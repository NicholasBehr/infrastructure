// Transport for synthetic installations. Readers and publishers have separate keys.
use super::*;

pub(super) struct Connection {
    endpoint: String,
    known: String,
    key: std::path::PathBuf,
    #[cfg(test)]
    proxy: Option<String>,
}

record!(Delivery { confirmed: String, pending: Option<String> });

impl Connection {
    pub(super) fn new(config: &Path, role: &str, key: &Path) -> Result<Self> {
        let endpoint = fs::read_to_string(config.join(role))?.trim().to_owned();
        let (user, server) = endpoint.split_once('@').ok_or("expected user@hostname")?;
        check!(
            name(user)
                && server.split('.').all(|s| !s.is_empty()
                    && s.len() <= 63
                    && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')),
            "invalid SFTP endpoint"
        );
        let known = config.join("known_hosts").canonicalize()?;
        let known = known.to_str().ok_or("invalid known_hosts path")?;
        check!(
            known
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"/._-+".contains(&c)),
            "unsafe known_hosts path"
        );
        Ok(Self {
            endpoint,
            known: known.to_string(),
            key: key.canonicalize()?,
            #[cfg(test)]
            proxy: None,
        })
    }

    fn batch(&self, dir: &Path, input: &str) -> Result<()> {
        let mut cmd = Command::new(env!("SFTP"));
        cmd.current_dir(dir)
            .args([
                "-q",
                "-F",
                "/dev/null",
                "-S",
                env!("SSH"),
                "-b",
                "-",
                "-oBatchMode=yes",
                "-oIdentitiesOnly=yes",
                "-oIdentityAgent=none",
                "-oStrictHostKeyChecking=yes",
                "-oUpdateHostKeys=no",
                "-oGlobalKnownHostsFile=/dev/null",
                "-oConnectTimeout=15",
                "-oServerAliveInterval=15",
                "-oServerAliveCountMax=2",
            ])
            .arg(format!("-oUserKnownHostsFile={}", self.known));
        #[cfg(test)]
        if let Some(proxy) = &self.proxy {
            cmd.arg(format!("-oProxyCommand={proxy}"));
        }
        cmd.arg("-i").arg(&self.key).arg(&self.endpoint);
        run(&mut cmd, input.as_bytes()).map_err(|_| "SFTP transfer failed")?;
        Ok(())
    }

    pub(super) fn fetch(&self, dir: &Path) -> Result<Vec<u8>> {
        let tmp = tempfile::tempdir_in(dir)?;
        self.batch(tmp.path(), "get bundle.json received\n")?;
        read(tmp.path().join("received"))
    }

    // One trusted publisher owns the directory. SFTP has no atomic compare-and-swap.
    pub(super) fn replace(
        &self,
        state: &Path,
        previous: Option<&str>,
        data: &[u8],
        expires: u64,
    ) -> Result<()> {
        let current = self.fetch(state)?;
        let observed = digest(&current);
        let target = digest(data);
        let receipt = state.join("delivery");
        let confirm = || {
            atomic(
                state,
                "delivery",
                &encode(&Delivery {
                    confirmed: target.clone(),
                    pending: None,
                })?,
            )
        };
        if current == data {
            return confirm();
        }
        // Readers can miss several local generations. A lost rename reply
        // leaves exactly two possible remote digests, both recorded locally.
        let expected = if receipt.try_exists()? {
            let old: Delivery = decode(&read(receipt)?)?;
            observed == old.confirmed || old.pending.as_ref() == Some(&observed)
        } else {
            previous == Some(observed.as_str())
        };
        check!(expected, "unexpected remote predecessor");
        atomic(
            state,
            "delivery",
            &encode(&Delivery {
                confirmed: observed,
                pending: Some(target.clone()),
            })?,
        )?;
        let tmp = tempfile::tempdir_in(state)?;
        fs::write(tmp.path().join("candidate"), data)?;
        let pending = format!("pending-{target}");
        self.batch(
            tmp.path(),
            &format!("put -f candidate {pending}\nget {pending} staged\n"),
        )?;
        check!(
            read(tmp.path().join("staged"))? == data,
            "staged readback failed"
        );
        check!(
            self.fetch(state)? == current && now()? < expires,
            "remote changed or lease expired"
        );
        self.batch(
            tmp.path(),
            &format!("rename {pending} bundle.json\nget bundle.json final\n"),
        )?;
        check!(
            read(tmp.path().join("final"))? == data,
            "remote readback failed"
        );
        confirm()
    }
}

