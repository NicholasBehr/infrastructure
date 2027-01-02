// Local evidence for operator-selected rehearsals, never deployment authority.
use super::*;
use serde_json::json;
use std::{
    fs::File,
    os::unix::fs::DirBuilderExt,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

// The longer scenarios already exercise install, backup and rotation.
const MATRIX: &[&str] = &[
    "local",
    "takeover",
    "paired",
    "selection",
    "occupied",
    "multi",
    "recovery",
    "multi-recovery",
    "cross-host",
    "host-incus",
    "host-gateway",
    "canary",
];

pub(super) fn is_native(gate: &str) -> bool {
    MATRIX[1..].contains(&gate) || matches!(gate, "install" | "backup" | "rotation")
}

fn execute(gate: &str, roots: &Path) -> Result<()> {
    if gate != "local" {
        return native(gate, roots);
    }
    output(Command::new("nix").args([
        "eval",
        "--no-update-lock-file",
        "--json",
        "path:.#lib.catalog",
    ]))?;
    for name in CHECKS {
        check(name, Some(roots))?;
    }
    // Rehearse both media without credentials, network distribution or boot.
    let launcher = Path::new(&build("infra-install", Some(roots))?).join("bin/infra-install");
    for role in ["incus", "gateway"] {
        let bundle = build(&format!("{role}-kexec"), Some(roots))?;
        if fs::read_to_string(Path::new(&bundle).join("role"))?.trim() != role {
            return Err("installer role mismatch".into());
        }
        let mirror = tempfile::tempdir()?;
        let pin = output(
            Command::new(&launcher)
                .args(["stage-installer", &bundle])
                .arg(mirror.path()),
        )?;
        super::run(Command::new(&launcher).current_dir(mirror.path()).args([
            "verify-installer",
            &pin,
            "trial",
            "--offline",
            ".",
        ]))?;
    }
    let variant = output(Command::new("nix").args([
        "eval",
        "--no-update-lock-file",
        "--raw",
        "path:.#packages.x86_64-linux.lab-backup.outPath",
    ]))?;
    super::run(
        Command::new(env!("PYTHON"))
            .args(["-E", "-B", "tests/cache.py"])
            .arg(build("provision", Some(roots))?)
            .arg(variant),
    )
}

fn revision() -> Result<String> {
    if !output(Command::new("git").args(["status", "--porcelain", "--untracked-files=all"]))?
        .is_empty()
    {
        return Err(
            "acceptance requires a clean checkout; use local or native for development".into(),
        );
    }
    output(Command::new("git").args(["rev-parse", "--verify", "HEAD"]))
}

fn save(path: &Path, record: &Value) -> Result<()> {
    let dir = path.parent().unwrap();
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut tmp, record)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    File::open(dir)?.sync_all()?;
    Ok(())
}

fn sequence(
    dir: &Path,
    rev: &str,
    gates: &[&str],
    retry: bool,
    mut invoke: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    let lock = File::open(dir)?;
    lock.try_lock()?;
    let pending = dir.join("pending.json");
    if pending.try_exists()? {
        let interrupted: Value = serde_json::from_slice(&fs::read(&pending)?)?;
        let gate = interrupted["gate"]
            .as_str()
            .ok_or("invalid pending record")?;
        if !retry || gates != [gate] {
            return Err(format!("inspect {pending:?}, running jobs and test resources before acceptance --retry {gate}").into());
        }
    } else if retry {
        return Err("no pending gate to retry".into());
    }
    for &gate in gates {
        let receipt = dir.join(format!("{rev}-{gate}.json"));
        if receipt.try_exists()? && !retry {
            let previous: Value = serde_json::from_slice(&fs::read(&receipt)?)?;
            if previous["revision"] != rev
                || previous["gate"] != gate
                || previous["result"] != "passed"
                || !previous["elapsed_ms"].is_u64()
            {
                return Err(format!("invalid acceptance evidence {receipt:?}").into());
            }
            eprintln!("already passed {gate} at {rev}");
            continue;
        }
        let mut record = json!({"revision":rev, "gate":gate, "result":"pending",
            "started_unix": SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs()});
        save(&pending, &record)?;
        eprintln!("running {gate} at {rev}");
        let start = Instant::now();
        let result = invoke(gate);
        record["elapsed_ms"] = json!(start.elapsed().as_millis());
        if let Err(e) = result {
            record["result"] = json!("failed");
            save(&pending, &record)?;
            return Err(format!("{gate} failed: {e}; inspect {pending:?} before retry").into());
        }
        record["result"] = json!("passed");
        save(&receipt, &record)?;
        fs::remove_file(&pending)?;
        lock.sync_all()?;
        eprintln!("{record}");
    }
    Ok(())
}

pub(super) fn run(args: &[&str]) -> Result<()> {
    let (gates, retry) = match args {
        [] => (MATRIX, false),
        ["--retry", _] => (&args[1..], true),
        _ => (args, false),
    };
    if !gates.iter().all(|g| *g == "local" || is_native(g)) {
        return Err("unknown acceptance gate (see HARNESS.md)".into());
    }
    let rev = revision()?;
    let dir = env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| Path::new(&h).join(".local/state")))
        .ok_or("missing state directory")?
        .join("infra-test");
    if !dir.is_absolute() || dir.starts_with(env::current_dir()?) {
        return Err("use an absolute state directory outside the checkout".into());
    }
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    eprintln!("acceptance evidence: {}", dir.display());
    let roots = tempfile::tempdir()?;
    sequence(&dir, &rev, gates, retry, |gate| {
        if revision()? != rev {
            return Err("checkout changed before gate".into());
        }
        execute(gate, roots.path())?;
        if revision()? != rev {
            return Err("checkout changed during gate".into());
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resume_only_matching_successes_and_never_replay_an_interruption() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let gates = ["local", "takeover", "paired"];
        let mut ran = Vec::new();
        assert!(sequence(dir, "a", &gates, false, |g| {
            ran.push(g.to_owned());
            if g == "takeover" {
                return Err("interrupted".into());
            }
            Ok(())
        })
        .is_err());
        assert_eq!(ran, ["local", "takeover"]);
        for rev in ["a", "b"] {
            assert!(sequence(dir, rev, &gates, false, |_| panic!()).is_err());
        }
        assert!(sequence(dir, "a", &["paired"], true, |_| panic!()).is_err());
        sequence(dir, "a", &["takeover"], true, |_| Ok(()))?;
        assert!(sequence(dir, "a", &["takeover"], true, |_| panic!()).is_err());
        sequence(dir, "a", &gates, false, |g| {
            assert_eq!(g, "paired");
            Ok(())
        })?;
        sequence(dir, "a", &gates, false, |_| panic!())?;
        let mut count = 0;
        sequence(dir, "b", &gates, false, |_| {
            count += 1;
            Ok(())
        })?;
        assert_eq!(count, gates.len());
        fs::write(dir.join("b-local.json"), "{}")?;
        assert!(sequence(dir, "b", &gates, false, |_| panic!()).is_err());
        Ok(())
    }
}
