use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const LIMIT: usize = 1024 * 1024;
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
record!(Assignment{service:String,protected:Vec<String>});
record!(Plan{schema:u32,project:String,id:String,system:String,hostname:String,guests:BTreeMap<String,Assignment>});
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Approval {
    plan: Plan,
    recipient: String,
    revision: u64,
    until: u64,
    records: BTreeMap<String, Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    runtime: Option<serde_json::Value>,
}
record!(Signed {
    body: String,
    signature: String
});
fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn bytes(input: impl Read) -> Result<Vec<u8>> {
    let mut data = vec![];
    input.take((LIMIT + 1) as u64).read_to_end(&mut data)?;
    check!(
        !data.is_empty() && data.len() <= LIMIT,
        "empty or oversized input"
    );
    Ok(data)
}
fn read(path: impl AsRef<Path>) -> Result<Vec<u8>> {
    bytes(File::open(path)?)
}
fn encode(x: &impl Serialize) -> Result<Vec<u8>> {
    let data = serde_json::to_vec(x)?;
    check!(data.len() <= LIMIT, "snapshot too large");
    Ok(data)
}
fn decode<T: serde::de::DeserializeOwned>(data: &[u8]) -> Result<T> {
    serde_json::from_slice(data).map_err(|_| "invalid provisioning document".into())
}
fn run(cmd: &mut Command, input: &[u8]) -> Result<String> {
    cmd.env_clear();
    invoke(cmd, input)
}
fn invoke(cmd: &mut Command, input: &[u8]) -> Result<String> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut pipe = child.stdin.take().unwrap();
    let out = std::thread::scope(|scope| -> Result<_> {
        let writer = scope.spawn(move || pipe.write_all(input));
        let out = child.wait_with_output()?;
        writer.join().unwrap()?;
        Ok(out)
    })?;
    check!(
        out.status.success(),
        "signature, key or encryption operation failed"
    );
    Ok(String::from_utf8(out.stdout).map_err(|_| "invalid tool response")?)
}
fn public(input: &str) -> Result<String> {
    let mut fields = input.split_ascii_whitespace();
    let (Some("ssh-ed25519"), Some(key)) = (fields.next(), fields.next()) else {
        return Err("expected Ed25519 public key".into());
    };
    check!(
        key.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)),
        "invalid signer"
    );
    Ok(format!("ssh-ed25519 {key}"))
}
fn verify<T: serde::de::DeserializeOwned>(signed: &Signed, ns: &str, pubkey: &str) -> Result<T> {
    let dir = tempfile::tempdir()?;
    fs::write(
        dir.path().join("allowed"),
        format!("test {}\n", public(pubkey)?),
    )?;
    fs::write(dir.path().join("proof"), &signed.signature)?;
    run(
        Command::new(SSH_KEYGEN).current_dir(dir.path()).args([
            "-Y", "verify", "-n", ns, "-I", "test", "-f", "allowed", "-s", "proof",
        ]),
        signed.body.as_bytes(),
    )?;
    decode(signed.body.as_bytes())
}
fn name(s: &str) -> bool {
    s.len() <= 63
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && !s.ends_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn atomic(dir: &Path, name: &str, value: &[u8]) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(value)?;
    temp.as_file().sync_all()?;
    temp.persist(dir.join(name))?;
    File::open(dir)?.sync_all()?;
    Ok(())
}
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::PathBuf,
};
mod borg;
mod receive;
mod replacement;
mod storage;
mod vault;
use storage::Policy;
const SSH_KEYGEN: &str = env!("SSH_KEYGEN");
const APPROVE: &str = "infrastructure-test-approval-v1";
#[derive(Deserialize, Serialize)]
struct Entry {
    runtime: Option<Value>,
    provisioning: Plan,
}
record!(Config{schema:u32,identity:PathBuf,recipient:String,signer:String,vault:Option<String>});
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
fn encrypt(dir: &Path, file: &str, to: &str, data: &[u8]) -> Result<()> {
    atomic(
        dir,
        file,
        run(Command::new(env!("AGE")).args(["-a", "-r", to]), data)?.as_bytes(),
    )
}
fn approve(
    plan: &Entry,
    to: &str,
    revision: u64,
    signer: &str,
    grants: Value,
    prior: Option<&Path>,
) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("plan");
    fs::write(&file, encode(plan)?)?;
    let mut cmd = Command::new(env!("PROVISION"));
    cmd.arg("approve")
        .arg(file)
        .args([to, &revision.to_string(), signer]);
    if let Some(p) = prior {
        cmd.arg(p);
    }
    run(&mut cmd, &encode(&grants)?)
}
fn approval(data: &[u8], cfg: &Config) -> Result<Approval> {
    let a: Approval = verify(&decode(data)?, APPROVE, &cfg.signer)?;
    check!(a.until > now()?, "approval expired");
    Ok(a)
}
fn signer(key: &str) -> Result<String> {
    public(&run(Command::new(SSH_KEYGEN).args(["-y", "-f", key]), b"")?)
}
fn init(root: &Path, identity: &str, key: &str, options: &[&str]) -> Result<()> {
    let vault = match options {
        [] => None,
        ["--test-vault", id] if vault::valid(id) => Some(id.to_string()),
        _ => return Err("expected --test-vault and immutable vault ID".into()),
    };
    let identity = fs::canonicalize(identity)?;
    let cfg = Config {
        schema: 1,
        recipient: recipient(&identity)?,
        identity,
        signer: signer(key)?,
        vault,
    };
    fs::DirBuilder::new().mode(0o700).create(root)?;
    fs::create_dir(root.join("hosts"))?;
    fs::create_dir(root.join("deployments"))?;
    Policy::default().save(root)?;
    atomic(root, "config", &encode(&cfg)?)
}
struct Inventory {
    plans: BTreeMap<String, Entry>,
    owners: BTreeMap<String, String>,
    paired: BTreeMap<String, Approval>,
    policy: Policy,
}
impl Inventory {
    fn load(root: &Path, file: &str, cfg: &Config) -> Result<Self> {
        let policy = Policy::load(root)?;
        policy.validate_paths(root)?;
        let plans: BTreeMap<String, Entry> = decode(&read(file)?)?;
        let mut owners = BTreeMap::new();
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("plan");
        for (host, entry) in &plans {
            let p = &entry.provisioning;
            check!(host == &p.id, "host mismatch");
            fs::write(&path, encode(entry)?)?;
            run(Command::new(env!("PROVISION")).arg("plan").arg(&path), b"")?;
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
fn grant(r: &Recovery, writer: &str, item: &str) -> Value {
    let payload = json!({
        "private_key":writer, "passphrase":r.passphrase, "locator":r.locator,
        "project":r.project, "host":r.host, "deployment":r.deployment,
        "repository_id":r.repository, "assignment":r.assignment
    });
    json!({"repository":format!("test-{}",r.repository),"writer":format!("test-{payload}"),"escrow":format!("test-{item}")})
}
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
        borg::create(tmp.path(), host, id, assignment, cfg)?;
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
    Policy::enable(root, &r)?;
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
    let args: Vec<_> = env::args().skip(1).collect();
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    let (root, plans) = match words.as_slice() {
        ["serve-writer", root, id, key] => return storage::serve(Path::new(root), id, key),
        ["recovery", key, record, action @ ..] => {
            let r: Recovery = decode(&bytes(std::io::stdin())?)?;
            return borg::witnessed(&r, key, record, action);
        }
        ["recover-point", repo, point, hash, dest] => {
            let r: Recovery = decode(&bytes(std::io::stdin())?)?;
            borg::stage(&r, Path::new(repo), point, hash, Path::new(dest))?;
            println!("verified {} at {point}", r.deployment);
            return Ok(());
        }
        ["recover-json", repo] => {
            let r: Recovery = decode(&bytes(std::io::stdin())?)?;
            borg::recover(&r, Path::new(repo))?;
            println!("recovered probe for {}", r.deployment);
            return Ok(());
        }
        ["recover", identity, record, repo] => {
            let r: Recovery = decode(decrypt(Path::new(identity), Path::new(record))?.as_bytes())?;
            borg::recover(&r, Path::new(repo))?;
            println!("recovered probe for {}", r.deployment);
            return Ok(());
        }
        ["init", root, identity, key, opts @ ..] => {
            return init(Path::new(root), identity, key, opts)
        }
        [_, root, plans, ..] => (fs::canonicalize(root)?, *plans),
        _ => {
            return Err(
                "expected init, list, pair, provision, revoke-writer, recover-point or recover"
                    .into(),
            )
        }
    };
    check!(
        root.metadata()?.permissions().mode() & 0o077 == 0,
        "private admin directory required"
    );
    let lock = File::open(&root)?;
    lock.try_lock()?;
    let cfg: Config = decode(&read(root.join("config"))?)?;
    check!(cfg.schema == 1, "unsupported config");
    if let ["revoke-writer", _, key, id] = words.as_slice() {
        check!(signer(key)? == cfg.signer, "untrusted signer");
        return Policy::load(&root)?.revoke(&root, id);
    }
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
