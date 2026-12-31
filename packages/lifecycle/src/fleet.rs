// This is an advisory planner. It cannot construct a mutation permit.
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
    let mut matched = installed.is_none();
    let mut choices = BTreeMap::new();
    for (r, withdrawn) in fleet.releases(service) {
        let release = Release {
            version: r.version.clone(),
            revision: r.revision.clone(),
            image: r.build.image.clone().ok_or("image")?,
        };
        if installed.as_ref() == Some(&release) {
            require!(!withdrawn, "installed release withdrawn");
            matched = true;
        }
        if !withdrawn
            && match &installed {
                None => true,
                Some(old) => eligible(old, &release, policy)?,
            }
        {
            choices.insert(release.validated_version()?, release);
        }
    }
    require!(matched, "unknown installed release");
    let selected = choices.pop_last().map(|(_, r)| r);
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
