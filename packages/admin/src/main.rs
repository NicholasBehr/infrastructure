use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

macro_rules! check {
    ($condition:expr,$message:literal) => {
        if !($condition) {
            return Err($message.into());
        }
    };
}
macro_rules! record {($name:ident {$($k:ident:$v:ty),* $(,)?})=>{
#[derive(Deserialize,Serialize,PartialEq)]
#[serde(deny_unknown_fields)]
struct $name {$($k:$v),*}
}}
use provision::{
    atomic, bytes, decode, digest, encode, invoke, name, public, read, run, verify, Assignment,
    Plan, Signed, LIMIT, SSH_KEYGEN,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
};
mod agent;
mod borg;
mod direct;
mod escrow;
mod handoff;
mod receive;
mod remote;
#[cfg(feature = "legacy-fixture")]
mod replacement;
mod storage;
mod storage_box;
mod vault;
#[cfg(feature = "legacy-fixture")]
use provision::{now, Approval, APPROVE};
use storage::Policy;
#[derive(Deserialize, Serialize)]
struct Entry {
    runtime: Option<Value>,
    provisioning: Plan,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Config {
    schema: u32,
    signer: String,
    vault: Option<String>,
    #[cfg(feature = "legacy-fixture")]
    #[serde(default, skip_serializing_if = "String::is_empty")]
    recipient: String,
    #[cfg(feature = "legacy-fixture")]
    #[serde(default, skip_serializing_if = "empty_path")]
    identity: std::path::PathBuf,
}
#[cfg(feature = "legacy-fixture")]
fn empty_path(path: &Path) -> bool {
    path.as_os_str().is_empty()
}
record!(Recovery {
    schema: u32,
    project: String,
    operation: String,
    host: String,
    deployment: String,
    assignment: Assignment,
    repository: String,
    locator: String,
    encryption: String,
    passphrase: String,
    key_export: String,
    writer_public: String,
    probe: String
});
#[cfg(feature = "legacy-fixture")]
record!(Receipt {
    escrow: String,
    item: String,
    ciphertext: String,
    writer: String
});
fn random() -> Result<String> {
    let mut b = [0; 32];
    File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(digest(&b))
}
#[cfg(feature = "legacy-fixture")]
fn recipient(path: &Path) -> Result<String> {
    Ok(
        run(Command::new(env!("AGE_KEYGEN")).arg("-y").arg(path), b"")?
            .trim()
            .into(),
    )
}
fn decrypt(identity: &Path, file: &Path) -> Result<String> {
    run(
        Command::new(env!("AGE")).arg("-d").arg("-i").arg(identity),
        &read(file)?,
    )
}
#[cfg(feature = "legacy-fixture")]
fn encrypt(dir: &Path, file: &str, to: &str, data: &[u8]) -> Result<()> {
    atomic(
        dir,
        file,
        run(Command::new(env!("AGE")).args(["-a", "-r", to]), data)?.as_bytes(),
    )
}
#[cfg(feature = "legacy-fixture")]
fn approve(
    plan: &Entry,
    to: &str,
    revision: u64,
    signer: &str,
    grants: Value,
    prior: Option<&Path>,
) -> Result<String> {
    let signed = provision::approve(
        &encode(plan)?,
        &encode(&grants)?,
        to,
        revision,
        signer,
        prior,
    )?;
    Ok(String::from_utf8(encode(&signed)?)?)
}
#[cfg(feature = "legacy-fixture")]
fn approval(data: &[u8], cfg: &Config) -> Result<Approval> {
    let a: Approval = verify(&decode(data)?, APPROVE, &cfg.signer)?;
    check!(a.until > now()?, "approval expired");
    Ok(a)
}
fn signer(key: &str) -> Result<String> {
    public(&run(Command::new(SSH_KEYGEN).args(["-y", "-f", key]), b"")?)
}
fn init(root: &Path, legacy: Option<&str>, key: &str, options: &[&str]) -> Result<()> {
    check!(!root.try_exists()?, "admin state already exists");
    let vault = match options {
        [] => None,
        ["--test-vault", id] if vault::valid(id) => Some(id.to_string()),
        ["--existing-test-vault", id] if key == agent::SELECTOR && vault::valid(id) => {
            Some(id.to_string())
        }
        _ => return Err("expected --test-vault and immutable vault ID".into()),
    };
    check!(legacy.is_some() || vault.is_some(), "vault required");
    #[cfg(feature = "legacy-fixture")]
    let identity = legacy
        .map(fs::canonicalize)
        .transpose()?
        .unwrap_or_default();
    let cfg = Config {
        schema: if legacy.is_some() { 1 } else { 2 },
        #[cfg(feature = "legacy-fixture")]
        recipient: if legacy.is_some() {
            recipient(&identity)?
        } else {
            String::new()
        },
        #[cfg(feature = "legacy-fixture")]
        identity,
        signer: if key == agent::SELECTOR {
            agent::init(
                vault.as_deref().ok_or("test vault required")?,
                matches!(options, ["--existing-test-vault", _]),
            )?
        } else {
            signer(key)?
        },
        vault,
    };
    fs::DirBuilder::new().mode(0o700).create(root)?;
    fs::create_dir(root.join("hosts"))?;
    fs::create_dir(root.join("deployments"))?;
    Policy::default().save(root)?;
    atomic(root, "config", &encode(&cfg)?)
}
#[cfg(feature = "legacy-fixture")]
struct Inventory {
    plans: BTreeMap<String, Entry>,
    owners: BTreeMap<String, String>,
    paired: BTreeMap<String, Approval>,
    policy: Policy,
}
#[cfg(feature = "legacy-fixture")]
impl Inventory {
    fn load(root: &Path, file: &str, cfg: &Config) -> Result<Self> {
        let policy = Policy::load(root)?;
        policy.validate_paths(root)?;
        let plans: BTreeMap<String, Entry> = decode(&read(file)?)?;
        let mut owners = BTreeMap::new();
        for (host, entry) in &plans {
            let p = &entry.provisioning;
            check!(host == &p.id, "host mismatch");
            provision::input_plan(&encode(entry)?)?;
            for id in p.guests.keys() {
                check!(
                    !plans.contains_key(id) && owners.insert(id.clone(), host.clone()).is_none(),
                    "duplicate deployment"
                );
            }
        }
        let mut paired = BTreeMap::new();
        let mut recipients = BTreeSet::new();
        for f in fs::read_dir(root.join("hosts"))? {
            let f = f?;
            let a = approval(&read(f.path())?, cfg)?;
            let id = &a.plan.id;
            check!(
                f.file_name() == format!("{id}.json").as_str()
                    && plans.get(id).is_some_and(|e| {
                        let p = &e.provisioning;
                        p.hostname == a.plan.hostname
                            && p.system == a.plan.system
                            && a.plan
                                .guests
                                .iter()
                                .all(|(id, g)| p.guests.get(id) == Some(g))
                            && a.plan.guests.keys().eq(a.records.keys())
                    })
                    && recipients.insert(a.recipient.clone()),
                "paired inventory drift"
            );
            paired.insert(id.clone(), a);
        }
        for f in fs::read_dir(root.join("deployments"))? {
            let f = f?;
            let id = f.file_name().into_string().map_err(|_| "bad ID")?;
            let host = owners.get(&id).ok_or("orphaned deployment")?;
            let a = paired.get(host).ok_or("missing pairing")?;
            let d = f.path();
            if d.join("receipt").exists() {
                let receipt: Receipt = decode(&read(d.join("receipt"))?)?;
                policy.verify(&id, &receipt.writer)?;
                check!(
                    receipt.escrow == digest(&read(d.join("recovery.age"))?)
                        && a.records
                            .get(&id)
                            .and_then(Option::as_ref)
                            .is_some_and(|c| digest(c.as_bytes()) == receipt.ciphertext),
                    "receipt mismatch"
                );
            } else {
                let current = digest(&read(root.join(format!("hosts/{host}.json")))?);
                check!(
                    read(d.join("base"))? == current.as_bytes()
                        || current == digest(&read(d.join("next"))?),
                    "pending operation conflicts with approval"
                );
            }
        }
        for (host, e) in &plans {
            let a = paired.get(host);
            println!(
                "{host} {} {}",
                e.provisioning.hostname,
                if a.is_some() { "paired" } else { "unpaired" }
            );
            for (id, g) in &e.provisioning.guests {
                let d = root.join("deployments").join(id);
                let state = if let Some(a) = a {
                    if policy.revoked(id) {
                        "revoked"
                    } else if d.join("receipt").exists() {
                        "provisioned"
                    } else if d.exists() {
                        "resume"
                    } else {
                        check!(
                            a.records.get(id).is_none_or(Option::is_none),
                            "missing deployment ledger"
                        );
                        "available"
                    }
                } else {
                    "blocked"
                };
                println!("  {id} {} {} {state}", g.service, g.protected.join(","));
            }
        }
        Ok(Self {
            plans,
            owners,
            paired,
            policy,
        })
    }
    // Extend only the reviewed revision. Never mint new deployment material
    // or silently grant a longer lifetime to a changed inventory.
    fn revise(
        &mut self,
        root: &Path,
        cfg: &Config,
        host: &str,
        revision: u64,
        key: &str,
        update_runtime: bool,
    ) -> Result<()> {
        let a = self.paired.get_mut(host).ok_or("unpaired installation")?;
        check!(
            a.revision == revision && a.plan == self.plans[host].provisioning,
            "stale revision or changed inventory"
        );
        for (id, record) in &a.records {
            let dir = root.join("deployments").join(id);
            check!(
                !self.policy.revoked(id)
                    && if record.is_some() {
                        dir.join("receipt").is_file()
                    } else {
                        !dir.try_exists()?
                    },
                "revoked or incomplete deployment"
            );
        }
        let time = now()?;
        check!(time < a.until, "approval expired");
        let runtime = &self.plans[host].runtime;
        if update_runtime {
            check!(
                runtime.is_some() && runtime != &a.runtime,
                "missing or unchanged runtime"
            );
            a.runtime = runtime.clone();
        } else {
            check!(runtime == &a.runtime, "review changed runtime separately");
            let until = time.checked_add(30 * 86400).ok_or("deadline overflow")?;
            check!(a.until < until, "already extended approval");
            a.until = until;
        }
        a.revision = revision.checked_add(1).ok_or("revision overflow")?;
        let body = serde_json::to_string(a)?;
        let signature = run(
            Command::new(SSH_KEYGEN).args(["-Y", "sign", "-n", APPROVE, "-f", key, "-"]),
            body.as_bytes(),
        )?;
        let data = encode(&Signed { body, signature })?;
        check!(&approval(&data, cfg)? == a, "extension verification failed");
        atomic(&root.join("hosts"), &format!("{host}.json"), &data)?;
        println!("approved {host} revision {} until {}", a.revision, a.until);
        Ok(())
    }
    fn pair(&self, root: &Path, cfg: &Config, host: &str, to: &str, key: &str) -> Result<()> {
        let p = &self.plans.get(host).ok_or("unknown host")?.provisioning;
        check!(
            !self.paired.contains_key(host)
                && !self.paired.values().any(|a| a.recipient == to)
                && to != cfg.recipient
                && !replacement::retired(root, to)?,
            "duplicate pairing or recovery identity"
        );
        run(Command::new(env!("AGE")).args(["-a", "-r", to]), b"test")?;
        check!(
            to.starts_with("age1") && to.trim() == to,
            "native age recipient required"
        );
        let grants = p
            .guests
            .keys()
            .map(|id| (id.clone(), Value::Null))
            .collect();
        let data = approve(&self.plans[host], to, 1, key, Value::Object(grants), None)?;
        approval(data.as_bytes(), cfg)?;
        atomic(
            &root.join("hosts"),
            &format!("{host}.json"),
            data.as_bytes(),
        )
    }
}
#[cfg(feature = "legacy-fixture")]
fn grant(r: &Recovery, writer: &str, item: &str) -> Value {
    let payload = json!({
        "private_key":writer, "passphrase":r.passphrase, "locator":r.locator,
        "project":r.project, "host":r.host, "deployment":r.deployment,
        "repository_id":r.repository, "assignment":r.assignment
    });
    json!({"repository":format!("test-{}",r.repository),"writer":format!("test-{payload}"),"escrow":format!("test-{item}")})
}
#[cfg(feature = "legacy-fixture")]
fn provision(root: &Path, cfg: &Config, inventory: &Inventory, key: &str, id: &str) -> Result<()> {
    check!(!inventory.policy.revoked(id), "writer revoked");
    let host = inventory.owners.get(id).ok_or("unknown deployment")?;
    let current = inventory.paired.get(host).ok_or("pair host first")?;
    let parent = root.join("deployments");
    let dir = parent.join(id);
    let file = root.join(format!("hosts/{host}.json"));
    let base = read(&file)?;
    let plan = &inventory.plans[host].provisioning;
    let assignment = &plan.guests[id];
    check!(
        recipient(&cfg.identity)? == cfg.recipient,
        "recovery identity changed"
    );
    for sibling in plan.guests.keys() {
        let other = parent.join(sibling);
        check!(
            sibling == id || !other.try_exists()? || other.join("receipt").try_exists()?,
            "resume pending sibling first"
        );
    }
    if !dir.try_exists()? {
        let tmp = tempfile::tempdir_in(root)?;
        atomic(tmp.path(), "base", digest(&base).as_bytes())?;
        borg::create_legacy(tmp.path(), host, id, assignment, cfg)?;
        fs::rename(tmp.path(), &dir)?;
        File::open(parent)?.sync_all()?;
    }
    let escrow = dir.join("recovery.age");
    let r: Recovery = decode(decrypt(&cfg.identity, &escrow)?.as_bytes())?;
    check!(
        r.deployment == id && r.host == *host && &r.assignment == assignment,
        "wrong escrow binding"
    );
    let item = vault::ensure(&dir, cfg, &r)?;
    borg::recover(&r, &dir.join("repository"))?;
    if dir.join("receipt").try_exists()? {
        let receipt: Receipt = decode(&read(dir.join("receipt"))?)?;
        check!(receipt.item == item, "wrong escrow item");
        println!("verified {id}");
        return Ok(());
    }
    let next = dir.join("next");
    if !next.try_exists()? {
        let writer = decrypt(&cfg.identity, &dir.join("writer.age"))?;
        let mut private = tempfile::NamedTempFile::new()?;
        private.write_all(writer.as_bytes())?;
        check!(
            signer(private.path().to_str().ok_or("invalid temp path")?)? == r.writer_public,
            "writer mismatch"
        );
        let mut grants = json!({(id): grant(&r,&writer,&item)});
        for added in plan
            .guests
            .keys()
            .filter(|g| g.as_str() != id && !current.records.contains_key(*g))
        {
            grants[added] = Value::Null;
        }
        let data = approve(
            &inventory.plans[host],
            &current.recipient,
            current.revision.checked_add(1).ok_or("revision overflow")?,
            key,
            grants,
            Some(&file),
        )?;
        atomic(&dir, "next", data.as_bytes())?;
    }
    let data = read(next)?;
    let a = approval(&data, cfg)?;
    check!(
        &a.plan == plan
            && a.runtime == inventory.plans[host].runtime
            && a.recipient == current.recipient
            && (data == base || a.revision > current.revision),
        "stale approval"
    );
    let ciphertext = digest(a.records[id].as_ref().ok_or("missing grant")?.as_bytes());
    Policy::enable(root, &r, &r.writer_public)?;
    atomic(&root.join("hosts"), &format!("{host}.json"), &data)?;
    fs::remove_file(dir.join("writer.age")).or_else(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Ok(())
        } else {
            Err(e)
        }
    })?;
    atomic(
        &dir,
        "receipt",
        &encode(&Receipt {
            item,
            ciphertext,
            writer: digest(r.writer_public.as_bytes()),
            escrow: digest(&read(escrow)?),
        })?,
    )?;
    println!("provisioned {id} for {host} at revision {}", a.revision);
    Ok(())
}
fn main() -> Result<()> {
    if env::args().nth(1).as_deref() == Some("fleet") {
        return provision::fleet::admin(&env::args().skip(2).collect::<Vec<_>>());
    }
    let args: Vec<_> = env::args().skip(1).collect();
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    let (root, plans) = match words.as_slice() {
        ["remote-request", action] => return remote::request(action),
        ["remote-worker", controller] => return remote::worker(controller),
        ["storage-access", root] | ["import-escrow", root, _, _, _, _] => {
            (fs::canonicalize(root)?, "")
        }
        ["qualify-escrow", "--create-test-item"] => return vault::qualify(),
        ["direct-init", dir, host, id, admin] => {
            return direct::init(Path::new(dir), host, id, admin)
        }
        ["direct-accept", dir] => return direct::accept(Path::new(dir)),
        ["serve-writer", root, id, key] => return storage::serve(Path::new(root), id, key),
        ["restore-reference", key, record, manifest, repository, action @ ..] => {
            return borg::restore_reference(key, record, manifest, repository, action);
        }
        ["recovery", key, record, action @ ..] => {
            let r = escrow::input()?;
            return borg::witnessed(&r, key, record, action);
        }
        ["recover-point", repo, point, hash, dest] => {
            let r = escrow::input()?;
            borg::stage(&r, Path::new(repo), point, hash, Path::new(dest))?;
            println!("verified {} at {point}", r.deployment);
            return Ok(());
        }
        ["recover-json", repo] => {
            let r = escrow::input()?;
            borg::recover(&r, Path::new(repo))?;
            println!("recovered probe for {}", r.deployment);
            return Ok(());
        }
        #[cfg(feature = "legacy-fixture")]
        ["recover", identity, record, repo] => {
            let r: Recovery = decode(decrypt(Path::new(identity), Path::new(record))?.as_bytes())?;
            borg::recover(&r, Path::new(repo))?;
            println!("recovered probe for {}", r.deployment);
            return Ok(());
        }
        ["init", root, key, mode @ ("--test-vault" | "--existing-test-vault"), vault] => {
            return init(Path::new(root), None, key, &[mode, vault])
        }
        #[cfg(feature = "legacy-fixture")]
        ["init", root, identity, key, opts @ ..] => {
            return init(Path::new(root), Some(identity), key, opts)
        }
        [_, root, plans, ..] => (fs::canonicalize(root)?, *plans),
        _ => return Err("expected fleet, init, direct-session, revoke-writer or recovery".into()),
    };
    check!(
        root.metadata()?.permissions().mode() & 0o077 == 0,
        "private admin directory required"
    );
    let lock = File::open(&root)?;
    lock.try_lock()?;
    let cfg: Config = decode(&read(root.join("config"))?)?;
    check!(
        (cfg!(feature = "legacy-fixture") && cfg.schema == 1)
            || (cfg.schema == 2 && cfg.vault.as_deref().is_some_and(vault::valid)),
        "unsupported config"
    );
    if let ["export-handoff", _, receipt, output] = words.as_slice() {
        return handoff::export(&root, &cfg, receipt, output);
    }
    if let ["recover-handoff", _, checkpoint, pin, proof, repo, dest] = words.as_slice() {
        return handoff::restore(&root, &cfg, checkpoint, pin, proof, repo, dest);
    }
    if let ["recover-signed", _, repo, point, expected, dest] = words.as_slice() {
        let r = escrow::input()?;
        let dest = Path::new(dest);
        check!(cfg.schema == 2 && r.schema == 2, "test escrow required");
        borg::stage(&r, Path::new(repo), point, expected, dest)?;
        let raw = read(dest.join("recovery.json"))?;
        let manifest: Value = decode(&raw)?;
        let writer = manifest["binding"]["writer_sha256"]
            .as_str()
            .ok_or("missing source writer")?;
        check!(
            digest(&raw) == *expected
                && writer.len() == 64
                && writer.bytes().all(|b| b.is_ascii_hexdigit())
                && writer != digest(cfg.signer.as_bytes()),
            "changed or self-witnessed point"
        );
        let signed = agent::sign_body(
            &cfg.signer,
            "infrastructure-test-recovery-v1",
            String::from_utf8(raw)?,
        )?;
        println!("{}", serde_json::to_string(&signed)?);
        return Ok(());
    }
    if matches!(
        words.first(),
        Some(
            &"stream-recovery"
                | &"authorize-adoption"
                | &"writer-policy"
                | &"backup-permit"
                | &"writer-access"
        )
    ) {
        return handoff::run(&root, &cfg, &words);
    }
    if let ["import-escrow", _, identity, source, deployment, repository] = words.as_slice() {
        check!(cfg.schema == 2, "use new test state");
        return escrow::import(
            &root,
            cfg.vault.as_deref().ok_or("missing vault")?,
            Path::new(identity),
            Path::new(source),
            deployment,
            repository,
        );
    }
    if matches!(words.as_slice(), ["storage-access", _]) {
        return storage_box::qualify(&cfg);
    }
    if matches!(words.as_slice(), ["provider-status", _, _])
        || (!cfg!(feature = "legacy-fixture") && matches!(words.as_slice(), ["list", _, _]))
    {
        return direct::list(&root, &cfg, plans);
    }
    if let ["provision-ssh", _, _, key, host, id, installation, options @ ..] = words.as_slice() {
        return direct::send(
            &root,
            &cfg,
            plans,
            key,
            host,
            id,
            direct::Via::Ssh,
            installation,
            options,
        );
    }
    if let [mode @ ("direct" | "direct-session"), _, _, key, host, id, dir, pin, options @ ..] =
        words.as_slice()
    {
        let dir = Path::new(dir);
        let via = if *mode == "direct" {
            direct::Via::Local(dir)
        } else {
            direct::Via::Pipe(dir)
        };
        return direct::send(&root, &cfg, plans, key, host, id, via, pin, options);
    }
    if let ["revoke-writer", _, key, id] = words.as_slice() {
        if *key == agent::SELECTOR {
            agent::prove(&cfg.signer)?;
        } else {
            check!(signer(key)? == cfg.signer, "untrusted signer");
        }
        return Policy::load(&root)?.revoke(&root, id);
    }
    #[cfg(not(feature = "legacy-fixture"))]
    return Err("unsupported administrative operation".into());
    #[cfg(feature = "legacy-fixture")]
    {
        if let ["replace-host", _, _, host, to, key, ids @ ..] = words.as_slice() {
            check!(signer(key)? == cfg.signer, "untrusted signer");
            return replacement::run_host(&root, plans, &cfg, host, to, key, ids);
        }
        check!(
            !root.join("replacement").try_exists()?,
            "resume interrupted host replacement first"
        );
        let mut inv = Inventory::load(&root, plans, &cfg)?;
        match words.as_slice() {
            ["list", _, _] => Ok(()),
            [action @ ("extend" | "update-runtime"), _, _, host, revision, key]
                if signer(key)? == cfg.signer =>
            {
                inv.revise(
                    &root,
                    &cfg,
                    host,
                    revision.parse()?,
                    key,
                    *action == "update-runtime",
                )
            }
            ["pair", _, _, host, to, key] if signer(key)? == cfg.signer => {
                inv.pair(&root, &cfg, host, to, key)
            }
            ["provision", _, _, key, choice @ ..]
                if choice.len() <= 1 && signer(key)? == cfg.signer =>
            {
                let mut line = String::new();
                let id = if let Some(id) = choice.first() {
                    *id
                } else {
                    eprint!("Deployment ID (empty cancels): ");
                    std::io::stdin().read_line(&mut line)?;
                    if line.trim().is_empty() {
                        return Ok(());
                    }
                    line.trim()
                };
                provision(&root, &cfg, &inv, key, id)
            }
            _ => Err("invalid arguments or untrusted signer".into()),
        }
    }
}
