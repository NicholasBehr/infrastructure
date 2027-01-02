// One lease per instance spans capture, upload and verification. Other deployments remain independent.
use super::*;
use serde_json::{json, Value};
mod policy;
#[cfg(any(feature = "fixture", feature = "native-test"))]
pub(super) mod recovery_release;
mod repository;
mod retention;
use policy::Runtime;
use repository::Repository;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    host: String,
    user: String,
    port: u16,
    #[cfg(feature = "fixture")]
    #[serde(default)]
    paired: bool,
    #[cfg(feature = "fixture")]
    #[serde(skip)]
    runtime_digest: String,
    #[serde(skip)]
    known_hosts: Vec<u8>,
    #[cfg(feature = "reference-test")]
    #[serde(skip)]
    prefix: String,
}
enum CaptureUse<'a> {
    Rotation {
        binding: &'a str,
        required: State,
    },
    #[cfg(feature = "native-test")]
    IsolatedDrill,
}
struct Registry {
    endpoint: Endpoint,
    deployments: Vec<Scope>,
}
fn journals() -> PathBuf {
    root().join("var/lib/incus-backup/journals")
}
pub fn lock_path(id: &str) -> PathBuf {
    journals().join(format!("{id}.lock"))
}
fn private(dir: &Path) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let m = dir.symlink_metadata()?;
    require!(
        m.is_dir() && m.uid() == fs::metadata("/proc/self")?.uid() && m.mode() & 0o077 == 0,
        "unsafe backup directory"
    );
    Ok(())
}
pub(super) fn save(path: &Path, data: &Value) -> Result<()> {
    let dir = path.parent().ok_or("bad journal path")?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut tmp, data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    File::open(dir)?.sync_all()?;
    Ok(())
}
fn nanos() -> Result<u128> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos())
}
// The key exists only during creation on tmpfs. Never mount a stale
// dataset or hide an existing directory with a second mount.
#[cfg(any(feature = "native-test", feature = "reference-test"))]
fn boot_spool(dir: &Path) -> Result<String> {
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    require!(hex(&boot.trim().replace('-', ""), 32), "invalid boot id");
    let dataset = format!("system/host/staging-{}", boot.trim());
    let _lock = lifecycle_lock(Path::new("/run/infrastructure-spool"))?;
    private(dir)?;
    require!(dir.canonicalize()? == dir, "invalid staging directory");
    if dir.metadata()?.dev() == dir.parent().ok_or("missing parent")?.metadata()?.dev() {
        require!(
            fs::read_dir(dir)?.next().is_none(),
            "occupied staging directory"
        );
        let mut key = tempfile::NamedTempFile::new_in("/run")?;
        let mut buf = [0; 32];
        File::open("/dev/urandom")?.read_exact(&mut buf)?;
        key.write_all(&buf)?;
        zfs(&[
            "create",
            "-o",
            "encryption=aes-256-gcm",
            "-o",
            "keyformat=raw",
            "-o",
            &format!("keylocation=file://{}", key.path().display()),
            "-o",
            &format!("mountpoint={}", dir.display()),
            "-o",
            "canmount=noauto",
            "-o",
            if cfg!(feature = "reference-test") {
                "quota=5G"
            } else {
                "quota=1G"
            },
            &dataset,
        ])?;
        key.close()?;
        zfs(&["mount", &dataset])?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(dataset)
}
// Require a dedicated, private encrypted spool. A missing mount must never
// silently redirect a send stream onto the host root filesystem.
fn spool(instance: &str) -> Result<tempfile::TempDir> {
    const MOUNT: &str = "/var/lib/incus-backup/staging";
    let dir = root().join(&MOUNT[1..]);
    #[cfg(any(feature = "native-test", feature = "reference-test"))]
    let expected = boot_spool(&dir)?;
    let table = fs::read_to_string(root().join("proc/self/mountinfo"))?;
    let mut mounts = table
        .lines()
        .filter(|line| line.split_whitespace().nth(4) == Some(MOUNT));
    let entry = mounts.next().ok_or("backup spool not mounted")?;
    let (_, right) = entry.split_once(" - ").ok_or("invalid spool mount")?;
    let mut fsinfo = right.split_whitespace();
    require!(
        mounts.next().is_none()
            && entry.split_whitespace().nth(3) == Some("/")
            && fsinfo.next() == Some("zfs")
            && dir.canonicalize()? == dir,
        "unsafe spool mount"
    );
    let dataset = fsinfo.next().ok_or("missing spool dataset")?;
    #[cfg(any(feature = "native-test", feature = "reference-test"))]
    require!(dataset == expected, "foreign staging dataset");
    require!(
        dataset.starts_with("system/host/")
            && !dataset.contains('@')
            && matches!(
                zfs(&["get", "-Hp", "-o", "value", "encryption", dataset])?.as_str(),
                "aes-128-ccm"
                    | "aes-192-ccm"
                    | "aes-256-ccm"
                    | "aes-128-gcm"
                    | "aes-192-gcm"
                    | "aes-256-gcm"
            ),
        "encrypted backup spool required"
    );
    private(&dir)?;
    let target = dir.join(instance);
    private(&target)?;
    require!(
        target.metadata()?.dev() == dir.metadata()?.dev()
            && fs::read_dir(&target)?.next().is_none(),
        "unexpected or interrupted backup staging"
    );
    Ok(tempfile::tempdir_in(target)?)
}
fn check_space(path: &Path, mib: u64) -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let p = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // statvfs initializes the output on success.
    let free = unsafe {
        if libc::statvfs(p.as_ptr(), info.as_mut_ptr()) != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let info = info.assume_init();
        u128::from(info.f_bavail) * u128::from(info.f_frsize)
    };
    require!(
        free >= (u128::from(mib) + 128) * 1048576,
        "insufficient spool space for backup and verification"
    );
    Ok(())
}
fn supplied() -> Result<(Registry, Runtime)> {
    let etc = root().join("etc/infrastructure");
    let (registry, runtime) = Runtime::load()?;
    let identity = fs::read_to_string(etc.join("identity"))?;
    let mut used = BTreeSet::new();
    for s in &registry.deployments {
        s.validate(&s.deployment, &identity)?;
        for (i, key) in [
            &s.deployment,
            &s.instance,
            &s.uuid,
            &s.service_id,
            &s.repository_id,
        ]
        .into_iter()
        .enumerate()
        {
            require!(used.insert((i, key)), "duplicate backup identity");
        }
    }
    Ok((registry, runtime))
}
pub(super) fn enrolled(id: &str) -> Result<Scope> {
    let (registry, _) = supplied()?;
    let scope = registry
        .deployments
        .into_iter()
        .find(|s| s.deployment == id)
        .ok_or("unregistered deployment")?;
    Ok(scope)
}
fn idle(id: &str) -> Result<Scope> {
    let scope = enrolled(id)?;
    require!(
        !journals()
            .join(format!("{}.pending", scope.instance))
            .try_exists()?,
        "unresolved incident"
    );
    Ok(scope)
}
pub(super) fn installed(id: &str) -> Result<(Scope, Release)> {
    let scope = idle(id)?;
    let (release, state) = scope.live()?;
    require!(state == State::Online, "expected online guest");
    Ok((scope, release))
}

