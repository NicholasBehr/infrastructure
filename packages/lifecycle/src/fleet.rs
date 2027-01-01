// Restricted to synthetic fixtures and the networkless test installation.
use super::*;
use provision::fleet::VerifiedHost;
use serde_json::{json, Value};

#[derive(Serialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub(super) enum Decision {
    #[cfg(feature = "native-test")]
    ReleaseRecovery {
        origin: String,
    },
    #[cfg(feature = "native-test")]
    Activate,
    #[cfg(feature = "native-test")]
    Grow,
    Blocked,
    Held,
    Paused,
    Review,
    ReviewResources,
    Current,
    PrepareInstall {
        selected: Release,
    },
    Upgrade {
        selected: Release,
        #[serde(skip)]
        before: Release,
    },
    Resume {
        binding: String,
    },
}

#[derive(Serialize)]
struct Entry {
    observed: &'static str,
    plan: Decision,
    #[serde(skip_serializing_if = "Option::is_none")]
    outcome: Option<&'static str>,
}

fn decision(fleet: &VerifiedHost, id: &str, observed: &str, rows: &[Value]) -> Result<Decision> {
    let Some((repository, _writer)) = fleet.binding(id) else {
        return Ok(Decision::Blocked);
    };
    let guest = &fleet.runtime()["guests"][id];
    let service = guest["service"].as_str().ok_or("service")?;
    let policy = guest["upgrade"].as_str().ok_or("policy")?;
    let dir = root().join("var/lib/infrastructure-lifecycle").join(id);
    let hold = held(&dir)?;
    let journal = dir.join("current.json");
    if journal.try_exists()? {
        let current: Journal = serde_json::from_slice(&read(&journal)?)?;
        if !current.phase.resolved() {
            let plan = current.plan.ok_or("missing transaction")?;
            require!(
                matches!(current.phase, Phase::PreBackup | Phase::PostBackup)
                    && matches!(observed, "running" | "stopped")
                    && plan.deployment == id
                    && plan.generation == current.generation
                    && plan.fleet_generation == Some(fleet.generation())
                    && plan.binding()? == current.binding,
                "unresolved transition"
            );
            if hold {
                return Ok(Decision::Paused);
            }
            return Ok(Decision::Resume {
                binding: current.binding,
            });
        }
    }
    if hold && observed == "missing" {
        return Ok(Decision::Paused);
    }
    let installed = if observed == "missing" {
        None
    } else {
        require!(
            observed == "running" || observed == "resource-drift",
            "review guest"
        );
        let row = rows
            .iter()
            .find(|r| r["name"] == guest["name"])
            .ok_or("instance")?;
        let c = &row["expanded_config"];
        #[cfg(feature = "native-test")]
        if hold && row["expanded_devices"].get("eth0").is_none() {
            return Ok(Decision::Paused);
        }
        #[cfg(feature = "native-test")]
        if let Some(origin) = backup::recovery_release::planned(id, row, fleet.generation())? {
            return Ok(Decision::ReleaseRecovery { origin });
        }
        #[cfg(feature = "native-test")]
        if placement::ready(id, fleet.generation())? {
            return Ok(Decision::Activate);
        }
        let current = Release {
            version: c["user.infrastructure.version"]
                .as_str()
                .ok_or("version")?
                .into(),
            revision: c["user.service.revision"]
                .as_str()
                .ok_or("revision")?
                .into(),
            image: c["volatile.base_image"].as_str().ok_or("image")?.into(),
        };
        #[cfg(feature = "native-test")]
        {
            if observed == "resource-drift" {
                return Ok(
                    if !hold && backup::growth(id, fleet.generation(), c).is_ok() {
                        Decision::Grow
                    } else {
                        Decision::ReviewResources
                    },
                );
            }
            let (scope, live) = backup::installed(id)?;
            backup::verify_writer(&scope, _writer)?;
            require!(
                scope.repository_id == repository
                    && scope.host == fleet.runtime()["id"]
                    && live == current,
                "binding mismatch"
            );
        }
        #[cfg(feature = "fixture")]
        require!(c["user.test.repository"] == repository, "repository drift");
        Some(current)
    };
    let selected = choose(fleet, service, policy, installed.as_ref())?;
    Ok(match (installed, selected, observed) {
        (None, Some(selected), _) => Decision::PrepareInstall { selected },
        (None, None, _) => Decision::Blocked,
        (_, _, "resource-drift") => Decision::ReviewResources,
        (Some(_), _, _) if hold => Decision::Held,
        (Some(before), Some(selected), _) => Decision::Upgrade { selected, before },
        _ => Decision::Current,
    })
}
pub(super) fn plan(args: &[&str]) -> Result<()> {
    #[cfg(feature = "fixture")]
    let (rows, args) = {
        let (file, rest) = args.split_first().ok_or("observations required")?;
        (
            serde_json::from_slice::<Vec<Value>>(&read(Path::new(file))?)?,
            rest,
        )
    };
    #[cfg(feature = "native-test")]
    let rows = list(&["list", "local:", "--project", PROJECT, "--format", "json"])?;
    let fleet = provision::fleet::pull(args).map_err(|e| e.to_string())?;
    report(&fleet, &observe(&fleet, &rows)?);
    Ok(())
}

