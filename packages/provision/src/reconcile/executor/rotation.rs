// One offline, data-compatible reference upgrade. Neither root can reach a network.
use super::*;
mod archive;
use archive::Repository;
#[derive(Serialize, Deserialize, PartialEq, Clone, Copy, Debug)]
enum Step {
    Quiesce,
    PreBackup,
    PostCapture,
    PostBackup,
    Committed,
    Reverting,
    Reverted,
}
type Snapshots = BTreeMap<String, String>;
record!(Transaction {
    operation: String,
    binding: String,
    candidate: String,
    step: Step,
    pre: Snapshots,
    post: Snapshots
});
struct Trial<'a> {
    lab: &'a Lab<'a>,
    dir: &'a Path,
    guest: &'a Guest,
    id: &'a str,
    journal: &'a Journal,
    candidate: String,
    target: String,
    file: String,
}
impl Trial<'_> {
    fn save(&self, tx: &Transaction) -> Result<()> {
        self.lab.check()?;
        atomic(self.dir, &self.file, &encode(tx)?)?;
        println!("{} {:?}", self.id, tx.step);
        Ok(())
    }
    fn inspect(&self) -> Result<(String, String)> {
        let raw = self
            .lab
            .instance(self.id, self.guest)?
            .ok_or("missing reference instance")?;
        let image = raw["expanded_config"]["volatile.base_image"]
            .as_str()
            .ok_or("missing root identity")?
            .to_owned();
        check!(
            image == IMAGE.trim() || image == self.candidate,
            "unexpected root"
        );
        let i = owned(raw, self.guest, self.id, &self.journal.operation, &image)?;
        check!(
            matches!(i.compare(self.id, self.guest), "running" | "stopped"),
            "unexpected lifecycle state"
        );
        for (role, v) in volumes(self.guest) {
            let vol = self
                .lab
                .volume(v, &format!("{}-{role}", self.id))?
                .ok_or("missing volume")?;
            verify_volume(&vol, v, &self.journal.operation, &self.guest.name, true)?;
        }
        Ok((image, i.status))
    }
    fn ensure_images(&self) -> Result<()> {
        let images: Vec<Value> = self.lab.json(&[
            "image",
            "list",
            "lab-test:",
            "--project",
            "test",
            "--format",
            "json",
        ])?;
        for fp in [IMAGE.trim(), self.candidate.as_str()] {
            check!(
                images
                    .iter()
                    .any(|i| i["fingerprint"] == fp && i["type"] == "container"),
                "import both pinned test images before rotation"
            );
        }
        Ok(())
    }
    fn stop(&self, expected: &str) -> Result<()> {
        let (image, status) = self.inspect()?;
        check!(image == expected, "wrong shutdown root");
        if status == "Running" {
            self.lab.call(
                &["stop", &self.target, "--project", "test", "--timeout", "45"],
                b"",
            )?;
        }
        check!(
            self.inspect()? == (expected.to_owned(), "Stopped".into()),
            "shutdown failed"
        );
        Ok(())
    }
    fn health(&self, image: &str) -> Result<()> {
        let mut ready: Journal = decode(&encode(self.journal)?)?;
        execute(
            self.lab,
            self.guest,
            self.id,
            &mut ready,
            |_| Err("unexpected enrollment".into()),
            self.dir,
            false,
            image,
        )?;
        let mut args = vec![
            "exec",
            self.target.as_str(),
            "--project",
            "test",
            "-T",
            "--",
            "/run/current-system/sw/bin/test",
        ];
        if image != self.candidate {
            args.push("!");
        }
        args.extend(["-f", "/etc/reference-generation"]);
        self.lab.call(&args, b"")?;
        Ok(())
    }
    fn switch(&self, to: &str) -> Result<()> {
        let (image, status) = self.inspect()?;
        if image != to {
            check!(
                status == "Stopped",
                "root replacement requires graceful shutdown"
            );
            self.lab.call(
                &[
                    "rebuild",
                    &format!("lab-test:{to}"),
                    &self.target,
                    "--project",
                    "test",
                ],
                b"",
            )?;
            check!(
                self.inspect()? == (to.to_owned(), "Stopped".into()),
                "rebuilt root mismatch"
            );
        }
        self.health(to)
    }
    fn snapshot(&self, role: &str, v: &Volume, label: &str) -> Result<Option<String>> {
        let source = format!("{}-{role}", self.id);
        let items: Vec<Value> = self.lab.json(&[
            "storage",
            "volume",
            "snapshot",
            "list",
            &format!("lab-test:{}", v.pool),
            &source,
            "--project",
            "test",
            "--format",
            "json",
        ])?;
        let Some(item) = items
            .iter()
            .find(|x| x["name"] == format!("{source}/{label}"))
        else {
            return Ok(None);
        };
        check!(
            item["config"][OP] == self.journal.operation
                && item["created_at"].is_string()
                && item["expires_at"].is_null(),
            "wrong or expiring snapshot"
        );
        Ok(Some(digest(&encode(item)?)))
    }
    fn capture(&self, image: &str, label: &str) -> Result<Snapshots> {
        // A resumed capture may only extend a continuously stopped set.
        if self.inspect()?.1 == "Running" {
            for (role, volume) in volumes(self.guest) {
                check!(
                    self.snapshot(role, volume, label)?.is_none(),
                    "guest restarted during capture"
                );
            }
        }
        self.stop(image)?;
        let mut set = Snapshots::new();
        for (role, v) in volumes(self.guest) {
            if self.snapshot(role, v, label)?.is_none() {
                self.lab.call(
                    &[
                        "storage",
                        "volume",
                        "snapshot",
                        "create",
                        &format!("lab-test:{}", v.pool),
                        &format!("{}-{role}", self.id),
                        label,
                        "--project",
                        "test",
                    ],
                    b"",
                )?;
            }
            set.insert(
                role.to_string(),
                self.snapshot(role, v, label)?
                    .ok_or("snapshot creation failed")?,
            );
        }
        check!(
            self.inspect()? == (image.to_owned(), "Stopped".into()),
            "interrupted shutdown set"
        );
        Ok(set)
    }
    fn validate_set(&self, label: &str, set: &Snapshots) -> Result<()> {
        for (role, v) in volumes(self.guest) {
            check!(
                set.contains_key(role) && self.snapshot(role, v, label)?.as_ref() == set.get(role),
                "snapshot identity changed"
            );
        }
        Ok(())
    }
    fn overlap(
        &self,
        repo: &Repository,
        label: &str,
        set: &Snapshots,
        from: &str,
        to: &str,
    ) -> Result<()> {
        self.validate_set(label, set)?;
        let outcome = std::thread::scope(|scope| -> Result<()> {
            let upload = scope
                .spawn(|| archive::backup(self, repo, label, set, from).map_err(|e| e.to_string()));
            let boot = self.switch(to);
            let backup = upload.join().map_err(|_| "archive worker interrupted")?;
            boot?;
            backup?;
            self.validate_set(label, set)
        });
        if outcome.is_err() && self.inspect()?.0 == to {
            self.stop(to)?;
        }
        outcome
    }
}

