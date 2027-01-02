use super::*;
use std::os::fd::AsRawFd;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    service: String,
    protected: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Writer {
    project: String,
    host: String,
    deployment: String,
    repository_id: String,
    assignment: Assignment,
    locator: String,
    private_key: String,
    passphrase: String,
}
pub(super) struct Repository {
    _secrets: [File; 2],
    cache: PathBuf,
    address: String,
    password: String,
    rsh: String,
}
fn digest(dir: &Path, names: &[&str]) -> Result<String> {
    let mut hash = Sha256::new();
    for name in names {
        let p = dir.join(name);
        require!(
            p.symlink_metadata()?.is_file() && p.metadata()?.len() > 0,
            "invalid archive member"
        );
        std::io::copy(&mut File::open(p)?, &mut hash)?;
    }
    Ok(format!("{:x}", hash.finalize()))
}
fn archive_project() -> &'static str {
    if cfg!(feature = "fixture") {
        "test"
    } else {
        PROJECT
    }
}
#[cfg(not(any(feature = "native-test", feature = "reference-test")))]
fn file_writer(dir: &Path, s: &Scope) -> Result<Writer> {
    let file = dir.join(format!("{}.json", s.deployment));
    let meta = file.symlink_metadata()?;
    require!(
        meta.is_file()
            && meta.uid() == fs::metadata("/proc/self")?.uid()
            && meta.mode() & 0o077 == 0,
        "unsafe writer credential"
    );
    Ok(serde_json::from_slice(&read(&file)?)?)
}

#[cfg(feature = "fixture")]
fn paired_writer(s: &Scope, host: &Endpoint) -> Result<Writer> {
    // Require the host's /run tmpfs, without a persistent overmount
    // at the credential directory. The fixture supplies a synthetic table.
    let table = fs::read_to_string(root().join("proc/self/mountinfo"))?;
    let mut mounts = table.lines().filter(|line| {
        matches!(
            line.split_whitespace().nth(4),
            Some("/run" | "/run/infrastructure-backup")
        )
    });
    let entry = mounts.next().ok_or("missing volatile writer mount")?;
    require!(
        mounts.next().is_none()
            && entry.split_whitespace().nth(4) == Some("/run")
            && entry
                .split_once(" - ")
                .is_some_and(|(_, fs)| fs.starts_with("tmpfs ")),
        "unsafe writer mount"
    );
    let state = root().join("var/lib/host-provision");
    #[cfg(feature = "fixture")]
    let identity = state.join("identity");
    #[cfg(feature = "native-test")]
    let identity = root().join("etc/infrastructure/identity");
    provision::with_writer(
        &state,
        &fs::read_to_string(identity)?,
        &s.deployment,
        &host.runtime_digest,
        |raw| Ok(serde_json::from_slice(raw)?),
    )
    .map_err(|_| "paired writer unavailable".into())
}

#[cfg(any(feature = "native-test", feature = "reference-test"))]
fn direct_writer(s: &Scope) -> Result<Writer> {
    let dir = root()
        .join("var/lib/host-provision/writers")
        .join(&s.deployment);
    require!(dir.canonicalize()? == dir, "unexpected writer path");
    for path in [
        dir.clone(),
        dir.join("writer"),
        dir.join("binding"),
        dir.join("peer"),
    ] {
        let meta = path.symlink_metadata()?;
        require!(
            meta.uid() == 0
                && meta.mode() & 0o077 == 0
                && if path == dir {
                    meta.is_dir()
                } else {
                    meta.is_file() && meta.nlink() == 1
                },
            "unsafe direct credential"
        );
    }
    let d: provision::Delivery = serde_json::from_slice(&read(&dir.join("binding"))?)?;
    require!(
        d.peer == serde_json::from_slice(&read(&dir.join("peer"))?)?
            && d.peer.admin == pin(&root().join("etc/infrastructure/backup-admin.pub"))?,
        "direct peer mismatch"
    );
    Ok(Writer {
        project: "test".into(),
        host: d.peer.host,
        deployment: d.peer.deployment,
        repository_id: d.repository,
        assignment: Assignment {
            service: d.assignment.service,
            protected: d.assignment.protected,
        },
        locator: d.locator,
        private_key: fs::read_to_string(dir.join("writer"))?,
        passphrase: d.passphrase,
    })
}
impl Repository {
    #[cfg(feature = "native-test")]
    pub(super) fn verify_writer(s: &Scope, host: &Endpoint, expected: &str) -> Result<()> {
        // Planning checks the local enrollment without contacting Borg.
        let (_, private_key) = Self::local_writer(s, host)?;
        require!(
            Self::fingerprint(&private_key)? == expected,
            "different writer"
        );
        Ok(())
    }

    #[cfg(any(feature = "native-test", feature = "reference-test"))]
    pub(super) fn writer_fingerprint(&self) -> Result<String> {
        Self::fingerprint(&self._secrets[0])
    }

