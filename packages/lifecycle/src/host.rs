// Isolated test installations only. Retain the old system as the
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
    guest: Option<String>,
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
    let fleet = if pins.is_empty() {
        fleet::local()?
    } else {
        let mut args = vec![REMOTE, FLEET];
        args.extend_from_slice(pins);
        provision::fleet::pull(&args).map_err(|e| e.to_string())?
    };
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
            && fleet.installation()
                == provision::digest(&read(Path::new("/var/lib/host-provision/keys/reader.pub"))?),
        "wrong test installation"
    );
    for service in ["host-bootstrap", "host-swap", "provision-identity"] {
        invoke("systemctl", &["is-active", "--quiet", service])?;
    }
    let guests = runtime["guests"].as_object().ok_or("guest inventory")?;
    let occupied = !guests.is_empty();
    require!(
        !occupied || (role == "incus" && guests.len() == 1 && guests.contains_key("demo")),
        "unsupported test fleet"
    );
    if role == "incus" {
        let rows = list(&["list", "local:", "--project", "test", "--format", "json"])?;
        require!(
            rows.len() == guests.len() && rows.iter().all(|r| r["name"] == "demo"),
            "guests must be drained"
        );
        if occupied {
            let port = rows[0]["config"]["volatile.eth0.host_name"]
                .as_str()
                .ok_or("missing guest port")?;
            backup::recovery_release::test_bridge(Some(port))?;
        }
    }
    require!(
        (occupied || !Path::new("/var/lib/incus-backup/journals").try_exists()?)
            && fs::read_dir(STATE)?.all(|e| e.is_ok_and(|entry| entry
                .file_type()
                .is_ok_and(|t| !t.is_dir() || (occupied && entry.file_name() == "demo")))),
        "guest operations require inspection"
    );
    Ok(fleet)
}

// The same lock order as guest reconciliation. Keep all guards until
// reboot admission or confirmation has finished.
struct Occupant {
    _deployment: File,
    _instance: File,
    plan: Plan,
    binding: String,
}

fn occupant(fleet: &VerifiedHost) -> Result<Option<Occupant>> {
    if fleet.runtime()["guests"].get("demo").is_none() {
        return Ok(None);
    }
    let dir = Path::new(STATE).join("demo");
    let deployment = lifecycle_lock(&dir)?;
    let instance = backup::instance_lock("demo")?;
    instance.try_lock()?;
    require!(!held(&dir)?, "guest held");
    let journal: Journal = serde_json::from_slice(&read(&dir.join("current.json"))?)?;
    let plan = journal.plan.ok_or("missing guest plan")?;
    let (scope, release) = backup::installed("demo")?;
    require!(
        journal.phase == Phase::Committed
            && journal.binding == plan.binding()?
            && plan.after == release
            && serde_json::to_value(&scope)? == serde_json::to_value(&plan.scope)?
            && fleet::verified_scope(&scope)?.generation() == fleet.generation()
            && fleet::choose(fleet, &scope.service, &scope.upgrade, Some(&release))?.is_none(),
        "guest not converged"
    );
    plan.recovery(
        journal.post.as_deref().ok_or("missing recovery point")?,
        &release,
    )?;
    invoke(
        "incus",
        &[
            "exec",
            "local:demo",
            "--project",
            "test",
            "-T",
            "--",
            "/run/current-system/sw/bin/systemctl",
            "is-active",
            "--quiet",
            "reference.service",
        ],
    )?;
    Ok(Some(Occupant {
        _deployment: deployment,
        _instance: instance,
        plan,
        binding: journal.binding,
    }))
}

fn binding(guest: &Option<Occupant>) -> Option<String> {
    guest.as_ref().map(|g| g.binding.clone())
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
    if trial.guest.is_some() {
        // Incus autostart and guest systemd may still be converging.
        for _ in 0..30 {
            if tool("incus")
                .args([
                    "exec",
                    "local:demo",
                    "--project",
                    PROJECT,
                    "-T",
                    "--",
                    "/run/current-system/sw/bin/systemctl",
                    "is-active",
                    "--quiet",
                    "reference.service",
                ])
                .output()?
                .status
                .success()
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
    let fleet = verify(role, &[])?;
    require!(
        fleet.generation() == trial.generation
            && select(&fleet, role, &trial.before)? == trial.after,
        "trial authority changed"
    );
    let guest = occupant(&fleet)?;
    require!(
        binding(&guest) == trial.guest,
        "guest changed across reboot"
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
            && fs::read_dir("/sys/class/net")?.all(|e| e.is_ok_and(|d| d.file_name() == "lo"
                || d.file_name() == "tailscale0"
                || (role == "incus"
                    && (d.file_name() == "br0"
                        || d.path()
                            .join("master")
                            .canonicalize()
                            .is_ok_and(|p| p.ends_with("br0")))))),
        "unexpected role or network"
    );
    let dir = Path::new(STATE);
    let lock = lifecycle_lock(dir)?;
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
    let guest = occupant(&fleet)?;
    let trial = Trial {
        guest: binding(&guest),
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
    if let Some(g) = &guest {
        g.plan.check(&g.plan.after, State::Online)?;
        g.plan.stop()?;
        g.plan.check(&g.plan.after, State::StoppedOnline)?;
    }
    invoke("bootctl", &["set-oneshot", &candidate])?;
    println!("armed one-shot host trial");
    if reboot {
        invoke("systemctl", &["--no-block", "reboot"])?;
    }
    Ok(())
}