pub(super) fn run_transaction(
    lab: &Lab<'_>,
    dir: &Path,
    g: &Guest,
    id: &str,
    j: &Journal,
    grant: &Grant,
    mode: &str,
) -> Result<()> {
    let trial = Trial {
        lab,
        dir,
        guest: g,
        id,
        journal: j,
        candidate: archive::fingerprint(Path::new(env!("CANDIDATE")))?,
        target: format!("lab-test:{}", g.name),
        file: format!("rotation-{id}.json"),
    };
    let path = dir.join(&trial.file);
    let mut tx = if path.try_exists()? {
        let saved: Transaction = decode(&read(path)?)?;
        check!(
            saved.binding == j.binding
                && saved.candidate == trial.candidate
                && saved.operation == j.operation,
            "wrong rotation journal"
        );
        saved
    } else {
        check!(
            mode == "rotate" && trial.inspect()?.0 == IMAGE.trim(),
            "rotation requires original root"
        );
        trial.health(IMAGE.trim())?;
        Transaction {
            operation: j.operation.clone(),
            binding: j.binding.clone(),
            candidate: trial.candidate.clone(),
            step: Step::Quiesce,
            pre: Snapshots::new(),
            post: Snapshots::new(),
        }
    };
    if matches!(mode, "prepare" | "execute") {
        let image = match tx.step {
            Step::Committed => trial.candidate.as_str(),
            Step::Reverted => IMAGE.trim(),
            _ => return Err("resume rotation or rollback first".into()),
        };
        check!(trial.inspect()?.0 == image, "unexpected active root");
        return if mode == "execute" {
            trial.health(image)
        } else {
            Ok(())
        };
    }
    check!(
        tx.operation.len() == 64 && tx.operation.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid operation id"
    );
    let pre = format!("pre-{}", &tx.operation[..16]);
    let post = format!("post-{}", &tx.operation[..16]);
    if mode == "rollback" {
        check!(tx.step != Step::Quiesce, "no complete capture");
        trial.validate_set(&pre, &tx.pre)?;
        if tx.step == Step::Reverted {
            return trial.health(IMAGE.trim());
        }
        tx.step = Step::Reverting;
        trial.save(&tx)?;
        let current = trial.inspect()?.0;
        trial.stop(&current)?;
        // The two reference roots share one data format. Never rewind the volumes.
        trial.switch(IMAGE.trim())?;
        tx.step = Step::Reverted;
        return trial.save(&tx);
    }
    check!(
        !matches!(tx.step, Step::Reverting | Step::Reverted),
        "rollback blocks automatic retry"
    );
    trial.ensure_images()?;
    let repo = Repository::open(dir, id, grant)?;
    if tx.step == Step::Quiesce {
        repo.image(env!("ORIGINAL"), IMAGE.trim())?;
        repo.image(env!("CANDIDATE"), &trial.candidate)?;
        trial.save(&tx)?;
        tx.pre = trial.capture(IMAGE.trim(), &pre)?;
        tx.step = Step::PreBackup;
        trial.save(&tx)?;
    }
    if tx.step == Step::PreBackup {
        trial.overlap(&repo, &pre, &tx.pre, IMAGE.trim(), &trial.candidate)?;
        tx.step = Step::PostCapture;
        trial.save(&tx)?;
    }
    if tx.step == Step::PostCapture {
        tx.post = trial.capture(&trial.candidate, &post)?;
        tx.step = Step::PostBackup;
        trial.save(&tx)?;
    }
    if tx.step == Step::PostBackup {
        trial.overlap(&repo, &post, &tx.post, &trial.candidate, &trial.candidate)?;
        trial.validate_set(&pre, &tx.pre)?;
        tx.step = Step::Committed;
        return trial.save(&tx);
    }
    // A repeated request audits both recovery points without creating new ones.
    trial.validate_set(&pre, &tx.pre)?;
    trial.validate_set(&post, &tx.post)?;
    archive::verify(&trial, &repo, &pre, &tx.pre, IMAGE.trim())?;
    archive::verify(&trial, &repo, &post, &tx.post, &trial.candidate)?;
    trial.health(&trial.candidate)
}
