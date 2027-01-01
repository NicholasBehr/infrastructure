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
    guests: BTreeMap<String, String>,
    profile: String,
}

fn invoke(exe: &str, args: &[&str]) -> Result<()> {
    if !tool(exe).args(args).status()?.success() {
        return Err(format!("{exe} {} failed", args[0]).into());
    }
    Ok(())
}

pub(super) fn ensure_idle() -> Result<()> {
    for marker in ["preparing.json", "trial.json"] {
        require!(
            !Path::new(STATE).join(marker).try_exists()?,
            "host trial pending"
        );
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
        !occupied
            || (role == "incus"
                && guests
                    .iter()
                    .all(|(id, g)| matches!(id.as_str(), "demo" | "second")
                        && g["name"] == *id
                        && g["service"] == "reference")),
        "unsupported test fleet"
    );
    if role == "incus" {
        let rows = list(&["list", "local:", "--project", "test", "--format", "json"])?;
        require!(
            rows.len() == guests.len()
                && rows
                    .iter()
                    .all(|r| r["name"].as_str().is_some_and(|id| guests.contains_key(id))),
            "guests must be drained"
        );
        if occupied {
            let mut ports = BTreeSet::new();
            for row in &rows {
                require!(
                    ports.insert(
                        row["config"]["volatile.eth0.host_name"]
                            .as_str()
                            .ok_or("missing guest port")?
                            .to_owned()
                    ),
                    "duplicate port"
                );
            }
            backup::recovery_release::test_bridge(&ports, rows.len(), true)?;
        }
    }
    require!(
        (occupied || !Path::new("/var/lib/incus-backup/journals").try_exists()?)
            && fs::read_dir(STATE)?.all(|e| e.is_ok_and(|entry| entry.file_type().is_ok_and(
                |t| !t.is_dir()
                    || entry
                        .file_name()
                        .to_str()
                        .is_some_and(|id| guests.contains_key(id))
            ))),
        "guest operations require inspection"
    );
    Ok(fleet)
}

// The same lock order as guest reconciliation. Keep all guards until
// reboot admission or confirmation has finished.
struct Occupant {
    _deployment: File,
    _instance: File,
    scope: Scope,
    release: Release,
    binding: String,
}

