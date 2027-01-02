// Test builds only. Native release requires a dedicated isolated bridge.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Permit {
    prior_uuid: String,
    prior_manifest_sha256: String,
    prior_owner: String,
    writer_revoked: bool,
    receipt_sha256: String,
    issued: u64,
    expires: u64,
}

impl Permit {
    fn current(&self) -> Result<()> {
        let at = now()?;
        require!(
            self.issued <= at && at < self.expires && self.expires - self.issued <= 300,
            "invalid recovery release lease"
        );
        Ok(())
    }
}

// Recovery is explicit. Never treat a networkless guest as a request to
// connect it. The controller must see both the reconstruction marker and
// signed permission to release this particular replacement.
#[cfg(feature = "native-test")]
pub(crate) fn planned(id: &str, row: &Value, generation: u64) -> Result<Option<String>> {
    let Some(origin) = row["expanded_config"]["user.infrastructure.recovery"].as_str() else {
        return Ok(None);
    };
    if row["expanded_devices"].get("eth0").is_some() {
        return Ok(None);
    }
    require!(
        matches!(id, "demo" | "second")
            && row["name"] == id
            && row["status"] == "Running"
            && hex(origin, 64),
        "unexpected recovery guest"
    );
    let scope = enrolled(id)?;
    require!(
        scope.instance == id && !journals().join(format!("{id}.pending")).try_exists()?,
        "unresolved recovery incident"
    );
    let (release, state) = scope.live()?;
    let (permit, _) = authorization(&scope, &release)?;
    require!(
        state == State::Isolated
            && permit.prior_manifest_sha256 == origin
            && fleet::recovery(&scope, &release)? == generation,
        "recovery admission changed"
    );
    Ok(Some(origin.to_owned()))
}

#[cfg(feature = "native-test")]
pub(crate) fn reconcile(id: &str, origin: &str, generation: u64) -> Result<()> {
    require!(
        matches!(id, "demo" | "second") && hex(origin, 64),
        "unexpected recovery deployment"
    );
    // Both workers observe and mutate one isolated bridge. Serialize release
    // so the next admission sees the previous guest fully online.
    static BRIDGE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _bridge = BRIDGE.lock().map_err(|_| "recovery bridge lock poisoned")?;
    let dir = root().join("var/lib/infrastructure-lifecycle").join(id);
    let _deployment = lifecycle_lock(&dir)?;
    require!(!held(&dir)?, "deployment held");
    let instance = instance_lock(id)?;
    instance.try_lock()?;
    let pending = journals().join(format!("{id}.pending"));
    let scope = enrolled(id)?;
    require!(
        scope.instance == id && !pending.try_exists()?,
        "unresolved recovery incident"
    );
    run(&scope, &pending, origin, generation)
}

fn authorization(
    scope: &Scope,
    #[cfg(feature = "native-test")] release: &Release,
) -> Result<(Permit, Vec<u8>)> {
    let etc = root().join("etc/infrastructure");
    let id = &scope.instance;
    let path = etc.join(format!("{id}.release"));
    let body = read(&path)?;
    let admin = pin(&etc.join("backup-admin.pub"))?;
    let witness = pin(&etc.join("fence-witness.pub"))?;
    require!(admin != witness, "independent fence witness required");
    for (role, key) in [("admin", &admin), ("witness", &witness)] {
        verify_signature(
            &body,
            role,
            key,
            &format!("infrastructure-test-{role}-recovery-release-v1"),
            &etc.join(format!("{id}.release.{role}.sig")),
        )?;
    }
    let permit: Permit = serde_json::from_slice(&body)?;
    permit.current()?;
    // A fence for an unrelated guest must never authorize this deployment.
    let origin = read(&etc.join(format!("{id}.origin")))?;
    verify_signature(
        &origin,
        "witness",
        &witness,
        "infrastructure-test-recovery-v1",
        &etc.join(format!("{id}.origin.sig")),
    )?;
    let source: Value = serde_json::from_slice(&origin)?;
    require!(
        permit.prior_manifest_sha256 == format!("{:x}", Sha256::digest(&origin))
            && source["project"] == "test"
            && source["scope"]["uuid"] == permit.prior_uuid
            && source["scope"]["service_id"] == scope.service_id
            && source["scope"]["repository_id"] == scope.repository_id
            && source["scope"]["deployment"] == scope.deployment
            && source["scope"]["service"] == scope.service,
        "unrelated recovery origin"
    );
    #[cfg(feature = "native-test")]
    require!(
        source["release"] == json!(release),
        "wrong recovered release"
    );
    require!(
        permit.prior_owner == "destroyed"
            && permit.writer_revoked
            && permit.prior_uuid != scope.uuid
            && permit.prior_uuid.len() == 36
            && [8, 13, 18, 23]
                .iter()
                .all(|&i| permit.prior_uuid.as_bytes()[i] == b'-')
            && hex(&permit.prior_uuid.replace('-', ""), 32)
            && scope.network == "br0"
            && matches!(scope.service.as_str(), "reference" | "prowlarr"),
        "prior owner not fenced or unexpected target"
    );
    require!(
        !root()
            .join("var/lib/infrastructure-lifecycle")
            .join(&scope.deployment)
            .join("current.json")
            .try_exists()?,
        "conflicting lifecycle journal"
    );
    Ok((permit, body))
}

