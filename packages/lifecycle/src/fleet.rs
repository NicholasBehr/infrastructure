// Restricted to synthetic fixtures and the networkless test installation.
use super::*;
use provision::fleet::VerifiedHost;
use serde_json::{json, Value};

fn decision(fleet: &VerifiedHost, id: &str, observed: &str, rows: &[Value]) -> Result<Value> {
    let Some((repository, _writer)) = fleet.binding(id) else {
        return Ok(json!({"action":"blocked"}));
    };
    let guest = &fleet.runtime()["guests"][id];
    let service = guest["service"].as_str().ok_or("service")?;
    let policy = guest["upgrade"].as_str().ok_or("policy")?;
    let dir = root().join("var/lib/infrastructure-lifecycle").join(id);
    if held(&dir)? {
        return Ok(json!({"action":"held"}));
    }
    let journal = dir.join("current.json");
    if journal.try_exists()? {
        let current: Journal = serde_json::from_slice(&read(&journal)?)?;
        require!(current.phase.resolved(), "unresolved transition");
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
    let action = match (installed.is_some(), selected.is_some(), observed) {
        (false, true, _) => "prepare-install",
        (false, false, _) => "blocked",
        (_, _, "resource-drift") => "review-resources",
        (true, true, _) => "upgrade",
        _ => "current",
    };
    Ok(json!({"action":action,"selected":selected}))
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
    for (id, state) in fleet.observe(&rows).map_err(|e| e.to_string())? {
        let d = decision(&fleet, &id, state, &rows).unwrap_or_else(|error| {
            eprintln!("{id} ({state}) requires review: {error}");
            json!({"action":"review"})
        });
        decisions.insert(id, json!({"observed":state,"plan":d}));
    }
    println!(
        "{}",
        json!({"generation":fleet.generation(),"host":fleet.runtime()["id"],"guests":decisions})
    );
    Ok(())
}

fn choose(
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
    #[cfg(feature = "fixture")]
    let dir = root().join("fleet");
    #[cfg(feature = "native-test")]
    let dir = root().join("var/lib/host-provision/fleet");
    let remote = dir.join("remote");
    let fleet = provision::fleet::pull(&[
        remote.to_str().ok_or("remote")?,
        dir.to_str().ok_or("checkpoint")?,
    ])
    .map_err(|e| e.to_string())?;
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
        fs::read_to_string(dir.join(format!("{}.writer", plan.deployment)))? == writer,
        "writer mismatch"
    );
    #[cfg(feature = "native-test")]
    {
        require!(
            plan.host == "vm"
                && plan.instance == "demo"
                && plan.service == "reference"
                && plan.network == "br0"
                && runtime["hostname"] == "lab-virtual"
                && runtime["system"] == "incus"
                && fleet.installation()
                    == provision::digest(&read(Path::new(
                        "/var/lib/host-provision/keys/reader.pub"
                    ))?)
                && *runtime
                    == serde_json::from_slice::<Value>(&read(Path::new(
                        "/etc/infrastructure/runtime.json"
                    ))?)?,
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
    selection::verify(dir, &plan, Gate::BeforeFence)?;
    Ok(Some(plan))
}