fn occupants(fleet: &VerifiedHost) -> Result<Vec<Occupant>> {
    let ids: BTreeSet<_> = fleet.runtime()["guests"]
        .as_object()
        .ok_or("guests")?
        .keys()
        .collect();
    ids.into_iter().map(|id| occupant(fleet, id)).collect()
}
fn occupant(fleet: &VerifiedHost, id: &str) -> Result<Occupant> {
    let dir = Path::new(STATE).join(id);
    let deployment = lifecycle_lock(&dir)?;
    let instance = backup::instance_lock(id)?;
    instance.try_lock()?;
    require!(!held(&dir)?, "guest held");
    let current = dir.join("current.json");
    if current.try_exists()? {
        let journal: Journal = serde_json::from_slice(&read(&current)?)?;
        let plan = journal.plan.ok_or("missing guest plan")?;
        require!(
            journal.phase == Phase::Committed && journal.binding == plan.binding()?,
            "unresolved guest transaction"
        );
    }
    let (scope, release) = backup::installed(id)?;
    require!(
        fleet::verified_scope(&scope)?.generation() == fleet.generation()
            && fleet::choose(fleet, &scope.service, &scope.upgrade, Some(&release))?.is_none(),
        "guest not converged"
    );
    let binding = backup::host_point(&scope, &release)?;
    invoke(
        "incus",
        &[
            "exec",
            &format!("local:{id}"),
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
    Ok(Occupant {
        _deployment: deployment,
        _instance: instance,
        scope,
        release,
        binding,
    })
}
fn binding(guests: &[Occupant]) -> BTreeMap<String, String> {
    guests
        .iter()
        .map(|g| (g.scope.deployment.clone(), g.binding.clone()))
        .collect()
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
    if !trial.guests.is_empty() {
        // Incus autostart and guest systemd may still be converging.
        for _ in 0..30 {
            if trial.guests.keys().all(|id| {
                matches!(id.as_str(), "demo" | "second")
                    && tool("incus")
                        .args([
                            "exec",
                            &format!("local:{id}"),
                            "--project",
                            PROJECT,
                            "-T",
                            "--",
                            "/run/current-system/sw/bin/systemctl",
                            "is-active",
                            "--quiet",
                            "reference.service",
                        ])
                        .status()
                        .is_ok_and(|s| s.success())
            }) {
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
    let guests = occupants(&fleet)?;
    require!(
        binding(&guests) == trial.guests,
        "guest changed across reboot"
    );
    invoke("host-storage", &["verify"])?;
    let next = entry(&trial.after)?;
    // Reuse the exact generation whose entry was booted. Creating another
    // profile link for the same closure makes subsequent trials ambiguous.
    let link = format!("{PROFILE}-{}-link", trial.profile.parse::<u64>()?);
    require!(
        fs::canonicalize(link)? == Path::new(&trial.after),
        "trial profile changed"
    );
    let previous = profile_generation()?;
    let switch = |generation: &str| {
        invoke(
            "nix-env",
            &["--profile", PROFILE, "--switch-generation", generation],
        )
    };
    switch(&trial.profile)?;
    if let Err(error) = invoke("bootctl", &["set-default", &next]) {
        switch(&previous)?;
        return Err(error);
    }
    Ok(())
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
    let preparing = dir.join("preparing.json");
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
        if result.is_ok() && dir.join("rejected.json").try_exists()? {
            fs::remove_file(dir.join("rejected.json"))?;
        }
        lock.sync_all()?;
        return result;
    }
    if let ["host-stage", "pair", pins @ ..] = args {
        require!(pins.len() == 6 && pins[0] == "vm", "invalid pairing");
        verify(role, pins)?;
        return Ok(());
    }
    ensure_idle()?;
    let retry = args == ["host-stage", "retry"];
    let reboot = retry || args == ["host-stage", "reboot"];
    require!(
        (args == ["host-stage"] || reboot) && retry == failed.try_exists()?,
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
    let guests = occupants(&fleet)?;
    let mut trial = Trial {
        profile: String::new(),
        guests: binding(&guests),
        generation: fleet.generation(),
        before,
        after,
        boot: boot()?,
    };
    if retry {
        let prior: Trial = serde_json::from_slice(&read(&failed)?)?;
        trial.profile = prior.profile.clone();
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
        let previous = dir.join("confirmed.json");
        if previous.try_exists()? {
            let last: Trial = serde_json::from_slice(&read(&previous)?)?;
            require!(
                last.after == trial.before && last.generation < trial.generation,
                "unexpected previous confirmation"
            );
        }
        // A power loss during bootloader preparation must leave evidence
        // before any profile or boot entry can change.
        backup::save(&preparing, &serde_json::to_value(&trial)?)?;
        let link = dir.join("trial-runner.next");
        std::os::unix::fs::symlink(env::current_exe()?, &link)?;
        fs::rename(link, runner)?;
        let old = profile_generation()?;
        invoke("nix-env", &["--profile", PROFILE, "--set", &trial.after])?;
        trial.profile = profile_generation()?;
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
    backup::save(&preparing, &serde_json::to_value(&trial)?)?;
    fs::rename(&preparing, &pending)?;
    lock.sync_all()?;
    for g in &guests {
        g.scope.check(&g.release, State::Online)?;
        g.scope.stop()?;
        g.scope.check(&g.release, State::StoppedOnline)?;
    }
    invoke("bootctl", &["set-oneshot", &candidate])?;
    println!("armed one-shot host trial");
    if reboot {
        invoke("systemctl", &["--no-block", "reboot"])?;
    }
    Ok(())
}