fn observe(fleet: &VerifiedHost, rows: &[Value]) -> Result<BTreeMap<String, Entry>> {
    #[cfg(feature = "native-test")]
    require!(
        fleet.installation()
            == provision::digest(&read(Path::new("/var/lib/host-provision/keys/reader.pub"))?)
            && fleet.runtime()["id"] == "vm"
            && fleet.runtime()["system"] == "incus"
            && fleet.runtime()["hostname"] == "lab-virtual",
        "wrong test installation"
    );
    let mut decisions = BTreeMap::new();
    for (id, state) in fleet.observe(rows).map_err(|e| e.to_string())? {
        let d = decision(fleet, &id, state, rows).unwrap_or_else(|error| {
            eprintln!("{id} ({state}) requires review: {error}");
            Decision::Review
        });
        decisions.insert(
            id,
            Entry {
                observed: state,
                plan: d,
                outcome: None,
            },
        );
    }
    Ok(decisions)
}

fn report(fleet: &VerifiedHost, decisions: &BTreeMap<String, Entry>) {
    println!(
        "{}",
        json!({"generation":fleet.generation(),"host":fleet.runtime()["id"],"guests":decisions})
    );
}

pub(super) fn choose(
    fleet: &VerifiedHost,
    service: &str,
    policy: &str,
    installed: Option<&Release>,
) -> Result<Option<Release>> {
    let mut matched = installed.is_none();
    let mut choices = BTreeMap::new();
    for (r, withdrawn) in fleet.releases(service) {
        let release = Release {
            version: r.version.clone(),
            revision: r.revision.clone(),
            image: r.build.image.clone().ok_or("image")?,
        };
        if installed == Some(&release) {
            require!(!withdrawn, "installed release withdrawn");
            matched = true;
        }
        if !withdrawn
            && match installed {
                None => true,
                Some(old) => eligible(old, &release, policy)?,
            }
        {
            choices.insert(release.validated_version()?, release);
        }
    }
    require!(matched, "unknown installed release");
    let selected = choices.pop_last().map(|(_, r)| r);

    Ok(selected)
}

