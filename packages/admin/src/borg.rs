use super::*;
fn borg(home: &Path, password: &str, args: &[&str]) -> Result<String> {
    let mut cmd = Command::new(env!("BORG"));
    cmd.env_clear()
        .env("HOME", home)
        .env("BORG_BASE_DIR", home)
        .env("BORG_PASSPHRASE_FD", "0")
        .env("LC_ALL", "C.UTF-8")
        .current_dir(home)
        .args(args);
    invoke(&mut cmd, password.as_bytes())
        .map_err(|_| format!("local Borg {} failed", args[0]).into())
}
fn id(home: &Path, password: &str, target: &str) -> Result<String> {
    let list: Value = decode(borg(home, password, &["list", "--json", target])?.as_bytes())?;
    let id = list["repository"]["id"]
        .as_str()
        .ok_or("missing repository ID")?;
    check!(
        id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()),
        "bad repository ID"
    );
    Ok(id.into())
}
#[cfg(feature = "legacy-fixture")]
pub use provision::direct::writer_key;
#[cfg(feature = "legacy-fixture")]
pub fn create_legacy(
    dir: &Path,
    host: &str,
    deployment: &str,
    assignment: &Assignment,
    cfg: &Config,
) -> Result<()> {
    let mut r = create(dir, deployment, assignment)?;
    let (writer, private) = writer_key(deployment)?;
    encrypt(dir, "writer.age", &cfg.recipient, private.as_bytes())?;
    r.schema = 1;
    r.host = host.into();
    r.writer_public = writer;
    encrypt(dir, "recovery.age", &cfg.recipient, &encode(&r)?)
}

pub fn create(dir: &Path, deployment: &str, assignment: &Assignment) -> Result<Recovery> {
    let tmp = tempfile::tempdir()?;
    let home = tmp.path();
    let passphrase = random()?;
    let repo = dir.join("repository");
    let target = repo.to_str().ok_or("bad repository path")?;
    let call = |args: &[&str]| borg(home, &passphrase, args);
    call(&[
        "init",
        "--encryption=repokey-blake2",
        "--append-only",
        target,
    ])?;
    let probe = random()?;
    fs::write(home.join("probe"), &probe)?;
    call(&["create", &format!("{target}::probe"), "probe"])?;
    check!(
        repo.join("transactions").is_file(),
        "missing append-only log"
    );
    let r = Recovery {
        schema: 2,
        project: "test".into(),
        host: String::new(),
        deployment: deployment.into(),
        assignment: decode(&encode(assignment)?)?,
        operation: random()?,
        repository: id(home, &passphrase, target)?,
        locator: format!("deployments/{deployment}/repository"),
        encryption: "repokey-blake2".into(),
        key_export: call(&["key", "export", target, "-"])?,
        writer_public: String::new(),
        passphrase,
        probe,
    };
    Ok(r)
}
fn copy(from: &Path, to: &Path) -> Result<()> {
    check!(
        from.symlink_metadata()?.is_dir(),
        "expected repository directory"
    );
    fs::create_dir(to)?;
    for f in fs::read_dir(from)? {
        let f = f?;
        let dst = to.join(f.file_name());
        if f.file_type()?.is_dir() {
            copy(&f.path(), &dst)?;
        } else {
            check!(f.file_type()?.is_file(), "unexpected repository entry");
            fs::copy(f.path(), dst)?;
        }
    }
    Ok(())
}
// Prove that the exported key works without relying on the repository's embedded key.
pub fn recover(r: &Recovery, repo: &Path) -> Result<()> {
    verified_copy(r, repo)?;
    Ok(())
}
fn verified_copy(r: &Recovery, repo: &Path) -> Result<tempfile::TempDir> {
    check!(
        matches!(r.schema, 1 | 2)
            && r.project == "test"
            && name(&r.deployment)
            && r.encryption == "repokey-blake2"
            && r.key_export
                .starts_with(&format!("BORG_KEY {}\n", r.repository)),
        "wrong recovery record"
    );
    let tmp = tempfile::tempdir()?;
    let home = tmp.path();
    let dest = home.join("copy");
    copy(repo, &dest)?;
    let config = dest.join("config");
    let mut stripped = String::new();
    let mut skip = false;
    let mut found = false;
    for line in fs::read_to_string(&config)?.lines() {
        if line.starts_with("key =") {
            found = true;
            skip = true;
            continue;
        }
        if skip && line.starts_with(char::is_whitespace) {
            continue;
        }
        skip = false;
        stripped.push_str(line);
        stripped.push('\n');
    }
    check!(found, "no embedded repository key");
    fs::write(config, stripped)?;
    fs::write(home.join("export"), &r.key_export)?;
    let call = |args: &[&str]| borg(home, &r.passphrase, args);
    call(&["key", "import", "./copy", "export"])?;
    check!(
        id(home, &r.passphrase, "./copy")? == r.repository
            && call(&["extract", "--stdout", "./copy::probe", "probe"])? == r.probe,
        "recovery mismatch"
    );
    Ok(tmp)
}