#[cfg(feature = "native-test")]
pub(super) fn growth(id: &str, generation: u64, config: &Value) -> Result<Scope> {
    let desired = idle(id)?;
    let mut observed = desired.clone();
    observed.cpu = config["limits.cpu"].as_str().ok_or("cpu")?.parse()?;
    observed.memory_mib = config["limits.memory"]
        .as_str()
        .and_then(|s| s.strip_suffix("MiB"))
        .ok_or("memory")?
        .parse()?;
    require!(
        observed.cpu > 0
            && observed.cpu <= desired.cpu
            && observed.memory_mib > 0
            && observed.memory_mib <= desired.memory_mib
            && (observed.cpu, observed.memory_mib) != (desired.cpu, desired.memory_mib),
        "unsafe resize"
    );
    // Match every other property, including the disk quotas and volume identities.
    let (release, state) = observed.live()?;
    let fleet = fleet::verified_scope(&desired)?;
    require!(
        state == State::Online && fleet.generation() == generation,
        "stale resize"
    );
    fleet::choose(&fleet, &desired.service, &desired.upgrade, Some(&release))?;
    Ok(desired)
}

#[cfg(feature = "native-test")]
pub(super) fn host_point(scope: &Scope, release: &Release) -> Result<String> {
    let point: String = serde_json::from_slice(&read(
        &journals().join(format!("{}.latest", scope.instance)),
    )?)?;
    scope.recovery(&point, release)?;
    let file = journals().join(format!("{PROJECT}-{}-{point}/state.json", scope.instance));
    let raw = read(&file)?;
    let digest = format!("{:x}", Sha256::digest(&raw));
    let receipt = scope.receipt(&point, &digest)?;
    require!(
        receipt["release"] == json!(release),
        "wrong host recovery release"
    );
    Ok(digest)
}

