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

pub fn quarantine(dir: &Path, m: &Value, digest: &str, target: &str) -> Result<String> {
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
    fenced(&parent)?;
    let point = m["recovery_point"].as_str().ok_or("missing point")?;
    for snapshot in m["snapshots"].as_array().ok_or("missing snapshots")? {
        let role = snapshot["role"].as_str().ok_or("missing role")?;
        check!(matches!(role, "persist" | "data"), "invalid role");
        let dataset = format!("{parent}/{role}");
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
        fenced(&dataset)?;
        let snap = format!("{dataset}@snapshot-{point}");
        check!(
            property(&dataset, "readonly")? == "on"
                && property(&snap, "guid")?.parse::<u64>()?
                    == snapshot["guid"].as_u64().ok_or("missing GUID")?
                && zfs(
                    &[
                        "list",
                        "-Hr",
                        "-t",
                        "filesystem,volume,snapshot",
                        "-o",
                        "name",
                        &dataset
                    ],
                    Stdio::null()
                )? == format!("{dataset}\n{snap}"),
            "received snapshot or isolation mismatch"
        );
    }
    zfs(
        &["set", "infrastructure:state=verified", &parent],
        Stdio::null(),
    )?;
    Ok(parent)
}