// Extract only fixed member names to files created by us. Never let archive paths,
// ownership, links or permissions control writes on the recovery machine.
fn member(home: &Path, r: &Recovery, archive: &str, file: &str, dest: &Path) -> Result<()> {
    let output = File::create_new(dest.join(file))?;
    let mut child = Command::new(env!("BORG"))
        .env_clear()
        .env("HOME", home)
        .env("BORG_BASE_DIR", home)
        .env("BORG_PASSPHRASE_FD", "0")
        .env("LC_ALL", "C.UTF-8")
        .current_dir(home)
        .args(["extract", "--stdout", &format!("./copy::{archive}"), file])
        .stdin(Stdio::piped())
        .stdout(output.try_clone()?)
        .stderr(Stdio::null())
        .spawn()?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(r.passphrase.as_bytes())?;
    check!(
        child.wait()?.success() && output.metadata()?.len() > 0,
        "missing or invalid recovery member"
    );
    output.sync_all()?;
    Ok(())
}
// Bind the acknowledged revocation to an independently signed point in
// the actual cold copy. This is not evidence that SSH sessions were drained.
pub fn handoff(
    r: &Recovery,
    signer: &str,
    old: &str,
    proof: &str,
    repo: &Path,
    host: &str,
) -> Result<String> {
    let signed: Signed = decode(&read(proof)?)?;
    let doc: Value = verify(&signed, "infrastructure-test-recovery-v1", signer)?;
    let point = doc["recovery_point"].as_str().ok_or("missing point")?;
    let raw = signed.body.as_bytes();
    let manifest = validate(&r.into(), point, raw)?;
    check!(
        manifest["scope"]["host"] != host
            && manifest["binding"]["writer_sha256"] == old
            && digest(public(signer)?.as_bytes()) != old,
        "wrong capture host or retired writer"
    );
    let tmp = verified_copy(r, repo)?;
    member(tmp.path(), r, point, "recovery.json", tmp.path())?;
    check!(
        read(tmp.path().join("recovery.json"))? == raw,
        "cold copy does not match witness"
    );
    Ok(digest(raw))
}

// Only the extraction step needs Borg key material.
struct Claims<'a> {
    project: &'a str,
    deployment: &'a str,
    repository: &'a str,
    assignment: &'a Assignment,
    legacy: Option<(&'a str, &'a str)>,
}

impl<'a> From<&'a Recovery> for Claims<'a> {
    fn from(r: &'a Recovery) -> Self {
        Self {
            project: &r.project,
            deployment: &r.deployment,
            repository: &r.repository,
            assignment: &r.assignment,
            legacy: (r.schema == 1).then_some((&r.host, &r.writer_public)),
        }
    }
}

