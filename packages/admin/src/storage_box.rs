// Only the public identity crosses the 1Password agent boundary.
use super::*;

const TITLE: &str = "infrastructure-storage-box-v1";
pub(super) const SERVER_KEY: &str =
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
    let tmp = tempfile::tempdir()?;
    batch(host, pk, tmp.path(), "ls -l .ssh/authorized_keys\n")
}
fn batch(host: &str, pk: &str, dir: &Path, commands: &str) -> Result<()> {
    let user = account(host)?;

    fs::write(dir.join("key.pub"), format!("{pk}\n"))?;
    fs::write(dir.join("known"), format!("[{host}]:23 {SERVER_KEY}\n"))?;
    let socket = env::var_os("SSH_AUTH_SOCK")
        .filter(|v| !v.is_empty())
        .ok_or("set SSH_AUTH_SOCK to the 1Password SSH agent")?;
    let mut cmd = Command::new(env!("SFTP"));
    cmd.env_clear()
        .env("SSH_AUTH_SOCK", socket)
        .current_dir(dir)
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
    invoke(&mut cmd, commands.as_bytes())
        .map_err(|_| "pinned SFTP check failed, check enrollment and the 1Password SSH agent")?;
    Ok(())
}

// A pending hostname is explicit. A failed vault read must never be
// mistaken for an incomplete enrollment or a reason to regenerate a key.
const PENDING: &str = "pending";

fn endpoint(vault: &str, id: &str) -> Result<(String, Option<String>)> {
    check!(
        vault::lookup(vault, TITLE)?.as_deref() == Some(id),
        "storage item changed"
    );
    let pk = public(&agent::field(vault, id, "public key")?)?;
    let host = agent::field(vault, id, "hostname")?;
    let user = agent::field(vault, id, "username")?;
    check!(
        agent::field(vault, id, "port")? == "23",
        "storage port changed"
    );
    if host == PENDING && user == PENDING {
        return Ok((pk, None));
    }
    check!(account(&host)? == user, "storage endpoint mismatch");
    Ok((pk, Some(host)))
}

pub fn qualify(cfg: &Config) -> Result<()> {
    let vault = cfg.vault.as_deref().ok_or("test vault required")?;
    check!(vault::valid(vault), "invalid vault");
    let id = match vault::lookup(vault, TITLE)? {
        Some(id) => id,
        None => agent::create(
            vault,
            TITLE,
            &[
                "hostname[text]=pending",
                "username[text]=pending",
                "port[text]=23",
            ],
        )?,
    };
    let (pk, host) = endpoint(vault, &id)?;
    check!(
        pk != cfg.signer && pk != SERVER_KEY && pk.len() == 80,
        "expected dedicated storage key"
    );
    match host {
        None => {
            eprintln!("Select this public key when creating the Storage Box. Enable SSH on port 23.\n{pk}");
            let host =
                prompt("Assigned hostname (u123456.your-storagebox.de), or Enter to finish later")?;
            if host.is_empty() {
                return Err("enrollment pending, rerun storage-access to resume".into());
            }
            let user = account(&host)?;
            verify_access(&host, &pk)?;
            let (current, assigned) = endpoint(vault, &id)?;
            check!(
                pk == current && assigned.is_none(),
                "storage item changed during enrollment"
            );
            // op supports SSH key creation but cannot edit existing SSH items.
            eprintln!("SFTP verified. In the 1Password app, edit {TITLE} in vault {vault}.\nSet hostname to {host} and username to {user}. Keep port 23 and the existing key.");
            check!(
                prompt("Save in 1Password, then press Enter to verify.")?.is_empty(),
                "enrollment cancelled"
            );
            check!(
                endpoint(vault, &id)? == (pk, Some(host)),
                "saved endpoint or key differs, check the existing item and rerun storage-access"
            );
        }
        Some(host) => {
            if verify_access(&host, &pk).is_err() {
                eprintln!(
                    "Check SSH access to {host} and the 1Password agent for this public key.\n{pk}"
                );
                check!(
                    prompt("Press Enter to retry or Ctrl-C to stop.")?.is_empty(),
                    "cancelled"
                );
                verify_access(&host, &pk)?;
            }
        }
    }
    println!("Verified test Storage Box access via 1Password");
    Ok(())
}

pub(super) fn registered(cfg: &Config) -> Result<(String, String)> {
    let vault = cfg.vault.as_deref().ok_or("missing vault")?;
    let id = vault::lookup(vault, TITLE)?.ok_or("enroll storage first")?;
    let (pk, host) = endpoint(vault, &id)?;
    check!(
        pk != cfg.signer && pk != SERVER_KEY && pk.len() == 80,
        "invalid storage key"
    );
    Ok((pk, host.ok_or("complete storage enrollment")?))
}

// The provider has no compare-and-swap. Require a single administrator and
// check the exact file immediately before rename and in a fresh session after.
pub(super) fn change(
    cfg: &Config,
    expected: &str,
    baseline: &[u8],
    writer: &str,
    render: impl Fn(&[u8]) -> Result<Vec<u8>>,
) -> Result<()> {
    let (pk, host) = registered(cfg)?;
    check!(
        host == expected
            && pk != writer
            && std::str::from_utf8(baseline)?
                .lines()
                .any(|line| line == pk || line.starts_with(&format!("{pk} "))),
        "wrong storage administrator or destination"
    );
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    let get = || -> Result<Vec<u8>> {
        batch(&host, &pk, dir, "get .ssh/authorized_keys current\n")?;
        read(dir.join("current"))
    };
    let current = get()?;
    let desired = render(&current)?;
    if current != desired {
        check!(
            desired.len() <= LIMIT
                && get()? == current
                && registered(cfg)? == (pk.clone(), host.clone()),
            "storage drift"
        );
        fs::write(dir.join("next"), &desired)?;
        let stage = format!(".ssh/authorized_keys.{}", random()?);
        batch(
            &host,
            &pk,
            dir,
            &format!("put next {stage}\nchmod 600 {stage}\nrename {stage} .ssh/authorized_keys\n"),
        )
        .map_err(|_| format!("update unconfirmed, inspect authorized_keys and {stage}"))?;
        check!(
            get()? == desired,
            "provider readback mismatch, inspect access"
        );
    }
    println!("Verified administrator access and exact writer policy");
    Ok(())
}
