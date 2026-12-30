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
    Ok(())
}
