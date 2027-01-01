use super::*;
use provision::{
    direct::{self, ACK, DELIVERY},
    Delivery, Peer,
};
pub fn init(dir: &Path, host: &str, id: &str, admin: &str) -> Result<()> {
    let peer = direct::prepare(dir, host, id, &fs::read_to_string(admin)?)?;
    println!("{}", digest(&encode(&peer)?));
    Ok(())
}
pub fn accept(dir: &Path) -> Result<()> {
    let p: Peer = decode(&read(dir.join("peer"))?)?;
    let signed = decode(&bytes(std::io::stdin())?)?;
    let ack = direct::accept(dir, &signed, &p.admin, &p.host, &p.deployment)?;
    println!("{}", serde_json::to_string(&ack)?);
    Ok(())
}
fn inventory(plans: &str) -> Result<BTreeMap<String, Entry>> {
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
    Ok(entries)
}

// Report provider access only. The signed fleet owns enrollment and placement.
pub fn list(root: &Path, cfg: &Config, plans: &str) -> Result<()> {
    let policy = Policy::load(root)?;
    policy.validate_paths(root)?;
    check!(
        fs::read_dir(root.join("hosts"))?.next().is_none(),
        "legacy provider"
    );
    let mut rows = Vec::new();
    for (host, entry) in inventory(plans)? {
        for (id, assignment) in entry.provisioning.guests {
            let path = root.join("deployments").join(&id);
            let state = if policy.revoked(&id) {
                "revoked"
            } else if let Some(writer) = policy.active(&id) {
                let peer = Peer {
                    host: host.clone(),
                    deployment: id.clone(),
                    admin: cfg.signer.clone(),
                    writer: writer.into(),
                };
                check!(
                    read(path.join("pin"))? == digest(&encode(&peer)?).as_bytes(),
                    "provider pairing mismatch"
                );
                "authorized"
            } else if path.try_exists()? {
                "incomplete"
            } else {
                "unprovisioned"
            };
            rows.push(
                json!({"host":host,"deployment":id,"service":assignment.service,"writer":state}),
            );
        }
    }
    println!("{}", serde_json::to_string(&rows)?);
    Ok(())
}

