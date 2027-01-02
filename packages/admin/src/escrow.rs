// Only deployment facts belong to a recovery item. Writer authority and
// placement are verified separately from the signed peer and provider policy.
use super::*;
use vault::{item_id, lookup, op, valid};

fn title(id: &str) -> String {
    format!("infrastructure-borg-{id}-v1")
}

fn fields(r: &Recovery) -> Value {
    let protected = r.assignment.protected.join(",");
    let mut fields = Vec::new();
    for (label, value, kind) in [
        ("deployment", r.deployment.as_str(), "STRING"),
        ("service", &r.assignment.service, "STRING"),
        ("protected", &protected, "STRING"),
        ("repository", &r.repository, "STRING"),
        ("locator", &r.locator, "STRING"),
        ("storage", "infrastructure-storage-box-v1", "STRING"),
        ("encryption", &r.encryption, "STRING"),
        ("operation", &r.operation, "STRING"),
        ("passphrase", &r.passphrase, "CONCEALED"),
        ("key_export", &r.key_export, "CONCEALED"),
        ("probe", &r.probe, "CONCEALED"),
    ] {
        fields.push(json!({"id":label,"label":label,"type":kind,"value":value}));
    }
    json!({"category":"SECURE_NOTE","title":title(&r.deployment),"fields":fields})
}

pub(super) fn parse(item: &Value) -> Result<Recovery> {
    let rows = item["fields"].as_array().ok_or("missing fields")?;
    let get = |label: &str| -> Result<String> {
        let mut matches = rows.iter().filter(|f| f["label"] == label);
        let f = matches.next().ok_or("missing escrow field")?;
        check!(matches.next().is_none(), "duplicate escrow field");
        Ok(f["value"].as_str().ok_or("missing value")?.to_string())
    };
    let r = Recovery {
        schema: 2,
        project: "test".into(),
        host: String::new(),
        writer_public: String::new(),
        deployment: get("deployment")?,
        operation: get("operation")?,
        assignment: Assignment {
            service: get("service")?,
            protected: get("protected")?.split(',').map(String::from).collect(),
        },
        repository: get("repository")?,
        locator: get("locator")?,
        encryption: get("encryption")?,
        passphrase: get("passphrase")?,
        key_export: get("key_export")?,
        probe: get("probe")?,
    };
    let expected = fields(&r);
    check!(
        item["category"] == expected["category"]
            && item["title"] == expected["title"]
            && name(&r.deployment)
            && name(&r.assignment.service)
            && r.locator == format!("deployments/{}/repository", r.deployment)
            && r.encryption == "repokey-blake2"
            && r.key_export
                .starts_with(&format!("BORG_KEY {}\n", r.repository))
            && [&r.repository, &r.operation, &r.passphrase, &r.probe]
                .iter()
                .all(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
            && r.assignment.protected.contains(&"persist".to_string())
            && r.assignment
                .protected
                .iter()
                .all(|v| matches!(v.as_str(), "persist" | "data"))
            && r.assignment.protected.iter().collect::<BTreeSet<_>>().len()
                == r.assignment.protected.len(),
        "invalid deployment escrow"
    );
    for field in expected["fields"].as_array().unwrap() {
        let label = field["label"].as_str().unwrap();
        check!(
            get(label)? == field["value"]
                && rows
                    .iter()
                    .any(|f| f["label"] == label && f["type"] == field["type"]),
            "invalid escrow field"
        );
    }
    check!(
        !rows.iter().any(|f| f["label"] == "recovery"),
        "mixed escrow formats"
    );
    Ok(r)
}

// Existing raw records are accepted only under the original, host-bound schema.
pub fn input() -> Result<Recovery> {
    let doc: Value = decode(&bytes(std::io::stdin())?)?;
    if doc.get("fields").is_some() {
        return parse(&doc);
    }
    let r: Recovery = decode(&encode(&doc)?)?;
    check!(
        cfg!(feature = "legacy-fixture") && r.schema == 1,
        "expected native vault item"
    );
    Ok(r)
}

pub fn absent(vault: &str, id: &str) -> Result<()> {
    check!(
        valid(vault)
            && lookup(vault, &title(id))?.is_none()
            && lookup(vault, &format!("infrastructure/test/{id}/borg-v1"))?.is_none(),
        "existing escrow requires recovery"
    );
    Ok(())
}

pub fn load(
    dir: &Path,
    vault: &str,
    id: &str,
    initial: Option<&Recovery>,
) -> Result<(String, Recovery)> {
    check!(valid(vault) && name(id), "invalid vault or deployment");
    let title = title(id);
    let pin = dir.join("item");
    let creating = read(dir.join("creating"))?;
    let item = if let Some(r) = initial {
        absent(vault, id)?;
        item_id(
            &op(&["create", "-"], vault, &encode(&fields(r))?)?,
            vault,
            &title,
        )?
    } else {
        lookup(vault, &title)?.ok_or("missing escrow, inspect interrupted enrollment")?
    };
    let result = op(&["get", &item], vault, b"")?;
    check!(
        item_id(&result, vault, &title)? == item
            && lookup(vault, &title)?.as_deref() == Some(&item),
        "changed escrow identity"
    );
    let r = parse(&result)?;
    check!(
        r.deployment == id && creating == digest(&encode(&r)?).as_bytes(),
        "escrow readback mismatch"
    );
    if pin.try_exists()? {
        check!(read(pin)? == item.as_bytes(), "escrow item changed");
    } else {
        atomic(dir, "item", item.as_bytes())?;
    }
    Ok((item, r))
}

// One-way test migration. Never adopt the old writer or modify either provider.
pub fn import(
    root: &Path,
    vault: &str,
    identity: &Path,
    source: &Path,
    id: &str,
    expected: &str,
) -> Result<()> {
    let mut r: Recovery = decode(decrypt(identity, &source.join("recovery.age"))?.as_bytes())?;
    check!(
        r.schema == 1 && r.project == "test" && r.deployment == id && r.repository == expected,
        "wrong legacy recovery identity"
    );
    r.schema = 2;
    r.host.clear();
    r.writer_public.clear();
    check!(parse(&fields(&r))? == r, "invalid legacy escrow");
    let repo = source.join("repository");
    borg::recover(&r, &repo)?;

    let dir = root.join(format!("import-{id}"));
    let hash = digest(&encode(&r)?);
    let first = !dir.try_exists()?;
    if first {
        absent(vault, id)?;
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        atomic(&dir, "creating", hash.as_bytes())?;
    }
    check!(
        read(dir.join("creating"))? == hash.as_bytes(),
        "different import already started"
    );
    // An ambiguous create must only retry readback, never create another item.
    let (item, saved) = load(&dir, vault, id, first.then_some(&r))?;
    drop(r);
    borg::recover(&saved, &repo)?;
    println!("verified escrow for {id}, repository {expected}, item {item}");
    Ok(())
}
