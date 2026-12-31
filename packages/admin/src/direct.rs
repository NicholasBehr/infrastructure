// Local test transport. Only the receiver opens the private writer file.
// The private pipe models a confidential, authenticated administrative session.
use super::*;
const DELIVERY: &str = "infrastructure-test-direct-v1";
const ACK: &str = "infrastructure-test-direct-ack-v1";
record!(Peer {
    host: String,
    deployment: String,
    admin: String,
    writer: String
});
record!(Delivery {
    peer: Peer,
    repository: String,
    locator: String,
    passphrase: String,
    assignment: Assignment
});
fn proof(key: &Path, domain: &str, data: &impl Serialize) -> Result<Signed> {
    let body = serde_json::to_string(data)?;
    let signature = run(
        Command::new(SSH_KEYGEN)
            .args(["-Y", "sign", "-n", domain, "-f"])
            .arg(key)
            .arg("-"),
        body.as_bytes(),
    )?;
    Ok(Signed { body, signature })
}
fn locked(dir: &Path) -> Result<File> {
    let meta = dir.symlink_metadata()?;
    check!(
        meta.is_dir() && meta.permissions().mode() & 0o077 == 0,
        "private peer required"
    );
    let lock = File::open(dir)?;
    lock.try_lock()?;
    Ok(lock)
}
pub fn init(dir: &Path, host: &str, id: &str, admin: &str) -> Result<()> {
    check!(name(host) && name(id) && host != id, "invalid placement");
    let admin = public(&fs::read_to_string(admin)?)?;
    let _lock = locked(dir)?;
    let path = dir.join(id);
    if !path.try_exists()? {
        let tmp = tempfile::tempdir_in(dir)?;
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o700))?;
        let (writer, secret) = borg::writer_key(id)?;
        atomic(tmp.path(), "writer", secret.as_bytes())?;
        atomic(
            tmp.path(),
            "peer",
            &encode(&Peer {
                host: host.into(),
                deployment: id.into(),
                admin: admin.clone(),
                writer,
            })?,
        )?;
        fs::rename(tmp.path(), &path)?;
        File::open(dir)?.sync_all()?;
    }
    let raw = read(path.join("peer"))?;
    let p: Peer = decode(&raw)?;
    check!(
        p.host == host
            && p.deployment == id
            && p.admin == admin
            && signer(path.join("writer").to_str().ok_or("writer path")?)? == p.writer,
        "peer mismatch"
    );
    println!("{}", digest(&raw));
    Ok(())
}
pub fn accept(dir: &Path) -> Result<()> {
    let _lock = locked(dir)?;
    let peer: Peer = decode(&read(dir.join("peer"))?)?;
    let signed: Signed = decode(&bytes(std::io::stdin())?)?;
    let d: Delivery = verify(&signed, DELIVERY, &peer.admin)?;
    let key = dir.join("writer");
    check!(
        d.peer == peer && signer(key.to_str().ok_or("key path")?)? == peer.writer,
        "wrong peer"
    );
    let payload = encode(&d)?;
    let file = dir.join("binding");
    if !file.try_exists()? {
        atomic(dir, "binding", &payload)?;
    }
    check!(read(file)? == payload, "conflicting direct delivery");
    println!(
        "{}",
        serde_json::to_string(&proof(&key, ACK, &digest(&payload))?)?
    );
    Ok(())
}
pub fn send(
    root: &Path,
    cfg: &Config,
    plans: &str,
    key: &str,
    host: &str,
    id: &str,
    dir: &Path,
    pin: &str,
) -> Result<()> {
    check!(
        cfg.vault.is_some()
            && name(id)
            && name(host)
            && signer(key)? == cfg.signer
            && recipient(&cfg.identity)? == cfg.recipient,
        "pinned test vault and signer required"
    );
    check!(
        !Policy::load(root)?.revoked(id)
            && !root.join("replacement").try_exists()?
            && fs::read_dir(root.join("hosts"))?.next().is_none(),
        "revoked or mixed delivery"
    );
    let entries: BTreeMap<String, Entry> = decode(&read(plans)?)?;
    let mut owners = BTreeSet::new();
    for (k, v) in &entries {
        let (p, _) = provision::input_plan(&encode(v)?)?;
        check!(
            &p.id == k
                && p.guests
                    .keys()
                    .all(|g| !entries.contains_key(g) && owners.insert(g.clone())),
            "ambiguous owner"
        );
    }
    let assignment = entries
        .get(host)
        .and_then(|v| v.provisioning.guests.get(id))
        .ok_or("unassigned")?;
    let target = dir.join(id);
    let raw = read(target.join("peer"))?;
    let peer: Peer = decode(&raw)?;
    check!(
        digest(&raw) == pin
            && peer.admin == cfg.signer
            && peer.host == host
            && peer.deployment == id,
        "peer not pinned"
    );
    let parent = root.join("deployments");
    let path = parent.join(id);
    if !path.try_exists()? {
        let tmp = tempfile::tempdir_in(root)?;
        borg::create(tmp.path(), host, id, assignment, cfg, Some(&peer.writer))?;
        atomic(tmp.path(), "pin", pin.as_bytes())?;
        fs::rename(tmp.path(), &path)?;
        File::open(parent)?.sync_all()?;
    }
    check!(
        read(path.join("pin"))? == pin.as_bytes(),
        "deployment already paired"
    );
    let r: Recovery = decode(decrypt(&cfg.identity, &path.join("recovery.age"))?.as_bytes())?;
    check!(
        r.host == host
            && r.deployment == id
            && &r.assignment == assignment
            && r.writer_public == peer.writer,
        "escrow binding changed"
    );
    let item = vault::ensure(&path, cfg, &r)?;
    borg::recover(&r, &path.join("repository"))?;
    let d = Delivery {
        peer,
        repository: r.repository.clone(),
        locator: r.locator.clone(),
        passphrase: r.passphrase.clone(),
        assignment: decode(&encode(assignment)?)?,
    };
    let signed = proof(Path::new(key), DELIVERY, &d)?;
    let reply = run(
        Command::new(env::current_exe()?)
            .arg("direct-accept")
            .arg(&target),
        &encode(&signed)?,
    )?;
    let ack: String = verify(&decode(reply.as_bytes())?, ACK, &r.writer_public)?;
    check!(ack == digest(&encode(&d)?), "delivery mismatch");
    Policy::enable(root, &r)?;
    println!(
        "{}",
        json!({"host":host,"deployment":id,"repository":r.repository,"writer":digest(r.writer_public.as_bytes()),"item":item})
    );
    Ok(())
}
