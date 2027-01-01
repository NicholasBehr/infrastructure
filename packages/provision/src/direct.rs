//! Test-domain writer pairing shared by the local rehearsal and socket receiver.
use super::*;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
pub const DELIVERY: &str = "infrastructure-test-direct-v1";
pub const ACK: &str = "infrastructure-test-direct-ack-v1";
pub const PREPARE: &str = "infrastructure-test-prepare-v1";
pub const RESPONSE: &str = "infrastructure-test-peer-v1";
record!(pub Prepare {host:String, deployment:String, installation:String, nonce:String});
record!(pub Response {peer:Peer, nonce:String});
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Request {
    Prepare(Signed),
    Deliver { deployment: String, signed: Signed },
}
record!(pub Attestation {reader:String, signed:Signed});

fn derived(path: &Path) -> Result<String> {
    public(&run(
        Command::new(SSH_KEYGEN)
            .args(["-y", "-P", "", "-f"])
            .arg(path),
        b"",
    )?)
}

fn hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
}
fn validate(d: &Delivery) -> Result<()> {
    let a = &d.assignment;
    check!(
        name(&a.service)
            && (a.protected == ["persist"] || a.protected == ["persist", "data"])
            && hex(&d.repository)
            && hex(&d.passphrase)
            && d.locator == format!("deployments/{}/repository", d.peer.deployment),
        "invalid delivery"
    );
    Ok(())
}
pub fn writer_key(deployment: &str) -> Result<(String, String)> {
    let tmp = tempfile::tempdir()?;
    let home = tmp.path();
    let key = home.join("writer");
    run(
        Command::new(SSH_KEYGEN)
            .args(["-q", "-t", "ed25519", "-C", deployment, "-N", "", "-f"])
            .arg(&key),
        b"",
    )?;
    let writer_public = public(&fs::read_to_string(key.with_extension("pub"))?)?;
    Ok((writer_public, String::from_utf8(read(key)?)?))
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
pub fn prepare(dir: &Path, host: &str, id: &str, admin: &str) -> Result<Peer> {
    check!(name(host) && name(id) && host != id, "invalid placement");
    let admin = public(admin)?;
    let _lock = locked(dir)?;
    let path = dir.join(id);
    if !path.try_exists()? {
        let tmp = tempfile::tempdir_in(dir)?;
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o700))?;
        let (writer, secret) = writer_key(id)?;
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
            && derived(&path.join("writer"))? == p.writer,
        "peer mismatch"
    );
    Ok(p)
}
pub fn accept(dir: &Path, signed: &Signed, admin: &str, host: &str, id: &str) -> Result<Signed> {
    let _lock = locked(dir)?;
    let peer: Peer = decode(&read(dir.join("peer"))?)?;
    check!(
        peer.admin == admin && peer.host == host && peer.deployment == id,
        "wrong destination"
    );
    let d: Delivery = verify(signed, DELIVERY, admin)?;
    validate(&d)?;
    let key = dir.join("writer");
    check!(
        d.peer == peer && derived(&key)? == peer.writer,
        "wrong peer"
    );
    let payload = encode(&d)?;
    let file = dir.join("binding");
    if !file.try_exists()? {
        atomic(dir, "binding", &payload)?;
    }
    check!(read(file)? == payload, "conflicting direct delivery");
    sign(key.to_str().ok_or("writer path")?, ACK, &digest(&payload))
}

const SOCKET: &str = "/run/infra-provision.sock";
const ETC: &str = "/etc/infrastructure";

fn receiver(state: &Path, etc: &Path, request: Request) -> Result<Vec<u8>> {
    let identity = fs::read_to_string(etc.join("identity"))?;
    let fields = identity.split_whitespace().collect::<Vec<_>>();
    let &["test", host, "incus", _, _] = fields.as_slice() else {
        return Err("expected test Incus host".into());
    };
    check!(
        name(host)
            && fs::read_to_string(etc.join("deployment"))?.trim() == host
            && fs::read_to_string(etc.join("role"))?.trim() == "incus",
        "wrong installation"
    );
    let admin = public(std::str::from_utf8(&read(etc.join("backup-admin.pub"))?)?)?;
    let writers = state.join("writers");
    match request {
        Request::Prepare(signed) => {
            let intent: Prepare = verify(&signed, PREPARE, &admin)?;
            let key = state.join("keys/reader");
            let reader = fs::read_to_string(state.join("keys/reader.pub"))?;
            check!(
                intent.host == host
                    && hex(&intent.nonce)
                    && intent.installation == digest(reader.as_bytes())
                    && derived(&key)? == public(&reader)?,
                "wrong installation pin"
            );
            let peer = prepare(&writers, host, &intent.deployment, &admin)?;
            let signed = sign(
                key.to_str().ok_or("reader path")?,
                RESPONSE,
                &Response {
                    peer,
                    nonce: intent.nonce,
                },
            )?;
            encode(&Attestation { reader, signed })
        }
        Request::Deliver { deployment, signed } => {
            check!(name(&deployment) && deployment != host, "bad deployment");
            encode(&accept(
                &writers.join(&deployment),
                &signed,
                &admin,
                host,
                &deployment,
            )?)
        }
    }
}

