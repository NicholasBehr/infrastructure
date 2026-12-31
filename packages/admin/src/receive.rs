pub mod reference;
// Test-only quarantine. Never import over an Incus dataset or mount recovered data.
use super::*;
use std::io::{Seek, SeekFrom};

const ROOT: &str = "system/host/recovery";

fn zfs(args: &[&str], input: Stdio) -> Result<String> {
    let out = Command::new("/run/current-system/sw/bin/zfs")
        .env_clear()
        .args(args)
        .stdin(input)
        .output()?;
    check!(
        out.status.success(),
        "ZFS operation failed, inspect quarantine"
    );
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}

fn property(dataset: &str, key: &str) -> Result<String> {
    zfs(&["get", "-Hp", "-o", "value", key, dataset], Stdio::null())
}

fn fenced(dataset: &str) -> Result<()> {
    check!(
        property(dataset, "type")? == "filesystem"
            && property(dataset, "canmount")? == "off"
            && property(dataset, "mountpoint")? == "none"
            && property(dataset, "mounted")? == "no",
        "unsafe recovery dataset"
    );
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Fresh,
    Resume,
    Verified,
    Populate,
    Publish,
    Reconstruct,
}

fn members(parent: &str) -> Result<std::collections::BTreeSet<String>> {
    let listing = zfs(
        &[
            "list",
            "-Hr",
            "-t",
            "filesystem,volume,snapshot",
            "-o",
            "name",
            parent,
        ],
        Stdio::null(),
    )?;
    Ok(listing.lines().map(str::to_owned).collect())
}

fn inspect(dataset: &str, point: &str, snapshot: &Value) -> Result<()> {
    fenced(dataset)?;
    let snap = format!("{dataset}@snapshot-{point}");
    check!(
        property(dataset, "readonly")? == "on"
            && property(&snap, "guid")?.parse::<u64>()?
                == snapshot["guid"].as_u64().ok_or("missing GUID")?
            && members(dataset)? == [dataset.to_owned(), snap].into(),
        "received snapshot or isolation mismatch"
    );
    Ok(())
}

// Keep the same lease until any follow-up Incus operations finish.
pub struct Quarantine {
    pub dataset: String,
    _lock: File,
}

pub fn quarantine(
    dir: &Path,
    m: &Value,
    digest: &str,
    target: &str,
    mode: Mode,
) -> Result<Quarantine> {
    let identity = fs::read_to_string("/etc/infrastructure/identity")?;
    let fields: Vec<_> = identity.split_whitespace().collect();
    check!(
        name(target)
            && fields.len() == 5
            && fields[..3] == ["test", target, "incus"]
            && fs::read_to_string("/etc/infrastructure/deployment")?.trim() == target,
        "wrong recovery host"
    );
    fenced(ROOT)?;
    let parent = format!("{ROOT}/{digest}");
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open("/run/infrastructure-quarantine.lock")?;
    lock.try_lock()?;
    if mode == Mode::Fresh {
        // A create without -p atomically claims the point. A failed operation
        // remains present and blocks replay, including after a power loss.
        zfs(
            &[
                "create",
                "-o",
                "infrastructure:state=receiving",
                "-o",
                "canmount=off",
                "-o",
                "mountpoint=none",
                &parent,
            ],
            Stdio::null(),
        )?;
    }
    fenced(&parent)?;
    let expected_state = match mode {
        Mode::Fresh | Mode::Resume => "receiving",
        Mode::Verified => "verified",
        Mode::Populate => "populating",
        Mode::Publish => "publishing",
        Mode::Reconstruct => "reconstructing",
    };
    let receiving = matches!(mode, Mode::Fresh | Mode::Resume);
    check!(
        zfs(
            &[
                "get",
                "-Hp",
                "-o",
                "value,source",
                "infrastructure:state",
                &parent
            ],
            Stdio::null()
        )? == format!("{expected_state}\tlocal"),
        "unexpected quarantine state"
    );
    let point = m["recovery_point"].as_str().ok_or("missing point")?;
    let snapshots = m["snapshots"].as_array().ok_or("missing snapshots")?;
    let existing = members(&parent)?;
    let mut expected = std::collections::BTreeSet::from([parent.clone()]);
    let mut missing = Vec::new();
    // Inspect every existing child before importing even one absent role.
    for snapshot in snapshots {
        let role = snapshot["role"].as_str().ok_or("missing role")?;
        check!(matches!(role, "persist" | "data"), "invalid role");
        let dataset = format!("{parent}/{role}");
        check!(expected.insert(dataset.clone()), "duplicate role");
        expected.insert(format!("{dataset}@snapshot-{point}"));
        if existing.contains(&dataset) {
            check!(mode != Mode::Fresh, "unexpected existing dataset");
            inspect(&dataset, point, snapshot)?;
        } else {
            check!(receiving, "incomplete verified quarantine");
            missing.push((role, dataset, snapshot));
        }
    }
    check!(
        existing.is_subset(&expected),
        "unexpected quarantine member"
    );
    for (role, dataset, snapshot) in missing {
        let file = format!("{role}.zfs");
        let mut stream = File::open(dir.join(&file))?;
        let mut hash = Sha256::new();
        std::io::copy(&mut stream, &mut hash)?;
        check!(
            m["sha256"][&file] == format!("{:x}", hash.finalize()),
            "changed stream"
        );
        stream.seek(SeekFrom::Start(0))?;
        zfs(
            &[
                "receive",
                "-u",
                "-o",
                "canmount=off",
                "-o",
                "mountpoint=none",
                "-o",
                "readonly=on",
                &dataset,
            ],
            Stdio::from(stream),
        )?;
        inspect(&dataset, point, snapshot)?;
    }
    check!(members(&parent)? == expected, "incomplete quarantine");
    if receiving {
        zfs(
            &["set", "infrastructure:state=verified", &parent],
            Stdio::null(),
        )?;
    }
    Ok(Quarantine {
        dataset: parent,
        _lock: lock,
    })
}