impl Scope {
    pub(super) fn live(&self) -> Result<(Release, State)> {
        let rows = list(&["list", "local:", "--project", PROJECT, "--format", "json"])?;
        let row = rows
            .iter()
            .find(|i| i["name"] == self.instance)
            .ok_or("guest absent")?;
        let config = &row["expanded_config"];
        let field = |k: &str| config[k].as_str().unwrap_or("").to_string();
        let release = Release {
            image: field("volatile.base_image"),
            revision: field("user.service.revision"),
            version: field("user.infrastructure.version"),
        };
        release.validated_version()?;
        let state = match (
            row["status"].as_str(),
            row["expanded_devices"].get("eth0").is_some(),
        ) {
            (Some("Running"), true) => State::Online,
            (Some("Stopped"), true) => State::StoppedOnline,
            (Some("Running"), false) => State::Isolated,
            _ => return Err("unsupported backup state".into()),
        };
        self.check(&release, state)?;
        Ok((release, state))
    }
    fn capture(
        &self,
        endpoint: &Endpoint,
        pending: &Path,
        rotation: bool,
        slot: Option<u64>,
        controller: Option<u64>,
    ) -> Result<(String, String)> {
        let (release, state) = self.live()?;
        require!(
            if cfg!(feature = "reference-test") {
                !rotation && state == State::Isolated && controller.is_none()
            } else if cfg!(feature = "native-test") {
                if controller.is_some() {
                    !rotation && slot.is_some() && state == State::Online
                } else if rotation {
                    state != State::StoppedOnline
                } else {
                    state == State::Isolated
                }
            } else if rotation {
                state != State::StoppedOnline
            } else {
                cfg!(feature = "fixture") || state != State::Isolated
            },
            "unexpected backup mode"
        );
        let lifecycle = root()
            .join("var/lib/infrastructure-lifecycle")
            .join(&self.deployment)
            .join("current.json");
        let transition = if rotation {
            let j: Journal = serde_json::from_slice(&read(&lifecycle)?)?;
            let plan = j.plan.as_ref().ok_or("missing pinned transition")?;
            plan.valid_time()?;
            let binding = plan.binding()?;
            let (phase, expected) = if state == State::Online {
                (Phase::PreBackup, &plan.before)
            } else {
                (Phase::PostBackup, &plan.after)
            };
            require!(
                j.phase == phase
                    && j.binding == binding
                    && j.generation == plan.generation
                    && json!(plan.scope) == json!(self)
                    && json!(expected) == json!(release),
                "wrong rotation request"
            );
            Some(binding)
        } else {
            if lifecycle.try_exists()? {
                let j: Journal = serde_json::from_slice(&read(&lifecycle)?)?;
                require!(j.phase.resolved(), "lifecycle unresolved");
            }
            None
        };
        let stage = spool(&self.instance)?;
        let expected: u64 = self
            .volumes
            .values()
            .filter(|v| v.backup)
            .map(|v| u64::from(v.size_mib))
            .sum();
        check_space(stage.path(), expected)?;
        #[cfg(feature = "native-test")]
        if !rotation {
            let fleet = fleet::verified_scope(self)?;
            if let Some(generation) = controller {
                let next = fleet::choose(&fleet, &self.service, &self.upgrade, Some(&release))?;
                require!(
                    fleet.generation() == generation
                        && (next.is_none()
                            || held(lifecycle.parent().ok_or("deployment directory")?)?),
                    "backup decision changed"
                );
            }
        }
        let repo = Repository::open(self, endpoint)?;
        repo.image(stage.path(), &release.image)?;
        self.check(&release, state)?;
        check_space(stage.path(), expected)?;
        let stamp = nanos()?;
        let point = format!("backup-guests-{stamp}-{}", std::process::id());
        let running = state != State::StoppedOnline;
        let stopped = if state == State::Isolated {
            State::Fenced
        } else {
            State::StoppedOnline
        };
        let mut record = json!({"schema_version":1,"project":PROJECT,"instance":self.instance,"instance_id":self.uuid,
            "instance_kind":"container","original_status":if running{"Running"}else{"Stopped"},
            "recovery_point":point,"phase":"prepared","scope":self,"release":release,"since":stamp.to_string(),
            "rotation":rotation,"isolated":state==State::Isolated,
            "binding":{"service_id":self.service_id,"repository_id":self.repository_id,"image":release.image,"revision":release.revision},
            "snapshots":[]});
        #[cfg(any(feature = "native-test", feature = "reference-test"))]
        {
            record["binding"]["writer_sha256"] = json!(repo.writer_fingerprint()?);
        }
        save(pending, &record)?;
        if running {
            self.stop()?;
        }
        self.check(&release, stopped)?;
        let mut snapshots = BTreeMap::new();
        for (role, v) in self.volumes.iter().filter(|(_, v)| v.backup) {
            let ds = self.dataset(role)?;
            require!(
                zfs(&[
                    "list",
                    "-H",
                    "-r",
                    "-t",
                    "filesystem,volume",
                    "-o",
                    "name",
                    &ds
                ])? == ds,
                "nested datasets cannot be captured as one filesystem"
            );
            require!(
                zfs(&["get", "-Hp", "-o", "value", "mounted", &ds])? == "no",
                "volume mounted during quiescence"
            );
            let source = self.source(role);
            incus(&[
                "storage",
                "volume",
                "snapshot",
                "create",
                &format!("local:{}", v.pool),
                &source,
                &point,
                "--project",
                PROJECT,
            ])?;
            let snap = format!("{ds}@snapshot-{point}");
            let id = guid(&snap)?;
            require!(id != 0, "invalid snapshot identity");
            snapshots.insert(role, (snap, id));
            record["snapshots"].as_array_mut().unwrap().push(
                json!({"pool":v.pool,"volume":source,"snapshot":point,"guid":id,"role":role}),
            );
            save(pending, &record)?;
        }
        self.check(&release, stopped)?;
        if running {
            self.start()?;
        }
        self.check(&release, state)?;
        record["phase"] = json!("captured");
        save(pending, &record)?;
        let mut files = vec![];
        for (role, (snap, id)) in &snapshots {
            require!(guid(snap)? == *id, "snapshot changed before export");
            let path = format!("{role}.zfs");
            let output = File::create_new(stage.path().join(&path))?;
            let status = tool("zfs").args(["send", snap]).stdout(output).status()?;
            require!(
                status.success() && guid(snap)? == *id,
                "snapshot stream failed"
            );
            #[cfg(feature = "reference-test")]
            require!(
                stage.path().join(&path).metadata()?.len() <= 64 * 1048576,
                "reference stream exceeds test limit"
            );
            files.push(path);
        }
        let digest = repo.publish(stage.path(), &point, record.clone(), &files)?;
        stage.close()?;
        record["manifest_sha256"] = json!(digest);
        record["phase"] = json!("verified");
        save(pending, &record)?;
        self.check(&release, state)?;
        for (role, (snap, id)) in snapshots {
            require!(guid(&snap)? == id, "snapshot changed during backup");
            incus(&[
                "storage",
                "volume",
                "snapshot",
                "delete",
                &format!("local:{}", self.volumes[role].pool),
                &self.source(role),
                &point,
                "--project",
                PROJECT,
            ])?;
        }
        let dir = journals().join(format!("{PROJECT}-{}-{point}", self.instance));
        private(&dir)?;
        record["phase"] = json!("cleaned");
        // Keep the transition binding local. The archived manifest remains unchanged.
        if let Some(binding) = transition {
            record["transition"] = json!(binding);
        }
        if let Some(slot) = slot {
            record["scheduled_slot"] = json!(slot);
        }
        save(&dir.join("state.json"), &record)?;
        save(
            &journals().join(format!("{}.latest", self.instance)),
            &json!(point),
        )?;
        let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(&record)?));
        Ok((point, digest))
    }
    fn receipt(&self, point: &str, expected: &str) -> Result<Value> {
        require!(
            point.starts_with("backup-guests-")
                && point
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-'),
            "unsafe recovery point"
        );
        let path = journals().join(format!("{PROJECT}-{}-{point}/state.json", self.instance));
        let raw = read(&path)?;
        require!(
            expected == format!("{:x}", Sha256::digest(&raw)),
            "capture receipt changed"
        );
        let receipt: Value = serde_json::from_slice(&raw)?;
        require!(
            receipt["phase"] == "cleaned"
                && receipt["project"] == PROJECT
                && receipt["recovery_point"] == point
                && receipt["scope"] == json!(self)
                && receipt["manifest_sha256"]
                    .as_str()
                    .is_some_and(|s| hex(s, 64)),
            "wrong capture binding"
        );
        Ok(receipt)
    }
    fn completed_window(&self, slot: u64) -> Result<Option<String>> {
        Ok(self.window_receipt(slot)?.map(|(_, point)| point))
    }
    fn window_receipt(&self, slot: u64) -> Result<Option<(u64, String)>> {
        let path = journals().join(format!("{}.window", self.instance));
        if !path.try_exists()? {
            return Ok(None);
        }
        let done: Value = serde_json::from_slice(&read(&path)?)?;
        if done["scope"] != json!(self) {
            return Ok(None);
        }
        let saved = done["slot"].as_u64().ok_or("bad window receipt")?;
        if saved < slot {
            return Ok(None);
        }
        require!(saved <= now()? / 21600, "future backup window");
        let point = done["point"].as_str().ok_or("missing scheduled point")?;
        let digest = done["sha256"].as_str().ok_or("missing scheduled digest")?;
        let receipt = self.receipt(point, digest)?;
        require!(
            receipt["rotation"] == false && receipt["scheduled_slot"] == saved,
            "wrong scheduled receipt"
        );
        Ok(Some((saved, point.to_owned())))
    }
    fn fresh_capture(&self, since: u128, expected: &str, usage: CaptureUse) -> Result<String> {
        let point: String = serde_json::from_slice(&read(
            &journals().join(format!("{}.latest", self.instance)),
        )?)?;
        let (release, state) = self.live()?;
        self.recovery(&point, &release)?;
        let receipt = self.receipt(&point, expected)?;
        let required = match usage {
            CaptureUse::Rotation { binding, required } => {
                require!(
                    receipt["rotation"] == true && receipt["transition"] == binding,
                    "wrong capture binding"
                );
                required
            }
            #[cfg(feature = "native-test")]
            CaptureUse::IsolatedDrill => {
                require!(
                    receipt["rotation"] == false
                        && receipt.get("transition").is_none()
                        && receipt["scheduled_slot"].is_u64(),
                    "expected scheduled capture"
                );
                State::Isolated
            }
        };
        let stamp = receipt["since"]
            .as_str()
            .ok_or("missing capture time")?
            .parse::<u128>()?;
        require!(
            stamp >= since
                && stamp <= nanos()?
                && receipt["release"] == json!(release)
                && receipt["isolated"] == (required == State::Isolated)
                && state == required,
            "stale or mismatched recovery point"
        );
        Ok(point)
    }
}
mod rotation;
pub(super) use rotation::{Rotation, Verified};

