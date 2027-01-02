// Host-local executor. Autonomous operation is restricted to test builds.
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
#[cfg(any(feature = "reference-test", feature = "native-test"))]
mod assets;
mod authority;
mod backup;
#[cfg(feature = "native-test")]
mod distribution;
#[cfg(any(feature = "native-test", feature = "fixture"))]
mod fleet;
#[cfg(feature = "native-test")]
mod host;
mod incus;
#[cfg(feature = "reference-test")]
mod reference;
#[cfg(all(
    feature = "reference-test",
    any(feature = "native-test", feature = "fixture")
))]
compile_error!("reference controller must run alone");
#[cfg(feature = "native-test")]
mod placement;
mod selection;
use authority::*;
use incus::*;
use selection::Gate;

// Project selection is compiled in. Never accept it from an operator flag.
#[cfg(all(feature = "native-test", feature = "fixture"))]
compile_error!("native and simulated fixtures cannot be combined");
const PROJECT: &str = if cfg!(any(feature = "native-test", feature = "reference-test")) {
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
    #[serde(default)]
    plan: Option<Plan>,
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

// Keep this guard alive for the whole operation, before taking instance or writer locks.
fn lifecycle_lock(dir: &Path) -> Result<File> {
    prepare_directory(dir)?;
    let lock = File::open(dir)?;
    lock.try_lock()?;
    Ok(lock)
}

fn control(dir: &Path, action: &str) -> Result<()> {
    if action == "held" {
        println!("{}", held(dir)?);
        return Ok(());
    }
    let lock = lifecycle_lock(dir)?;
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
        eprintln!("{} {} {:?}", self.plan.deployment, j.generation, phase);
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

    fn apply(&self, phase: Phase) -> Result<()> {
        if phase == Phase::PreBackup {
            self.capture(false)?;
        }
        self.capture(true)?;
        // The backup incident must be durably cleared before commit.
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
        let transaction = backup::Rotation::begin(self, post)?;
        // Image inspection is read-only. Join before any root mutation.
        let captured = std::thread::scope(|scope| -> Result<_> {
            let images = scope.spawn(|| p.images());
            let capture = transaction.capture();
            images.join().map_err(|_| "image check interrupted")??;
            capture
        })?;
        captured.execute()
    }
    fn locked(&self, verified: &backup::Verified) -> Result<()> {
        let post = verified.post();
        let point = verified.point().to_owned();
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
            #[cfg(feature = "native-test")]
            backup::recovery_release::fenced_bridge(&p.scope)?;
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
        self.rebuild_fenced(&mut j, || selection::verify(&self.dir, p, Gate::Isolated))?;
        p.health()?;
        p.check(&p.after, State::Isolated)?;
        self.persist(&mut j, Phase::PostBackup)
    }

    // Both controllers use the same durable shutdown set and root transition.
    // The caller must prove its own release authority at the last safe point.
    fn rebuild_fenced(&self, j: &mut Journal, recheck: impl FnOnce() -> Result<()>) -> Result<()> {
        let p = &self.plan;
        p.check(&p.before, State::Fenced)?;
        self.persist(j, Phase::Capturing)?;
        for role in p.volumes.keys() {
            let guid = p.snapshot(role)?;
            j.snapshots.insert(role.clone(), guid);
            self.persist(j, Phase::Capturing)?;
        }
        p.validate_set(&j.snapshots)?;
        p.check(&p.before, State::Fenced)?;
        recheck()?;
        self.persist(j, Phase::Rebuilding)?;
        p.rebuild()?;
        p.check(&p.after, State::Fenced)?;
        p.validate_set(&j.snapshots)?;
        self.persist(j, Phase::Checking)?;
        p.start()
    }
}
#[cfg(feature = "native-test")]
fn lab_host() -> Result<(&'static str, &'static str)> {
    let identity = fs::read_to_string("/etc/infrastructure/identity")?;
    match identity.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["test", "vm", "incus", "lab-virtual", "http://127.0.0.1:8080"] => {
            Ok(("vm", "lab-virtual"))
        }
        ["test", "peer", "incus", "lab-peer", "http://127.0.0.1:8080"] => Ok(("peer", "lab-peer")),
        _ => Err("unexpected test installation".into()),
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    #[cfg(feature = "reference-test")]
    if words == ["check-release"] || words == ["check-patch"] {
        return reference::check_release(words[0] == "check-patch");
    }
    #[cfg(not(feature = "fixture"))]
    require!(
        fs::metadata("/proc/self")?.uid() == 0,
        "host administrator required"
    );
    #[cfg(feature = "reference-test")]
    if cfg!(feature = "reference-test") {
        return reference::run(&words);
    }
    #[cfg(feature = "native-test")]
    if matches!(words.as_slice(), ["host-stage", ..] | ["host-confirm"]) {
        return host::run(&words);
    }
    #[cfg(feature = "native-test")]
    require!(
        (words == ["capture-due"]
            || matches!(words.as_slice(), ["reconcile"] | ["reconcile", "--dry-run"])
            || matches!(
                words.as_slice(),
                ["fleet", ..] | ["hold" | "unhold" | "held", "demo" | "second"]
            )
            || matches!(words.as_slice(), ["verify-capture", "demo", _, _]))
            && lab_host().is_ok(),
        "native test runner requires the isolated test installation and an allowed action"
    );
    #[cfg(any(feature = "native-test", feature = "fixture"))]
    if let ["fleet", args @ ..] = words.as_slice() {
        return fleet::plan(args);
    }
    if let ["backup", tail @ ..] = words.as_slice() {
        return backup::run(tail);
    }
    if Path::new(&env::args_os().next().unwrap())
        .file_name()
        .is_some_and(|n| n == "backup-guests")
    {
        return backup::run(&words);
    }
    let (action, id) = match words.as_slice() {
        #[cfg(any(feature = "fixture", feature = "native-test"))]
        ["reconcile"] | ["reconcile", "--dry-run"] => return fleet::control(&words),
        ["status" | "hold" | "unhold" | "held", id] => (words[0], *id),
        #[cfg(feature = "fixture")]
        ["select" | "apply", id] | ["cancel-prebackup", id, _] => (words[0], *id),
        _ => return Err("expected a supported host action and deployment".into()),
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
    #[cfg(feature = "fixture")]
    if action == "select" {
        return selection::run(&dir, id);
    }
    execute(
        action,
        id,
        words.get(2).copied(),
        #[cfg(any(feature = "native-test", feature = "fixture"))]
        None,
    )
}

fn execute(
    action: &str,
    id: &str,
    cancel: Option<&str>,
    #[cfg(any(feature = "native-test", feature = "fixture"))] expected: Option<(
        u64,
        &fleet::Decision,
    )>,
) -> Result<()> {
    require!(name(id), "invalid deployment name");
    let dir = root().join("var/lib/infrastructure-lifecycle").join(id);
    let _lock = lifecycle_lock(&dir)?;
    let path = dir.join("current.json");
    let mut prior: Option<Journal> = if path.try_exists()? {
        Some(serde_json::from_slice(&read(&path)?)?)
    } else {
        None
    };
    #[cfg(any(feature = "fixture", feature = "native-test"))]
    let automatic = expected.is_some();
    #[cfg(any(feature = "fixture", feature = "native-test"))]
    require!(
        automatic || !root().join("fleet").try_exists()? || action == "cancel-prebackup",
        "fleet reconciliation required"
    );
    #[cfg(feature = "fixture")]
    let grant = grant(id)?;
    if let Some(j) = prior.as_mut().filter(|j| !j.phase.resolved()) {
        let plan = j
            .plan
            .take()
            .ok_or("legacy transaction requires inspection")?;
        require!(
            plan.deployment == id
                && plan.generation == j.generation
                && plan.binding()? == j.binding,
            "transaction changed"
        );
        #[cfg(feature = "fixture")]
        require!(
            plan.grant_revision == grant.revision
                && serde_json::to_value(&grant.scope)? == serde_json::to_value(&plan.scope)?,
            "transaction changed"
        );
        #[cfg(any(feature = "fixture", feature = "native-test"))]
        if let Some((generation, decision)) = expected {
            require!(
                plan.fleet_generation == Some(generation)
                    && matches!(decision,fleet::Decision::Resume{binding} if binding==&j.binding),
                "stale resume decision"
            );
        }
        let run = Run {
            plan,
            binding: j.binding.clone(),
            dir,
        };
        if action == "cancel-prebackup" {
            return run.cancel_prebackup(cancel.ok_or("missing operation binding")?);
        }
        #[cfg(any(feature = "fixture", feature = "native-test"))]
        require!(
            automatic == run.plan.fleet_generation.is_some(),
            "reconciliation mode changed"
        );
        #[cfg(feature = "fixture")]
        grant.current()?;
        match j.phase {
            Phase::PreBackup => {
                require!(!held(&run.dir)?, "deployment on hold");
                selection::verify(&run.dir, &run.plan, Gate::BeforeFence)?;
            }
            Phase::PostBackup => selection::verify(&run.dir, &run.plan, Gate::Isolated)?,
            _ => return Err("interrupted lifecycle operation requires operator inspection".into()),
        }
        return run.apply(j.phase);
    }
    require!(
        action == "apply" && !held(&dir)?,
        "deployment held or no cancellable transaction"
    );
    #[cfg(feature = "fixture")]
    let plan = {
        grant.current()?;
        let Some(plan) = selection::admit(&dir, grant, prior.as_ref())? else {
            require!(!automatic, "stale upgrade decision");
            println!("already current");
            return Ok(());
        };
        #[cfg(any(feature = "fixture", feature = "native-test"))]
        let plan = if automatic {
            let generation = fleet::authorize(&plan)?;
            Plan {
                fleet_generation: Some(generation),
                ..plan
            }
        } else {
            plan
        };
        plan
    };
    #[cfg(feature = "native-test")]
    let Some(plan) = fleet::admit(&dir, id, prior.as_ref())?
    else {
        return Err("stale upgrade decision".into());
    };
    #[cfg(not(any(feature = "fixture", feature = "native-test")))]
    return Err("production activation disabled".into());
    #[cfg(any(feature = "fixture", feature = "native-test"))]
    {
        if let Some((generation, decision)) = expected {
            require!(
                plan.fleet_generation == Some(generation)
                    && matches!(decision,fleet::Decision::Upgrade{selected,before} if selected==&plan.after && before==&plan.before),
                "stale upgrade decision"
            );
        }
        let binding = plan.binding()?;
        let mut j = Journal {
            generation: plan.generation,
            binding: binding.clone(),
            plan: Some(plan.clone()),
            phase: Phase::PreBackup,
            pre: None,
            post: None,
            snapshots: BTreeMap::new(),
        };
        let run = Run { plan, binding, dir };
        run.persist(&mut j, Phase::PreBackup)?;
        run.apply(Phase::PreBackup)
    }
}

// Scoped workers borrow disjoint entries. A failed job never starves its siblings.
fn parallel<T: Send>(
    items: impl ExactSizeIterator<Item = T> + Send,
    limit: usize,
    job: impl Fn(T) + Sync,
) {
    let count = limit.min(items.len());
    let queue = std::sync::Mutex::new(items);
    std::thread::scope(|threads| {
        for _ in 0..count {
            threads.spawn(|| loop {
                let Some(item) = queue.lock().unwrap().next() else {
                    break;
                };
                job(item);
            });
        }
    });
}