    #[cfg(any(feature = "native-test", feature = "reference-test"))]
    fn fingerprint(private_key: &File) -> Result<String> {
        let key = format!(
            "/proc/{}/fd/{}",
            std::process::id(),
            private_key.as_raw_fd()
        );
        let public = provision::run(
            Command::new(env!("SSH_KEYGEN")).args(["-y", "-P", "", "-f", &key]),
            b"",
        )
        .map_err(|e| e.to_string())?;
        let public = provision::public(&public).map_err(|e| e.to_string())?;
        Ok(provision::digest(public.as_bytes()))
    }

    fn local_writer(s: &Scope, _host: &Endpoint) -> Result<(Writer, File)> {
        let dir = root().join("run/infrastructure-backup");
        #[cfg(any(feature = "native-test", feature = "reference-test"))]
        let writer = {
            private(&dir)?;
            direct_writer(s)?
        };
        #[cfg(feature = "fixture")]
        let writer = if _host.paired {
            private(&dir)?;
            paired_writer(s, _host)?
        } else {
            file_writer(&dir, s)?
        };
        #[cfg(not(any(
            feature = "native-test",
            feature = "fixture",
            feature = "reference-test"
        )))]
        let writer = file_writer(&dir, s)?;
        require!(
            writer.locator == format!("deployments/{}/repository", s.deployment)
                && hex(&writer.passphrase, 64)
                && writer
                    .private_key
                    .starts_with("-----BEGIN OPENSSH PRIVATE KEY-----"),
            "wrong writer"
        );
        let mut roles = vec!["persist"];
        if s.volumes.get("data").is_some_and(|v| v.backup) {
            roles.push("data");
        }
        require!(
            writer.project == archive_project()
                && writer.host == s.host
                && writer.deployment == s.deployment
                && writer.repository_id == s.repository_id
                && writer.assignment.service == s.service
                && writer.assignment.protected == roles,
            "writer does not cover the enrolled deployment"
        );
        let key = Self::anonymous(writer.private_key.as_bytes())?;
        Ok((writer, key))
    }
    // Unlink before writing. SSH reopens each file through the live
    // runner, so Borg need not inherit descriptors across exec.
    fn anonymous(bytes: &[u8]) -> Result<File> {
        let mut file = tempfile::tempfile_in(root().join("run/infrastructure-backup"))?;
        require!(file.metadata()?.nlink() == 0, "linked SSH credential");
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        file.write_all(bytes)?;
        Ok(file)
    }
    pub fn open(s: &Scope, host: &Endpoint) -> Result<Self> {
        let (writer, key) = Self::local_writer(s, host)?;
        let known = Self::anonymous(&host.known_hosts)?;
        let path = |f: &File| format!("/proc/{}/fd/{}", std::process::id(), f.as_raw_fd());
        require!(
            name(&host.user)
                && host.port != 0
                && (host.host.split('.').all(name)
                    || (cfg!(feature = "reference-test")
                        && host.host == "127.0.0.1"
                        && host.user == "fixture"
                        && host.port == 2222)),
            "invalid storage endpoint"
        );
        #[cfg(feature = "native-test")]
        require!(
            host.host == "localhost" && host.port == 2222 && host.user == "fixture",
            "unexpected lab endpoint"
        );
        let locator = writer.locator;
        #[cfg(feature = "reference-test")]
        let locator = if host.prefix.is_empty() {
            locator
        } else {
            format!("{}/{}", host.prefix, locator)
        };
        let address = format!(
            "ssh://{}@{}:{}/./{}",
            host.user, host.host, host.port, locator
        );
        let rsh=format!("{} -F /dev/null -oBatchMode=yes -oIdentitiesOnly=yes -oIdentityAgent=none -oStrictHostKeyChecking=yes -oGlobalKnownHostsFile=/dev/null -oUserKnownHostsFile={} -i {}",env!("SSH"),path(&known),path(&key));
        #[cfg(feature = "fixture")]
        let (address, rsh) = {
            require!(
                host.host == "fixture.invalid" && address.starts_with("ssh://"),
                "fixture requires local storage"
            );
            let proxy = root().join("ssh-pipe");
            if proxy.try_exists()? {
                // The fixture server is an isolated sshd -i process on pipes.
                // Never fall through to the network for a test repository.
                (address, format!("{rsh} -oProxyCommand={}", proxy.display()))
            } else {
                let path = root().join(locator);
                require!(
                    path.canonicalize()? == path
                        && fs::read_to_string(path.join("config"))?
                            .lines()
                            .any(|l| l == "append_only = 1"),
                    "unsafe test repository"
                );
                (path.to_str().ok_or("bad fixture path")?.to_owned(), rsh)
            }
        };
        #[cfg(feature = "reference-test")]
        let rsh = if host.port == 23 {
            format!("{rsh} -oConnectTimeout=15 -oServerAliveInterval=15 -oServerAliveCountMax=3")
        } else {
            rsh
        };
        let cache = root()
            .join("var/lib/incus-backup/clients")
            .join(&s.repository_id);
        private(&cache)?;
        let repo = Self {
            _secrets: [key, known],
            cache,
            address,
            password: writer.passphrase,
            rsh,
        };
        let status: Value = serde_json::from_slice(
            &repo.borg(Path::new("/"), &["info", "--json", &repo.address])?,
        )?;
        require!(
            status["repository"]["id"] == s.repository_id
                && status["encryption"]["mode"] == "repokey-blake2",
            "wrong Borg identity or encryption"
        );
        Ok(repo)
    }
    fn spawn(&self, dir: &Path, args: &[&str]) -> Result<std::process::Child> {
        let mut child = Command::new(env!("BORG"))
            .env_clear()
            .env("HOME", &self.cache)
            .env("BORG_BASE_DIR", &self.cache)
            .env("BORG_RSH", &self.rsh)
            .env("BORG_PASSPHRASE_FD", "0")
            .env("LC_ALL", "C.UTF-8")
            .current_dir(dir)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        child
            .stdin
            .take()
            .unwrap()
            .write_all(self.password.as_bytes())?;
        Ok(child)
    }
    fn borg(&self, dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
        let out = self.spawn(dir, args)?.wait_with_output()?;
        if !out.status.success() {
            return Err(format!("Borg {} failed", args[0]).into());
        }
        Ok(out.stdout)
    }
    fn archive(&self, dir: &Path, id: &str, files: &[&str]) -> Result<()> {
        let target = format!("{}::{id}", self.address);
        let mut args = vec!["create", "--files-cache=disabled", &target];
        args.extend(files);
        self.borg(dir, &args)?;
        Ok(())
    }
    // Read each member directly into the digest. No restored copy or archive
    // file names are materialized on the host.
    fn readback(&self, dir: &Path, id: &str, files: &[&str]) -> Result<String> {
        let target = format!("{}::{id}", self.address);
        let mut hash = Sha256::new();
        for file in files {
            let mut child = self.spawn(dir, &["extract", "--stdout", &target, file])?;
            let bytes = std::io::copy(
                &mut child.stdout.take().ok_or("missing Borg output")?,
                &mut hash,
            );
            let status = child.wait()?;
            require!(
                status.success() && bytes? > 0,
                "Borg readback failed or empty"
            );
        }
        Ok(format!("{:x}", hash.finalize()))
    }
    pub fn image(&self, dir: &Path, fp: &str) -> Result<()> {
        let id = format!("image-{fp}");
        let list: Value =
            serde_json::from_slice(&self.borg(dir, &["list", "--json", &self.address])?)?;
        let files = ["image", "image.root"];
        if !list["archives"]
            .as_array()
            .ok_or("missing archive inventory")?
            .iter()
            .any(|a| a["name"] == id)
        {
            let tmp = tempfile::tempdir_in(dir)?;
            incus(&[
                "image",
                "export",
                &format!("local:{fp}"),
                tmp.path()
                    .join("image")
                    .to_str()
                    .ok_or("invalid staging path")?,
                "--project",
                PROJECT,
                "--quiet",
            ])?;
            require!(
                digest(tmp.path(), &files)? == fp,
                "image export fingerprint mismatch"
            );
            self.archive(tmp.path(), &id, &files)?;
        }
        require!(
            self.readback(dir, &id, &files)? == fp,
            "image recovery mismatch"
        );
        Ok(())
    }
    pub fn publish(
        &self,
        dir: &Path,
        point: &str,
        mut manifest: Value,
        files: &[String],
    ) -> Result<String> {
        let parts: Vec<_> = files.iter().map(String::as_str).collect();
        for path in &parts {
            manifest["sha256"][*path] = json!(digest(dir, &[path])?);
        }
        let data = format!("streams-{point}");
        self.archive(dir, &data, &parts)?;
        {
            for path in &parts {
                require!(
                    manifest["sha256"][*path] == self.readback(dir, &data, &[path])?,
                    "stream recovery mismatch"
                );
            }
        }
        // The fixture simulates the production Incus API, but its exported
        // recovery material must stay inside the disposable test trust domain.
        manifest["project"] = json!(archive_project());
        manifest["scope"]["project"] = json!(archive_project());
        manifest["archive"] = json!(data);
        let bytes = serde_json::to_vec(&manifest)?;
        fs::write(dir.join("recovery.json"), &bytes)?;
        self.archive(dir, point, &["recovery.json"])?;
        let expected = format!("{:x}", Sha256::digest(&bytes));
        require!(
            self.readback(dir, point, &["recovery.json"])? == expected,
            "manifest recovery mismatch"
        );
        Ok(expected)
    }
}
