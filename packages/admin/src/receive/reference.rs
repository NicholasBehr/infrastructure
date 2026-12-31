// Narrow lab rehearsal on a newly installed test VM. No start or release action.
use super::*;

fn command(tool: &str, args: &[&str]) -> Result<Vec<u8>> {
    let bin = "/run/current-system/sw/bin";
    let output = Command::new(Path::new(bin).join(tool))
        .env_clear()
        .env("PATH", bin)
        .env("HOME", "/root")
        .stdin(Stdio::null())
        .args(args)
        .output()?;
    if !output.status.success() {
        return Err(format!("{} {} failed during isolated reconstruction", tool, args[0]).into());
    }
    Ok(output.stdout)
}
fn incus(args: &[&str]) -> Result<Vec<u8>> {
    let mut a = args.to_vec();
    a.extend(["--project", "test"]);
    command("incus", &a)
}
// Never reuse a half-written volume. Only publish names after both copies
// are unmounted. Failed attempts stay detached for inspection.
fn prepare_volume(parent: &str, role: &str, pool: &str, point: Option<&str>) -> Result<String> {
    let scratch = tempfile::tempdir_in("/run")?;
    let suffix = scratch
        .path()
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("invalid temporary directory")?;
    let volume = format!("recovery-{role}-{:.24}", digest(suffix.as_bytes()));
    let dataset = format!("system/incus/{pool}/custom/test_{volume}");

    let clone = format!("{ROOT}/{volume}");
    if let Some(point) = point {
        let source = format!("{parent}/{role}@snapshot-{point}");
        // Preserve the verified, unmounted original. The clone is test evidence.
        zfs(
            &[
                "clone",
                "-o",
                "readonly=on",
                "-o",
                "canmount=noauto",
                "-o",
                "mountpoint=legacy",
                "-o",
                "exec=off",
                "-o",
                "devices=off",
                "-o",
                "setuid=off",
                &source,
                &clone,
            ],
            Stdio::null(),
        )?;
    }
    incus(&[
        "storage",
        "volume",
        "create",
        &format!("local:{pool}"),
        &volume,
        "size=128MiB",
        "security.shifted=true",
    ])?;
    check!(
        property(&dataset, "mounted")? == "no"
            && property(&dataset, "mountpoint")? == "legacy"
            && property(&dataset, "type")? == "filesystem",
        "unexpected new volume"
    );
    let base = scratch.path().to_str().ok_or("invalid scratch directory")?;
    let src = format!("{base}/src");
    let dst = format!("{base}/dst");
    fs::create_dir(&src)?;
    fs::create_dir(&dst)?;
    // Never recursively clean a scratch path which could still be mounted.
    let scratch = scratch.keep();
    if point.is_some() {
        command(
            "mount",
            &["-t", "zfs", "-o", "ro,nosuid,nodev,noexec", &clone, &src],
        )?;
    }
    let result = (|| -> Result<()> {
        command(
            "mount",
            &["-t", "zfs", "-o", "nosuid,nodev,noexec", &dataset, &dst],
        )?;
        let copied = (|| -> Result<()> {
            check!(
                fs::read_dir(&dst)?.next().is_none(),
                "nonempty recovery volume"
            );
            if point.is_some() {
                command(
                    "cp",
                    &["-a", "--one-file-system", &format!("{src}/."), &dst],
                )?;
                File::open(&dst)?.sync_all()?;
            }
            Ok(())
        })();
        command("umount", &[&dst])?;
        copied
    })();
    if point.is_some() {
        command("umount", &[&src])?;
    }
    result?;
    fs::remove_dir(src)?;
    fs::remove_dir(dst)?;
    fs::remove_dir(scratch)?;
    check!(
        property(&dataset, "mounted")? == "no",
        "copy remains mounted"
    );
    Ok(volume)
}

// Persist both identities before making either name visible. Incus can finish
// a rename even if its caller never sees the reply.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CopyIdentity {
    temporary: String,
    guid: u64,
}
impl CopyIdentity {
    fn dataset(pool: &str, name: &str) -> String {
        format!("system/incus/{pool}/custom/test_{name}")
    }

    fn new(pool: &str, temporary: String) -> Result<Self> {
        let guid = property(&Self::dataset(pool, &temporary), "guid")?.parse()?;
        Ok(Self { temporary, guid })
    }

    fn published(&self, role: &str, pool: &str) -> Result<bool> {
        let suffix = self
            .temporary
            .strip_prefix(&format!("recovery-{role}-"))
            .ok_or("invalid temporary volume")?;
        check!(
            suffix.len() == 24 && suffix.bytes().all(|b| b.is_ascii_hexdigit()) && self.guid != 0,
            "invalid publication identity"
        );
        let name = format!("demo-{role}");
        let volumes: Vec<Value> = decode(&incus(&[
            "storage",
            "volume",
            "list",
            &format!("local:{pool}"),
            "--format=json",
        ])?)?;
        let mut matches = volumes.iter().filter(|v| {
            v["type"] == "custom" && (v["name"] == name || v["name"] == self.temporary)
        });
        let v = matches.next().ok_or("missing recovery volume")?;
        check!(
            matches.next().is_none()
                && v["project"] == "test"
                && v["content_type"] == "filesystem"
                && v["used_by"] == json!([])
                && v["config"]["security.shifted"] == "true"
                && v["config"]["size"] == "128MiB",
            "ambiguous or unsafe recovery volume"
        );
        let published = v["name"] == name;
        let dataset = Self::dataset(pool, if published { &name } else { &self.temporary });
        check!(
            property(&dataset, "guid")?.parse::<u64>()? == self.guid
                && property(&dataset, "mounted")? == "no"
                && property(&dataset, "mountpoint")? == "legacy"
                && property(&dataset, "type")? == "filesystem"
                && members(&dataset)? == [dataset].into(),
            "changed recovery volume"
        );
        Ok(published)
    }
}