pub(super) fn run(
    scope: &Scope,
    pending: &Path,
    #[cfg(feature = "native-test")] expected_origin: &str,
    #[cfg(feature = "native-test")] generation: u64,
) -> Result<()> {
    let id = &scope.instance;
    let point: String = serde_json::from_slice(&read(&journals().join(format!("{id}.latest")))?)?;
    let (release, state) = scope.live()?;
    require!(state == State::Isolated, "expected isolated guest");
    let (permit, body) = authorization(
        scope,
        #[cfg(feature = "native-test")]
        &release,
    )?;
    #[cfg(feature = "native-test")]
    require!(
        permit.prior_manifest_sha256 == expected_origin
            && fleet::recovery(scope, &release)? == generation,
        "stale recovery decision"
    );
    scope.recovery(&point, &release)?;
    let dir = journals().join(format!("{PROJECT}-{id}-{point}"));
    let raw = read(&dir.join("state.json"))?;
    let receipt: Value = serde_json::from_slice(&raw)?;
    let stamp = receipt["since"]
        .as_str()
        .ok_or("missing timestamp")?
        .parse::<u128>()?
        / 1_000_000_000;
    let issued = u128::from(permit.issued);
    require!(
        format!("{:x}", Sha256::digest(&raw)) == permit.receipt_sha256
            && receipt["isolated"] == true
            && receipt["rotation"] == false
            && receipt["scope"] == json!(scope)
            && receipt["release"] == json!(release)
            && receipt["manifest_sha256"]
                .as_str()
                .is_some_and(|v| hex(v, 64))
            && stamp <= issued
            && issued - stamp <= 3600,
        "wrong or stale replacement backup"
    );
    let consumed = dir.join("release.json");
    require!(
        !consumed.try_exists()?,
        "recovery release already attempted"
    );
    #[cfg(feature = "native-test")]
    {
        fenced_bridge(scope)?;
        let row = list(&["list", "local:", "--project", PROJECT, "--format=json"])?;
        let fleet = fleet::verified_scope(scope)?;
        let expected = fleet.runtime()["guests"]
            .as_object()
            .ok_or("guest inventory")?;
        let guest = row
            .iter()
            .find(|r| r["name"] == *id)
            .ok_or("missing recovery guest")?;
        require!(
            row.len() == expected.len()
                && row.iter().all(|r| r["name"]
                    .as_str()
                    .is_some_and(|name| expected.contains_key(name)))
                && guest["expanded_config"]["user.infrastructure.recovery"]
                    == permit.prior_manifest_sha256,
            "guest was not reconstructed from the approved origin"
        );
        health(scope)?;
    }
    #[cfg(feature = "fixture")]
    incus(&[
        "exec",
        &format!("local:{id}"),
        "--project",
        PROJECT,
        "-T",
        "--",
        "/run/current-system/sw/bin/guest-offline-check",
    ])?;
    scope.check(&release, State::Isolated)?;
    permit.current()?;
    let mut record = json!({"operation":format!("release-{}",nanos()?),"point":point,
        "permit":serde_json::from_slice::<Value>(&body)?,"phase":"stopping"});
    save(pending, &record)?;
    scope.stop()?;
    scope.check(&release, State::Fenced)?;
    permit.current()?;
    #[cfg(feature = "native-test")]
    {
        fenced_bridge(scope)?;
        require!(
            fleet::recovery(scope, &release)? == generation,
            "fleet changed during recovery"
        );
    }
    // Once the NIC might have been attached, require inspection even after
    // acknowledgement. A new attempt needs a new isolated recovery point.
    record["phase"] = json!("releasing");
    save(&consumed, &record)?;
    save(pending, &record)?;
    scope.release()?;
    scope.check(&release, State::Online)?;
    record["phase"] = json!("online");
    save(&consumed, &record)?;
    fs::remove_file(pending)?;
    File::open(journals())?.sync_all()?;
    Ok(())
}

#[cfg(feature = "native-test")]
pub(crate) fn isolated_bridge() -> Result<()> {
    test_bridge(&BTreeSet::new(), 0, false)
}