// Only a verified snapshot can constrain a typed plan. Never consume planner JSON.
pub(super) fn verified_scope(plan: &Scope) -> Result<VerifiedHost> {
    let fleet = local()?;
    let (repo, writer) = fleet
        .binding(&plan.deployment)
        .ok_or("inactive deployment")?;
    let runtime = fleet.runtime();
    let g = &runtime["guests"][&plan.deployment];
    require!(
        runtime["id"] == plan.host
            && g["name"] == plan.instance
            && g["service"] == plan.service
            && g["upgrade"] == plan.upgrade
            && repo == plan.repository_id
            && g["cpu"] == plan.cpu
            && g["memoryMiB"] == plan.memory_mib
            && g["rootMiB"] == plan.root_mib,
        "fleet placement or writer mismatch"
    );
    #[cfg(feature = "fixture")]
    require!(
        fs::read_to_string(directory().join(format!("{}.writer", plan.deployment)))? == writer,
        "writer mismatch"
    );
    #[cfg(feature = "native-test")]
    {
        require!(
            plan.host == "vm"
                && plan.instance == plan.deployment
                && matches!(plan.instance.as_str(), "demo" | "second")
                && matches!(plan.service.as_str(), "reference" | "prowlarr")
                && plan.network == "br0"
                && runtime["hostname"] == "lab-virtual"
                && runtime["system"] == "incus"
                && fleet.installation()
                    == provision::digest(&read(Path::new(
                        "/var/lib/host-provision/keys/reader.pub"
                    ))?),
            "wrong lab installation"
        );
        backup::verify_writer(plan, writer)?;
    }
    let volumes = g["volumes"].as_object().ok_or("volumes")?;
    require!(
        volumes.len() == plan.volumes.len()
            && plan.volumes.iter().all(|(role, v)| {
                let spec = &g["volumes"][role];
                spec["pool"] == v.pool
                    && spec["sizeMiB"] == v.size_mib
                    && spec["backup"].as_bool().unwrap_or(role == "persist") == v.backup
            }),
        "fleet storage mismatch"
    );
    Ok(fleet)
}

// Recovery can restore a prior release even when a newer patch exists.
// An unknown or withdrawn root must remain fenced.
#[cfg(feature = "native-test")]
pub(crate) fn recovery(scope: &Scope, restored: &Release) -> Result<u64> {
    let fleet = verified_scope(scope)?;
    choose(&fleet, &scope.service, &scope.upgrade, Some(restored))?;
    Ok(fleet.generation())
}

pub(super) fn authorize(plan: &Plan) -> Result<u64> {
    let fleet = verified_scope(&plan.scope)?;
    require!(
        choose(&fleet, &plan.service, &plan.upgrade, Some(&plan.before))?.as_ref()
            == Some(&plan.after),
        "fleet selection mismatch"
    );
    Ok(fleet.generation())
}

#[cfg(feature = "native-test")]
pub(super) fn admit(dir: &Path, id: &str, prior: Option<&Journal>) -> Result<Option<Plan>> {
    let (scope, before) = backup::installed(id)?;
    let fleet = verified_scope(&scope)?;
    let Some(after) = choose(&fleet, &scope.service, &scope.upgrade, Some(&before))? else {
        return Ok(None);
    };
    let generation = match prior {
        None => 1,
        Some(j) => {
            let old = j.plan.as_ref().ok_or("missing pinned transition")?;
            require!(
                old.fleet_generation.is_some()
                    && j.binding == old.binding()?
                    && old.deployment == id
                    && j.phase == Phase::Committed
                    && old.after == before,
                "inconsistent prior transaction"
            );
            j.generation.checked_add(1).ok_or("generation overflow")?
        }
    };
    let plan = Plan {
        scope,
        before,
        after,
        generation,
        fleet_generation: Some(fleet.generation()),
    };
    plan.validate(
        id,
        &fs::read_to_string(root().join("etc/infrastructure/identity"))?,
    )?;
    selection::stage(&plan.service, &plan.after, &fleet)?;
    selection::verify(dir, &plan, Gate::BeforeFence)?;
    require!(
        authorize(&plan)? == fleet.generation(),
        "publication changed during download"
    );
    plan.images()?;
    plan.valid_time()?;
    Ok(Some(plan))
}

fn directory() -> PathBuf {
    #[cfg(feature = "fixture")]
    let dir = root().join("fleet");
    #[cfg(feature = "native-test")]
    let dir = root().join("var/lib/host-provision/fleet");
    dir
}

pub(super) fn local() -> Result<VerifiedHost> {
    // The checkpoint writer uses a nonblocking process lock. Serialize only pulls.
    static CHECKPOINT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = CHECKPOINT.lock().map_err(|_| "checkpoint lock poisoned")?;
    let dir = directory();
    #[cfg(feature = "fixture")]
    let remote = dir.join("remote");
    #[cfg(feature = "native-test")]
    let incoming;
    #[cfg(feature = "native-test")]
    let remote = if distribution::enabled()? {
        incoming = tempfile::tempdir_in(&dir)?;
        let file = incoming.path().join("fleet.bundle");
        distribution::fetch("fleet.bundle", 16 << 20, &file)?;
        file
    } else {
        dir.join("remote")
    };
    let fleet = provision::fleet::pull(&[
        remote.to_str().ok_or("remote")?,
        dir.to_str().ok_or("checkpoint")?,
    ])
    .map_err(|e| e.to_string())?;
    Ok(fleet)
}

