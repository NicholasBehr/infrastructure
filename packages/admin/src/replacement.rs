// Replace one lost installation. Repository encryption and archival escrow
// remain unchanged. All new writer secrets exist only inside the age grants.
use super::*;
const NS: &str = "infrastructure-test-replacement-v1";
record!(Change {
    prior: Receipt,
    public: String
});
record!(Pending { inventory:String, base:String, old_recipient:String, next:String, keys:BTreeMap<String,Change> });

fn tombstone(to: &str) -> String {
    format!("retired-{}", digest(to.as_bytes()))
}
pub fn retired(root: &Path, to: &str) -> Result<bool> {
    root.join(tombstone(to)).try_exists().map_err(Into::into)
}

pub fn run_host(
    root: &Path,
    plans: &str,
    cfg: &Config,
    host: &str,
    to: &str,
    key: &str,
    ids: &[&str],
) -> Result<()> {
    let pending = root.join("replacement");
    let selected: BTreeSet<_> = ids.iter().copied().collect();
    check!(
        name(host)
            && !selected.is_empty()
            && selected.len() == ids.len()
            && to.starts_with("age1")
            && to
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && !retired(root, to)?
            && to != cfg.recipient,
        "invalid replacement identities"
    );
    let inventory = digest(&read(plans)?);
    let hosts = root.join("hosts");
    let filename = format!("{host}.json");
    let path = hosts.join(&filename);
    let current = read(&path)?;
    let deployments = root.join("deployments");
    if !pending.try_exists()? {
        let inv = Inventory::load(root, plans, cfg)?;
        let prior = inv.paired.get(host).ok_or("unknown installation")?;
        let plan = &inv.plans[host].provisioning;
        check!(
            &prior.plan == plan
                && prior.runtime == inv.plans[host].runtime
                && !inv.paired.values().any(|a| a.recipient == to)
                && recipient(&cfg.identity)? == cfg.recipient,
            "unexpected installation or recipient"
        );
        // Delegate native recipient validation to age, including hybrid recipients.
        run(Command::new(env!("AGE")).args(["-a", "-r", to]), b"test")?;
        let mut keys = BTreeMap::new();
        let mut grants = json!({});
        for (id, record) in &prior.records {
            let dir = deployments.join(id);
            if record.is_none() {
                check!(!dir.try_exists()?, "pending deployment");
                grants[id] = Value::Null;
                continue;
            }
            check!(
                selected.contains(id.as_str()) && inv.policy.revoked(id),
                "explicitly revoke and select every provisioned writer"
            );
            storage::drained(root, id)?;
            let receipt: Receipt = decode(&read(dir.join("receipt"))?)?;
            let escrow: Recovery =
                decode(decrypt(&cfg.identity, &dir.join("recovery.age"))?.as_bytes())?;
            check!(
                escrow.host == host
                    && escrow.deployment == *id
                    && escrow.assignment == plan.guests[id]
                    && escrow.locator == format!("deployments/{id}/repository")
                    && vault::ensure(&dir, cfg, &escrow)? == receipt.item,
                "replacement escrow mismatch"
            );
            borg::recover(&escrow, &dir.join("repository"))?;
            let (public, private) = borg::writer_key(id)?;
            grants[id] = grant(&escrow, &private, &receipt.item);
            keys.insert(
                id.clone(),
                Change {
                    prior: receipt,
                    public,
                },
            );
        }
        check!(keys.len() == ids.len(), "unexpected deployment selection");
        let revision = prior.revision.checked_add(1).ok_or("revision overflow")?;
        let next = approve(&inv.plans[host], to, revision, key, grants, None)?;
        let a = approval(next.as_bytes(), cfg)?;
        check!(
            a.plan == *plan && a.recipient == to && a.revision == revision,
            "wrong replacement approval"
        );
        let body = serde_json::to_string(&Pending {
            inventory: inventory.clone(),
            base: digest(&current),
            old_recipient: prior.recipient.clone(),
            next,
            keys,
        })?;
        let signature = run(
            Command::new(SSH_KEYGEN).args(["-Y", "sign", "-n", NS, "-f", key, "-"]),
            body.as_bytes(),
        )?;
        atomic(root, "replacement", &encode(&Signed { body, signature })?)?;
    }
    let job: Pending = verify(&decode(&read(&pending)?)?, NS, &cfg.signer)?;
    let a = approval(job.next.as_bytes(), cfg)?;
    check!(
        a.plan.id == host
            && a.recipient == to
            && inventory == job.inventory
            && selected
                .iter()
                .copied()
                .eq(job.keys.keys().map(String::as_str))
            && (digest(&current) == job.base || current == job.next.as_bytes()),
        "conflicting replacement"
    );
    let mut policy = Policy::load(root)?;
    let mut updates = Vec::new();
    for (id, change) in &job.keys {
        let dir = deployments.join(id);
        let receipt: Receipt = decode(&read(dir.join("receipt"))?)?;
        let next = Receipt {
            item: change.prior.item.clone(),
            escrow: change.prior.escrow.clone(),
            ciphertext: digest(
                a.records[id]
                    .as_ref()
                    .ok_or("missing replacement grant")?
                    .as_bytes(),
            ),
            writer: digest(change.public.as_bytes()),
        };
        check!(
            (receipt == change.prior || receipt == next)
                && digest(&read(dir.join("recovery.age"))?) == next.escrow,
            "replacement receipt drift"
        );
        if policy.revoked(id) {
            storage::drained(root, id)?;
        }
        policy.replace(id, &change.prior.writer, &change.public)?;
        updates.push((dir, encode(&next)?));
    }
    policy.validate_paths(root)?;
    atomic(root, &tombstone(&job.old_recipient), job.base.as_bytes())?;
    for (dir, receipt) in updates {
        atomic(&dir, "receipt", &receipt)?;
    }
    atomic(&hosts, &filename, job.next.as_bytes())?;
    policy.save(root)?;
    fs::remove_file(pending)?;
    File::open(root)?.sync_all()?;
    println!("replaced {host} at revision {}", a.revision);
    Ok(())
}
