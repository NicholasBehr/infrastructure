// Simulated Incus only. Neither native tests nor production expose this command.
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

pub(super) fn run(scope: &Scope, pending: &Path) -> Result<()> {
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
            && scope.service == "reference",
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
    let point: String = serde_json::from_slice(&read(&journals().join(format!("{id}.latest")))?)?;
    let (release, state) = scope.live()?;
    require!(state == State::Isolated, "expected isolated guest");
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