fn capture_all(action: &str) -> Result<()> {
    let (registry, runtime) = supplied()?;
    let guests = list(&["list", "local:", "--project", PROJECT, "--format", "json"])?;
    let mut names: BTreeSet<_> = registry
        .deployments
        .iter()
        .map(|s| s.instance.as_str())
        .collect();
    for guest in guests {
        require!(
            guest["project"] == PROJECT
                && guest["type"] == "container"
                && guest["ephemeral"] == false
                && names.remove(guest["name"].as_str().ok_or("missing instance name")?),
            "backup inventory mismatch"
        );
    }
    require!(names.is_empty(), "registered guest absent");
    let failed = std::sync::atomic::AtomicBool::new(false);
    parallel(registry.deployments.iter(), runtime.connections, |scope| {
        if let Err(e) = run(&[action, &scope.instance]) {
            eprintln!("{}: {e}", scope.instance);
            failed.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    });
    require!(!failed.into_inner(), "one or more captures failed");
    Ok(())
}
pub(super) fn instance_lock(id: &str) -> Result<File> {
    private(&journals())?;
    Ok(File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path(id))?)
}

pub fn run(args: &[&str]) -> Result<()> {
    if args == ["capture-all"] {
        return capture_all("capture");
    }
    if args == ["capture-due"] {
        return capture_all("scheduled");
    }
    let id =
        match args {
            #[cfg(feature = "fixture")]
            ["release-recovery", id] => *id,
            #[cfg(feature = "native-test")]
            ["verify-capture", id, _, _] => *id,
            ["resolve", id, _] | ["capture" | "scheduled" | "retention-plan", id] => *id,
            _ => return Err(
                "usage: backup-guests capture-all | capture INSTANCE | resolve INSTANCE OPERATION"
                    .into(),
            ),
        };
    require!(name(id), "invalid instance");
    let lock = instance_lock(id)?;
    if matches!(args[0], "capture" | "scheduled") {
        lock.try_lock()?;
    } else {
        lock.lock()?;
    }
    #[cfg(feature = "native-test")]
    host::ensure_idle()?;
    let pending = journals().join(format!("{id}.pending"));
    if let ["resolve", _, operation] = args {
        let record: Value = serde_json::from_slice(&read(&pending)?)?;
        let expected = record
            .get("operation")
            .or_else(|| record.get("recovery_point"))
            .and_then(Value::as_str)
            .ok_or("unknown incident")?;
        require!(
            *operation == expected
                && operation
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
            "wrong incident ID"
        );
        let audit = journals().join(format!("{id}-{operation}.resolved"));
        require!(!audit.try_exists()?, "incident already acknowledged");
        fs::rename(pending, audit)?;
        File::open(journals())?.sync_all()?;
        return Ok(());
    }
    require!(
        !pending.try_exists()?,
        "unresolved backup or lifecycle incident"
    );
    let (registry, runtime) = supplied()?;
    let scope = registry
        .deployments
        .iter()
        .find(|s| s.instance == id)
        .ok_or("unregistered instance")?;
    #[cfg(feature = "fixture")]
    if args[0] == "release-recovery" {
        return recovery_release::run(scope, &pending);
    }
    // Exercise the locked preconditions on a fenced lab container. This
    // path cannot create an incident, invoke a worker or authorize rotation.
    #[cfg(feature = "native-test")]
    if let ["verify-capture", _, since, expected] = args {
        let point = scope.fresh_capture(since.parse()?, expected, CaptureUse::IsolatedDrill)?;
        println!("{point}");
        return Ok(());
    }
    if args[0] == "retention-plan" {
        return retention::report(scope, runtime.policy(scope)?);
    }
    capture_locked(
        scope,
        &registry,
        &runtime,
        &pending,
        args[0] == "scheduled",
        None,
    )?;
    Ok(())
}

