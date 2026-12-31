// Empty, networkless test installations only. Retain the old system as the
// bootloader default until a fresh boot verifies the same signed selection.
use super::*;
use provision::fleet::VerifiedHost;

const STATE: &str = "/var/lib/infrastructure-lifecycle";
const FLEET: &str = "/var/lib/host-provision/fleet";
const REMOTE: &str = "/var/lib/host-provision/fleet/remote";
const PROFILE: &str = "/nix/var/nix/profiles/system";

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
struct Trial {
    generation: u64,
    before: String,
    after: String,
    boot: String,
}

fn invoke(exe: &str, args: &[&str]) -> Result<()> {
    if !tool(exe).args(args).status()?.success() {
        return Err(format!("{exe} {} failed", args[0]).into());
    }
    Ok(())
}

fn boot() -> Result<String> {
    Ok(fs::read_to_string("/proc/sys/kernel/random/boot_id")?
        .trim()
        .into())
}

fn verify(role: &str, pins: &[&str]) -> Result<VerifiedHost> {
    let mut args = vec![REMOTE, FLEET];
    args.extend_from_slice(pins);
    let fleet = provision::fleet::pull(&args).map_err(|e| e.to_string())?;
    let runtime = fleet.runtime();
    require!(
        runtime["system"] == role
            && runtime["id"] == "vm"
            && runtime["hostname"]
                == if role == "incus" {
                    "lab-virtual"
                } else {
                    "lab-exit"
                }
            && runtime["upgrade"] == "patch"
            && runtime["guests"].as_object().is_some_and(|g| g.is_empty())
            && fleet.installation()
                == provision::digest(&read(Path::new("/var/lib/host-provision/keys/reader.pub"))?),
        "wrong test installation or nonempty fleet"
    );
    for service in ["host-bootstrap", "host-swap", "provision-identity"] {
        invoke("systemctl", &["is-active", "--quiet", service])?;
    }
    if role == "incus" {
        require!(
            list(&["list", "local:", "--project", "test", "--format", "json"])?.is_empty(),
            "guests must be drained"
        );
    }
    require!(
        !Path::new("/var/lib/incus-backup/journals").try_exists()?
            && fs::read_dir(STATE)?
                .all(|e| e.is_ok_and(|entry| entry.file_type().is_ok_and(|t| !t.is_dir()))),
        "guest operations require inspection"
    );
    Ok(fleet)
}

fn select(fleet: &VerifiedHost, role: &str, before: &str) -> Result<String> {
    let mut versions = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut installed = None;
    for (release, withdrawn) in fleet.releases(role) {
        let v = version(&release.version)?;
        let closure = &release.build.closure;
        require!(seen.insert(closure), "ambiguous host closure");
        if closure == before {
            require!(!withdrawn, "installed host withdrawn");
            installed = Some(v);
        }
        if !withdrawn {
            versions.insert(v, closure);
        }
    }
    let old = installed.ok_or("unknown host closure")?;
    let next = versions
        .into_iter()
        .rev()
        .find(|(v, _)| v[..2] == old[..2] && v > &old)
        .ok_or("no eligible host patch")?;
    Ok(next.1.clone())
}

fn entry(closure: &str) -> Result<String> {
    let mut entries = vec![];
    let init = format!("init={closure}/init");
    for item in fs::read_dir("/boot/loader/entries")? {
        let path = item?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("invalid boot entry")?;
        if name.starts_with("nixos-")
            && name.ends_with(".conf")
            && fs::read_to_string(&path)?
                .lines()
                .any(|l| l.starts_with("options ") && l.split_whitespace().any(|a| a == init))
        {
            entries.push(name.to_string());
        }
    }
    require!(entries.len() == 1, "missing or ambiguous boot entry");
    Ok(entries.remove(0))
}

fn profile_generation() -> Result<String> {
    let link = fs::read_link(PROFILE)?;
    let n = link
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("system-"))
        .and_then(|s| s.strip_suffix("-link"))
        .ok_or("invalid system profile")?;
    Ok(n.parse::<u64>()?.to_string())
}

