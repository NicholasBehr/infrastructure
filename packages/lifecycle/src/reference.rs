// Operator-installed test controller. The paired signature authorizes one
// offline placement. A separate grant permits one isolated patch.
use super::*;
use provision::{digest, Delivery};
use serde_json::{json, Value};
const BASE: &str = "/var/lib/infrastructure-lifecycle";
const PLAN: &str = include_str!("reference.json");
const NS: &str = "infrastructure-test-first-install-v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Desired {
    project: String,
    deployment: String,
    service: String,
    cpu: u32,
    memory_mib: u32,
    root_mib: u32,
    persist_mib: u32,
    #[serde(flatten)]
    image: Image,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Image {
    release: Release,
    metadata: String,
    rootfs: String,
}

struct Binding {
    scope: Scope,
    pin: String,
    writer: String,
    admin: String,
}
fn binding(plan: &Desired) -> Result<Binding> {
    let identity = fs::read_to_string("/etc/infrastructure/identity")?;
    let fields: Vec<_> = identity.split_whitespace().collect();
    let &["test", host, "incus", hostname, _] = fields.as_slice() else {
        return Err("test Incus installation required".into());
    };
    require!(
        name(host)
            && name(hostname)
            && host != plan.deployment
            && plan.project == PROJECT
            && PROJECT == "test"
            && plan.deployment == "reference-01"
            && plan.service == "reference"
            && plan.cpu > 0
            && plan.memory_mib > 0
            && plan.root_mib > 0
            && plan.persist_mib > 0,
        "invalid test plan"
    );
    plan.image.release.validated_version()?;
    let state = Path::new("/var/lib/host-provision");
    let pin = digest(&read(&state.join("keys/reader.pub"))?);
    let admin = fs::read_to_string("/etc/infrastructure/backup-admin.pub")?;
    let dir = state.join("writers").join(&plan.deployment);
    let binding: Delivery = serde_json::from_slice(&read(&dir.join("binding"))?)?;
    let peer = &binding.peer;
    let writer = digest(peer.writer.as_bytes());
    let repo = &binding.repository;
    require!(
        peer.host == host
            && peer.deployment == plan.deployment
            && peer.admin == admin.trim()
            && binding.assignment.service == plan.service
            && binding.assignment.protected == ["persist"]
            && hex(repo, 64)
            && binding.locator == format!("deployments/{}/repository", plan.deployment)
            && serde_json::from_slice::<provision::Peer>(&read(&dir.join("peer"))?)? == *peer,
        "wrong writer binding"
    );
    let out = tool("ssh-keygen")
        .args(["-y", "-P", "", "-f"])
        .arg(dir.join("writer"))
        .output()?;
    require!(
        out.status.success()
            && provision::public(std::str::from_utf8(&out.stdout)?)
                .ok()
                .as_ref()
                == Some(&peer.writer),
        "wrong writer key"
    );
    Ok(Binding {
        scope: Scope {
            schema: 1,
            project: PROJECT.into(),
            repository: "NicholasBehr/infrastructure".into(),
            service_id: writer[..32].into(),
            repository_id: repo.clone(),
            host: host.into(),
            deployment: plan.deployment.clone(),
            instance: plan.deployment.clone(),
            service: plan.service.clone(),
            uuid: String::new(),
            upgrade: "manual".into(),
            network: "isolated".into(),
            cpu: plan.cpu,
            memory_mib: plan.memory_mib,
            root_mib: plan.root_mib,
            volumes: BTreeMap::from([(
                "persist".into(),
                Volume {
                    pool: "fast".into(),
                    guid: 0,
                    size_mib: plan.persist_mib,
                    backup: true,
                },
            )]),
        },
        pin,
        writer,
        admin,
    })
}

