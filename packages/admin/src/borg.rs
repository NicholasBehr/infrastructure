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
pub fn create(
    dir: &Path,
    host: &str,
    deployment: &str,
    assignment: &Assignment,
    cfg: &Config,
) -> Result<()> {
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
    encrypt(dir, "writer.age", &cfg.recipient, &read(key)?)?;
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
        schema: 1,
        project: "test".into(),
        host: host.into(),
        deployment: deployment.into(),
        assignment: decode(&encode(assignment)?)?,
        operation: random()?,
        repository: id(home, &passphrase, target)?,
        locator: format!("deployments/{deployment}/repository"),
        encryption: "repokey-blake2".into(),
        key_export: call(&["key", "export", target, "-"])?,
        writer_public,
        passphrase,
        probe,
    };
    encrypt(dir, "recovery.age", &cfg.recipient, &encode(&r)?)?;
    Ok(())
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
        r.schema == 1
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
    let m: Value = decode(&raw)?;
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
            && scope["host"] == r.host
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
            && m["release"]["revision"].is_string()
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
    for snapshot in m["snapshots"].as_array().ok_or("missing snapshots")? {
        let role = snapshot["role"].as_str().ok_or("missing volume role")?;
        let volume = &scope["volumes"][role];
        check!(
            roles.remove(role)
                && volume["backup"] == true
                && snapshot["snapshot"] == point
                && snapshot["guid"].as_u64().is_some_and(|id| id != 0)
                && snapshot["volume"] == format!("{}-{role}", r.deployment)
                && matches!(volume["pool"].as_str(), Some("fast" | "bulk"))
                && snapshot["pool"] == volume["pool"],
            "unexpected recovery member"
        );
    }
    check!(roles.is_empty(), "incomplete recovery point");
    fs::DirBuilder::new().mode(0o700).create(dest)?;
    let mut h = Sha256::new();
    for file in ["image", "image.root"] {
        member(home, r, &format!("image-{image}"), file, dest)?;
        std::io::copy(&mut File::open(dest.join(file))?, &mut h)?;
    }
    check!(
        format!("{:x}", h.finalize()) == image,
        "image fingerprint mismatch"
    );
    for role in &r.assignment.protected {
        let file = format!("{role}.zfs");
        member(home, r, &archive, &file, dest)?;
        let mut hash = Sha256::new();
        std::io::copy(&mut File::open(dest.join(&file))?, &mut hash)?;
        check!(
            m["sha256"][&file] == format!("{:x}", hash.finalize()),
            "corrupt volume stream"
        );
    }
    let mut manifest = File::create_new(dest.join("recovery.json"))?;
    manifest.write_all(&raw)?;
    manifest.sync_all()?;
    File::open(dest)?.sync_all()?;
    let mut ready = File::create_new(dest.join("VERIFIED"))?;
    ready.write_all(expected.as_bytes())?;
    ready.sync_all()?;
    File::open(dest)?.sync_all()?;
    Ok(())
}