fn validate(r: &Claims<'_>, point: &str, raw: &[u8]) -> Result<Value> {
    check!(
        r.project == "test"
            && name(r.deployment)
            && point.starts_with("backup-guests-")
            && point.len() <= 128
            && point
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "invalid recovery selection"
    );
    let m: Value = decode(raw)?;
    let revision = m["release"]["revision"]
        .as_str()
        .ok_or("missing revision")?;
    let version = m["release"]["version"].as_str().ok_or("missing version")?;
    let canonical = |part: &str| part.parse::<u64>().is_ok_and(|v| v.to_string() == part);
    check!(
        matches!(revision.len(), 40 | 64)
            && revision.bytes().all(|b| b.is_ascii_hexdigit())
            && version.split('.').count() == 3
            && version.split('.').all(canonical),
        "invalid release metadata"
    );
    let scope = &m["scope"];
    let binding = &m["binding"];
    let image = binding["image"].as_str().ok_or("missing recovery image")?;
    let archive = format!("streams-{point}");
    check!(
        m["schema_version"] == 1
            && m["project"] == r.project
            && m["instance_kind"] == "container"
            && m["phase"] == "captured"
            && m["recovery_point"] == point
            && m["archive"] == archive
            && scope["host"].as_str().is_some_and(name)
            && r.legacy.is_none_or(|(host, _)| scope["host"] == host)
            && scope["deployment"] == r.deployment
            && scope["service"] == r.assignment.service
            && scope["repository_id"] == r.repository
            && binding["repository_id"] == r.repository
            && scope["service_id"]
                .as_str()
                .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
            && binding["service_id"] == scope["service_id"]
            && scope["uuid"].is_string()
            && scope["uuid"] == m["instance_id"]
            && scope["instance"].is_string()
            && scope["instance"] == m["instance"]
            && m["release"]["image"] == image
            && m["release"]["revision"] == binding["revision"]
            && image.len() == 64
            && image.bytes().all(|b| b.is_ascii_hexdigit()),
        "mismatched recovery identity"
    );
    let mut roles: BTreeSet<_> = r.assignment.protected.iter().map(String::as_str).collect();
    check!(
        roles.contains("persist")
            && roles.len() == r.assignment.protected.len()
            && roles.iter().all(|v| matches!(*v, "persist" | "data"))
            && m["sha256"]
                .as_object()
                .is_some_and(|h| h.len() == roles.len()),
        "unexpected protected membership"
    );
    let volumes = scope["volumes"]
        .as_object()
        .ok_or("missing volume declaration")?;
    check!(
        volumes
            .keys()
            .all(|role| matches!(role.as_str(), "persist" | "data"))
            && volumes
                .iter()
                .all(|(role, v)| v["backup"].as_bool() == Some(roles.contains(role.as_str()))),
        "declared protection differs from escrow"
    );
    let mut guids = BTreeSet::new();
    for snapshot in m["snapshots"].as_array().ok_or("missing snapshots")? {
        let role = snapshot["role"].as_str().ok_or("missing volume role")?;
        let volume = &scope["volumes"][role];
        check!(
            roles.remove(role)
                && m["sha256"][format!("{role}.zfs")].as_str().is_some_and(
                    |hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
                )
                && volume["backup"] == true
                && snapshot["snapshot"] == point
                && snapshot["guid"]
                    .as_u64()
                    .is_some_and(|id| id != 0 && guids.insert(id))
                && snapshot["volume"] == format!("{}-{role}", r.deployment)
                && matches!(volume["pool"].as_str(), Some("fast" | "bulk"))
                && snapshot["pool"] == volume["pool"],
            "unexpected recovery member"
        );
    }
    check!(roles.is_empty(), "incomplete recovery point");
    Ok(m)
}