#[cfg(feature = "native-test")]
pub(super) fn scheduled(
    id: &str,
    generation: u64,
    decision: &fleet::Decision,
) -> Result<&'static str> {
    let dir = root().join("var/lib/infrastructure-lifecycle").join(id);
    let _deployment = lifecycle_lock(&dir)?;
    let hold = held(&dir)?;
    require!(
        hold == matches!(decision, fleet::Decision::Held),
        "hold changed since observation"
    );
    let (registry, runtime) = supplied()?;
    let scope = registry
        .deployments
        .iter()
        .find(|s| s.deployment == id)
        .ok_or("deployment absent")?;
    let lock = instance_lock(&scope.instance)?;
    lock.try_lock()?;
    let pending = journals().join(format!("{}.pending", scope.instance));
    require!(!pending.try_exists()?, "unresolved incident");
    if matches!(decision, fleet::Decision::Activate) {
        require!(placement::ready(id, generation)?, "no initial release");
        recovery_release::isolated_bridge()?;
        recovery_release::health(scope)?;
        let slot = runtime
            .policy(scope)?
            .due(now()?)
            .ok_or("no backup window")?;
        let _slot = runtime.slot()?;
        let since = nanos()?;
        let (point, digest) =
            scope.capture(&registry.endpoint, &pending, false, Some(slot), None)?;
        require!(
            scope.fresh_capture(since, &digest, CaptureUse::IsolatedDrill)? == point,
            "initial backup changed"
        );
        recovery_release::health(scope)?;
        require!(placement::ready(id, generation)?, "initial release changed");
        let (release, state) = scope.live()?;
        require!(state == State::Isolated, "expected isolated guest");
        scope.stop()?;
        scope.check(&release, State::Fenced)?;
        recovery_release::isolated_bridge()?;
        require!(
            fleet::verified_scope(scope)?.generation() == generation,
            "initial authority changed"
        );
        placement::consume()?;
        scope.release()?;
        scope.check(&release, State::Online)?;
        save_window(scope, slot, &point, &digest)?;
        finish(&pending)?;
        return Ok("activated");
    }
    capture_locked(scope, &registry, &runtime, &pending, true, Some(generation))
}

