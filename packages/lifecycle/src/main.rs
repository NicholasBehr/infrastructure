// Standalone host-local executor. No daemon, automatic enrollment or production keys.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::{self, File},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
macro_rules! require {
    ($test:expr,$msg:literal $(,)?) => {
        if !($test) {
            return Err($msg.into());
        }
    };
}
mod authority;
mod backup;
mod incus;
mod selection;
use authority::*;
use incus::*;
use selection::Gate;

// Project selection is compiled in. Never accept it from an operator flag.
#[cfg(all(feature = "native-test", feature = "fixture"))]
compile_error!("native and simulated fixtures cannot be combined");
const PROJECT: &str = if cfg!(feature = "native-test") {
    "test"
} else {
    "prod"
};

fn root() -> PathBuf {
    #[cfg(feature = "fixture")]
    {
        PathBuf::from(env::var_os("FIXTURE_ROOT").expect("fixture requires private test root"))
    }
    #[cfg(not(feature = "fixture"))]
    {
        PathBuf::from("/")
    }
}
fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}
fn tool(name: &str) -> Command {
    let mut cmd = Command::new(root().join("run/current-system/sw/bin").join(name));
    cmd.env_clear()
        .env("HOME", "/root")
        .env("PATH", "/run/current-system/sw/bin")
        .env(
            "INCUS_CONF",
            root().join("run/infrastructure-lifecycle/client"),
        );
    #[cfg(feature = "fixture")]
    cmd.env("FIXTURE_ROOT", root());
    cmd
}
fn read(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    File::open(path)?
        .take(1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    require!(
        !bytes.is_empty() && bytes.len() <= 1024 * 1024,
        "invalid document size"
    );
    Ok(bytes)
}
#[derive(Serialize, Deserialize, PartialEq, Debug, Clone, Copy)]
enum Phase {
    PreBackup,
    Fencing,
    Capturing,
    Rebuilding,
    Checking,
    PostBackup,
    Releasing,
    Released,
    Committed,
    Cancelled,
}
impl Phase {
    fn resolved(self) -> bool {
        matches!(self, Self::Committed | Self::Cancelled)
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    generation: u64,
    binding: String,
    phase: Phase,
    pre: Option<String>,
    post: Option<String>,
    snapshots: BTreeMap<String, u64>,
}
// The deployment directory lock serializes admission with hold changes.
fn held(dir: &Path) -> Result<bool> {
    match dir.join("hold").symlink_metadata() {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err("invalid deployment hold".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn prepare_directory(dir: &Path) -> Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let meta = dir.symlink_metadata()?;
    require!(
        meta.is_dir()
            && meta.uid() == fs::metadata("/proc/self")?.uid()
            && meta.mode() & 0o077 == 0,
        "unsafe lifecycle state directory"
    );
    Ok(())
}

fn control(dir: &Path, action: &str) -> Result<()> {
    if action == "held" {
        println!("{}", held(dir)?);
        return Ok(());
    }
    prepare_directory(dir)?;
    let lock = File::open(dir)?;
    lock.try_lock()?;
    let current = held(dir)?;
    match action {
        "hold" if !current => fs::create_dir(dir.join("hold"))?,
        "unhold" if current => fs::remove_dir(dir.join("hold"))?,
        "hold" | "unhold" => (),
        _ => return Err("invalid hold command".into()),
    }
    lock.sync_all()?;
    File::open(dir.parent().ok_or("missing state parent")?)?.sync_all()?;
    println!("{}", held(dir)?);
    Ok(())
}

struct Run {
    plan: Plan,
    binding: String,
    dir: PathBuf,
}
impl Run {
    fn load(&self) -> Result<Option<Journal>> {
        let path = self.dir.join("current.json");
        if !path.try_exists()? {
            return Ok(None);
        }
        Ok(Some(serde_json::from_slice(&read(&path)?)?))
    }
    fn persist(&self, j: &mut Journal, phase: Phase) -> Result<()> {
        j.phase = phase;
        let mut file = tempfile::NamedTempFile::new_in(&self.dir)?;
        serde_json::to_writer(&mut file, j)?;
        file.as_file_mut().flush()?;
        file.as_file().sync_all()?;
        file.persist(self.dir.join("current.json"))?;
        File::open(&self.dir)?.sync_all()?;
        println!("{} {} {:?}", self.plan.deployment, j.generation, phase);
        Ok(())
    }
    fn current(&self) -> Result<Journal> {
        let j = self.load()?.ok_or("missing lifecycle journal")?;
        require!(
            j.generation == self.plan.generation && j.binding == self.binding,
            "operation binding mismatch"
        );
        Ok(j)
    }
    fn cancel_prebackup(&self, expected: &str) -> Result<()> {
        require!(expected == self.binding, "wrong operation binding");
        let deployment = File::open(&self.dir)?;
        deployment.try_lock()?;
        let instance = backup::instance_lock(&self.plan.instance)?;
        instance.try_lock()?;
        let mut j = self.current()?;
        require!(
            j.phase == Phase::PreBackup
                && j.pre.is_none()
                && j.post.is_none()
                && j.snapshots.is_empty(),
            "not an untouched pre-backup transition"
        );
        let (scope, installed) = backup::installed(&self.plan.deployment)?;
        require!(
            serde_json::to_value(&scope)? == serde_json::to_value(&self.plan.scope)?
                && installed == self.plan.before,
            "original deployment changed"
        );
        self.persist(&mut j, Phase::Cancelled)
    }

    fn apply(&self) -> Result<()> {
        let lock = File::open(&self.dir)?;
        lock.try_lock()?;
        let p = &self.plan;
        let phase = match self.load()? {
            Some(j) if j.generation == p.generation => {
                require!(j.binding == self.binding, "conflicting generation");
                match j.phase {
                    Phase::Committed => {
                        println!("already committed");
                        return Ok(());
                    }
                    Phase::Cancelled => return Err("cancelled generation".into()),
                    Phase::PreBackup => {
                        require!(!held(&self.dir)?, "deployment on hold");
                        selection::verify(&self.dir, p, Gate::BeforeFence)?;
                        j.phase
                    }
                    // A hold must not strand a guest already isolated for verification.
                    Phase::PostBackup => j.phase,
                    _ => {
                        return Err(
                            "interrupted lifecycle operation requires operator inspection".into(),
                        )
                    }
                }
            }
            old => {
                require!(
                    old.is_none_or(|j| j.generation < p.generation && j.phase.resolved()),
                    "rollback or unresolved operation"
                );
                require!(!held(&self.dir)?, "deployment on hold");
                selection::verify(&self.dir, p, Gate::Admission)?;
                p.check(&p.before, State::Online)?;
                let mut j = Journal {
                    generation: p.generation,
                    binding: self.binding.clone(),
                    phase: Phase::PreBackup,
                    pre: None,
                    post: None,
                    snapshots: BTreeMap::new(),
                };
                self.persist(&mut j, Phase::PreBackup)?;
                Phase::PreBackup
            }
        };
        if phase == Phase::PreBackup {
            self.capture(false)?;
        }
        self.capture(true)?;
        // The runner must finish registry refresh and resolve its own marker first.
        let mut j = self.current()?;
        require!(j.phase == Phase::Released, "incomplete transaction");
        self.persist(&mut j, Phase::Committed)
    }
    fn capture(&self, post: bool) -> Result<()> {
        let p = &self.plan;
        p.valid_time()?;
        let phase = if post {
            Phase::PostBackup
        } else {
            Phase::PreBackup
        };
        require!(self.current()?.phase == phase, "unexpected backup phase");
        if post {
            p.check(&p.after, State::Isolated)?;
        } else {
            p.check(&p.before, State::Online)?;
        }
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)?
            .as_nanos()
            .to_string();
        // Independent read-only image verification overlaps the protected capture.
        let receipt = std::thread::scope(|scope| -> Result<String> {
            let images = scope.spawn(|| p.images());
            let backup = tool("backup-guests")
                .args(["rotation-capture", &p.instance])
                .stderr(Stdio::inherit())
                .output();
            images.join().map_err(|_| "image check interrupted")??;
            let output = backup?;
            require!(output.status.success(), "backup failed");
            let raw = std::str::from_utf8(&output.stdout)?;
            let digest = raw.strip_suffix('\n').unwrap_or(raw);
            require!(hex(digest, 64), "missing or malformed capture receipt");
            Ok(digest.to_owned())
        })?;
        selection::verify(
            &self.dir,
            p,
            if post {
                Gate::Isolated
            } else {
                Gate::BeforeFence
            },
        )?;
        let mut cmd = tool("backup-guests");
        cmd.args([
            "with-lock",
            "--wait",
            "--require-backup",
            &p.instance,
            &since,
            &receipt,
            "--",
        ])
        .arg(env::current_exe()?)
        .args([
            if post { "_release" } else { "_rotate" },
            &p.deployment,
            &self.binding,
        ]);
        require!(cmd.status()?.success(), "locked lifecycle operation failed");
        Ok(())
    }
    fn locked(&self, post: bool) -> Result<()> {
        inherited_lock(&self.plan.instance)?;
        let point = env::var("INCUS_BACKUP_RECOVERY_POINT")?;
        require!(
            !point.is_empty()
                && point.len() <= 256
                && point
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b)),
            "invalid recovery point"
        );
        let p = &self.plan;
        let mut j = self.current()?;
        p.recovery(&point, if post { &p.after } else { &p.before })?;
        p.images()?;
        p.valid_time()?;
        if post {
            require!(
                j.phase == Phase::PostBackup && j.pre.as_ref().is_some_and(|v| v != &point),
                "missing independent post-upgrade backup"
            );
            p.check(&p.after, State::Isolated)?;
            j.post = Some(point);
            // No automatic retry or rollback once this worker has begun final checks.
            self.persist(&mut j, Phase::Releasing)?;
            p.health()?;
            p.stop()?;
            p.check(&p.after, State::Fenced)?;
            p.validate_set(&j.snapshots)?;
            selection::verify(&self.dir, p, Gate::Isolated)?;
            // Persist the irreversible boundary before any NIC can reappear.
            self.persist(&mut j, Phase::Released)?;
            p.release()?;
            p.check(&p.after, State::Online)?;
            return Ok(());
        }
        require!(j.phase == Phase::PreBackup, "wrong upgrade phase");
        p.check(&p.before, State::Online)?;
        require!(!held(&self.dir)?, "deployment on hold");
        selection::verify(&self.dir, p, Gate::BeforeFence)?;
        j.pre = Some(point);
        self.persist(&mut j, Phase::Fencing)?;
        p.fence()?;
        p.check(&p.before, State::Fenced)?;
        self.persist(&mut j, Phase::Capturing)?;
        for role in p.volumes.keys() {
            let guid = p.snapshot(role)?;
            j.snapshots.insert(role.clone(), guid);
            self.persist(&mut j, Phase::Capturing)?;
        }
        p.validate_set(&j.snapshots)?;
        p.check(&p.before, State::Fenced)?;
        selection::verify(&self.dir, p, Gate::Isolated)?;
        self.persist(&mut j, Phase::Rebuilding)?;
        p.rebuild()?;
        p.check(&p.after, State::Fenced)?;
        p.validate_set(&j.snapshots)?;
        self.persist(&mut j, Phase::Checking)?;
        p.start()?;
        p.health()?;
        p.check(&p.after, State::Isolated)?;
        self.persist(&mut j, Phase::PostBackup)
    }
}
// The backup runner clears CLOEXEC on its exclusive journal flock for this worker.
fn inherited_lock(id: &str) -> Result<()> {
    let path = backup::lock_path(id);
    let lock = path.metadata()?;
    for fd in fs::read_dir("/proc/self/fd")? {
        let fd = fd?;
        let Ok(meta) = fs::metadata(fd.path()) else {
            continue;
        };
        if meta.ino() == lock.ino() && meta.dev() == lock.dev() {
            let info = fs::read_to_string(Path::new("/proc/self/fdinfo").join(fd.file_name()))?;
            if info
                .lines()
                .any(|l| l.starts_with("lock:") && l.contains("FLOCK") && l.contains("WRITE"))
            {
                return Ok(());
            }
        }
    }
    Err("missing inherited exclusive backup lock".into())
}
fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    #[cfg(not(feature = "fixture"))]
    require!(
        fs::metadata("/proc/self")?.uid() == 0,
        "host administrator required"
    );
    #[cfg(feature = "native-test")]
    require!(
        (words == ["capture-due"]
            || words == ["release-recovery", "demo"]
            || words == ["select", "demo"]
            || matches!(words.as_slice(), ["verify-capture", "demo", _, _]))
            && fs::read_to_string("/etc/infrastructure/identity")?
                .split_whitespace()
                .take(3)
                .eq(["test", "vm", "incus"]),
        "native test runner requires the isolated test installation and an allowed action"
    );
    if Path::new(&env::args_os().next().unwrap())
        .file_name()
        .is_some_and(|n| n == "backup-guests")
    {
        return backup::run(&words);
    }
    let (action, id) = match words.as_slice() {
        ["select" | "apply" | "status" | "hold" | "unhold" | "held", id]
        | ["_rotate" | "_release" | "cancel-prebackup", id, _] => (words[0], *id),
        _ => return Err("usage: lifecycle select|apply|status|hold|unhold|held DEPLOYMENT | cancel-prebackup DEPLOYMENT BINDING".into()),
    };
    require!(name(id), "invalid deployment name");
    let dir = root().join("var/lib/infrastructure-lifecycle").join(id);
    if action == "status" {
        let j: Journal = serde_json::from_slice(&read(&dir.join("current.json"))?)?;
        println!("{}", serde_json::to_string_pretty(&j)?);
        return Ok(());
    }
    if matches!(action, "hold" | "unhold" | "held") {
        return control(&dir, action);
    }
    if action == "select" {
        return selection::run(&dir, id);
    }
    if action == "cancel-prebackup" {
        let (plan, binding) = signed_plan(id)?;
        prepare_directory(&dir)?;
        return Run { plan, binding, dir }.cancel_prebackup(words[2]);
    }
    let (plan, binding) = authorize(id)?;
    prepare_directory(&dir)?;
    let run = Run { plan, binding, dir };
    if action == "apply" {
        return run.apply();
    }
    require!(
        words[2] == run.binding,
        "approval changed while waiting for lock"
    );
    let result = run.locked(action == "_release");
    if result.is_err()
        && inherited_lock(&run.plan.instance).is_ok()
        && run
            .current()
            .is_ok_and(|j| matches!(j.phase, Phase::Checking | Phase::Releasing))
    {
        run.plan.contain();
    }
    result
}