#[cfg(all(test, target_os = "linux"))]
pub(super) fn exercise(state: &Path, host: &Path, initial: &[u8], removed: &[u8]) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let scratch = tempfile::tempdir()?;
    let dir = scratch.path();
    let base = dir.display();
    let meta = dir.metadata()?;
    assert_ne!(meta.uid(), 0);
    let shell = env::var("TEST_SHELL")?;
    let home = dir.join("remote");
    fs::create_dir(&home)?;
    fs::write(home.join("bundle.json"), initial)?;
    for file in ["server", "upload", "unrelated"] {
        run(
            Command::new(SSH_KEYGEN)
                .args(["-q", "-t", "ed25519", "-N", "", "-f"])
                .arg(dir.join(file)),
            b"",
        )?;
    }
    fs::write(
        dir.join("passwd"),
        format!("fixture:x:{}:{}::{base}:{shell}\n", meta.uid(), meta.gid()),
    )?;
    fs::write(dir.join("group"), format!("fixture:x:{}:\n", meta.gid()))?;
    fs::write(
        dir.join("sshd.conf"),
        format!(
            "HostKey {base}/server
AuthorizedKeysFile {base}/authorized_keys
PasswordAuthentication no
KbdInteractiveAuthentication no
AuthenticationMethods publickey
AllowUsers fixture
UsePAM no
Subsystem sftp internal-sftp
"
        ),
    )?;
    let reader = host.join("keys/reader");
    let read_key = fs::read_to_string(reader.with_extension("pub"))?;
    let write_key = fs::read_to_string(dir.join("upload.pub"))?;
    let access = format!("restrict,command=\"internal-sftp -d remote\" {write_key}");
    fs::write(
        dir.join("authorized_keys"),
        format!("{access}restrict,command=\"internal-sftp -R -d remote\" {read_key}"),
    )?;
    let proxy = format!("{} LD_PRELOAD={} NSS_WRAPPER_PASSWD={base}/passwd NSS_WRAPPER_GROUP={base}/group {} -i -e -f {base}/sshd.conf",env::var("TEST_ENV")?,env::var("TEST_NSS")?,env::var("TEST_SSHD")?);
    let pin = |file: &str| -> Result<()> {
        fs::write(
            dir.join("known_hosts"),
            format!("fixture.invalid {}", fs::read_to_string(dir.join(file))?),
        )?;
        Ok(())
    };
    pin("server.pub")?;
    fs::write(dir.join("reader"), "fixture@fixture.invalid")?;
    fs::write(dir.join("writer"), "fixture@fixture.invalid")?;
    let connection = |role: &str, key: &Path| -> Result<Connection> {
        let mut c = Connection::new(dir, role, key)?;
        c.proxy = Some(proxy.clone());
        Ok(c)
    };
    let input = connection("reader", &reader)?;
    let writer = connection("writer", &dir.join("upload"))?;
    let remote = home.join("bundle.json");
    assert_eq!(input.fetch(host)?, initial);
    assert!(connection("reader", &dir.join("unrelated"))?
        .fetch(host)
        .is_err());
    pin("unrelated.pub")?;
    assert!(input.fetch(host).is_err() && publish::upload(state, "vm", &writer).is_err());
    pin("server.pub")?;
    assert!(publish::upload(state, "vm", &input).is_err());
    assert_eq!(read(&remote)?, initial);
    fs::write(&remote, b"drift")?;
    assert!(publish::upload(state, "vm", &writer).is_err());
    assert_eq!(read(&remote)?, b"drift");
    fs::write(&remote, initial)?;
    // Interruption during upload leaves the old name intact.
    fs::write(
        home.join(format!("pending-{}", digest(removed))),
        b"partial",
    )?;
    assert_eq!(input.fetch(host)?, initial);
    publish::upload(state, "vm", &writer)?;
    let inode = remote.metadata()?.ino();
    publish::upload(state, "vm", &writer)?;
    assert_eq!(remote.metadata()?.ino(), inode);
    assert_eq!(input.fetch(host)?, removed);
    assert_eq!(fs::read_dir(&home)?.count(), 1);
    // Skip a local generation after an outage. Only the last confirmed
    // remote version, or the recorded in-flight rename, may be replaced.
    let path = |file: &str| state.join(file).display().to_string();
    let latest = encode(&renew(
        &path("withdraw"),
        &super::pin(&path("admin.pub"))?,
        4,
        &path("publisher"),
    )?)?;
    let skipped = digest(b"not delivered");
    writer.replace(state, Some(&skipped), &latest, now()? + 60)?;
    assert_eq!(input.fetch(host)?, latest);
    fs::write(&remote, initial)?;
    assert!(writer
        .replace(state, Some(&digest(initial)), &latest, now()? + 60)
        .is_err());
    fs::write(&remote, &latest)?;
    fs::write(dir.join("authorized_keys"), access)?;
    assert!(input.fetch(host).is_err());
    assert_eq!(writer.fetch(state)?, latest);
    Ok(())
}