fn capture_locked(
    scope: &Scope,
    registry: &Registry,
    runtime: &Runtime,
    pending: &Path,
    scheduled: bool,
    controller: Option<u64>,
) -> Result<&'static str> {
    let mut window = None;
    if scheduled {
        let Some(slot) = runtime.policy(scope)?.due(now()?) else {
            return Ok("unchanged");
        };
        if scope.completed_window(slot)?.is_some() {
            return Ok("unchanged");
        }
        window = Some(slot);
    }
    let _slot = runtime.slot()?;
    let (point, digest) = scope.capture(&registry.endpoint, pending, false, window, controller)?;
    if let Some(slot) = window {
        save_window(scope, slot, &point, &digest)?;
    }
    finish(pending)?;
    if controller.is_none() {
        println!("{} {point}", scope.instance);
    }
    Ok("backed-up")
}
fn save_window(scope: &Scope, slot: u64, point: &str, digest: &str) -> Result<()> {
    save(
        &journals().join(format!("{}.window", scope.instance)),
        &json!({"scope":scope,"slot":slot,"point":point,"sha256":digest}),
    )
}
fn finish(pending: &Path) -> Result<()> {
    fs::remove_file(pending)?;
    File::open(journals())?.sync_all()?;
    Ok(())
}

#[cfg(feature = "native-test")]
pub(super) fn pending_placement(id: &str) -> Result<Scope> {
    let (registry, _) = Runtime::load()?;
    let [s] = registry.deployments.as_slice() else {
        return Err("expected a single test placement".into());
    };
    require!(
        s.deployment == id
            && s.uuid.is_empty()
            && s.volumes.values().all(|v| v.guid == 0)
            && !journals().join(format!("{id}.pending")).try_exists()?
            && !journals().join(format!("{id}.latest")).try_exists()?,
        "already enrolled or recovery required"
    );
    Ok(s.clone())
}

