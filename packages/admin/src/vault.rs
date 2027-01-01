use super::*;
pub fn valid(s: &str) -> bool {
    s.len() == 26
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}
pub(super) fn op(args: &[&str], vault: &str, input: &[u8]) -> Result<Value> {
    let mut cmd = Command::new("op");
    cmd.args(["item"])
        .args(args)
        .args(["--vault", vault, "--format=json"]);
    let result = invoke(&mut cmd, input).map_err(|_| "test vault operation failed")?;
    decode(result.as_bytes())
}
pub(super) fn item_id(item: &Value, vault: &str, title: &str) -> Result<String> {
    let id = item["id"].as_str().ok_or("missing item ID")?;
    check!(
        valid(id) && item["vault"]["id"] == vault && item["title"] == title,
        "unexpected vault item"
    );
    Ok(id.into())
}
pub(super) fn lookup(vault: &str, title: &str) -> Result<Option<String>> {
    let list = op(&["list"], vault, b"")?;
    let items: Vec<_> = list
        .as_array()
        .ok_or("invalid item list")?
        .iter()
        .filter(|i| i["title"] == title)
        .collect();
    match items.as_slice() {
        [] => Ok(None),
        [i] => Ok(Some(item_id(i, vault, title)?)),
        _ => Err("ambiguous vault title".into()),
    }
}
pub fn ensure(dir: &Path, cfg: &Config, r: &Recovery) -> Result<String> {
    let Some(vault) = &cfg.vault else {
        return Ok(r.operation.clone());
    };
    check!(valid(vault), "invalid vault ID");
    let title = format!("infrastructure/test/{}/borg-v1", r.deployment);
    let intent = dir.join("creating");
    let pin = dir.join("item");
    let id = match lookup(vault, &title)? {
        None if !intent.try_exists()? && !pin.try_exists()? => {
            let body = json!({"title":title,"category":"SECURE_NOTE","fields":[{"id":"recovery","label":"recovery","type":"CONCEALED","value":serde_json::to_string(r)?}]});
            atomic(dir, "creating", r.operation.as_bytes())?;
            item_id(
                &op(&["create", "-"], vault, &encode(&body)?)?,
                vault,
                &title,
            )?
        }
        Some(id) if read(&intent)? == r.operation.as_bytes() => id,
        _ => return Err("conflicting or unresolved escrow item".into()),
    };
    if pin.try_exists()? {
        check!(read(&pin)? == id.as_bytes(), "escrow item changed");
    } else {
        atomic(dir, "item", id.as_bytes())?;
    }
    check!(
        lookup(vault, &title)?.as_deref() == Some(id.as_str()),
        "vault item is not unique"
    );
    check!(&fetch(vault, &title, &id)? == r, "escrow readback mismatch");
    Ok(id)
}
fn fetch(vault: &str, title: &str, id: &str) -> Result<Recovery> {
    let item = op(&["get", id], vault, b"")?;
    check!(
        item_id(&item, vault, title)? == id && item["category"] == "SECURE_NOTE",
        "invalid escrow readback"
    );
    let fields: Vec<_> = item["fields"]
        .as_array()
        .ok_or("missing fields")?
        .iter()
        .filter(|f| f["label"] == "recovery")
        .collect();
    check!(
        fields.len() == 1 && fields[0]["type"] == "CONCEALED",
        "invalid escrow field"
    );
    decode(
        fields[0]["value"]
            .as_str()
            .ok_or("missing recovery record")?
            .as_bytes(),
    )
}

pub fn qualify() -> Result<()> {
    const NAME: &str = "Infrastructure Test";
    const DEPLOYMENT: &str = "escrow-probe";
    let info: Value = decode(
        invoke(
            Command::new("op").args(["vault", "get", NAME, "--format=json"]),
            b"",
        )
        .map_err(|_| "cannot access Infrastructure Test")?
        .as_bytes(),
    )?;
    let vault = info["id"].as_str().ok_or("missing vault ID")?;
    check!(valid(vault) && info["name"] == NAME, "wrong test vault");
    check!(
        op(&["list"], vault, b"")? == json!([]),
        "Infrastructure Test must be empty"
    );
    let backup = tempfile::tempdir()?;
    let repo = backup.path().join("repository");
    let item = {
        let work = tempfile::tempdir()?;
        let dir = work.path();
        let identity = dir.join("identity");
        run(
            Command::new(env!("AGE_KEYGEN")).arg("-o").arg(&identity),
            b"",
        )?;
        let cfg = Config {
            schema: 1,
            recipient: recipient(&identity)?,
            identity,
            signer: String::new(),
            vault: Some(vault.into()),
        };
        let assignment = Assignment {
            service: "reference".into(),
            protected: vec!["persist".into()],
        };
        borg::create(dir, "test-host", DEPLOYMENT, &assignment, &cfg, None)?;
        let record: Recovery =
            decode(decrypt(&cfg.identity, &dir.join("recovery.age"))?.as_bytes())?;
        let item = ensure(dir, &cfg, &record)?;
        check!(ensure(dir, &cfg, &record)? == item, "retry changed item");
        fs::rename(dir.join("repository"), &repo)?;
        work.close()?;
        item
    };
    // Only the synthetic repository and public identifiers survive the rehearsal.
    let title = format!("infrastructure/test/{DEPLOYMENT}/borg-v1");
    let restored = fetch(vault, &title, &item)?;
    borg::recover(&restored, &repo)?;
    backup.close()?;
    println!("PASS: escrow, retry and independent Borg recovery");
    Ok(())
}