#[cfg(feature = "native-test")]
pub(crate) fn fenced_bridge(scope: &Scope) -> Result<()> {
    let fleet = fleet::verified_scope(scope)?;
    let guests = fleet.runtime()["guests"].as_object().ok_or("guests")?;
    if guests.len() == 1 {
        return isolated_bridge();
    }
    // An attached sibling can be between stop and restart during capture.
    // Match configured NICs separately from live kernel bridge ports.
    let mut ports = BTreeSet::new();
    let mut attached = 0;
    for row in list(&["list", "local:", "--project", PROJECT, "--format=json"])? {
        let Some(nic) = row["expanded_devices"].get("eth0") else {
            continue;
        };
        let id = row["name"].as_str().ok_or("guest name")?;
        let peer = enrolled(id)?;
        require!(
            id != scope.instance
                && peer.instance == id
                && fleet.binding(id).is_some()
                && row["config"]["volatile.uuid"] == peer.uuid
                && row["config"]["user.infrastructure.deployment"] == id
                && *nic == json!({"type":"nic","network":"br0","name":"eth0"}),
            "unexpected attached guest"
        );
        attached += 1;
        if row["status"] == "Running" {
            require!(
                ports.insert(
                    row["config"]["volatile.eth0.host_name"]
                        .as_str()
                        .ok_or("missing port")?
                        .to_owned()
                ),
                "duplicate port"
            );
        } else {
            require!(row["status"] == "Stopped", "changing bridge");
        }
    }
    test_bridge(&ports, attached, false)
}

#[cfg(feature = "native-test")]
pub(crate) fn test_bridge(ports: &BTreeSet<String>, attached: usize, host: bool) -> Result<()> {
    let networks = list(&[
        "network",
        "list",
        "local:",
        "--project",
        PROJECT,
        "--format=json",
    ])?;
    let bridge = networks
        .iter()
        .find(|n| n["name"] == "br0")
        .ok_or("missing isolated bridge")?;
    let config = &bridge["config"];
    require!(
        bridge["managed"] == true
            && bridge["type"] == "bridge"
            && bridge["used_by"]
                .as_array()
                .is_some_and(|used| used.len() == attached)
            && config["ipv4.address"] == "none"
            && config["ipv6.address"] == "none"
            && config
                .as_object()
                .is_some_and(|c| c.keys().all(|k| matches!(
                    k.as_str(),
                    "ipv4.address" | "ipv6.address" | "volatile.bridge.hwaddr"
                )))
            && fs::read_dir("/sys/class/net/br0/brif")?
                .map(|entry| entry.map(|e| e.file_name().to_string_lossy().into_owned()))
                .collect::<std::io::Result<BTreeSet<_>>>()?
                == *ports
            && fs::read_dir("/sys/class/net")?.all(|item| item.is_ok_and(|i| i.file_name()
                == "br0"
                || i.file_name() == "lo"
                || ports.contains(i.file_name().to_string_lossy().as_ref())
                || (host && i.file_name() == "tailscale0"))),
        "unexpected host interface or bridge configuration"
    );
    Ok(())
}

#[cfg(feature = "native-test")]
pub(crate) fn health(scope: &Scope) -> Result<()> {
    if scope.service == "prowlarr" {
        let probe = |args: &[&str]| -> Result<Vec<u8>> {
            let out = tool("incus")
                .args([
                    "exec",
                    &format!("local:{}", scope.instance),
                    "--project",
                    PROJECT,
                    "-T",
                    "--",
                ])
                .args(args)
                .output()?;
            require!(out.status.success(), "application probe failed");
            Ok(out.stdout)
        };
        probe(&["/run/current-system/sw/bin/mountpoint", "-q", "/persist"])?;
        for attempt in 0..60 {
            if let Ok(body) = probe(&[
                "/run/current-system/sw/bin/curl",
                "-fsS",
                "--max-time",
                "2",
                "http://127.0.0.1:9696/ping",
            ]) {
                require!(
                    serde_json::from_slice::<Value>(&body)?["status"] == "OK",
                    "application unavailable"
                );
                break;
            }
            require!(attempt < 59, "application startup timed out");
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        require!(
            probe(&[
                "/run/current-system/sw/bin/sqlite3",
                "-readonly",
                "/persist/prowlarr/prowlarr.db",
                "PRAGMA quick_check;"
            ])? == b"ok\n",
            "database integrity failure"
        );
        return Ok(());
    }
    require!(scope.service == "reference", "unsupported health probe");
    let token = Path::new(if scope.instance == "demo" {
        "/run/native-probe"
    } else {
        "/run/native-probe-second"
    });
    let meta = token.symlink_metadata()?;
    require!(
        meta.is_file() && meta.uid() == 0 && meta.mode() & 0o077 == 0 && meta.len() == 64,
        "expected private test probe"
    );
    let out = tool("incus")
        .args([
            "exec",
            &format!("local:{}", scope.instance),
            "--project",
            PROJECT,
            "-T",
            "--",
            "/run/current-system/sw/bin/reference-check",
            "verify",
            "data",
        ])
        .stdin(File::open(token)?)
        .output()?;
    require!(
        out.status.success() && out.stdout == b"reference-ready\n",
        "offline reference check failed"
    );
    Ok(())
}
