// Local, test-only operator actions. Never send the administrator key to the host.
use super::*;

record!(Receipt {
    installation: String,
    deployment: String,
    host: String,
    item: String,
    provider_grant: String,
    public_key: String,
    repository: String,
    writer: String
});

fn hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

// The first imported reservation predates delivery receipts. Its peer
// digest still commits to the administrator, host, deployment and writer.
record!(Retirement {
    peer: String,
    writer: String,
    manifest: String,
    retired: String
});

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    manifest: String,
    peer: String,
    retired: String,
    #[serde(default)]
    history: Vec<Retirement>,
    #[serde(default)]
    installation: Option<String>,
    #[serde(default)]
    recovery_only: bool,
}

impl Claim {
    fn receipt_name(&self) -> String {
        if self.history.is_empty() {
            "acknowledged".into()
        } else {
            format!("acknowledged-{}", self.peer)
        }
    }
}

pub fn reserve(
    dir: &Path,
    peer: &provision::Peer,
    installation: &str,
    manifest: String,
    source: &str,
    previous: Option<(&str, &str)>,
) -> Result<String> {
    let pin = digest(&encode(peer)?);
    let next = digest(peer.writer.as_bytes());
    let path = dir.join("handoff");
    let mut claim = Claim {
        manifest,
        peer: pin,
        retired: source.into(),
        history: Vec::new(),
        installation: Some(installation.into()),
        recovery_only: false,
    };
    let prior = previous
        .map(|(host, writer)| -> Result<_> {
            check!(
                name(host) && public(writer)? == writer,
                "invalid previous peer"
            );
            let old = provision::Peer {
                host: host.into(),
                deployment: peer.deployment.clone(),
                admin: peer.admin.clone(),
                writer: writer.into(),
            };
            Ok((digest(&encode(&old)?), digest(writer.as_bytes())))
        })
        .transpose()?;
    if path.try_exists()? {
        let mut active: Claim = decode(&read(path)?)?;
        check!(
            hash(&active.peer) && hash(&active.retired) && hash(&active.manifest),
            "invalid imported reservation"
        );
        if active.peer == claim.peer {
            check!(
                !active.recovery_only
                    && active.manifest == claim.manifest
                    && active.retired == source
                    && active
                        .installation
                        .as_deref()
                        .is_none_or(|p| p == installation)
                    && prior.as_ref().is_none_or(|(p, w)| active
                        .history
                        .last()
                        .is_some_and(|h| &h.peer == p && &h.writer == w)),
                "conflicting imported retry"
            );
            return Ok(active.receipt_name());
        }
        let (pin, writer) = prior.ok_or("conflicting imported handoff")?;
        check!(
            pin == active.peer
                && writer != next
                && active.retired != next
                && !active
                    .history
                    .iter()
                    .any(|h| h.writer == next || h.retired == next)
                && ((active.manifest == claim.manifest && active.retired == source)
                    || writer == source),
            "wrong revoked peer, retired writer or unrelated point"
        );
        active.history.push(Retirement {
            peer: active.peer,
            writer,
            manifest: active.manifest,
            retired: active.retired,
        });
        claim.history = active.history;
    } else {
        check!(prior.is_none(), "missing previous reservation");
    }
    // The locked, atomic write both retires the old peer and reserves the
    // new one before private delivery. Historical receipts stay untouched.
    atomic(dir, "handoff", &encode(&claim)?)?;
    Ok(claim.receipt_name())
}

impl Receipt {
    fn load(root: &Path, cfg: &Config, path: &str) -> Result<(Self, Claim)> {
        let r: Self = decode(&read(path)?)?;
        r.validate(cfg)?;
        let dir = root.join(format!("import-{}", r.deployment));
        let claim: Claim = decode(&read(dir.join("handoff"))?)?;
        check!(
            !claim.recovery_only
                && claim
                    .installation
                    .as_ref()
                    .is_none_or(|p| p == &r.installation)
                && decode::<Receipt>(&read(dir.join(claim.receipt_name()))?)? == r,
            "receipt not acknowledged"
        );
        r.check_peer(cfg, &claim)?;
        check!(
            read(dir.join("item"))? == r.item.as_bytes(),
            "escrow item changed"
        );
        Ok((r, claim))
    }
    fn validate(&self, cfg: &Config) -> Result<()> {
        let r = self;
        check!(
            cfg.schema == 2
                && hash(&r.installation)
                && vault::valid(&r.item)
                && name(&r.deployment)
                && name(&r.host)
                && r.provider_grant == "external"
                && r.public_key == public(&r.public_key)?
                && r.public_key != cfg.signer
                && r.writer == digest(r.public_key.as_bytes())
                && hash(&r.repository),
            "invalid replacement receipt"
        );
        Ok(())
    }
    fn check_peer(&self, cfg: &Config, claim: &Claim) -> Result<()> {
        let r = self;
        let peer = provision::Peer {
            host: r.host.clone(),
            deployment: r.deployment.clone(),
            admin: cfg.signer.clone(),
            writer: r.public_key.clone(),
        };
        check!(
            claim.peer == digest(&encode(&peer)?)
                && claim.retired != r.writer
                && hash(&claim.manifest)
                && hash(&claim.retired)
                && claim.history.iter().all(|h| hash(&h.peer)
                    && hash(&h.manifest)
                    && hash(&h.retired)
                    && hash(&h.writer)
                    && h.writer != r.writer
                    && h.retired != r.writer),
            "unreserved replacement peer"
        );
        Ok(())
    }
}

