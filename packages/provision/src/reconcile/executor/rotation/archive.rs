// The lab ledger contains disposable append-only Borg repositories only.
use super::*;
const PARTS: [&str; 2] = ["metadata.tar.xz", "rootfs.tar.xz"];
fn hash(dir: &Path, files: &[&str]) -> Result<String> {
    let mut h = Sha256::new();
    for f in files {
        let mut input = File::open(dir.join(f))?;
        std::io::copy(&mut input, &mut h)?;
    }
    Ok(format!("{:x}", h.finalize()))
}
pub(super) fn fingerprint(dir: &Path) -> Result<String> {
    hash(dir, &PARTS)
}

#[derive(Deserialize)]
struct Writer {
    passphrase: String,
    locator: String,
}
pub(super) struct Repository {
    path: String,
    passphrase: String,
    id: String,
}
impl Repository {
    pub(super) fn open(dir: &Path, id: &str, grant: &Grant) -> Result<Self> {
        let w: Writer = decode(
            grant
                .writer
                .strip_prefix("test-")
                .ok_or("missing writer")?
                .as_bytes(),
        )?;
        check!(
            w.locator == format!("deployments/{id}/repository"),
            "wrong repository locator"
        );
        let root = dir.canonicalize()?;
        let path = root
            .parent()
            .ok_or("missing lab directory")?
            .join("ledger")
            .join(w.locator);
        check!(
            path.canonicalize()? == path
                && fs::read_to_string(path.join("config"))?
                    .lines()
                    .any(|line| line == "append_only = 1"),
            "expected local append-only test repository"
        );
        let repo = Self {
            path: path.to_str().ok_or("invalid lab path")?.into(),
            passphrase: w.passphrase,
            id: grant
                .repository
                .strip_prefix("test-")
                .ok_or("invalid repository")?
                .into(),
        };
        repo.exists("probe")?
            .then_some(repo)
            .ok_or("missing enrollment archive".into())
    }
    fn borg(&self, dir: &Path, args: &[&str]) -> Result<Vec<u8>> {
        let home = tempfile::tempdir()?;
        let mut child = Command::new(env!("BORG"))
            .env_clear()
            .env("HOME", home.path())
            .env("BORG_BASE_DIR", home.path())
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
            .write_all(self.passphrase.as_bytes())?;
        let out = child.wait_with_output()?;
        if !out.status.success() {
            return Err(format!("test Borg {} failed", args[0]).into());
        }
        Ok(out.stdout)
    }
    fn exists(&self, name: &str) -> Result<bool> {
        let data: Value = decode(&self.borg(Path::new("."), &["list", "--json", &self.path])?)?;
        check!(
            data["repository"]["id"] == self.id,
            "Borg repository ID mismatch"
        );
        Ok(data["archives"]
            .as_array()
            .ok_or("missing archives")?
            .iter()
            .any(|a| a["name"] == name))
    }
    fn create(&self, dir: &Path, name: &str, files: &[&str]) -> Result<()> {
        let dest = format!("{}::{name}", self.path);
        let mut args = vec!["create", &dest];
        args.extend_from_slice(files);
        self.borg(dir, &args)?;
        Ok(())
    }
    fn extract(&self, name: &str, files: &[&str]) -> Result<tempfile::TempDir> {
        let dest = tempfile::tempdir()?;
        let src = format!("{}::{name}", self.path);
        let mut args = vec!["extract", &src];
        args.extend_from_slice(files);
        self.borg(dest.path(), &args)?;
        for file in files {
            check!(
                dest.path().join(file).symlink_metadata()?.is_file(),
                "missing archived file"
            );
        }
        Ok(dest)
    }
    pub(super) fn image(&self, src: &str, expected: &str) -> Result<()> {
        let name = format!("image-{expected}");
        if !self.exists(&name)? {
            let tmp = tempfile::tempdir()?;
            for f in PARTS {
                fs::copy(Path::new(src).join(f), tmp.path().join(f))?;
            }
            check!(fingerprint(tmp.path())? == expected, "untrusted image");
            self.create(tmp.path(), &name, &PARTS)?;
        }
        check!(
            fingerprint(self.extract(&name, &PARTS)?.path())? == expected,
            "image readback failed"
        );
        Ok(())
    }
}

