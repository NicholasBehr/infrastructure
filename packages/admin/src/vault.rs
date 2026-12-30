use super::*;
pub fn valid(s: &str) -> bool {
    s.len() == 26
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}
fn op(args: &[&str], vault: &str, input: &[u8]) -> Result<Value> {
    let mut cmd = Command::new("op");
    cmd.args(["item"])
        .args(args)
        .args(["--vault", vault, "--format=json"]);
    let result = invoke(&mut cmd, input).map_err(|_| "test vault operation failed")?;
    decode(result.as_bytes())
}
fn item_id(item: &Value, vault: &str, title: &str) -> Result<String> {
    let id = item["id"].as_str().ok_or("missing item ID")?;
    check!(
        valid(id) && item["vault"]["id"] == vault && item["title"] == title,
        "unexpected vault item"
    );
    Ok(id.into())
}
fn lookup(vault: &str, title: &str) -> Result<Option<String>> {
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
    let item = op(&["get", &id], vault, b"")?;
    check!(
        item_id(&item, vault, &title)? == id && item["category"] == "SECURE_NOTE",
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
    let actual: Recovery = decode(
        fields[0]["value"]
            .as_str()
            .ok_or("missing recovery record")?
            .as_bytes(),
    )?;
    check!(&actual == r, "escrow readback mismatch");
    Ok(id)
}