#[cfg(feature = "native-test")]
pub(super) fn verify_writer(scope: &Scope, expected: &str) -> Result<()> {
    let (registry, _) = Runtime::load()?;
    repository::Repository::verify_writer(scope, &registry.endpoint, expected)
}

// Only the paired, offline test deployment can enter here. The caller holds
// the deployment and instance guards through capture, verification and resume.
#[cfg(feature = "reference-test")]
pub(super) fn reference_capture(scope: &Scope, release: &Release) -> Result<()> {
    let etc = root().join("etc/infrastructure");
    require!(
        !etc.join("reference-schedule.json").try_exists()?,
        "manual and scheduled capture cannot overlap"
    );
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Permit {
        host: String,
        deployment: String,
        repository: String,
        uuid: String,
        image: String,
        server_key: String,
        account: String,
        prefix: String,
    }
    let signed = serde_json::from_slice(&read(&etc.join("reference-backup.json"))?)?;
    let permit: Permit = provision::verify(
        &signed,
        "infrastructure-test-reference-backup-v1",
        &pin(&etc.join("backup-admin.pub"))?,
    )
    .map_err(|_| "invalid backup permit")?;
    require!(
        scope.host == permit.host
            && scope.deployment == permit.deployment
            && scope.repository_id == permit.repository
            && scope.uuid == permit.uuid
            && release.image == permit.image,
        "backup permit does not match placement"
    );
    let key = provision::public(&permit.server_key).map_err(|_| "invalid provider key")?;
    require!(key == permit.server_key, "noncanonical provider key");
    let (host, port) = if permit.account == "fixture" && permit.prefix.is_empty() {
        ("localhost".to_string(), 2222)
    } else {
        require!(
            permit
                .account
                .strip_prefix('u')
                .is_some_and(|n| !n.is_empty()
                    && n.len() <= 12
                    && n.bytes().all(|b| b.is_ascii_digit()))
                && permit
                    .prefix
                    .strip_prefix("lab-")
                    .is_some_and(|v| hex(v, 32)),
            "expected isolated test account and namespace"
        );
        (format!("{}.your-storagebox.de", permit.account), 23)
    };
    let endpoint = Endpoint {
        known_hosts: format!("[{host}]:{port} {key}\n").into_bytes(),
        host,
        port,
        user: permit.account,
        prefix: permit.prefix,
    };
    capture_reference_locked(scope, release, endpoint, None)
}