pub fn dispatch() -> Result<()> {
    let request = decode(&bytes(std::io::stdin())?)?;
    let reply = receiver(Path::new(STATE), Path::new(ETC), request)?;
    std::io::stdout().write_all(&reply)?;
    Ok(())
}

pub fn request() -> Result<()> {
    use std::{io::IsTerminal, net::Shutdown, os::unix::net::UnixStream};
    check!(
        !std::io::stdin().is_terminal(),
        "private request pipe required"
    );
    let input = bytes(std::io::stdin())?;
    let mut stream = UnixStream::connect(SOCKET)?;
    stream.write_all(&input)?;
    stream.shutdown(Shutdown::Write)?;
    let reply = bytes(stream).map_err(|_| "provisioning refused")?;
    std::io::stdout().write_all(&reply)?;
    Ok(())
}

// The operator compares this with the Mac's public key before authorizing once.
// Neither the socket nor the SSH user can create or replace this pin.
pub fn trust() -> Result<()> {
    use std::io::{BufRead, BufReader};
    let etc = Path::new(ETC);
    let pin = etc.join("backup-admin.pub");
    let reader = read(Path::new(STATE).join("keys/reader.pub"))?;
    let signer = public(std::str::from_utf8(&bytes(std::io::stdin())?)?)?;
    let fp = run(
        Command::new(SSH_KEYGEN).args(["-lf", "-"]),
        format!("{signer}\n").as_bytes(),
    )?;
    let mut tty = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/tty")?;
    writeln!(tty, "Compare this signer on the Mac: {}", fp.trim())?;
    writeln!(tty, "Type PAIR to pin this administrator:")?;
    let mut answer = String::new();
    BufReader::new(tty).read_line(&mut answer)?;
    check!(answer.trim() == "PAIR", "cancelled");
    let mut tmp = tempfile::NamedTempFile::new_in(etc)?;
    writeln!(tmp, "{signer}")?;
    tmp.as_file().sync_all()?;
    if !pin.try_exists()? {
        tmp.persist_noclobber(&pin)?;
        File::open(etc)?.sync_all()?;
    }
    check!(
        public(&fs::read_to_string(pin)?)? == signer,
        "administrator already pinned"
    );
    println!("Installation pin: {}", digest(&reader));
    Ok(())
}

pub fn init() -> Result<()> {
    identity()?;
    let dir = Path::new(STATE).join("writers");
    if !dir.try_exists()? {
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
    }
    let _lock = locked(&dir)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pinned_host_and_immutable_delivery() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::write(root.join("identity"), "test vm incus lab-vm -")?;
        fs::write(root.join("deployment"), "vm")?;
        fs::write(root.join("role"), "incus")?;
        fs::create_dir(root.join("keys"))?;
        reader_key(&root.join("keys"))?;
        fs::DirBuilder::new()
            .mode(0o700)
            .create(root.join("writers"))?;
        let (admin, private) = writer_key("admin")?;
        let key = root.join("admin");
        atomic(root, "admin", private.as_bytes())?;
        let key = key.to_str().unwrap();
        let reader = fs::read_to_string(root.join("keys/reader.pub"))?;
        let mut intent = Prepare {
            host: "vm".into(),
            deployment: "demo".into(),
            installation: digest(reader.as_bytes()),
            nonce: "a".repeat(64),
        };
        let issue = |i: &Prepare| receiver(root, root, Request::Prepare(sign(key, PREPARE, i)?));
        assert!(issue(&intent).is_err());
        fs::write(root.join("backup-admin.pub"), &admin)?;
        intent.host = "other".into();
        assert!(issue(&intent).is_err());
        intent.host = "vm".into();
        intent.deployment = "../bad".into();
        assert!(issue(&intent).is_err());
        intent.deployment = "demo".into();
        assert_eq!(root.join("writers").read_dir()?.count(), 0);
        let att: Attestation = decode(&issue(&intent)?)?;
        let proof: Response = verify(&att.signed, RESPONSE, &reader)?;
        assert!(proof.nonce == intent.nonce && proof.peer.admin == admin);
        let mut delivery = Delivery {
            peer: proof.peer,
            repository: "a".repeat(64),
            passphrase: "b".repeat(64),
            locator: "../bad".into(),
            assignment: Assignment {
                service: "reference".into(),
                protected: vec!["persist".into()],
            },
        };
        let send = |d: &Delivery| {
            receiver(
                root,
                root,
                Request::Deliver {
                    deployment: "demo".into(),
                    signed: sign(key, DELIVERY, d)?,
                },
            )
        };
        assert!(send(&delivery).is_err());
        let path = root.join("writers/demo/binding");
        assert!(!path.exists());
        delivery.locator = "deployments/demo/repository".into();
        let expected = encode(&delivery)?;
        for _ in 0..2 {
            let ack: String = verify(&decode(&send(&delivery)?)?, ACK, &delivery.peer.writer)?;
            assert_eq!(ack, digest(&expected));
        }
        delivery.passphrase = "c".repeat(64);
        assert!(send(&delivery).is_err());
        assert_eq!(read(&path)?, expected);
        Ok(())
    }
}