fn confirm(role: &str, trial: &Trial) -> Result<()> {
    require!(
        trial.boot != boot()?
            && fs::canonicalize("/run/booted-system")? == Path::new(&trial.after)
            && fs::canonicalize(PROFILE)? == Path::new(&trial.before),
        "unexpected trial boot"
    );
    let fleet = verify(role, &[])?;
    require!(
        fleet.generation() == trial.generation
            && select(&fleet, role, &trial.before)? == trial.after,
        "trial authority changed"
    );
    invoke("host-storage", &["verify"])?;
    let next = entry(&trial.after)?;
    invoke("nix-env", &["--profile", PROFILE, "--set", &trial.after])?;
    invoke("bootctl", &["set-default", &next])
}

pub(super) fn run(args: &[&str]) -> Result<()> {
    let identity = fs::read_to_string("/etc/infrastructure/identity")?;
    let role = match identity.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["test", "vm", "incus", "lab-virtual", "http://127.0.0.1:8080"] => "incus",
        ["test", "vm", "gateway", "lab-exit", "http://127.0.0.1:8080"] => "gateway",
        _ => return Err("host trials require the isolated test installation".into()),
    };
    require!(
        fs::read_to_string("/etc/infrastructure/role")?.trim() == role
            && fs::read_dir("/sys/class/net")?
                .all(|e| e.is_ok_and(|d| d.file_name() == "lo" || d.file_name() == "tailscale0")),
        "unexpected role or network"
    );
    let dir = Path::new(STATE);
    prepare_directory(dir)?;
    let lock = File::open(dir)?;
    lock.try_lock()?;
    let pending = dir.join("trial.json");
    let failed = dir.join("rejected.json");
    if args == ["host-confirm"] {
        let trial = serde_json::from_slice(&read(&pending)?)?;
        let result = confirm(role, &trial);
        fs::rename(
            &pending,
            if result.is_ok() {
                dir.join("confirmed.json")
            } else {
                failed
            },
        )?;
        lock.sync_all()?;
        return result;
    }
    if let ["host-stage", "pair", pins @ ..] = args {
        require!(pins.len() == 6 && pins[0] == "vm", "invalid pairing");
        verify(role, pins)?;
        return Ok(());
    }
    let retry = args == ["host-stage", "retry"];
    let reboot = retry || args == ["host-stage", "reboot"];
    require!(
        (args == ["host-stage"] || reboot)
            && !pending.try_exists()?
            && !dir.join("confirmed.json").try_exists()?
            && retry == failed.try_exists()?,
        "trial requires inspection"
    );
    let fleet = verify(role, &[])?;
    let before = fs::canonicalize("/run/booted-system")?
        .to_str()
        .ok_or("system")?
        .to_string();
    require!(
        fs::canonicalize(PROFILE)? == Path::new(&before),
        "unexpected current profile"
    );
    let after = select(&fleet, role, &before)?;
    invoke("nix-store", &["--verify-path", &after])?;
    let trial = Trial {
        generation: fleet.generation(),
        before,
        after,
        boot: boot()?,
    };
    if retry {
        let prior: Trial = serde_json::from_slice(&read(&failed)?)?;
        require!(
            trial.boot != prior.boot
                && Trial {
                    boot: prior.boot.clone(),
                    ..trial.clone()
                } == prior,
            "changed retry"
        );
    } else {
        let runner = dir.join("trial-runner");
        std::os::unix::fs::symlink(env::current_exe()?, runner)?;
        let old = profile_generation()?;
        invoke("nix-env", &["--profile", PROFILE, "--set", &trial.after])?;
        invoke(
            "nix-env",
            &["--profile", PROFILE, "--switch-generation", &old],
        )?;
        // Generate both entries with the original system as default.
        invoke(
            &format!("{}/bin/switch-to-configuration", trial.before),
            &["boot"],
        )?;
    }
    let fallback = entry(&trial.before)?;
    let candidate = entry(&trial.after)?;
    require!(
        fs::read_to_string("/boot/loader/loader.conf")?
            .lines()
            .any(|l| l == format!("default {fallback}")),
        "previous boot entry is not the default"
    );
    let current = verify(role, &[])?;
    require!(
        current.generation() == trial.generation
            && select(&current, role, &trial.before)? == trial.after,
        "stale host selection"
    );
    backup::save(&pending, &serde_json::to_value(&trial)?)?;
    invoke("bootctl", &["set-oneshot", &candidate])?;
    println!("armed one-shot host trial");
    if reboot {
        invoke("systemctl", &["--no-block", "reboot"])?;
    }
    Ok(())
}