fn publish(parent: &str, copies: &[CopyIdentity; 2]) -> Result<()> {
    let roles = [("persist", "fast"), ("data", "bulk")];
    let done = [
        copies[0].published("persist", "fast")?,
        copies[1].published("data", "bulk")?,
    ];
    check!(
        copies[0].guid != copies[1].guid && (done[0] || !done[1]),
        "invalid publication order"
    );
    for ((role, pool), (copy, already)) in roles.into_iter().zip(copies.iter().zip(done)) {
        if !already {
            incus(&[
                "storage",
                "volume",
                "rename",
                &format!("local:{pool}"),
                &copy.temporary,
                &format!("demo-{role}"),
            ])?;
        }
        check!(copy.published(role, pool)?, "incomplete volume rename");
    }
    zfs(
        &["set", "infrastructure:state=reconstructing", parent],
        Stdio::null(),
    )?;
    Ok(())
}

fn attach(role: &str, pool: &str) -> Result<()> {
    let volume = format!("demo-{role}");
    incus(&[
        "config",
        "device",
        "add",
        "local:demo",
        role,
        "disk",
        &format!("pool={pool}"),
        &format!("source={volume}"),
        &format!("path=/{role}"),
    ])?;
    Ok(())
}

pub fn rebuild(
    dir: &Path,
    m: &Value,
    digest: &str,
    target: &str,
    pin: &str,
    empty_data: bool,
    mode: Mode,
) -> Result<String> {
    let scope = &m["scope"];
    check!(
        scope["service"] == "reference"
            && scope["deployment"] == "demo"
            && scope["instance"] == "demo"
            && scope["host"] == target
            && m["release"]["image"] == pin
            && scope["volumes"]["data"]["backup"].as_bool() == Some(!empty_data)
            && m["snapshots"]
                .as_array()
                .is_some_and(|v| v.len() == if empty_data { 1 } else { 2 })
            && scope["volumes"]["persist"]["pool"] == "fast"
            && scope["volumes"]["data"]["pool"] == "bulk",
        "unexpected reference recovery plan"
    );
    let lease = quarantine(dir, m, digest, target, mode)?;
    let parent = lease.dataset;
    let point = m["recovery_point"].as_str().ok_or("missing point")?;
    let empty: Vec<Value> = decode(&incus(&["list", "local:", "--format=json"])?)?;
    check!(empty.is_empty(), "test project must be empty");
    let copies: [CopyIdentity; 2] = if mode == Mode::Publish {
        let record = zfs(
            &[
                "get",
                "-Hp",
                "-s",
                "local",
                "-o",
                "value",
                "infrastructure:publication",
                &parent,
            ],
            Stdio::null(),
        )?;
        decode(record.as_bytes())?
    } else {
        if mode != Mode::Populate {
            zfs(
                &["set", "infrastructure:state=populating", &parent],
                Stdio::null(),
            )?;
        }
        let copies = [
            CopyIdentity::new(
                "fast",
                prepare_volume(&parent, "persist", "fast", Some(point))?,
            )?,
            CopyIdentity::new(
                "bulk",
                prepare_volume(&parent, "data", "bulk", (!empty_data).then_some(point))?,
            )?,
        ];
        let record = serde_json::to_string(&copies)?;
        zfs(
            &[
                "set",
                &format!("infrastructure:publication={record}"),
                &parent,
            ],
            Stdio::null(),
        )?;
        zfs(
            &["set", "infrastructure:state=publishing", &parent],
            Stdio::null(),
        )?;
        copies
    };
    publish(&parent, &copies)?;
    incus(&[
        "image",
        "import",
        dir.join("image").to_str().ok_or("invalid path")?,
        dir.join("image.root").to_str().ok_or("invalid path")?,
        "local:",
    ])?;
    incus(&[
        "init",
        &format!("local:{pin}"),
        "local:demo",
        "--no-profiles",
        "-s",
        "fast",
        "-d",
        "root,size=4096MiB",
        "-c",
        "boot.autostart=false",
        "-c",
        "limits.cpu=1",
        "-c",
        "limits.memory=512MiB",
        "-c",
        &format!("user.infrastructure.recovery={digest}"),
    ])?;
    attach("persist", "fast")?;
    attach("data", "bulk")?;
    let rows: Vec<Value> = decode(&incus(&["list", "local:", "--format=json"])?)?;
    let [guest] = rows.as_slice() else {
        return Err("unexpected guest count".into());
    };
    let config = &guest["expanded_config"];
    let devices = &guest["expanded_devices"];
    check!(
        guest["name"] == "demo"
            && guest["project"] == "test"
            && guest["status"] == "Stopped"
            && guest["type"] == "container"
            && guest["ephemeral"] == false
            && guest["profiles"] == json!([])
            && config["boot.autostart"] == "false"
            && config["volatile.base_image"] == pin
            && config["user.infrastructure.recovery"] == digest
            && config["volatile.uuid"]
                .as_str()
                .is_some_and(|v| !v.is_empty())
            && config["volatile.uuid"] != m["instance_id"]
            && devices.as_object().is_some_and(|d| d.len() == 3)
            && ["root", "persist", "data"]
                .iter()
                .all(|key| devices[*key]["type"] == "disk")
            && devices["persist"]["source"] == "demo-persist"
            && devices["data"]["source"] == "demo-data",
        "reconstructed guest failed isolation check"
    );
    zfs(
        &["set", "infrastructure:state=reconstructed", &parent],
        Stdio::null(),
    )?;
    Ok(parent)
}