#[derive(Clone, Copy)]
pub enum Via<'a> {
    Local(&'a Path),
    Pipe(&'a Path),
    Ssh,
}

fn exchange(hostname: &str, request: direct::Request) -> Result<Vec<u8>> {
    check!(name(hostname), "invalid SSH hostname");
    let input = encode(&request)?;
    let mut child = Command::new(env!("SSH"))
        .args([
            "-T",
            "-F",
            "/dev/null",
            "-oBatchMode=yes",
            "-oStrictHostKeyChecking=yes",
            "-oConnectTimeout=15",
            "-oServerAliveInterval=10",
            "-oServerAliveCountMax=3",
            "-oForwardAgent=no",
            "-oIdentityAgent=none",
            "-oClearAllForwardings=yes",
            &format!("admin@{hostname}"),
            "/run/current-system/sw/bin/provision",
            "request",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut pipe = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let result = std::thread::scope(|s| {
        let writer = s.spawn(move || pipe.write_all(&input));
        let reply = bytes(output);
        if reply.is_err() {
            let _ = child.kill();
        }
        let status = child.wait()?;
        writer.join().unwrap()?;
        check!(status.success(), "SSH provisioning failed");
        reply
    });
    result.map_err(|_| "SSH provisioning failed; verify host trust and console pairing".into())
}

fn remote_peer(
    pk: &str,
    hostname: &str,
    host: &str,
    id: &str,
    key: &str,
    installation: &str,
) -> Result<Peer> {
    check!(
        installation.len() == 64 && installation.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid installation pin"
    );
    let intent = direct::Prepare {
        host: host.into(),
        deployment: id.into(),
        installation: installation.into(),
        nonce: random()?,
    };
    let request = direct::Request::Prepare(agent::sign(key, pk, direct::PREPARE, &intent)?);
    let proof: direct::Attestation = decode(&exchange(hostname, request)?)?;
    check!(
        digest(proof.reader.as_bytes()) == installation,
        "wrong host key"
    );
    let response: direct::Response = verify(&proof.signed, direct::RESPONSE, &proof.reader)?;
    check!(response.nonce == intent.nonce, "stale response");
    Ok(response.peer)
}

pub fn send(
    root: &Path,
    cfg: &Config,
    plans: &str,
    key: &str,
    host: &str,
    id: &str,
    via: Via,
    pin: &str,
    replace: Option<&str>,
) -> Result<()> {
    check!(
        cfg.vault.is_some()
            && name(id)
            && name(host)
            && (key == agent::SELECTOR || signer(key)? == cfg.signer)
            && recipient(&cfg.identity)? == cfg.recipient,
        "pinned test vault and signer required"
    );
    if key == agent::SELECTOR && !matches!(via, Via::Ssh) {
        agent::prove(&cfg.signer)?;
    }
    let mut policy = Policy::load(root)?;
    check!(
        (replace.is_some() || !policy.revoked(id))
            && !root.join("replacement").try_exists()?
            && fs::read_dir(root.join("hosts"))?.next().is_none(),
        "revoked or mixed delivery"
    );
    let entries = inventory(plans)?;
    let assignment = entries
        .get(host)
        .and_then(|v| v.provisioning.guests.get(id))
        .ok_or("unassigned")?;
    let hostname = &entries[host].provisioning.hostname;
    let peer: Peer = match via {
        Via::Local(dir) | Via::Pipe(dir) => {
            let raw = read(dir.join(id).join("peer"))?;
            check!(digest(&raw) == pin, "peer not pinned");
            decode(&raw)?
        }
        Via::Ssh => remote_peer(&cfg.signer, hostname, host, id, key, pin)?,
    };
    let pin = digest(&encode(&peer)?);
    check!(
        peer.admin == cfg.signer && peer.host == host && peer.deployment == id,
        "peer not pinned"
    );
    let parent = root.join("deployments");
    let path = parent.join(id);
    if let Some(old) = replace {
        let next = digest(peer.writer.as_bytes());
        check!(
            old.len() == 64
                && old.bytes().all(|b| b.is_ascii_hexdigit())
                && path.join("pin").is_file()
                && next != old,
            "invalid replacement"
        );
        let prior = path.join(format!("retired-{old}"));
        check!(
            !path.join(format!("retired-{next}")).try_exists()?,
            "retired writer"
        );
        if policy.revoked(id) {
            policy.verify(id, old)?;
            storage::drained(root, id)?;
            if prior.try_exists()? {
                check!(read(prior)? == pin.as_bytes(), "conflicting replacement");
            }
        } else {
            // Lost final response. Only the exact acknowledged replacement can resume.
            policy.verify(id, &next)?;
            check!(
                read(prior)? == pin.as_bytes() && read(path.join("pin"))? == pin.as_bytes(),
                "unexpected active writer"
            );
        }
    } else if !path.try_exists()? {
        let tmp = tempfile::tempdir_in(root)?;
        borg::create(tmp.path(), host, id, assignment, cfg, Some(&peer.writer))?;
        atomic(tmp.path(), "pin", pin.as_bytes())?;
        fs::rename(tmp.path(), &path)?;
        File::open(parent)?.sync_all()?;
    }
    check!(
        replace.is_some() || read(path.join("pin"))? == pin.as_bytes(),
        "deployment already paired"
    );
    let r: Recovery = decode(decrypt(&cfg.identity, &path.join("recovery.age"))?.as_bytes())?;
    check!(
        r.host == host
            && r.deployment == id
            && &r.assignment == assignment
            && (replace.is_some() || r.writer_public == peer.writer),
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
    let signed = agent::sign(key, &cfg.signer, DELIVERY, &d)?;
    let reply = match via {
        Via::Ssh => exchange(
            hostname,
            direct::Request::Deliver {
                deployment: id.into(),
                signed,
            },
        )?,
        Via::Pipe(_) => {
            use std::io::IsTerminal;
            check!(
                !std::io::stdout().is_terminal() && !std::io::stdin().is_terminal(),
                "private session pipes required"
            );
            let mut out = std::io::stdout().lock();
            out.write_all(&encode(&signed)?)?;
            out.write_all(b"\n")?;
            out.flush()?;
            bytes(std::io::stdin())?
        }
        Via::Local(dir) => run(
            Command::new(env::current_exe()?)
                .arg("direct-accept")
                .arg(dir.join(id)),
            &encode(&signed)?,
        )?
        .into_bytes(),
    };
    let ack: String = verify(&decode(&reply)?, ACK, &d.peer.writer)?;
    check!(ack == digest(&encode(&d)?), "delivery mismatch");
    if let Some(old) = replace {
        policy.replace(id, old, &d.peer.writer)?;
        policy.validate_paths(root)?;
        atomic(&path, &format!("retired-{old}"), pin.as_bytes())?;
        atomic(&path, "pin", pin.as_bytes())?;
        policy.save(root)?;
    } else {
        Policy::enable(root, &r)?;
    }
    println!(
        "{}",
        json!({"host":host,"deployment":id,"repository":r.repository,"writer":digest(d.peer.writer.as_bytes()),"item":item})
    );
    Ok(())
}