fn apply(id: &str, generation: u64, decision: &Decision) -> Result<&'static str> {
    match decision {
        Decision::Upgrade { .. } | Decision::Resume { .. } => {
            super::execute("apply", id, None, Some((generation, decision)))?;
            Ok("committed")
        }
        #[cfg(feature = "native-test")]
        Decision::Grow => {
            let dir = root().join("var/lib/infrastructure-lifecycle").join(id);
            let _guard = lifecycle_lock(&dir)?;
            let scope = backup::enrolled(id)?;
            require!(
                verified_scope(&scope)?.generation() == generation,
                "changed generation"
            );
            let lock = backup::instance_lock(&scope.instance)?;
            lock.try_lock()?;
            let fresh = local()?;
            let rows = list(&["list", "local:", "--project", PROJECT, "--format", "json"])?;
            require!(
                fresh.generation() == generation
                    && matches!(
                        self::decision(&fresh, id, "resource-drift", &rows)?,
                        Decision::Grow
                    ),
                "resize no longer permitted"
            );
            incus(&[
                "config",
                "set",
                &format!("local:{}", scope.instance),
                &format!("limits.cpu={}", scope.cpu),
                &format!("limits.memory={}MiB", scope.memory_mib),
                "--project",
                PROJECT,
            ])?;
            backup::installed(id)?;
            Ok("resized")
        }
        #[cfg(feature = "native-test")]
        Decision::PrepareInstall { selected } => {
            placement::install(id, generation, selected)?;
            Ok("installed")
        }
        #[cfg(feature = "native-test")]
        Decision::ReleaseRecovery { origin } => {
            backup::recovery_release::reconcile(id, origin, generation)?;
            Ok("released")
        }
        #[cfg(feature = "native-test")]
        Decision::Current | Decision::Held | Decision::Activate => {
            backup::scheduled(id, generation, decision)
        }
        #[cfg(feature = "fixture")]
        Decision::PrepareInstall { .. } => Ok("deferred"),
        #[cfg(feature = "fixture")]
        Decision::Current | Decision::Held => Ok("unchanged"),
        Decision::Paused => Ok("unchanged"),
        Decision::Blocked | Decision::Review | Decision::ReviewResources => Ok("blocked"),
    }
}

fn cycle(dry: bool) -> Result<()> {
    #[cfg(feature = "native-test")]
    host::ensure_idle()?;
    let fleet = local()?;
    #[cfg(feature = "native-test")]
    let rows = list(&["list", "local:", "--project", PROJECT, "--format", "json"])?;
    #[cfg(feature = "fixture")]
    let rows = serde_json::from_slice::<Vec<Value>>(&read(&directory().join("rows"))?)?;
    let mut entries = observe(&fleet, &rows)?;
    if dry {
        report(&fleet, &entries);
        return Ok(());
    }
    let generation = fleet.generation();
    // Provider sessions are limited separately by Runtime::slot.
    let limit = std::thread::available_parallelism()?.get().clamp(2, 4);
    parallel(entries.iter_mut(), limit, |(id, entry)| {
        entry.outcome = Some(apply(id, generation, &entry.plan).unwrap_or_else(|error| {
            eprintln!("{id}: {error}");
            "failed"
        }));
    });
    report(&fleet, &entries);
    require!(
        !entries
            .values()
            .any(|e| matches!(e.outcome, Some("failed" | "blocked"))),
        "host reconciliation incomplete"
    );
    Ok(())
}

pub(super) fn control(words: &[&str]) -> Result<()> {
    if words == ["reconcile", "--dry-run"] {
        return cycle(true);
    }
    let dir = root().join("var/lib/infrastructure-lifecycle");
    let _lock = lifecycle_lock(&dir)?;
    require!(words == ["reconcile"], "unknown controller operation");
    cycle(false)
}