fn authorize(plan: &Desired, signature: String) -> Result<(Scope, String)> {
    let Binding {
        scope,
        pin,
        writer,
        admin,
    } = binding(plan)?;
    let host = &scope.host;
    let repo = &scope.repository_id;
    let body = format!("[\"{host}\",\"{pin}\",\"{repo}\",\"{writer}\",{PLAN}]");
    let grant = digest(body.as_bytes());
    provision::verify::<Value>(&provision::Signed { body, signature }, NS, &admin)
        .map_err(|_| "first-install signature mismatch")?;
    Ok((scope, grant))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Adoption {
    host: String,
    installation: String,
    deployment: String,
    repository: String,
    writer: String,
    uuid: String,
    persist_guid: u64,
    image: String,
    manifest: String,
    probe: String,
}

fn adoption(plan: &mut Desired, bytes: &[u8]) -> Result<(Scope, String, Adoption)> {
    let Binding {
        mut scope,
        pin,
        writer,
        admin,
    } = binding(plan)?;
    let signed: provision::Signed = serde_json::from_slice(bytes)?;
    let a: Adoption = provision::verify(&signed, "infrastructure-test-reference-adopt-v1", &admin)
        .map_err(|_| "invalid adoption signature")?;
    plan.image = serde_json::from_str(PATCH)?;
    require!(
        a.host == scope.host
            && a.installation == pin
            && a.deployment == scope.deployment
            && a.repository == scope.repository_id
            && a.writer == writer
            && a.image == plan.image.release.image
            && hex(&a.manifest, 64)
            && hex(&a.probe, 64),
        "wrong replacement binding"
    );
    scope.uuid = a.uuid.clone();
    scope.volumes.get_mut("persist").unwrap().guid = a.persist_guid;
    scope.validate(
        &plan.deployment,
        &fs::read_to_string("/etc/infrastructure/identity")?,
    )?;
    Ok((scope, digest(signed.body.as_bytes()), a))
}

// The signed handoff pins the new local identities. Check the reconstruction
// receipt and original probe before adding lifecycle labels to the guest.
fn adopt(scope: &Scope, r: &Release, a: &Adoption, grant: &str) -> Result<()> {
    let parent = Path::new(BASE).join(&scope.deployment);
    let _lease = lifecycle_lock(&parent)?;
    let lock = backup::instance_lock(&scope.instance)?;
    lock.try_lock()?;
    prepare_directory(Path::new("/run/infrastructure-lifecycle/client"))?;
    let dir = parent.join("placement");
    require!(
        !held(&parent)?
            && !dir.try_exists()?
            && !parent.join("current.json").try_exists()?
            && fs::read_dir("/var/lib/incus-backup/journals")?
                .all(|e| e.is_ok_and(|v| v.file_name() == "reference-01.lock")),
        "existing placement or history"
    );
    let manifest = read(Path::new("recovered/recovery.json"))?;
    let m: Value = serde_json::from_slice(&manifest)?;
    require!(
        digest(&manifest) == a.manifest
            && m["scope"]["repository_id"] == scope.repository_id
            && m["scope"]["deployment"] == scope.deployment
            && m["release"] == json!(r),
        "wrong source recovery point"
    );
    let ds = format!("system/host/recovery/{}", a.manifest);
    let local = |key: &str| zfs(&["get", "-Hp", "-s", "local", "-o", "value", key, &ds]);
    let copies: Vec<Value> = serde_json::from_str(&local("infrastructure:publication")?)?;
    let attempt = local("infrastructure:attempt")?;
    let rows = list(&["list", "local:", "--project", PROJECT, "--format", "json"])?;
    require!(
        rows.len() == 1
            && local("infrastructure:state")? == "reconstructed"
            && local("infrastructure:guest")? == a.uuid
            && copies.len() == 1
            && copies[0]["guid"] == a.persist_guid
            && hex(&attempt, 64)
            && rows[0]["expanded_config"]["user.infrastructure.attempt"] == attempt
            && rows[0]["expanded_config"]["user.infrastructure.recovery"] == a.manifest,
        "wrong reconstruction receipt"
    );
    scope.check_instance(r, State::Isolated, true)?;
    let probe = read(Path::new("probe"))?;
    require!(digest(&probe) == a.probe, "wrong recovery probe");
    let tmp = tempfile::tempdir_in(&parent)?;
    let mut file = File::create_new(tmp.path().join("probe"))?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    file.write_all(&probe)?;
    file.sync_all()?;
    health(scope, tmp.path(), "verify")?;
    scope.check_instance(r, State::Isolated, true)?;
    let labels = scope.labels(r).map(|(key, value)| format!("{key}={value}"));
    let target = format!("local:{}", scope.instance);
    let mut args = vec!["config", "set", &target, "--project", PROJECT];
    args.extend(labels.iter().map(String::as_str));
    incus(&args)?;
    scope.check(r, State::Isolated)?;
    save_placement(scope, grant, &tmp.path().join("identity.json"))?;
    fs::rename(tmp.path(), dir)?;
    File::open(parent)?.sync_all()?;
    Ok(())
}

fn health(scope: &Scope, dir: &Path, mode: &str) -> Result<()> {
    let target = format!("local:{}", scope.instance);
    for _ in 0..60 {
        if incus(&[
            "exec",
            &target,
            "--project",
            PROJECT,
            "-T",
            "--",
            "/run/current-system/sw/bin/systemctl",
            "is-active",
            "--quiet",
            "reference.service",
        ])
        .is_ok()
        {
            let status = tool("incus")
                .args([
                    "exec",
                    &target,
                    "--project",
                    PROJECT,
                    "-T",
                    "--",
                    "/run/current-system/sw/bin/reference-check",
                    mode,
                    "persist",
                ])
                .stdin(File::open(dir.join("probe"))?)
                .status()?;
            require!(status.success(), "offline reference check failed");
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Err("offline boot timeout".into())
}

const PATCH: &str = include_str!("reference-patch.json");
const PATCH_NS: &str = "infrastructure-test-reference-patch-v1";

fn patch(intent: &Path, signature: String, before: &Release) -> Result<Image> {
    let body = format!(r#"["{}",{PATCH}]"#, digest(&read(intent)?));
    let admin = fs::read_to_string("/etc/infrastructure/backup-admin.pub")?;
    let (_, image): (String, Image) =
        provision::verify(&provision::Signed { body, signature }, PATCH_NS, &admin)
            .map_err(|_| "patch signature mismatch")?;
    require!(
        eligible(before, &image.release, "patch")?,
        "ineligible patch"
    );
    Ok(image)
}

// Pre-stage immutable inputs while the old root is still serving. A failed
// download can retry. After Fencing no destructive step is ever replayed.
fn stage(image: &Image, assets: &Path) -> Result<()> {
    if selection::build::present(&image.release)? {
        return Ok(());
    }
    let scratch;
    let source = if assets.join("metadata.tar.xz").try_exists()? {
        assets
    } else {
        scratch = tempfile::tempdir_in(BASE)?;
        fetch(image, scratch.path())?;
        scratch.path()
    };
    selection::build::import(
        source,
        &image.release,
        image.metadata.clone(),
        image.rootfs.clone(),
    )
}

fn rotate(run: &Run, dir: &Path, image: &Image, grant: &str) -> Result<()> {
    let p = &run.plan;
    stage(image, &Path::new(BASE).join("reference/patch"))?;
    let recheck = || -> Result<()> {
        let assets = Path::new(BASE).join("reference");
        let intent = assets.join("intent.sig");
        let (_, current) = authorize(&serde_json::from_str(PLAN)?, fs::read_to_string(&intent)?)?;
        let signed = serde_json::from_slice(&read(&assets.join("patch.sig"))?)?;
        require!(
            current == grant
                && !held(&run.dir)?
                && patch(&intent, signed, &p.before)?.release == p.after,
            "changed authority or hold"
        );
        p.images()
    };
    recheck()?;
    p.check(&p.before, State::Isolated)?;
    // The reference root always uses fast. Allow a complete replacement
    // alongside the retained image and old root, even without ZFS sharing.
    let available = zfs(&[
        "get",
        "-Hp",
        "-o",
        "value",
        "available",
        "system/incus/fast",
    ])?
    .parse::<u64>()?;
    require!(
        available >= u64::from(p.root_mib) * 1048576,
        "insufficient fast capacity for replacement root"
    );
    let mut j = Journal {
        generation: p.generation,
        binding: run.binding.clone(),
        plan: Some(p.clone()),
        phase: Phase::Fencing,
        pre: None,
        post: None,
        snapshots: BTreeMap::new(),
    };
    run.persist(&mut j, Phase::Fencing)?;
    p.stop()?;
    run.rebuild_fenced(&mut j, recheck)?;
    let result = (|| -> Result<()> {
        p.check(&p.after, State::Isolated)?;
        health(p, dir, "verify")?;
        p.check(&p.after, State::Isolated)?;
        p.validate_set(&j.snapshots)?;
        p.images()?;
        run.persist(&mut j, Phase::Committed)
    })();
    if result.is_err() && p.check(&p.after, State::Isolated).is_ok() {
        p.stop()?;
    }
    result
}

// The old binary ignores patch.sig. Publish the complete replacement last.
// Never change placement, the paired writer or the original signed intent.
fn enable(plan: &Desired, assets: &Path) -> Result<()> {
    let mut signature = String::new();
    std::io::stdin().take(8193).read_to_string(&mut signature)?;
    require!(signature.len() <= 8192, "oversized signature");
    let base = Path::new(BASE);
    let parent = base.join(&plan.deployment);
    let _lease = lifecycle_lock(&parent)?;
    let intent = assets.join("intent.sig");
    let (_, grant) = authorize(plan, fs::read_to_string(&intent)?)?;
    patch(&intent, signature.clone(), &plan.image.release)?;
    let facts: Value = serde_json::from_slice(&read(&parent.join("placement/identity.json"))?)?;
    require!(
        facts["grant"] == grant
            && !held(&parent)?
            && !parent.join("current.json").try_exists()?
            && fs::metadata(base.join("controller"))?.ino()
                == fs::metadata(assets.join("controller"))?.ino(),
        "expected original controller and completed placement"
    );
    backup::save(&assets.join("patch.sig"), &json!(signature))?;
    let tmp = tempfile::NamedTempFile::new_in(base)?;
    fs::copy(env::current_exe()?, tmp.path())?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o700))?;
    tmp.as_file().sync_all()?;
    tmp.persist(base.join("controller"))?;
    File::open(base)?.sync_all()?;
    println!("Enabled isolated reference patch on the next reconciliation");
    Ok(())
}

fn fetch(plan: &Image, dir: &Path) -> Result<()> {
    let tag = format!("image-{}", plan.release.image);
    for (name, pin) in [
        ("metadata.tar.xz", &plan.metadata),
        ("rootfs.tar.xz", &plan.rootfs),
    ] {
        assets::fetch(&tag, name, pin, &dir.join(name))?;
    }
    Ok(())
}

pub(super) fn check_release(candidate: bool) -> Result<()> {
    let plan: Image = if candidate {
        serde_json::from_str(PATCH)?
    } else {
        serde_json::from_str::<Desired>(PLAN)?.image
    };
    let scratch = tempfile::tempdir()?;
    fetch(&plan, scratch.path())?;
    selection::build::verify_parts(scratch.path(), &plan.release, plan.metadata, plan.rootfs)?;
    println!("Verified reference image {}", plan.release.image);
    Ok(())
}

fn save_placement(scope: &Scope, grant: &str, record: &Path) -> Result<()> {
    backup::save(
        record,
        &json!({"grant":grant,"uuid":scope.uuid,"guids":{"persist":scope.volumes["persist"].guid},"repository":scope.repository_id,"service":scope.service_id,"installation":digest(&read(Path::new("/var/lib/host-provision/keys/reader.pub"))?)}),
    )?;
    Ok(())
}

fn reconcile(
    plan: &Desired,
    mut scope: Scope,
    grant: &str,
    capture: Option<&[u8]>,
    adopted: Option<Adoption>,
) -> Result<()> {
    let id = &plan.deployment;
    let parent = Path::new(BASE).join(id);
    let _lease = lifecycle_lock(&parent)?;
    let lock = backup::instance_lock(id)?;
    lock.try_lock()?;
    require!(!held(&parent)?, "held deployment");
    require!(
        !Path::new("/var/lib/incus-backup/journals/reference-01.pending").try_exists()?,
        "unresolved backup"
    );
    prepare_directory(Path::new("/run/infrastructure-lifecycle/client"))?;
    let dir = parent.join("placement");
    let record = dir.join("identity.json");
    let assets = Path::new(BASE).join("reference");
    let journal = parent.join("current.json").try_exists()?;
    require!(
        capture.is_none() || ((journal || adopted.is_some()) && record.try_exists()?),
        "capture requires committed patch"
    );
    let offer = assets.join("patch.sig");
    if let Some(ref a) = adopted {
        require!(
            !journal
                && !offer.try_exists()?
                && record.try_exists()?
                && digest(&read(&dir.join("probe"))?) == a.probe,
            "incomplete or conflicting adoption"
        );
        let facts: Value = serde_json::from_slice(&read(&record)?)?;
        require!(
            facts["uuid"] == a.uuid && facts["guids"]["persist"] == a.persist_guid,
            "changed adoption identity"
        );
    }
    let candidate = if offer.try_exists()? {
        Some(patch(
            &assets.join("intent.sig"),
            serde_json::from_slice(&read(&offer)?)?,
            &plan.image.release,
        )?)
    } else {
        None
    };
    require!(!journal || candidate.is_some(), "unresolved deployment");
    let rows = list(&["list", "local:", "--project", PROJECT, "--format", "json"])?;
    let fresh = !dir.try_exists()?;
    if fresh {
        require!(
            candidate.is_none() && rows.is_empty(),
            "expected empty test project"
        );
        for pool in ["fast", "bulk"] {
            let volumes = list(&[
                "storage",
                "volume",
                "list",
                &format!("local:{pool}"),
                "--project",
                PROJECT,
                "--format",
                "json",
            ])?;
            require!(
                !volumes.iter().any(|v| v["type"] == "custom"),
                "existing storage requires review"
            );
        }
        require!(
            fs::read_dir("/var/lib/incus-backup/journals")?
                .all(|e| e.is_ok_and(|v| v.file_name() == format!("{id}.lock").as_str())),
            "prior backup history"
        );
        stage(&plan.image, &assets)?;
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        File::open(&parent)?.sync_all()?;
        let mut random = [0u8; 32];
        File::open("/dev/urandom")?.read_exact(&mut random)?;
        let mut probe = File::create_new(dir.join("probe"))?;
        probe.set_permissions(fs::Permissions::from_mode(0o600))?;
        probe.write_all(digest(&random).as_bytes())?;
        probe.sync_all()?;
        File::open(&dir)?.sync_all()?;
        scope.create_reference(&plan.image.release)?;
    } else {
        require!(record.try_exists()?, "partial placement requires review");
        let facts: Value = serde_json::from_slice(&read(&record)?)?;
        require!(
            facts["grant"] == grant && rows.len() == 1,
            "changed placement or inventory"
        );
        scope.uuid = facts["uuid"].as_str().ok_or("missing UUID")?.into();
        scope.volumes.get_mut("persist").unwrap().guid =
            facts["guids"]["persist"].as_u64().ok_or("missing GUID")?;
    }
    scope.validate(id, &fs::read_to_string("/etc/infrastructure/identity")?)?;
    let upgrade = if let Some(image) = &candidate {
        let transition = Plan {
            scope: scope.clone(),
            generation: 1,
            before: plan.image.release.clone(),
            after: image.release.clone(),
        };
        let run = Run {
            binding: transition.binding()?,
            plan: transition,
            dir: parent.clone(),
        };
        if journal {
            let j = run.current()?;
            require!(
                j.phase == Phase::Committed,
                "interrupted reference upgrade requires inspection"
            );
            run.plan.images()?;
            run.plan.validate_set(&j.snapshots)?;
        }
        Some((run, image))
    } else {
        None
    };
    let release = match &upgrade {
        Some((run, _)) if journal => &run.plan.after,
        _ => &plan.image.release,
    };
    let stopped = fresh || rows[0]["status"] == "Stopped";
    if let Some(permit) = capture {
        scope.check(release, State::Isolated)?;
        health(&scope, &dir, "verify")?;
        backup::reference_capture(&scope, release, permit)?;
        health(&scope, &dir, "verify")?;
        return scope.check(release, State::Isolated);
    }
    if stopped {
        scope.check(release, State::Fenced)?;
        scope.start()?;
    }
    scope.check(release, State::Isolated)?;
    let verify = || -> Result<()> {
        if fresh {
            health(&scope, &dir, "enroll")?;
        }
        health(&scope, &dir, "verify")?;
        scope.check(release, State::Isolated)?;
        if fresh {
            save_placement(&scope, grant, &record)?;
        }
        Ok(())
    };
    if let Err(e) = verify() {
        if stopped && scope.check(release, State::Isolated).is_ok() {
            scope.stop()?;
        }
        return Err(e);
    }
    if let Some((run, image)) = &upgrade {
        if !journal {
            rotate(run, &dir, image, grant)?;
        }
    }
    if adopted.is_some() && backup::scheduled_reference(&scope, release, grant)? {
        health(&scope, &dir, "verify")?;
        scope.check(release, State::Isolated)?;
    }
    println!(
        "{id} offline healthy, UUID {}, persist GUID {}",
        scope.uuid, scope.volumes["persist"].guid
    );
    Ok(())
}

pub(super) fn run(args: &[&str]) -> Result<()> {
    let mut plan: Desired = serde_json::from_str(PLAN)?;
    let base = Path::new(BASE);
    let assets = base.join("reference");
    let sig = assets.join("intent.sig");
    match args {
        [action @ ("install" | "adopt")] => {
            let mut signature = String::new();
            std::io::stdin().take(8193).read_to_string(&mut signature)?;
            require!(signature.len() <= 8192, "oversized signature");

            let _lock = lifecycle_lock(base)?;
            require!(
                !base.join("controller").try_exists()? && !assets.try_exists()?,
                "existing controller or partial installation"
            );
            let tmp = tempfile::tempdir_in(base)?;
            let file = if *action == "adopt" {
                let (scope, grant, a) = adoption(&mut plan, signature.as_bytes())?;
                adopt(&scope, &plan.image.release, &a, &grant)?;
                "adopt.json"
            } else {
                authorize(&plan, signature.clone())?;
                "intent.sig"
            };
            if *action == "install" && Path::new("metadata.tar.xz").try_exists()? {
                for part in ["metadata.tar.xz", "rootfs.tar.xz"] {
                    fs::copy(part, tmp.path().join(part))?;
                    File::open(tmp.path().join(part))?.sync_all()?;
                }
            }
            fs::write(tmp.path().join(file), signature)?;
            File::open(tmp.path().join(file))?.sync_all()?;
            fs::copy(env::current_exe()?, tmp.path().join("controller"))?;
            File::open(tmp.path().join("controller"))?.sync_all()?;
            File::open(tmp.path())?.sync_all()?;
            fs::rename(tmp.path(), &assets)?;
            fs::hard_link(assets.join("controller"), base.join("controller"))?;
            File::open(base)?.sync_all()?;
            require!(
                tool("systemctl")
                    .args(["start", "infra-reconcile.timer"])
                    .status()?
                    .success(),
                "timer start failed"
            );
            println!("Installed offline reference controller");
            Ok(())
        }
        ["enable-patch"] => enable(&plan, &assets),
        [action @ ("reconcile" | "capture-reference" | "capture-stdin")] => {
            require!(
                tool("systemctl")
                    .args(["is-active", "--quiet", "host-bootstrap.service"])
                    .status()?
                    .success()
                    && tool("systemctl")
                        .args(["is-active", "--quiet", "provision-identity.service"])
                        .status()?
                        .success(),
                "host preparation incomplete"
            );
            let handoff = assets.join("adopt.json");
            let (scope, grant, adopted) = if handoff.try_exists()? {
                require!(!sig.try_exists()?, "conflicting authorities");
                let (scope, grant, a) = adoption(&mut plan, &read(&handoff)?)?;
                (scope, grant, Some(a))
            } else {
                let (scope, grant) = authorize(&plan, fs::read_to_string(sig)?)?;
                (scope, grant, None)
            };
            let permit = match *action {
                "capture-stdin" => {
                    Some(provision::bytes(std::io::stdin()).map_err(|_| "invalid capture permit")?)
                }
                "capture-reference" => Some(read(Path::new(
                    "/etc/infrastructure/reference-backup.json",
                ))?),
                _ => None,
            };
            reconcile(&plan, scope, &grant, permit.as_deref(), adopted)
        }
        _ => Err("expected install, adopt, enable-patch, reconcile or capture-reference".into()),
    }
}
