// Use the pinned public key as the only SSH agent selector. Never read
// private key fields or forward an agent socket to the host.
use super::*;

pub const SELECTOR: &str = "@1password";
const TITLE: &str = "infrastructure/test/admin-signer-v1";

pub fn field(vault: &str, id: &str, label: &str) -> Result<String> {
    let value = invoke(
        Command::new("op").args(["read", &format!("op://{vault}/{id}/{label}")]),
        b"",
    )
    .map_err(|_| "cannot read SSH item field")?;
    Ok(value.trim().to_owned())
}

pub fn create(vault: &str, title: &str, fields: &[&str]) -> Result<String> {
    check!(
        vault::lookup(vault, title)?.is_none(),
        "SSH item appeared during enrollment"
    );
    let mut args = vec![
        "create",
        "--category",
        "ssh",
        "--ssh-generate-key=ed25519",
        "--title",
        title,
    ];
    args.extend_from_slice(fields);
    let item = vault::op(&args, vault, b"")?;
    let id = vault::item_id(&item, vault, title)?;
    check!(
        vault::lookup(vault, title)?.as_deref() == Some(&id),
        "SSH item changed"
    );
    Ok(id)
}

pub fn init(vault: &str) -> Result<String> {
    check!(vault::valid(vault), "invalid vault");
    let id = match vault::lookup(vault, TITLE)? {
        Some(id) => id,
        None => create(vault, TITLE, &[])?,
    };
    let pk = public(&field(vault, &id, "public key")?)?;
    prove(&pk)?;
    println!("{pk}");
    Ok(pk)
}

pub fn prove(pk: &str) -> Result<()> {
    sign(
        SELECTOR,
        pk,
        "infrastructure-test-admin-possession-v1",
        &random()?,
    )?;
    Ok(())
}

pub fn sign(key: &str, pk: &str, ns: &str, value: &impl Serialize) -> Result<Signed> {
    if key != SELECTOR {
        return provision::sign(key, ns, value);
    }
    let socket =
        env::var_os("SSH_AUTH_SOCK").ok_or("set SSH_AUTH_SOCK to the 1Password SSH agent")?;
    let tmp = tempfile::tempdir()?;
    fs::write(tmp.path().join("signer.pub"), format!("{}\n", public(pk)?))?;
    let body = serde_json::to_string(value)?;
    let signature = invoke(
        Command::new(SSH_KEYGEN)
            .env_clear()
            .env("SSH_AUTH_SOCK", socket)
            .current_dir(tmp.path())
            .args(["-Y", "sign", "-n", ns, "-f", "signer.pub", "-"]),
        body.as_bytes(),
    )
    .map_err(|_| "agent signing failed, check that the pinned signer is available in 1Password")?;
    let signed = Signed { body, signature };
    verify::<Value>(&signed, ns, pk)?;
    Ok(signed)
}
