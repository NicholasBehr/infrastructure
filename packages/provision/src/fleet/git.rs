// Use a private object database. Never checkout or execute the published tree.
use super::*;
use std::path::PathBuf;
pub(super) struct Remote {
    db: tempfile::TempDir,
    origin: String,
    main: String,
    tags: BTreeMap<u64, String>,
}
fn command(dir: &Path, args: &[&str], body: &[u8]) -> Result<String> {
    let git = Path::new(env!("FLEET_GIT"));
    let mut cmd = Command::new(git);
    cmd.env_clear()
        .current_dir(dir)
        .env("PATH", git.parent().unwrap())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", dir)
        .env("GIT_ALLOW_PROTOCOL", "file")
        .args([
            "-c",
            "user.name=Test Fleet",
            "-c",
            "user.email=fleet@example.invalid",
            "-c",
            "gpg.format=ssh",
            "-c",
            &format!("gpg.ssh.program={SSH_KEYGEN}"),
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args);
    invoke(&mut cmd, body).map_err(|_| format!("git {} failed", args[0]).into())
}
fn tag(n: u64) -> String {
    format!("state/{n:020}")
}
impl Remote {
    pub(super) fn open(path: &str) -> Result<Self> {
        let db = tempfile::tempdir()?;
        let root = PathBuf::from(path).canonicalize()?;
        // Bundles are transport only. Git reads them in our private object
        // database and the same signed history and checkpoint rules apply.
        if root.is_file() {
            check!(
                root.metadata()?.len() <= 16 * 1024 * 1024,
                "oversized publication bundle"
            );
            command(
                db.path(),
                &["bundle", "list-heads", root.to_str().ok_or("bundle path")?],
                b"",
            )?;
        } else {
            check!(
                root.join("infrastructure-test-remote").is_file(),
                "disposable bare remote required"
            );
        }
        let origin = root.to_str().ok_or("remote path")?.to_owned();
        let list = command(
            db.path(),
            &[
                "ls-remote",
                "--refs",
                &origin,
                "refs/heads/main",
                "refs/tags/state/*",
            ],
            b"",
        )?;
        let mut main = String::new();
        let mut tags = BTreeMap::new();
        for line in list.lines() {
            let (oid, r) = line.split_once('\t').ok_or("invalid advertisement")?;
            if r == "refs/heads/main" {
                main = oid.to_owned();
                continue;
            }
            let n = r
                .strip_prefix("refs/tags/state/")
                .ok_or("unexpected ref")?
                .parse::<u64>()?;
            check!(
                n > 0
                    && r == format!("refs/tags/{}", tag(n))
                    && tags.insert(n, oid.into()).is_none(),
                "ambiguous publication"
            );
        }
        check!(
            matches!(main.len(), 40 | 64)
                && hex(&main, main.len())
                && tags.values().all(|s: &String| hex(s, main.len()))
                && tags.keys().copied().eq(1..=tags.len() as u64),
            "missing publication history or main"
        );
        command(
            db.path(),
            &[
                "init",
                "--bare",
                if main.len() == 64 {
                    "--object-format=sha256"
                } else {
                    "--object-format=sha1"
                },
            ],
            b"",
        )?;
        Ok(Self {
            db,
            origin,
            main,
            tags,
        })
    }
    fn git(&self, args: &[&str]) -> Result<String> {
        Ok(command(self.db.path(), args, b"")?.trim_end().into())
    }
    fn fetch(&self, r: &str) -> Result<()> {
        self.git(&[
            "fetch",
            "--no-tags",
            "--no-write-fetch-head",
            &self.origin,
            r,
        ])?;
        Ok(())
    }
    fn load(&self, n: u64, publisher: &str) -> Result<Snapshot> {
        let id = self.tags.get(&n).ok_or("missing generation")?;
        let name = tag(n);
        self.fetch(&format!("refs/tags/{name}"))?;
        let size = self.git(&["cat-file", "-s", id])?.parse::<usize>()?;
        check!(size <= LIMIT, "tag too large");
        let raw = command(self.db.path(), &["cat-file", "tag", id], b"")?;
        let (body, sig) = raw
            .rsplit_once("-----BEGIN SSH SIGNATURE-----")
            .ok_or("unsigned tag")?;
        let keyring = self.db.path().join("allowed");
        fs::write(&keyring, format!("fleet {publisher}\n"))?;
        fs::write(
            self.db.path().join("proof"),
            format!("-----BEGIN SSH SIGNATURE-----{sig}"),
        )?;
        run(
            Command::new(SSH_KEYGEN).current_dir(self.db.path()).args([
                "-Y", "verify", "-n", "git", "-I", "fleet", "-f", "allowed", "-s", "proof",
            ]),
            body.as_bytes(),
        )?;
        let (header, message) = body.split_once("\n\n").ok_or("invalid tag")?;
        let state: Snapshot = decode(message.as_bytes())?;
        check!(
            state.generation == n
                && state.previous.as_ref() == self.tags.get(&(n - 1))
                && hex(&state.revision, self.main.len())
                && header.starts_with(&format!(
                    "object {}\ntype commit\ntag {name}\ntagger ",
                    state.revision
                ))
                && header.lines().count() == 4
                && self.git(&["cat-file", "-t", &state.revision])? == "commit",
            "misdirected tag"
        );
        // Independently enforce the merge boundary even for a valid publisher.
        check!(
            self.enrollments(&state.revision)? == state.contents.enrollments,
            "tag enrollments differ from its commit"
        );
        Ok(state)
    }
    pub(super) fn check_main(&self, state: &Snapshot) -> Result<()> {
        // The publisher must be able to advance a stale tag after a merge.
        // Consumers may only use the old generation while grants are unchanged.
        if state.revision != self.main {
            self.fetch("refs/heads/main")?;
            self.descend(&state.revision, &self.main)?;
            check!(
                self.enrollments(&self.main)? == state.contents.enrollments,
                "unpublished enrollment change on main"
            );
        }
        Ok(())
    }
    fn descend(&self, from: &str, to: &str) -> Result<()> {
        self.git(&["merge-base", "--is-ancestor", from, to])?;
        Ok(())
    }
    pub(super) fn latest(
        &self,
        start: u64,
        floor: &str,
        admin: &str,
        publisher: &str,
    ) -> Result<(Snapshot, Map<Enrollment>, String)> {
        check!(
            admin != publisher && self.tags.get(&start).is_some_and(|v| v == floor),
            "publication rollback or checkpoint mismatch"
        );
        let mut state = self.load(start, publisher)?;
        let mut entries = state.validate(admin, None)?;
        for n in start + 1..=self.tags.len() as u64 {
            let next = self.load(n, publisher)?;
            self.descend(&state.revision, &next.revision)?;
            entries = next.validate(admin, Some(&state))?;
            state = next;
        }
        let oid = self.tags[&state.generation].clone();
        Ok((state, entries, oid))
    }
    pub(super) fn publish(
        &self,
        input: &str,
        key: &str,
        admin: &str,
        publisher: &str,
    ) -> Result<()> {
        let n = self.tags.len() as u64 + 1;
        let previous = self.tags.get(&(n - 1)).cloned();
        let old = previous
            .as_ref()
            .map(|id| self.latest(n - 1, id, admin, publisher))
            .transpose()?;
        self.fetch("refs/heads/main")?;
        let revision = self.main.clone();
        if let Some((last, _, _)) = &old {
            self.descend(&last.revision, &revision)?;
        }
        let state = Snapshot {
            schema: 1,
            repository: REPO.into(),
            project: "test".into(),
            revision,
            generation: n,
            previous,
            contents: decode(&read(input)?)?,
        };
        state.validate(admin, old.as_ref().map(|v| &v.0))?;
        let approved = self.enrollments(&self.main)?;
        check!(
            approved == state.contents.enrollments,
            "enrollments differ from main"
        );
        let name = tag(n);
        let key = Path::new(key).canonicalize()?;
        let key = key.to_str().ok_or("signing key path")?;
        let public = self.git_public(key)?;
        check!(
            public == publisher && admin != publisher,
            "wrong publishing identity"
        );
        let mut data = encode(&state)?;
        data.push(b'\n');
        command(
            self.db.path(),
            &[
                "tag",
                "-u",
                key,
                "--cleanup=verbatim",
                "-F",
                "-",
                &name,
                &self.main,
            ],
            &data,
        )?;
        let tagref = format!("refs/tags/{name}");
        let oid = self.git(&["rev-parse", &tagref])?;
        check!(
            self.git(&["cat-file", "-s", &oid])?.parse::<usize>()? <= LIMIT,
            "tag too large"
        );
        let current = Self::open(&self.origin)?;
        check!(
            current.main == self.main && current.tags == self.tags,
            "publication raced"
        );
        self.git(&["push", &self.origin, &format!("{tagref}:{tagref}")])?;
        let readback = Self::open(&self.origin)?;
        check!(
            readback.tags.get(&n) == Some(&oid) && readback.load(n, publisher)? == state,
            "publication readback mismatch"
        );
        println!("{n} {oid}");
        Ok(())
    }
    fn git_public(&self, key: &str) -> Result<String> {
        public(&run(
            Command::new(SSH_KEYGEN).args(["-y", "-P", "", "-f", key]),
            b"",
        )?)
    }
    pub(super) fn reserve(&self, key: &str, subjects: &[&str]) -> Result<()> {
        check!(
            !subjects.is_empty()
                && subjects.iter().all(|id| name(id))
                && subjects.iter().collect::<BTreeSet<_>>().len() == subjects.len(),
            "invalid batch"
        );
        self.fetch("refs/heads/main")?;
        let tree = self.git(&["rev-parse", &format!("{}^{{tree}}", self.main)])?;
        let mut nonce = [0; 32];
        File::open("/dev/urandom")?.read_exact(&mut nonce)?;
        let intent = json!({"repository":REPO,"project":"test","operation":digest(&nonce),"base":self.main,"subjects":subjects});
        let signed = sign(key, "infrastructure-test-reservation-v1", &intent)?;
        let commit = command(
            self.db.path(),
            &["commit-tree", &tree, "-p", &self.main],
            &encode(&signed)?,
        )?;
        let oid = commit.trim();
        self.git(&[
            "push",
            "--force-with-lease=refs/heads/provisioning:",
            &self.origin,
            &format!("{oid}:refs/heads/provisioning"),
        ])?;
        self.owned(oid)?;
        println!("{oid}");
        Ok(())
    }
    fn owned(&self, oid: &str) -> Result<()> {
        check!(
            hex(oid, self.main.len())
                && self.git(&[
                    "ls-remote",
                    "--refs",
                    &self.origin,
                    "refs/heads/provisioning"
                ])? == format!("{oid}\trefs/heads/provisioning"),
            "reservation changed"
        );
        Ok(())
    }
    fn enrollments(&self, commit: &str) -> Result<Map<Signed>> {
        let path = "enrollments/test.json";
        if self.git(&["ls-tree", commit, "--", path])?.is_empty() {
            return Ok(Map::new());
        }
        let spec = format!("{commit}:{path}");
        check!(
            self.git(&["cat-file", "-s", &spec])?.parse::<usize>()? <= LIMIT,
            "oversized enrollments"
        );
        decode(self.git(&["cat-file", "blob", &spec])?.as_bytes())
    }
    pub(super) fn inspect(&self, admin: &str) -> Result<()> {
        let (_, intent) = self.pending(admin)?;
        println!("{intent}");
        Ok(())
    }
    fn pending(&self, admin: &str) -> Result<(String, Value)> {
        let line = self.git(&[
            "ls-remote",
            "--refs",
            &self.origin,
            "refs/heads/provisioning",
        ])?;
        let (oid, _) = line.split_once('\t').ok_or("no reservation")?;
        self.fetch("refs/heads/provisioning")?;
        let msg = self.git(&["show", "-s", "--format=%B", oid])?;
        let intent: Value = verify(
            &decode(msg.as_bytes())?,
            "infrastructure-test-reservation-v1",
            admin,
        )?;
        check!(
            intent["repository"] == REPO
                && intent["project"] == "test"
                && intent["base"] == self.git(&["rev-parse", &format!("{oid}^")])?,
            "reservation mismatch"
        );
        self.owned(oid)?;
        Ok((oid.to_owned(), intent))
    }
    // Update only the reserved subjects. The client cannot merge or write main.
    pub(super) fn stage(&self, pin: &str, expected: &str, input: &str) -> Result<()> {
        let (oid, intent) = self.pending(pin)?;
        check!(
            oid == expected && intent["base"] == self.main,
            "stale batch"
        );
        let items: Map<Signed> = decode(&read(input)?)?;
        let mut records = self.enrollments(&self.main)?;
        let subjects: Vec<String> = serde_json::from_value(intent["subjects"].clone())?;
        check!(
            items.len() == subjects.len() && !items.is_empty(),
            "incomplete reservation"
        );
        for id in subjects {
            let item = items.get(&id).ok_or("unreserved enrollment")?;
            let e: Enrollment = verify(item, ENROLL, pin)?;
            check!(
                e.repository == REPO && e.subject == id && name(&id) && e.generation > 0,
                "invalid subject"
            );
            if let Some(prior) = records.get(&id) {
                let old: Enrollment = verify(prior, ENROLL, pin)?;
                check!(e.generation > old.generation, "stale enrollment");
            }
            records.insert(id, decode(&encode(item)?)?);
        }
        let blob = command(
            self.db.path(),
            &["hash-object", "-w", "--stdin"],
            &encode(&records)?,
        )?;
        self.git(&["read-tree", &self.main])?;
        self.git(&[
            "update-index",
            "--add",
            "--cacheinfo",
            "100644",
            blob.trim(),
            "enrollments/test.json",
        ])?;
        let tree = self.git(&["write-tree"])?;
        let commit = self.git(&[
            "commit-tree",
            &tree,
            "-p",
            &oid,
            "-m",
            "Submit verified test enrollments",
        ])?;
        self.git(&[
            "push",
            &format!("--force-with-lease=refs/heads/provisioning:{oid}"),
            &self.origin,
            &format!("{commit}:refs/heads/provisioning"),
        ])?;
        self.owned(&commit)?;
        println!("{commit}");
        Ok(())
    }
}
