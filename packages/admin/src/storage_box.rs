// Only the public identity crosses the 1Password agent boundary.
use super::*;

const TITLE: &str = "infrastructure/test/storage-box-v1";
const SERVER_KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIICf9svRenC/PLKIL9nk6K/pxQgoiFC41wTNvoIncOxs";

fn prompt(message: &str) -> Result<String> {
    eprint!("{message} ");
    std::io::stderr().flush()?;
    let mut line = String::new();
    check!(std::io::stdin().read_line(&mut line)? > 0, "input required");
    Ok(line.trim().to_string())
}

fn account(host: &str) -> Result<&str> {
    let user = host
        .strip_suffix(".your-storagebox.de")
        .ok_or("expected a Storage Box hostname")?;
    check!(
        user.strip_prefix('u').is_some_and(|v| !v.is_empty()
            && v.len() <= 12
            && v.bytes().all(|b| b.is_ascii_digit())),
        "invalid Storage Box account"
    );
    Ok(user)
}

fn verify_access(host: &str, pk: &str) -> Result<()> {
    let user = account(host)?;
    let tmp = tempfile::tempdir()?;
    fs::write(tmp.path().join("key.pub"), format!("{pk}\n"))?;
    fs::write(
        tmp.path().join("known"),
        format!("[{host}]:23 {SERVER_KEY}\n"),
    )?;
    let socket = env::var_os("SSH_AUTH_SOCK")
        .filter(|v| !v.is_empty())
        .ok_or("set SSH_AUTH_SOCK to the 1Password SSH agent")?;
    let mut cmd = Command::new(env!("SFTP"));
    cmd.env_clear()
        .env("SSH_AUTH_SOCK", socket)
        .current_dir(tmp.path())
        .args([
            "-S",
            env!("SSH"),
            "-q",
            "-b",
            "-",
            "-F",
            "/dev/null",
            "-P",
            "23",
            "-i",
            "key.pub",
            "-oBatchMode=yes",
            "-oIdentitiesOnly=yes",
            "-oUserKnownHostsFile=known",
            "-oGlobalKnownHostsFile=/dev/null",
            "-oStrictHostKeyChecking=yes",
            "-oHostKeyAlgorithms=ssh-ed25519",
            "-oConnectTimeout=10",
            "-oServerAliveInterval=10",
            "-oServerAliveCountMax=2",
            &format!("{user}@{host}"),
        ]);
    invoke(&mut cmd, b"ls -l .ssh/authorized_keys\n")
        .map_err(|_| "pinned SFTP check failed, check enrollment and the 1Password SSH agent")?;
    Ok(())
}

pub fn qualify(cfg: &Config) -> Result<()> {
    let vault = cfg.vault.as_deref().ok_or("test vault required")?;
    check!(vault::valid(vault), "invalid vault");
    let (id, created) = if let Some(id) = vault::lookup(vault, TITLE)? {
        (id, None)
    } else {
        let host = prompt("Test Storage Box hostname (u123456.your-storagebox.de)")?;
        account(&host)?;
        (
            agent::create(vault, TITLE, &[&format!("hostname[text]={host}")])?,
            Some(host),
        )
    };
    check!(
        vault::lookup(vault, TITLE)?.as_deref() == Some(&id),
        "storage item changed"
    );
    let host = agent::field(vault, &id, "hostname")?;
    account(&host)?;
    check!(
        created.as_ref().is_none_or(|h| h == &host),
        "storage hostname changed"
    );
    let pk = public(&agent::field(vault, &id, "public key")?)?;
    check!(
        pk != cfg.signer && pk != SERVER_KEY && pk.len() == 80,
        "expected dedicated storage key"
    );
    if created.is_some() || verify_access(&host, &pk).is_err() {
        eprintln!(
            "Enroll this public key on {host} for SSH port 23. Preserve existing keys.\n{pk}"
        );
        let answer = prompt("Press Enter after enrollment or Ctrl-C to resume later.")?;
        check!(answer.is_empty(), "enrollment cancelled");
        verify_access(&host, &pk)?;
    }
    println!("Verified test Storage Box access via 1Password");
    Ok(())
}
