// Operator-installed test controller. The paired signature authorizes one
// offline placement, never online activation, rollback, or replacement.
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
    release: Release,
    metadata: String,
    rootfs: String,
}

fn authorize(plan: &Desired, signature: String) -> Result<(Scope, String)> {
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
    plan.release.validated_version()?;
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
    let body = format!("[\"{host}\",\"{pin}\",\"{repo}\",\"{writer}\",{PLAN}]");
    let grant = digest(body.as_bytes());
    provision::verify::<Value>(&provision::Signed { body, signature }, NS, &admin)
        .map_err(|_| "first-install signature mismatch")?;
    Ok((
        Scope {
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
        grant,
    ))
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

// Substitution into a disposable store keeps the test key out of host trust.
// Resolve only the two signed store links under that store, never on the host.
fn fetch(dir: &Path) -> Result<()> {
    const IMAGE: &str = "/nix/store/bvphh2jmsrnf5smvqra02gw6h1gzmasz-reference-image";
    const KEY: &str =
        "nb-infrastructure-test.cachix.org-1:GS1LtPLkmRF30s0dsuJU2kXN5igosXM6L+IYnMykQjQ=";
    let store = dir.join("store");
    let status = tool("timeout")
        .args(["300", "nix-store", "--store"])
        .arg(&store)
        .env("HOME", dir)
        .args([
            "--option",
            "trusted-public-keys",
            KEY,
            "--option",
            "require-sigs",
            "true",
            "--option",
            "substituters",
            "https://nb-infrastructure-test.cachix.org?trusted=false",
            "--option",
            "max-jobs",
            "0",
            "--option",
            "builders",
            "",
            "--realise",
            IMAGE,
        ])
        .status()?;
    require!(status.success(), "signed test image unavailable");
    let image = store.join(&IMAGE[1..]);
    let base = store.join("nix/store").canonicalize()?;
    for name in ["metadata.tar.xz", "rootfs.tar.xz"] {
        let link = fs::read_link(image.join(name))?;
        let relative = link.strip_prefix("/nix/store")?;
        require!(
            relative
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_))),
            "invalid artifact link"
        );
        let path = base.join(relative);
        require!(
            path.canonicalize()? == path && path.is_file(),
            "unexpected artifact location"
        );
        fs::hard_link(path, dir.join(name))?;
    }
    Ok(())
}

pub(super) fn check_cache() -> Result<()> {
    let plan: Desired = serde_json::from_str(PLAN)?;
    let scratch = tempfile::tempdir()?;
    fetch(scratch.path())?;
    selection::build::verify_parts(scratch.path(), &plan.release, plan.metadata, plan.rootfs)?;
    println!("Verified reference image {}", plan.release.image);
    Ok(())
}

fn reconcile(plan: &Desired, mut scope: Scope, grant: &str) -> Result<()> {
    let id = &plan.deployment;
    let parent = Path::new(BASE).join(id);
    let _lease = lifecycle_lock(&parent)?;
    let lock = backup::instance_lock(id)?;
    lock.try_lock()?;
    require!(
        !held(&parent)? && !parent.join("current.json").try_exists()?,
        "held or unresolved deployment"
    );
    prepare_directory(Path::new("/run/infrastructure-lifecycle/client"))?;
    let dir = parent.join("placement");
    let record = dir.join("identity.json");
    let release = &plan.release;
    let rows = list(&["list", "local:", "--project", PROJECT, "--format", "json"])?;
    let fresh = !dir.try_exists()?;
    if fresh {
        require!(rows.is_empty(), "expected empty test project");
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
        if !selection::build::present(release)? {
            let assets = Path::new(BASE).join("reference");
            let scratch;
            let source = if assets.join("metadata.tar.xz").try_exists()? {
                assets.as_path()
            } else {
                scratch = tempfile::tempdir_in(BASE)?;
                fetch(scratch.path())?;
                scratch.path()
            };
            selection::build::import(source, release, plan.metadata.clone(), plan.rootfs.clone())?;
        }
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        File::open(&parent)?.sync_all()?;
        let mut random = [0u8; 32];
        File::open("/dev/urandom")?.read_exact(&mut random)?;
        let mut probe = File::create_new(dir.join("probe"))?;
        probe.set_permissions(fs::Permissions::from_mode(0o600))?;
        probe.write_all(digest(&random).as_bytes())?;
        probe.sync_all()?;
        File::open(&dir)?.sync_all()?;
        scope.create_reference(release)?;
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
    let stopped = fresh || rows[0]["status"] == "Stopped";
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
            backup::save(
                &record,
                &json!({"grant":grant,"uuid":scope.uuid,"guids":{"persist":scope.volumes["persist"].guid},"repository":scope.repository_id,"service":scope.service_id,"installation":digest(&read(Path::new("/var/lib/host-provision/keys/reader.pub"))?)}),
            )?;
        }
        Ok(())
    };
    if let Err(e) = verify() {
        if stopped && scope.check(release, State::Isolated).is_ok() {
            scope.stop()?;
        }
        return Err(e);
    }
    println!(
        "{id} offline healthy, UUID {}, persist GUID {}",
        scope.uuid, scope.volumes["persist"].guid
    );
    Ok(())
}

pub(super) fn run(args: &[&str]) -> Result<()> {
    let plan: Desired = serde_json::from_str(PLAN)?;
    let base = Path::new(BASE);
    let assets = base.join("reference");
    let sig = assets.join("intent.sig");
    match args {
        ["install"] => {
            let mut signature = String::new();
            std::io::stdin().take(8193).read_to_string(&mut signature)?;
            require!(signature.len() <= 8192, "oversized signature");
            authorize(&plan, signature.clone())?;
            let _lock = lifecycle_lock(base)?;
            require!(
                !base.join("controller").try_exists()? && !assets.try_exists()?,
                "existing controller or partial installation"
            );
            let tmp = tempfile::tempdir_in(base)?;
            if Path::new("metadata.tar.xz").try_exists()? {
                for part in ["metadata.tar.xz", "rootfs.tar.xz"] {
                    fs::copy(part, tmp.path().join(part))?;
                    File::open(tmp.path().join(part))?.sync_all()?;
                }
            }
            fs::write(tmp.path().join("intent.sig"), signature)?;
            File::open(tmp.path().join("intent.sig"))?.sync_all()?;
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
        ["reconcile"] => {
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
            let (scope, grant) = authorize(&plan, fs::read_to_string(sig)?)?;
            reconcile(&plan, scope, &grant)
        }
        _ => Err("expected install or reconcile".into()),
    }
}
