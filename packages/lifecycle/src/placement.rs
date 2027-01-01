// First placement is available only for the isolated reference installation.
// An existing instance, storage, or consumed first-install grant requires
// inspection or recovery. Never adopt an object by its name alone.
use super::*;
use serde_json::json;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Facts {
    installation: String,
    repository: String,
    service: String,
    pub(super) uuid: String,
    pub(super) guids: BTreeMap<String, u64>,
}

fn directory() -> PathBuf {
    root().join("var/lib/infrastructure-lifecycle/demo/placement")
}

pub(super) fn facts(repository: &str, service: &str) -> Result<Option<Facts>> {
    let path = directory().join("identity.json");
    if !path.try_exists()? {
        return Ok(None);
    }
    let f: Facts = serde_json::from_slice(&read(&path)?)?;
    require!(
        f.repository == repository
            && f.service == service
            && f.installation
                == provision::digest(&read(Path::new("/var/lib/host-provision/keys/reader.pub"))?),
        "wrong initial placement"
    );
    Ok(Some(f))
}

fn enroll(scope: &Scope, release: &Release) -> Result<()> {
    for attempt in 0..60 {
        if incus(&[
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
        .is_ok()
        {
            break;
        }
        require!(attempt < 59, "reference boot timed out");
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    scope.check(release, State::Isolated)?;
    let token = Path::new("/run/native-probe");
    let meta = token.symlink_metadata()?;
    require!(
        meta.is_file() && meta.uid() == 0 && meta.mode() & 0o077 == 0 && meta.len() == 64,
        "private test credential required"
    );
    let out = tool("incus")
        .args([
            "exec",
            "local:demo",
            "--project",
            PROJECT,
            "-T",
            "--",
            "/run/current-system/sw/bin/reference-check",
            "enroll",
            "data",
        ])
        .stdin(File::open(token)?)
        .output()?;
    require!(out.status.success(), "offline enrollment failed");
    backup::recovery_release::health(scope)?;
    scope.check(release, State::Isolated)
}

pub(super) fn install(id: &str, generation: u64, selected: &Release) -> Result<()> {
    require!(id == "demo", "unexpected first placement");
    let dir = directory();
    let parent = dir.parent().ok_or("placement path")?;
    let _lock = lifecycle_lock(parent)?;
    let backup_lock = backup::instance_lock(id)?;
    backup_lock.try_lock()?;
    require!(
        !held(parent)? && !parent.join("current.json").try_exists()? && !dir.try_exists()?,
        "held or interrupted placement"
    );
    let pending = backup::pending_placement(id)?;
    let verify = || -> Result<_> {
        let fleet = fleet::verified_scope(&pending)?;
        require!(
            fleet.generation() == generation
                && fleet::choose(&fleet, &pending.service, &pending.upgrade, None)?.as_ref()
                    == Some(selected)
                && json!(backup::pending_placement(id)?) == json!(pending),
            "first placement changed"
        );
        Ok(fleet)
    };
    let fleet = verify()?;
    require!(
        pending.service == "reference"
            && pending.volumes.len() == 2
            && pending.volumes.contains_key("persist")
            && pending.volumes.contains_key("data")
            && pending
                .volumes
                .values()
                .all(|v| matches!(v.pool.as_str(), "fast" | "bulk") && v.backup && v.size_mib > 0)
            && pending.cpu > 0
            && pending.memory_mib > 0
            && pending.root_mib > 0
            && hex(&pending.service_id, 32)
            && hex(&pending.repository_id, 64),
        "unexpected test resources"
    );
    selection::stage(&pending.service, selected, &fleet)?;
    require!(
        list(&["list", "local:", "--project", PROJECT, "--format", "json"])?.is_empty(),
        "expected empty test project"
    );
    for pool in ["fast", "bulk"] {
        let volumes = list(&[
            "storage",
            "volume",
            "list",
            &format!("local:{pool}"),
            "--project",
            PROJECT,
            "--format",
            "json",
        ])?;
        require!(
            !volumes.iter().any(|v| v["type"] == "custom"
                && (v["name"] == "demo-persist" || v["name"] == "demo-data")),
            "existing volume requires recovery"
        );
    }
    verify()?;
    // Exclusive, durable claim before creating anything that can hold user data.
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    File::open(parent)?.sync_all()?;
    let mut scope = pending.clone();
    incus(&[
        "init",
        &format!("local:{}", selected.image),
        "local:demo",
        "--project",
        PROJECT,
        "--no-profiles",
        "-s",
        "fast",
        "-d",
        &format!("root,size={}MiB", scope.root_mib),
        "-c",
        &format!("limits.cpu={}", scope.cpu),
        "-c",
        &format!("limits.memory={}MiB", scope.memory_mib),
        "-c",
        "boot.autostart=false",
        "-c",
        "user.infrastructure.host=vm",
        "-c",
        "user.infrastructure.deployment=demo",
        "-c",
        "user.infrastructure.service=reference",
        "-c",
        &format!("user.infrastructure.upgrade={}", scope.upgrade),
        "-c",
        &format!("user.service.revision={}", selected.revision),
        "-c",
        &format!("user.infrastructure.version={}", selected.version),
    ])?;
    let rows = list(&["list", "local:", "--project", PROJECT, "--format", "json"])?;
    let [row] = rows.as_slice() else {
        return Err("unexpected placement inventory".into());
    };
    require!(
        row["name"] == "demo" && row["status"] == "Stopped",
        "unexpected initial instance"
    );
    scope.uuid = row["expanded_config"]["volatile.uuid"]
        .as_str()
        .ok_or("missing initial UUID")?
        .into();
    let mut guids = BTreeMap::new();
    for role in ["persist", "data"] {
        let disk = &scope.volumes[role];
        incus(&[
            "storage",
            "volume",
            "create",
            &format!("local:{}", disk.pool),
            &scope.source(role),
            &format!("size={}MiB", disk.size_mib),
            "security.shifted=true",
            "--project",
            PROJECT,
        ])?;
        incus(&[
            "config",
            "device",
            "add",
            "local:demo",
            role,
            "disk",
            &format!("pool={}", disk.pool),
            &format!("source={}", scope.source(role)),
            &format!("path=/{role}"),
            "--project",
            PROJECT,
        ])?;
        let (_, guid) = scope.dataset_identifier(role)?;
        scope.volumes.get_mut(role).ok_or("unknown role")?.guid = guid;
        guids.insert(role, guid);
    }
    scope.validate(id, &fs::read_to_string("/etc/infrastructure/identity")?)?;
    scope.check(selected, State::Fenced)?;
    verify()?;
    scope.start()?;
    if let Err(error) = enroll(&scope, selected).and_then(|_| verify().map(|_| ())) {
        if scope.check(selected, State::Isolated).is_ok() {
            let _ = scope.stop();
        }
        return Err(error);
    }
    backup::save(
        &dir.join("identity.json"),
        &json!({
            "installation":fleet.installation(),"repository":scope.repository_id,"service":scope.service_id,
            "uuid":scope.uuid,"guids":guids
        }),
    )?;
    require!(
        json!(backup::enrolled(id)?) == json!(scope),
        "different installed identity"
    );
    backup::save(
        &dir.join("ready.json"),
        &json!({"scope":scope,"generation":generation,"release":selected}),
    )?;
    Ok(())
}

// A normal isolated guest is never a release request. Only this one-time
// record, written after successful offline enrollment, admits a first backup.
pub(super) fn ready(id: &str, generation: u64) -> Result<bool> {
    let path = directory().join("ready.json");
    if id != "demo" || !path.try_exists()? {
        return Ok(false);
    }
    let scope = backup::enrolled(id)?;
    let (release, state) = scope.live()?;
    let fleet = fleet::verified_scope(&scope)?;
    require!(
        state == State::Isolated
            && fleet.generation() == generation
            && fleet::choose(&fleet, &scope.service, &scope.upgrade, None)?.as_ref()
                == Some(&release)
            && serde_json::from_slice::<serde_json::Value>(&read(&path)?)?
                == json!({"scope":scope,"generation":generation,"release":release}),
        "initial placement changed"
    );
    Ok(true)
}

pub(super) fn consume() -> Result<()> {
    let dir = directory();
    fs::rename(dir.join("ready.json"), dir.join("activated.json"))?;
    File::open(dir)?.sync_all()?;
    Ok(())
}
