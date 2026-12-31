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
fn prepare_volume(parent: &str, role: &str, pool: &str, point: Option<&str>) -> Result<()> {
    let volume = format!("demo-{role}");
    let dataset = format!("system/incus/{pool}/custom/test_{volume}");

    let clone = format!("{parent}/copy-{role}");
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
    let scratch = tempfile::tempdir_in("/run")?;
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
    zfs(
        &["set", "infrastructure:state=reconstructing", &parent],
        Stdio::null(),
    )?;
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
    prepare_volume(&parent, "persist", "fast", Some(point))?;
    prepare_volume(&parent, "data", "bulk", (!empty_data).then_some(point))?;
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
