// Test-only provisioning. No activation or storage administration.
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
pub const LIMIT: usize = 1024 * 1024;
pub const APPROVE: &str = "infrastructure-test-approval-v1";
const RENEW: &str = "infrastructure-test-index-v1";
const STATE: &str = "/var/lib/host-provision";
pub const SSH_KEYGEN: &str = env!("SSH_KEYGEN");
macro_rules! check {
    ($condition:expr,$message:literal) => {
        if !($condition) {
            return Err($message.into());
        }
    };
}
macro_rules! record {($vis:vis $name:ident {$( $(#[$attr:meta])* $k:ident:$v:ty),* $(,)?})=>{
#[derive(Deserialize,Serialize,PartialEq)]
#[serde(deny_unknown_fields)]
$vis struct $name {$( $(#[$attr])* $vis $k:$v),*}
}}
#[cfg(feature = "fleet")]
pub mod fleet;
mod publish;
mod reconcile;
mod sftp;
record!(pub Assignment{service:String,protected:Vec<String>});
record!(pub Plan{schema:u32,project:String,id:String,system:String,hostname:String,guests:BTreeMap<String,Assignment>});
record!(pub Peer {
    host: String,
    deployment: String,
    admin: String,
    writer: String
});
record!(pub Delivery {
    peer: Peer,
    repository: String,
    locator: String,
    passphrase: String,
    assignment: Assignment
});
record!(Grant {
    repository: String,
    escrow: String,
    writer: String
});
record!(Payload {
    host: String,
    deployment: String,
    revision: u64,
    grant: Grant
});
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Approval {
    pub plan: Plan,
    pub recipient: String,
    pub revision: u64,
    pub until: u64,
    pub records: BTreeMap<String, Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<serde_json::Value>,
}
record!(Index {
    digest: String,
    generation: u64,
    issued: u64,
    expires: u64
});
record!(pub Signed {
    body: String,
    signature: String
});
record!(Bundle {
    approval: Signed,
    index: Signed
});
record!(Checkpoint {
    admin: String,
    publisher: String,
    bundle: Bundle
});

#[cfg(test)]
thread_local! {
    static TEST_TIME: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}
pub fn now() -> Result<u64> {
    #[cfg(test)]
    if let Some(time) = TEST_TIME.get() {
        return Ok(time);
    }
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn bytes(input: impl Read) -> Result<Vec<u8>> {
    let mut data = vec![];
    input.take((LIMIT + 1) as u64).read_to_end(&mut data)?;
    check!(
        !data.is_empty() && data.len() <= LIMIT,
        "empty or oversized input"
    );
    Ok(data)
}
pub fn read(path: impl AsRef<Path>) -> Result<Vec<u8>> {
    bytes(File::open(path)?)
}
pub fn encode(x: &impl Serialize) -> Result<Vec<u8>> {
    let data = serde_json::to_vec(x)?;
    check!(data.len() <= LIMIT, "snapshot too large");
    Ok(data)
}
pub fn decode<T: serde::de::DeserializeOwned>(data: &[u8]) -> Result<T> {
    serde_json::from_slice(data).map_err(|_| "invalid provisioning document".into())
}
pub fn run(cmd: &mut Command, input: &[u8]) -> Result<String> {
    invoke(cmd.env_clear(), input)
}
pub fn invoke(cmd: &mut Command, input: &[u8]) -> Result<String> {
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
pub fn public(input: &str) -> Result<String> {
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
fn pin(path: &str) -> Result<String> {
    public(std::str::from_utf8(&read(path)?)?)
}
fn sign(key: &str, ns: &str, value: &impl Serialize) -> Result<Signed> {
    let body = serde_json::to_string(value)?;
    let signature = run(
        Command::new(SSH_KEYGEN).args(["-Y", "sign", "-n", ns, "-f", key, "-"]),
        body.as_bytes(),
    )?;
    Ok(Signed { body, signature })
}
pub fn verify<T: serde::de::DeserializeOwned>(
    signed: &Signed,
    ns: &str,
    pubkey: &str,
) -> Result<T> {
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
pub fn name(s: &str) -> bool {
    s.len() <= 63
        && s.starts_with(|c: char| c.is_ascii_lowercase())
        && !s.ends_with('-')
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
impl Plan {
    fn validate(&self) -> Result<()> {
        check!(
            self.project == "test"
                && self.schema == 1
                && name(&self.id)
                && name(&self.hostname)
                && (self.system == "incus" || self.system == "gateway" && self.guests.is_empty()),
            "invalid test scope"
        );
        for (id, g) in &self.guests {
            check!(
                name(id)
                    && id != &self.id
                    && name(&g.service)
                    && (g.protected == ["persist"] || g.protected == ["persist", "data"]),
                "invalid assignment"
            );
        }
        Ok(())
    }
}
impl Grant {
    fn validate(&self) -> Result<()> {
        for item in [&self.repository, &self.escrow, &self.writer] {
            check!(
                item.starts_with("test-") && item.len() > 5 && item.len() <= 4096,
                "only synthetic test grants accepted"
            );
        }
        Ok(())
    }
}
pub fn input_plan(raw: &[u8]) -> Result<(Plan, Option<serde_json::Value>)> {
    #[derive(Deserialize)]
    struct Entry {
        provisioning: Plan,
        runtime: Option<serde_json::Value>,
    }
    let (plan, runtime) = if let Ok(plan) = decode::<Plan>(&raw) {
        (plan, None)
    } else {
        let entry: Entry = decode(&raw)?;
        (entry.provisioning, entry.runtime)
    };
    plan.validate()?;
    if let Some(value) = &runtime {
        reconcile::validate_inventory(value, &plan)?;
    }
    Ok((plan, runtime))
}
impl Approval {
    fn validate(&self, time: u64) -> Result<()> {
        self.plan.validate()?;
        if let Some(value) = &self.runtime {
            reconcile::validate_inventory(value, &self.plan)?;
        }
        check!(
            self.until > time
                && self.revision > 0
                && self.records.keys().eq(self.plan.guests.keys()),
            "expired or incomplete approval"
        );
        Ok(())
    }
}
pub fn approve(
    plan: &[u8],
    grants: &[u8],
    recipient: &str,
    revision: u64,
    key: &str,
    prior: Option<&Path>,
) -> Result<Signed> {
    let (plan, runtime) = input_plan(plan)?;
    let grants: BTreeMap<String, Option<Grant>> = decode(grants)?;
    let mut records = BTreeMap::new();
    if let Some(path) = prior {
        let signer = public(&run(Command::new(SSH_KEYGEN).args(["-y", "-f", key]), b"")?)?;
        let old: Approval = verify(&decode(&read(path)?)?, APPROVE, &signer)?;
        old.validate(now()?)?;
        check!(
            (old.runtime.is_none() || runtime.is_some())
                && old.plan.id == plan.id
                && old.plan.system == plan.system
                && old.plan.hostname == plan.hostname
                && old.recipient == recipient
                && revision > old.revision,
            "wrong predecessor"
        );
        for (id, record) in old.records {
            if !plan.guests.contains_key(&id) {
                check!(record.is_none(), "withdraw before removing an assignment");
            } else if !grants.contains_key(&id) {
                check!(
                    old.plan.guests[&id] == plan.guests[&id],
                    "changed assignment needs a fresh grant"
                );
                records.insert(id, record);
            }
        }
    }
    let mut repos = std::collections::BTreeSet::new();
    for (deployment, grant) in grants {
        let record = if let Some(grant) = grant {
            grant.validate()?;
            check!(repos.insert(grant.repository.clone()), "shared repository");
            let payload = Payload {
                host: plan.id.clone(),
                deployment: deployment.clone(),
                revision,
                grant,
            };
            Some(run(
                Command::new(env!("AGE")).args(["-a", "-r", recipient]),
                &encode(&payload)?,
            )?)
        } else {
            None
        };
        records.insert(deployment, record);
    }
    let approval = Approval {
        runtime,
        plan,
        recipient: recipient.into(),
        revision,
        until: now()? + 86400,
        records,
    };
    approval.validate(now()?)?;
    sign(key, APPROVE, &approval)
}
fn renew(path: &str, admin: &str, generation: u64, key: &str) -> Result<Bundle> {
    let approval: Signed = decode(&read(path)?)?;
    let a: Approval = verify(&approval, APPROVE, admin)?;
    issue(approval, &a, generation, key)
}
fn issue(approval: Signed, a: &Approval, generation: u64, key: &str) -> Result<Bundle> {
    let issued = now()?;
    a.validate(issued)?;
    check!(generation > 0, "invalid generation");
    let index = Index {
        generation,
        issued,
        expires: a.until.min(issued + 3600),
        digest: digest(&encode(&approval)?),
    };
    Ok(Bundle {
        approval,
        index: sign(key, RENEW, &index)?,
    })
}
fn checked(bundle: &Bundle, admin: &str, publisher: &str, time: u64) -> Result<(Approval, Index)> {
    check!(
        public(admin)? != public(publisher)?,
        "distinct pins required"
    );
    let index: Index = verify(&bundle.index, RENEW, publisher)?;
    check!(
        index.generation > 0
            && index.issued <= time
            && time < index.expires
            && index.expires - index.issued <= 3600
            && index.digest == digest(&encode(&bundle.approval)?),
        "invalid index or expired lease"
    );
    let a: Approval = verify(&bundle.approval, APPROVE, admin)?;
    a.validate(time)?;
    check!(index.expires <= a.until, "index exceeds approval deadline");
    Ok((a, index))
}
fn advance(old: &Bundle, new: &Bundle) -> Result<()> {
    let previous: Index = decode(old.index.body.as_bytes())?;
    let next: Index = decode(new.index.body.as_bytes())?;
    let a: Approval = decode(old.approval.body.as_bytes())?;
    let b: Approval = decode(new.approval.body.as_bytes())?;
    check!(
        old == new
            || (next.generation > previous.generation
                && next.issued >= previous.issued
                && (a.runtime.is_none() || b.runtime.is_some())
                && (b.revision > a.revision || old.approval == new.approval)),
        "rollback or conflicting generation"
    );
    Ok(())
}
pub fn atomic(dir: &Path, name: &str, value: &[u8]) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(value)?;
    temp.as_file().sync_all()?;
    temp.persist(dir.join(name))?;
    File::open(dir)?.sync_all()?;
    Ok(())
}
fn recipient(dir: &Path) -> Result<String> {
    Ok(run(
        Command::new(env!("AGE_KEYGEN"))
            .arg("-y")
            .arg(dir.join("age")),
        b"",
    )?
    .trim()
    .to_owned())
}
fn reader_key(dir: &Path) -> Result<()> {
    run(
        Command::new(SSH_KEYGEN)
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(dir.join("reader")),
        b"",
    )?;
    Ok(())
}

pub fn identity() -> Result<()> {
    let dir = Path::new(STATE);
    let lock = File::open(dir)?;
    lock.try_lock()?;
    let keys = dir.join("keys");
    if !keys.try_exists()? {
        check!(
            !dir.join("checkpoint").try_exists()? && !dir.join("writers").try_exists()?,
            "installation keys lost"
        );
        let tmp = tempfile::tempdir_in(dir)?;
        reader_key(tmp.path())?;
        fs::rename(tmp.path(), &keys)?;
        lock.sync_all()?;
    }
    let key = public(&fs::read_to_string(keys.join("reader.pub"))?)?;
    let derived = run(
        Command::new(SSH_KEYGEN)
            .args(["-y", "-P", "", "-f"])
            .arg(keys.join("reader")),
        b"",
    )?;
    check!(public(&derived)? == key, "installation key mismatch");
    println!("{key}");
    Ok(())
}
fn initialize(dir: &Path) -> Result<()> {
    let keys = dir.join("keys");
    if !keys.try_exists()? {
        check!(
            !dir.join("checkpoint").try_exists()?,
            "installation keys lost"
        );
        let t = tempfile::tempdir_in(dir)?;
        run(
            Command::new(env!("AGE_KEYGEN"))
                .arg("-o")
                .arg(t.path().join("age")),
            b"",
        )?;
        reader_key(t.path())?;
        // Only fresh installation keys authorize a first pairing. Never
        // recreate this marker on reboot or after checkpoint loss.
        atomic(t.path(), "unpaired", b"")?;
        fs::rename(t.path(), &keys)?;
        File::open(dir)?.sync_all()?;
    }
    println!("{}", recipient(&keys)?);
    println!("{}", public(&fs::read_to_string(keys.join("reader.pub"))?)?);
    Ok(())
}
fn verified(dir: &Path, identity: &str, cp: &Checkpoint) -> Result<(Approval, Index)> {
    verify_grants(dir, identity, cp, None).map(|(a, index, _)| (a, index))
}
fn verify_grants(
    dir: &Path,
    identity: &str,
    cp: &Checkpoint,
    requested: Option<&str>,
) -> Result<(Approval, Index, Option<Grant>)> {
    let mut selected = None;
    let (a, index) = checked(&cp.bundle, &cp.admin, &cp.publisher, now()?)?;
    let p = &a.plan;
    let scope = identity.split_whitespace().collect::<Vec<_>>();
    check!(
        scope.len() == 5
            && scope[..4] == ["test", &p.id, &p.system, &p.hostname]
            && a.recipient == recipient(&dir.join("keys"))?,
        "wrong host or installation"
    );

    let mut bindings = std::collections::BTreeSet::new();
    for (id, record) in &a.records {
        if let Some(cipher) = record {
            let plain = run(
                Command::new(env!("AGE"))
                    .args(["-d", "-i"])
                    .arg(dir.join("keys/age")),
                cipher.as_bytes(),
            )?;
            let data: Payload = decode(plain.as_bytes())?;
            check!(
                data.host == p.id
                    && data.deployment == *id
                    && data.revision > 0
                    && data.revision <= a.revision,
                "misdirected grant"
            );
            data.grant.validate()?;
            for (kind, value) in [
                ("repository", &data.grant.repository),
                ("writer", &data.grant.writer),
                ("escrow", &data.grant.escrow),
            ] {
                check!(
                    bindings.insert((kind, digest(value.as_bytes()))),
                    "shared deployment credentials"
                );
            }
            if requested == Some(id.as_str()) {
                selected = Some(data.grant);
            }
        }
    }
    check!(now()? < index.expires, "expired during verification");
    Ok((a, index, selected))
}

// The writer stays in memory. No CLI, environment variable or socket
// can be used to export it. Validate the live checkpoint on every use.
pub fn with_writer<T>(
    dir: &Path,
    identity: &str,
    id: &str,
    runtime: &str,
    consume: impl FnOnce(&[u8]) -> Result<T>,
) -> Result<T> {
    use std::os::unix::fs::PermissionsExt;
    check!(
        dir.symlink_metadata()?.is_dir() && dir.metadata()?.permissions().mode() & 0o077 == 0,
        "private receiver required"
    );
    let lock = File::open(dir)?;
    lock.try_lock_shared()?;
    let cp: Checkpoint = decode(&read(dir.join("checkpoint"))?)?;
    let (a, index, grant) = verify_grants(dir, identity, &cp, Some(id))?;
    check!(
        a.plan.system == "incus"
            && digest(&encode(
                a.runtime.as_ref().ok_or("signed runtime required")?
            )?) == runtime,
        "wrong backup runtime"
    );
    let grant = grant.ok_or("writer withdrawn")?;
    let raw = grant
        .writer
        .strip_prefix("test-")
        .ok_or("expected test writer")?;
    let writer: serde_json::Value = decode(raw.as_bytes())?;
    check!(
        writer["project"] == "test"
            && writer["host"] == a.plan.id
            && writer["deployment"] == id
            && writer["assignment"] == serde_json::to_value(&a.plan.guests[id])?
            && writer["repository_id"].as_str() == grant.repository.strip_prefix("test-")
            && now()? < index.expires,
        "writer binding mismatch"
    );
    consume(raw.as_bytes())
}
fn consume(dir: &Path, identity: &str, cp: &Checkpoint) -> Result<()> {
    let (a, index) = verified(dir, identity, cp)?;
    let p = &a.plan;
    let decisions: BTreeMap<_, _> = a
        .records
        .iter()
        .map(|(id, g)| (id, if g.is_some() { "granted" } else { "withdrawn" }))
        .collect();
    let data = encode(cp)?;
    let checkpoint = dir.join("checkpoint");
    let initial = !checkpoint.try_exists()?;
    if initial || read(&checkpoint)? != data {
        reconcile::invalidate(dir)?;
        if initial {
            // Fail closed even if the first checkpoint write is interrupted.
            let keys = dir.join("keys");
            fs::remove_file(keys.join("unpaired"))?;
            File::open(keys)?.sync_all()?;
        }
        atomic(dir, "checkpoint", &data)?;
    }
    println!(
        "{} generation {} revision {} expires {} {}",
        p.id,
        index.generation,
        a.revision,
        index.expires,
        serde_json::to_string(&decisions)?
    );
    Ok(())
}
fn fetch(dir: &Path) -> Result<Vec<u8>> {
    sftp::Connection::new(
        Path::new("/etc/infrastructure"),
        "reader",
        &dir.join("keys/reader"),
    )?
    .fetch(dir)
}
fn receiver(dir: &Path, identity: &str, args: &[String]) -> Result<()> {
    let lock = File::open(dir)?;
    lock.try_lock()?;
    let path = dir.join("checkpoint");
    let words = args.iter().map(String::as_str).collect::<Vec<_>>();
    match words.as_slice() {
        ["init"] => initialize(dir),
        ["pair", admin, publisher, sha, file] => {
            check!(
                !path.try_exists()? && dir.join("keys/unpaired").try_exists()?,
                "pairing requires fresh installation keys"
            );
            let raw = read(file)?;
            check!(digest(&raw) == *sha, "initial digest mismatch");
            consume(
                dir,
                identity,
                &Checkpoint {
                    admin: pin(admin)?,
                    publisher: pin(publisher)?,
                    bundle: decode(&raw)?,
                },
            )
        }
        ["reconcile"] => {
            reconcile::reconcile(dir, identity, Path::new("/etc/infrastructure/runtime.json"))
        }
        ["status"] | ["pull"] | ["receive", _] => {
            let mut cp: Checkpoint = decode(&read(path)?)?;
            if words[0] != "status" {
                let new: Bundle = decode(&if words[0] == "pull" {
                    fetch(dir)?
                } else {
                    read(words[1])?
                })?;
                checked(&new, &cp.admin, &cp.publisher, now()?)?;
                advance(&cp.bundle, &new)?;
                cp.bundle = new;
            }
            consume(dir, identity, &cp)
        }
        _ => Err(
            "expected init, pair ADMIN.pub INDEX.pub SHA256 FILE, receive FILE, pull, reconcile or status"
                .into(),
        ),
    }
}
pub fn host(args: &[String]) -> Result<()> {
    receiver(
        Path::new(STATE),
        &fs::read_to_string("/etc/infrastructure/identity")?,
        args,
    )
}
pub fn cli() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let words = args.iter().map(String::as_str).collect::<Vec<_>>();
    let data = match words.as_slice() {
        ["approve", plan, recipient, revision, key, prior @ ..] if prior.len() <= 1 => {
            encode(&approve(
                &read(plan)?,
                &bytes(std::io::stdin())?,
                recipient,
                revision.parse()?,
                key,
                prior.first().map(Path::new),
            )?)?
        }
        #[cfg(feature = "lab")]
        ["lab", dir, args @ ..] => return reconcile::executor::dispatch(Path::new(dir), args),
        ["inspect", runtime, observed] => reconcile::inspect(runtime, observed)?,
        ["plan", plan] => {
            let (p, _) = input_plan(&read(plan)?)?;
            return {
                println!("{} ({})", p.id, p.hostname);
                for (id, g) in p.guests {
                    println!("{id} {} {}", g.service, g.protected.join(","));
                }
                Ok(())
            };
        }
        ["deliver", state, host, config] => {
            let config = Path::new(config);
            let writer = sftp::Connection::new(config, "writer", &config.join("upload"))?;
            return publish::upload(Path::new(state), host, &writer);
        }
        ["publish", state, host, approval, key, pins @ ..] => {
            return publish::run(Path::new(state), host, approval, key, pins);
        }
        ["renew", approval, admin, generation, key] => {
            encode(&renew(approval, &pin(admin)?, generation.parse()?, key)?)?
        }
        _ => return host(&args),
    };
    std::io::stdout().write_all(&data)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_installations_renew_without_admin() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = |id: &str| root.path().join(id).display().to_string();
        for role in ["admin", "publisher"] {
            run(
                Command::new(SSH_KEYGEN).args(["-q", "-t", "ed25519", "-N", "", "-f", &path(role)]),
                b"",
            )?;
        }
        let admin = pin(&path("admin.pub"))?;
        let issued = now()?;
        let deadline = issued + 30 * 86400;
        let hosts = [("east", "office"), ("west", "home")];
        for (host, deployment) in hosts {
            let dir = root.path().join(host);
            fs::create_dir(&dir)?;
            initialize(&dir)?;
            let recipient = recipient(&dir.join("keys"))?;
            let grant = Grant {
                repository: format!("test-{host}"),
                escrow: format!("test-item-{host}"),
                writer: format!("test-writer-{host}"),
            };
            let payload = Payload {
                host: host.into(),
                deployment: deployment.into(),
                revision: 1,
                grant,
            };
            let cipher = run(
                Command::new(env!("AGE")).args(["-a", "-r", &recipient]),
                &encode(&payload)?,
            )?;
            let plan = Plan {
                schema: 1,
                project: "test".into(),
                id: host.into(),
                system: "incus".into(),
                hostname: host.into(),
                guests: BTreeMap::from([(
                    deployment.into(),
                    Assignment {
                        service: "reference".into(),
                        protected: vec!["persist".into()],
                    },
                )]),
            };
            let a = Approval {
                runtime: None,
                plan,
                recipient,
                revision: 2,
                until: deadline,
                records: BTreeMap::from([(deployment.into(), Some(cipher))]),
            };
            fs::write(
                dir.join("approved"),
                encode(&sign(&path("admin"), APPROVE, &a)?)?,
            )?;
            let initial = encode(&renew(
                &path(&format!("{host}/approved")),
                &admin,
                1,
                &path("publisher"),
            )?)?;
            fs::write(dir.join("initial"), &initial)?;
            receiver(
                &dir,
                &format!("test {host} incus {host} -"),
                &[
                    "pair".into(),
                    path("admin.pub"),
                    path("publisher.pub"),
                    digest(&initial),
                    path(&format!("{host}/initial")),
                ],
            )?;
        }
        fs::remove_file(path("admin"))?;
        for time in [issued + 2 * 86400, deadline - 60, deadline] {
            TEST_TIME.set(Some(time));
            for (host, _) in hosts {
                let dir = root.path().join(host);
                let identity = format!("test {host} incus {host} -");
                assert!(receiver(&dir, &identity, &["status".into()]).is_err());
                let result = renew(
                    &path(&format!("{host}/approved")),
                    &admin,
                    time,
                    &path("publisher"),
                );
                if time == deadline {
                    assert!(result.is_err());
                    continue;
                }
                let bundle = result?;
                let index: Index = decode(bundle.index.body.as_bytes())?;
                assert_eq!(index.expires, deadline.min(time + 3600));
                let file = path("bundle");
                fs::write(&file, encode(&bundle)?)?;
                receiver(&dir, &identity, &["receive".into(), file.clone()])?;
                let other = if host == "east" { "west" } else { "east" };
                assert!(receiver(
                    &root.path().join(other),
                    &format!("test {other} incus {other} -"),
                    &["receive".into(), file]
                )
                .is_err());
                receiver(&dir, &identity, &["status".into()])?;
            }
        }
        TEST_TIME.set(None);
        Ok(())
    }
    #[test]
    fn offline_pairing_and_renewal() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path();
        initialize(dir)?;
        let key = |s: &str| dir.join(s).display().to_string();
        for n in ["admin", "index"] {
            run(
                Command::new(SSH_KEYGEN).args(["-q", "-t", "ed25519", "-N", "", "-f", &key(n)]),
                b"",
            )?;
        }
        let plan:Plan=decode(br#"{"schema":1,"project":"test","id":"vm","hostname":"fixture","system":"incus","guests":{"first":{"service":"app","protected":["persist"]}}}"#)?;
        let recipient = recipient(&dir.join("keys"))?;
        let payload=br#"{"host":"vm","deployment":"first","revision":1,"grant":{"repository":"test-repo","writer":"test-writer","escrow":"test-vault"}}"#;
        let cipher = run(
            Command::new(env!("AGE")).args(["-a", "-r", &recipient]),
            payload,
        )?;
        let mut approval = Approval {
            runtime: None,
            plan,
            recipient,
            revision: 1,
            until: now()? + 86400,
            records: BTreeMap::from([("first".into(), Some(cipher))]),
        };
        let issue = |a: &Approval, n| -> Result<Bundle> {
            fs::write(key("approved"), encode(&sign(&key("admin"), APPROVE, a)?)?)?;
            renew(&key("approved"), &pin(&key("admin.pub"))?, n, &key("index"))
        };
        let first = issue(&approval, 1)?;
        let data = encode(&first)?;
        fs::write(key("file"), &data)?;
        let identity = "test vm incus fixture -";
        let mut pair = [
            "pair".into(),
            key("admin.pub"),
            key("index.pub"),
            "wrong".into(),
            key("file"),
        ];
        assert!(receiver(dir, identity, &pair).is_err());
        pair[3] = digest(&data);
        assert!(receiver(dir, "test other incus fixture -", &pair).is_err());
        receiver(dir, identity, &pair)?;
        assert!(receiver(dir, identity, &pair).is_err());
        let state = read(key("checkpoint"))?;
        reconcile::test_cycle(dir, identity, true)?;
        assert!(!std::str::from_utf8(&state)?.contains("test-writer"));
        let admin = pin(&key("admin.pub"))?;
        let publisher = pin(&key("index.pub"))?;
        assert!(checked(&first, &admin, &publisher, now()? + 3601).is_err());
        assert!(checked(&first, &admin, &admin, now()?).is_err());
        let receive = |b: &Bundle| -> Result<()> {
            fs::write(key("file"), encode(b)?)?;
            receiver(dir, identity, &["receive".into(), key("file")])
        };
        receive(&first)?;
        let renewal = issue(&approval, 2)?;
        receive(&renewal)?;
        assert!(!dir.join("reconciliation.json").exists());
        reconcile::test_cycle(dir, identity, true)?;
        assert!(receive(&first).is_err());
        approval.revision = 2;
        approval.records.insert("first".into(), None);
        assert!(receive(&issue(&approval, 2)?).is_err());
        // The host misses the first withdrawal. Its cached lease remains
        // valid until expiry, then the next renewal can skip generation 3.
        let missed = issue(&approval, 3)?;
        let lease: Index = decode(renewal.index.body.as_bytes())?;
        TEST_TIME.set(Some(lease.expires - 1));
        receiver(dir, identity, &["status".into()])?;
        TEST_TIME.set(Some(lease.expires));
        assert!(receiver(dir, identity, &["status".into()]).is_err());
        let removal = issue(&approval, 4)?;
        receive(&removal)?;
        reconcile::test_cycle(dir, identity, false)?;
        assert!(receive(&renewal).is_err());
        assert!(receive(&missed).is_err());
        let mut bad = issue(&approval, 5)?;
        bad.approval.signature.push_str("tamper");
        assert!(receive(&bad).is_err());
        let cp: Checkpoint = decode(&read(key("checkpoint"))?)?;
        assert!(cp.bundle == removal);
        TEST_TIME.set(None);
        // Gateways use the same lease and approval checks without any Incus dependency.
        let gateway = tempfile::tempdir()?;
        let gw = gateway.path();
        initialize(gw)?;
        let runtime=br#"{"schema":1,"project":"test","id":"exit","hostname":"edge","system":"gateway","guests":{}}"#;
        fs::write(gw.join("runtime"), runtime)?;
        let gateway_approval = Approval {
            runtime: Some(decode(runtime)?),
            plan: decode(runtime)?,
            recipient: super::recipient(&gw.join("keys"))?,
            revision: 1,
            until: now()? + 86400,
            records: BTreeMap::new(),
        };
        let gw_bundle = encode(&issue(&gateway_approval, 1)?)?;
        fs::write(key("file"), &gw_bundle)?;
        pair[3] = digest(&gw_bundle);
        let edge = "test exit gateway edge -";
        receiver(gw, edge, &pair)?;
        fs::remove_file(gw.join("runtime"))?;
        reconcile::reconcile(gw, edge, &gw.join("runtime"))?;
        let report: serde_json::Value = decode(&read(gw.join("reconciliation.json"))?)?;
        assert_eq!(report["guests"], serde_json::json!({}));
        assert_eq!(report["system"], "gateway");
        fs::write(key("checkpoint"), b"broken")?;
        assert!(receiver(dir, identity, &["reconcile".into()]).is_err());
        assert!(!dir.join("reconciliation.json").exists());

        // Restore the original valid inputs, but lose only the checkpoint.
        // Neither reboot nor replaying the original pairing may reset trust.
        fs::remove_file(key("checkpoint"))?;
        initialize(dir)?;
        fs::write(key("file"), &data)?;
        pair[3] = digest(&data);
        checked(&first, &admin, &publisher, now()?)?;
        assert!(receiver(dir, identity, &pair).is_err());
        assert!(receive(&first).is_err());
        assert!(!dir.join("checkpoint").exists());
        Ok(())
    }
}