// A signature proves origin. The caller must pin the most recent digest
// separately, since a lost workstation has no trusted local high-water mark.
const CHECKPOINT: &str = "infrastructure-test-handoff-checkpoint-v1";
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    vault: String,
    escrow: String,
    receipt: Receipt,
    claim: Claim,
}

pub fn export(root: &Path, cfg: &Config, path: &str, output: &str) -> Result<()> {
    let (receipt, claim) = Receipt::load(root, cfg, path)?;
    let vault = cfg.vault.clone().ok_or("missing test vault")?;
    let dir = root.join(format!("import-{}", receipt.deployment));
    let (_, r) = escrow::load(&dir, &vault, &receipt.deployment, None)?;
    check!(r.repository == receipt.repository, "changed repository");
    let envelope = Checkpoint {
        vault,
        escrow: digest(&encode(&r)?),
        receipt,
        claim,
    };
    let signed = encode(&agent::sign(
        agent::SELECTOR,
        &cfg.signer,
        CHECKPOINT,
        &envelope,
    )?)?;
    let path = Path::new(output);
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(&signed)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path)?;
    File::open(parent)?.sync_all()?;
    println!("{}", digest(&signed));
    Ok(())
}

pub fn restore(
    root: &Path,
    cfg: &Config,
    path: &str,
    pin: &str,
    proof: &str,
    repo: &str,
    dest: &str,
) -> Result<()> {
    let raw = read(path)?;
    check!(digest(&raw) == pin, "wrong handoff checkpoint");
    let Checkpoint {
        vault,
        escrow,
        receipt,
        mut claim,
    } = verify(&decode(&raw)?, CHECKPOINT, &cfg.signer)?;
    receipt.validate(cfg)?;
    receipt.check_peer(cfg, &claim)?;
    let id = &receipt.deployment;
    let dir = root.join(format!("import-{id}"));
    let policy = Policy::load(root)?;
    check!(
        cfg.vault.as_ref() == Some(&vault)
            && !claim.recovery_only
            && !dir.try_exists()?
            && !root.join("deployments").join(id).try_exists()?
            && !root.join("replacement").try_exists()?
            && fs::read_dir(root.join("hosts"))?.next().is_none()
            && policy.active(id).is_none()
            && !policy.revoked(id),
        "wrong vault or existing owner state"
    );
    let witness: Signed = decode(&read(proof)?)?;
    let doc: Value = verify(&witness, "infrastructure-test-recovery-v1", &cfg.signer)?;
    let point = doc["recovery_point"].as_str().ok_or("missing point")?;
    let manifest = digest(witness.body.as_bytes());
    let writer = &doc["binding"]["writer_sha256"];
    check!(
        (manifest == claim.manifest && *writer == claim.retired)
            || (doc["scope"]["host"] == receipt.host && *writer == receipt.writer),
        "checkpoint does not cover this recovery point"
    );
    agent::prove(&cfg.signer)?;
    let tmp = tempfile::tempdir_in(root)?;
    atomic(tmp.path(), "creating", escrow.as_bytes())?;
    atomic(tmp.path(), "item", receipt.item.as_bytes())?;
    let (_, r) = escrow::load(tmp.path(), &vault, id, None)?;
    check!(
        r.repository == receipt.repository,
        "wrong checkpoint repository"
    );
    borg::stage(&r, Path::new(repo), point, &manifest, Path::new(dest))?;

    // Never reinstall an acknowledgement or permit re-delivery to the old
    // destination. A fresh writer requires explicit verified supersession.
    claim.recovery_only = true;
    atomic(tmp.path(), "handoff", &encode(&claim)?)?;
    fs::rename(tmp.path(), dir)?;
    File::open(root)?.sync_all()?;
    println!(
        "{}",
        json!({"deployment":id,"previous_host":receipt.host,
        "previous_public_key":receipt.public_key,"capture_writer":writer})
    );
    Ok(())
}