fn check_files(dir: &Path, r: &Claims<'_>, m: &Value) -> Result<()> {
    let mut files = BTreeSet::from([
        "image".to_owned(),
        "image.root".to_owned(),
        "recovery.json".to_owned(),
    ]);
    for role in &r.assignment.protected {
        files.insert(format!("{role}.zfs"));
    }
    if dir.join("VERIFIED").try_exists()? {
        files.insert("VERIFIED".into());
    }
    check!(
        dir.symlink_metadata()?.is_dir(),
        "invalid staging directory"
    );
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        check!(
            entry.file_type()?.is_file()
                && entry.file_name().to_str().is_some_and(|s| files.remove(s)),
            "unexpected staging entry"
        );
    }
    check!(files.is_empty(), "incomplete staging directory");
    let mut h = Sha256::new();
    for file in ["image", "image.root"] {
        std::io::copy(&mut File::open(dir.join(file))?, &mut h)?;
    }
    check!(
        m["release"]["image"] == format!("{:x}", h.finalize()),
        "image fingerprint mismatch"
    );
    for role in &r.assignment.protected {
        let file = format!("{role}.zfs");
        let mut hash = Sha256::new();
        check!(
            std::io::copy(&mut File::open(dir.join(&file))?, &mut hash)? > 0
                && m["sha256"][&file] == format!("{:x}", hash.finalize()),
            "corrupt volume stream"
        );
    }
    Ok(())
}

// The witness signs the exact archived bytes. Its public key must be pinned
// independently of both the writer and the repository being recovered.
pub fn witnessed(r: &Recovery, key: &str, record: &str, action: &[&str]) -> Result<()> {
    inspect(&r.into(), key, record, action, Evidence::Escrow(r))
}

// The operator pins the exact manifest verified against escrow on the Mac.
// This entry point cannot decrypt archives or enroll a writer.
pub fn restore_reference(
    key: &str,
    record: &str,
    manifest: &str,
    repository: &str,
    action: &[&str],
) -> Result<()> {
    check!(
        repository.len() == 64 && repository.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid repository pin"
    );
    let claims = Claims {
        project: "test",
        deployment: "reference-01",
        repository,
        assignment: &Assignment {
            service: "reference".into(),
            protected: vec!["persist".into()],
        },
        legacy: None,
    };
    inspect(&claims, key, record, action, Evidence::Pinned(manifest))
}