// Rehearse the same scheduler after signed adoption without making any
// hosted permit reusable. This intent has no configurable network address.
#[cfg(feature = "reference-test")]
pub(super) fn scheduled_reference(
    scope: &Scope,
    release: &Release,
    adoption: &str,
) -> Result<bool> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Schedule {
        adoption: String,
        server_key: String,
        windows: BTreeSet<String>,
    }
    let etc = root().join("etc/infrastructure");
    let path = etc.join("reference-schedule.json");
    if !path.try_exists()? {
        return Ok(false);
    }
    require!(
        !etc.join("reference-backup.json").try_exists()?,
        "schedule requires an isolated replacement fixture"
    );
    let signed = serde_json::from_slice(&read(&path)?)?;
    let schedule: Schedule = provision::verify(
        &signed,
        "infrastructure-test-reference-schedule-v1",
        &pin(&etc.join("backup-admin.pub"))?,
    )
    .map_err(|_| "invalid fixture schedule")?;
    let key = provision::public(&schedule.server_key).map_err(|_| "invalid fixture key")?;
    require!(
        schedule.adoption == adoption
            && key == schedule.server_key
            && policy::valid_windows(&schedule.windows),
        "wrong fixture schedule"
    );
    let slot = policy::due(&schedule.windows, now()?).ok_or("missing fixture window")?;
    let latest = journals().join(format!("{}.latest", scope.instance));
    if latest.try_exists()? {
        let point: String = serde_json::from_slice(&read(&latest)?)?;
        let (saved, recorded) = scope.window_receipt(0)?.ok_or("missing fixture window")?;
        require!(recorded == point, "stale fixture window");
        if saved >= slot {
            return Ok(false);
        }
    }
    let endpoint = Endpoint {
        known_hosts: format!("[127.0.0.1]:2222 {key}\n").into_bytes(),
        host: "127.0.0.1".into(),
        port: 2222,
        user: "fixture".into(),
        prefix: String::new(),
    };
    let _slot = policy::writer_slot(1)?;
    capture_reference_locked(scope, release, endpoint, Some(slot))?;
    Ok(true)
}

#[cfg(feature = "reference-test")]
fn capture_reference_locked(
    scope: &Scope,
    release: &Release,
    endpoint: Endpoint,
    slot: Option<u64>,
) -> Result<()> {
    let pending = journals().join(format!("{}.pending", scope.instance));
    let latest = journals()
        .join(format!("{}.latest", scope.instance))
        .try_exists()?;
    let scheduled = journals()
        .join(format!("{}.window", scope.instance))
        .try_exists()?;
    require!(
        !pending.try_exists()?
            && ((!scheduled && !latest) || (scheduled && latest && slot.is_some()))
            && scope.deployment == "reference-01"
            && scope.volumes.len() == 1
            && scope.volumes["persist"].size_mib == 4096,
        "reference capture already performed, invalid or pending"
    );
    let used = zfs(&[
        "get",
        "-Hp",
        "-o",
        "value",
        "referenced",
        &scope.dataset("persist")?,
    ])?
    .parse::<u64>()?;
    require!(
        used <= 32 * 1048576,
        "reference exceeds synthetic capture limit"
    );
    let (point, digest) = scope.capture(&endpoint, &pending, false, slot, None)?;
    let receipt = scope.receipt(&point, &digest)?;
    require!(
        receipt["release"] == json!(release) && receipt["isolated"] == true,
        "incorrect reference capture"
    );
    if let Some(slot) = slot {
        save_window(scope, slot, &point, &digest)?;
    }
    finish(&pending)?;
    println!("Verified isolated recovery point {point}");
    Ok(())
}