pub fn run(root: &Path, cfg: &Config, args: &[&str]) -> Result<()> {
    let [action, _, receipt, rest @ ..] = args else {
        return Err("missing receipt".into());
    };
    let (r, claim) = Receipt::load(root, cfg, receipt)?;
    match (*action, rest) {
        ("writer-policy", [mode @ ("grant" | "revoke"), prefix, baseline, current]) => {
            let original = read(baseline)?;
            let installed = read(current)?;
            let output = policy(
                &original,
                &installed,
                &r.public_key,
                &r.deployment,
                prefix,
                *mode == "grant",
            )?;
            std::io::stdout().write_all(&output)?;
        }
        ("writer-access", [mode @ ("grant" | "revoke"), prefix, baseline, host, "--apply"]) => {
            let original = read(baseline)?;
            storage_box::change(cfg, host, &original, &r.public_key, |current| {
                policy(
                    &original,
                    current,
                    &r.public_key,
                    &r.deployment,
                    prefix,
                    *mode == "grant",
                )
            })?;
        }
        ("backup-permit", [adopt, prefix]) => {
            let doc: Signed = decode(&read(adopt)?)?;
            let a: Value = verify(&doc, "infrastructure-test-reference-adopt-v1", &cfg.signer)?;
            check!(
                a["deployment"] == r.deployment
                    && a["host"] == r.host
                    && a["writer"] == r.writer
                    && a["manifest"] == claim.manifest
                    && a["repository"] == r.repository
                    && prefix
                        .strip_prefix("lab-")
                        .is_some_and(|v| v.len() == 32 && v.bytes().all(|b| b.is_ascii_hexdigit())),
                "adoption or namespace mismatch"
            );
            let (pk, host) = storage_box::registered(cfg)?;
            check!(pk != r.public_key, "administrator cannot be writer");
            let permit = json!({"host":r.host,"deployment":r.deployment,"repository":r.repository,"uuid":a["uuid"],
                "image":a["image"],"server_key":storage_box::SERVER_KEY,"account":host.split('.').next().unwrap(),"prefix":prefix});
            let signed = agent::sign(
                agent::SELECTOR,
                &cfg.signer,
                "infrastructure-test-reference-backup-v1",
                &permit,
            )?;
            println!("{}", serde_json::to_string(&signed)?);
        }
        ("stream-recovery", [proof, dir, probe]) => {
            let signed: Signed = decode(&read(proof)?)?;
            let m: Value = verify(&signed, "infrastructure-test-recovery-v1", &cfg.signer)?;
            check!(
                hash(probe)
                    && claim.manifest == digest(signed.body.as_bytes())
                    && claim.retired == m["binding"]["writer_sha256"]
                    && m["scope"]["deployment"] == r.deployment
                    && m["scope"]["repository_id"] == r.repository
                    && read(Path::new(dir).join("recovery.json"))? == signed.body.as_bytes(),
                "unexpected recovery source"
            );
            let grant = remote::authorize(
                cfg,
                &r.host,
                &r.installation,
                &r.repository,
                &r.writer,
                &claim.manifest,
                probe,
            )?;
            remote::send(grant, signed, Path::new(dir))?;
        }
        ("authorize-adoption", [proof, uuid, guid, probe]) => {
            let signed: Signed = decode(&read(proof)?)?;
            let m: Value = verify(&signed, "infrastructure-test-recovery-v1", &cfg.signer)?;
            let manifest = digest(signed.body.as_bytes());
            let guid = guid.parse::<u64>()?;
            check!(
                claim.manifest == manifest
                    && claim.retired == m["binding"]["writer_sha256"]
                    && m["scope"]["deployment"] == r.deployment
                    && m["scope"]["repository_id"] == r.repository
                    && m["scope"]["host"] != r.host
                    && m["scope"]["uuid"] != *uuid
                    && m["release"]["image"].as_str().is_some_and(hash)
                    && hash(&r.installation)
                    && hash(probe)
                    && guid > 0
                    && uuid.len() == 36
                    && uuid
                        .bytes()
                        .enumerate()
                        .all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) {
                            b == b'-'
                        } else {
                            b.is_ascii_hexdigit()
                        }),
                "wrong recovery point or replacement identity"
            );
            let grant = json!({"deployment":r.deployment,"host":r.host,"repository":r.repository,
                "writer":r.writer,"installation":r.installation,"uuid":uuid,"persist_guid":guid,
                "manifest":manifest,"image":m["release"]["image"],"probe":probe});
            let proof = agent::sign(
                agent::SELECTOR,
                &cfg.signer,
                "infrastructure-test-reference-adopt-v1",
                &grant,
            )?;
            println!("{}", serde_json::to_string(&proof)?);
        }
        _ => return Err("expected writer-policy or authorize-adoption arguments".into()),
    }
    Ok(())
}

fn policy(
    original: &[u8],
    current: &[u8],
    key: &str,
    id: &str,
    prefix: &str,
    grant: bool,
) -> Result<Vec<u8>> {
    let token = key.split_whitespace().nth(1).ok_or("invalid writer")?;
    let path = format!("/home/{prefix}/deployments/{id}/repository");
    let baseline = std::str::from_utf8(original)?;
    check!(
        prefix
            .strip_prefix("lab-")
            .is_some_and(|v| v.len() == 32 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            && baseline.ends_with('\n')
            && !baseline.contains(token)
            && !baseline.contains(prefix)
            && !baseline.contains("--restrict-to-repository")
            && !baseline.contains('\0')
            && key.len() == 80
            && key != storage_box::SERVER_KEY,
        "unexpected test baseline or namespace"
    );
    let active=format!("{baseline}restrict,command=\"borg-1.4 serve --append-only --restrict-to-repository {path}\" {key}\n");
    let (before, after) = if grant {
        (original, active.as_bytes())
    } else {
        (active.as_bytes(), original)
    };
    check!(
        current == before || current == after,
        "provider policy drift"
    );
    Ok(after.to_vec())
}