enum Evidence<'a> {
    Escrow(&'a Recovery),
    Pinned(&'a str),
}

fn inspect(
    r: &Claims<'_>,
    key: &str,
    record: &str,
    action: &[&str],
    evidence: Evidence<'_>,
) -> Result<()> {
    let signed: Signed = decode(&read(record)?)?;
    let pinned = String::from_utf8(read(key)?)?;
    if let Some((_, writer)) = r.legacy {
        check!(
            public(&pinned)? != public(writer)?,
            "writer cannot witness its own backup"
        );
    }
    let document: Value = verify(&signed, "infrastructure-test-recovery-v1", &pinned)?;
    let point = document["recovery_point"]
        .as_str()
        .ok_or("missing recovery point")?;
    let raw = signed.body.as_bytes();
    let m = validate(r, point, raw)?;
    if r.legacy.is_none() {
        let writer = m["binding"]["writer_sha256"]
            .as_str()
            .ok_or("missing capture writer")?;
        check!(
            writer.len() == 64
                && writer.bytes().all(|b| b.is_ascii_hexdigit())
                && writer != digest(public(&pinned)?.as_bytes()),
            "invalid or self-witnessed capture"
        );
    }
    let expected = digest(raw);
    if let Evidence::Pinned(pin) = evidence {
        check!(pin == expected, "untrusted manifest digest");
    }
    let verified = |dir: &Path| -> Result<()> {
        check_files(dir, r, &m)?;
        check!(
            read(dir.join("VERIFIED"))? == expected.as_bytes()
                && read(dir.join("recovery.json"))? == raw,
            "staged receipt mismatch"
        );
        Ok(())
    };
    let mut quarantine = None;
    match action {
        ["plan"] => {}
        ["stage", repo, dest] => stage(
            match evidence {
                Evidence::Escrow(record) => record,
                Evidence::Pinned(_) => return Err("stage requires escrow".into()),
            },
            Path::new(repo),
            point,
            &expected,
            Path::new(dest),
        )?,
        ["verify", dest] => verified(Path::new(dest))?,
        [op @ ("receive" | "resume-receive"), dest, target] => {
            check!(m["scope"]["host"] == *target, "unexpected capture host");
            let dir = Path::new(dest);
            verified(dir)?;
            let mode = if *op == "receive" {
                receive::Mode::Fresh
            } else {
                receive::Mode::Resume
            };
            quarantine = Some(receive::quarantine(dir, &m, &expected, target, mode)?.dataset);
        }
        [op, dest, target, pin, options @ ..] => {
            let source = m["scope"]["host"].as_str().ok_or("missing capture host")?;
            let options = match options {
                ["--from-host", from, rest @ ..]
                    if *from == source && source != *target && r.legacy.is_none() =>
                {
                    rest
                }
                other if source == *target => other,
                _ => return Err("explicit capture host required for migration".into()),
            };
            check!(
                matches!(options, [] | ["--empty-data"]),
                "invalid reconstruction options"
            );
            let mode = match *op {
                "reconstruct-reference" => receive::Mode::Fresh,
                "reconstruct-verified-reference" => receive::Mode::Verified,
                "resume-reference" => receive::Mode::Populate,
                "resume-publication" => receive::Mode::Publish,
                "resume-reconstruction" => receive::Mode::Reconstruct,
                _ => return Err("unsupported reconstruction action".into()),
            };
            let dir = Path::new(dest);
            verified(dir)?;
            quarantine = Some(receive::reference::rebuild(
                dir,
                &m,
                &expected,
                target,
                pin,
                !options.is_empty(),
                mode,
            )?);
        }
        _ => return Err("unsupported recovery action or arguments".into()),
    }
    println!(
        "{}",
        json!({"action":action[0],"project":r.project,"deployment":r.deployment,
        "service":r.assignment.service,"repository_id":r.repository,"point":point,
        "manifest_sha256":expected,"release":m["release"],"snapshots":m["snapshots"],
        "data_protected":m["scope"]["volumes"]["data"]["backup"],
        "quarantine":quarantine,"network_release":false})
    );
    Ok(())
}

pub fn stage(r: &Recovery, repo: &Path, point: &str, expected: &str, dest: &Path) -> Result<()> {
    check!(
        point.starts_with("backup-guests-")
            && point.len() <= 128
            && point
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && expected.len() == 64
            && expected.bytes().all(|b| b.is_ascii_hexdigit())
            && !dest.try_exists()?,
        "invalid restore destination or selection"
    );
    let tmp = verified_copy(r, repo)?;
    let home = tmp.path();
    member(home, r, point, "recovery.json", home)?;
    let raw = read(home.join("recovery.json"))?;
    check!(digest(&raw) == expected, "untrusted manifest digest");
    let m = validate(&r.into(), point, &raw)?;
    let image = m["release"]["image"].as_str().ok_or("missing image")?;
    fs::DirBuilder::new().mode(0o700).create(dest)?;
    for file in ["image", "image.root"] {
        member(home, r, &format!("image-{image}"), file, dest)?;
    }
    for role in &r.assignment.protected {
        member(
            home,
            r,
            &format!("streams-{point}"),
            &format!("{role}.zfs"),
            dest,
        )?;
    }
    let mut manifest = File::create_new(dest.join("recovery.json"))?;
    manifest.write_all(&raw)?;
    manifest.sync_all()?;
    File::open(dest)?.sync_all()?;
    check_files(dest, &r.into(), &m)?;
    let mut ready = File::create_new(dest.join("VERIFIED"))?;
    ready.write_all(expected.as_bytes())?;
    ready.sync_all()?;
    File::open(dest)?.sync_all()?;
    Ok(())
}