fn export(trial: &Trial<'_>, v: &Volume, role: &str, label: &str, dest: &Path) -> Result<()> {
    let source = format!("lab-test:{}/{}-{role}/{label}", v.pool, trial.id);
    let copy = format!("{}-{role}-{label}", trial.id);
    let pool = format!("lab-test:{}", v.pool);
    let lab = trial.lab;
    // A copy left by an interrupted command cannot prove its own provenance.
    check!(
        lab.volume(v, &copy)?.is_none(),
        "inspect leftover snapshot copy before retry"
    );
    {
        lab.call(
            &[
                "storage",
                "volume",
                "copy",
                &source,
                &format!("{pool}/{copy}"),
                "--project",
                "test",
            ],
            b"",
        )?;
    }
    let check_copy = || -> Result<()> {
        let vol = lab.volume(v, &copy)?.ok_or("missing snapshot copy")?;
        verify_volume(&vol, v, &trial.journal.operation, &trial.guest.name, false)
    };
    check_copy()?;
    lab.call(
        &[
            "storage",
            "volume",
            "export",
            &pool,
            &copy,
            dest.to_str().ok_or("bad export path")?,
            "--volume-only",
            "--compression",
            "none",
            "--project",
            "test",
        ],
        b"",
    )?;
    check_copy()?;
    lab.call(
        &[
            "storage",
            "volume",
            "delete",
            &pool,
            &copy,
            "--project",
            "test",
        ],
        b"",
    )?;
    Ok(())
}
pub(super) fn backup(
    trial: &Trial<'_>,
    repo: &Repository,
    label: &str,
    set: &Snapshots,
    image: &str,
) -> Result<()> {
    let name = format!("{}-{label}", trial.id);
    let receipt = format!("{name}.manifest");
    let files = members(trial.guest);
    let metadata = metadata(trial, repo, &name, set, image);
    if !repo.exists(&name)? {
        let tmp = tempfile::tempdir()?;
        let mut hashes = BTreeMap::new();
        for (role, v) in volumes(trial.guest) {
            if v.backup == Some(false) {
                continue;
            }
            let file = format!("{role}.tar");
            export(trial, v, role, label, &tmp.path().join(&file))?;
            hashes.insert(file.clone(), hash(tmp.path(), &[&file])?);
        }
        trial.validate_set(label, set)?;
        let manifest = encode(&json!({"metadata":metadata,"sha256":hashes}))?;
        atomic(tmp.path(), "recovery.json", &manifest)?;
        atomic(trial.dir, &receipt, &manifest)?;
        repo.create(tmp.path(), &name, &files)?;
    }
    verify(trial, repo, label, set, image)
}
fn members(guest: &Guest) -> Vec<&'static str> {
    let mut files = vec!["recovery.json", "persist.tar"];
    if guest
        .volumes
        .data
        .as_ref()
        .is_some_and(|v| v.backup == Some(true))
    {
        files.push("data.tar");
    }
    files
}
fn metadata(
    trial: &Trial<'_>,
    repo: &Repository,
    name: &str,
    set: &Snapshots,
    image: &str,
) -> Value {
    json!({"schema":1,"project":"test","deployment":trial.id,"repository":repo.id,
        "binding":trial.journal.binding,"image":image,"snapshots":set,"archive":name})
}
pub(super) fn verify(
    trial: &Trial<'_>,
    repo: &Repository,
    label: &str,
    set: &Snapshots,
    image: &str,
) -> Result<()> {
    let name = format!("{}-{label}", trial.id);
    let receipt = format!("{name}.manifest");
    let metadata = metadata(trial, repo, &name, set, image);
    let files = members(trial.guest);
    let restored = repo.extract(&name, &files)?;
    let actual = read(restored.path().join("recovery.json"))?;
    let manifest: Value = decode(&actual)?;
    check!(
        actual == read(trial.dir.join(receipt))? && manifest["metadata"] == metadata,
        "recovery metadata mismatch"
    );
    for file in &files[1..] {
        check!(
            manifest["sha256"][file] == hash(restored.path(), &[file])?,
            "volume archive readback failed"
        );
    }
    Ok(())
}

#[test]
fn protection_is_independent_of_snapshot_scope() -> Result<()> {
    let mut r: Runtime = serde_json::from_value(fixture())?;
    let guest = r.guests.get_mut("first").unwrap();
    guest.volumes.data = Some(Volume {
        pool: "bulk".into(),
        size: 128,
        backup: Some(false),
    });
    assert_eq!(volumes(guest).count(), 2);
    assert_eq!(members(guest), ["recovery.json", "persist.tar"]);
    guest.volumes.data.as_mut().unwrap().backup = Some(true);
    assert_eq!(members(guest), ["recovery.json", "persist.tar", "data.tar"]);
    Ok(())
}

#[test]
fn encrypted_image_roundtrip() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let path = dir.join("repository").display().to_string();
    let mut repo = Repository {
        path,
        passphrase: random()?,
        id: String::new(),
    };
    repo.borg(
        dir,
        &[
            "init",
            "--encryption=repokey-blake2",
            "--append-only",
            &repo.path,
        ],
    )?;
    let info: Value = decode(&repo.borg(dir, &["list", "--json", &repo.path])?)?;
    repo.id = info["repository"]["id"].as_str().unwrap().into();
    fs::write(dir.join(PARTS[0]), b"metadata")?;
    fs::write(dir.join(PARTS[1]), b"rootfs")?;
    let expected = digest(b"metadatarootfs");
    let src = dir.to_str().unwrap();
    assert!(repo.image(src, &digest(b"other")).is_err());
    repo.image(src, &expected)?;
    fs::remove_file(dir.join(PARTS[1]))?;
    repo.image(src, &expected)?;
    repo.id = "wrong".into();
    assert!(repo.image(src, &expected).is_err());
    Ok(())
}
