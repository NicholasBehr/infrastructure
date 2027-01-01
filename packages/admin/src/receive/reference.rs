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
fn prepare_volume(
    parent: &str,
    role: &str,
    pool: &str,
    point: Option<&str>,
    size: &str,
) -> Result<String> {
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
        &format!("size={size}"),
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

    fn published(&self, id: &str, role: &str, pool: &str, attached: bool) -> Result<bool> {
        let suffix = self
            .temporary
            .strip_prefix(&format!("recovery-{role}-"))
            .ok_or("invalid temporary volume")?;
        check!(
            suffix.len() == 24 && suffix.bytes().all(|b| b.is_ascii_hexdigit()) && self.guid != 0,
            "invalid publication identity"
        );
        let name = format!("{id}-{role}");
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
                && v["used_by"]
                    == if attached {
                        json!([format!("/1.0/instances/{id}?project=test")])
                    } else {
                        json!([])
                    }
                && v["config"]["security.shifted"] == "true"
                && v["config"]["size"] == volume_size(id),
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

const ROLES: [(&str, &str); 2] = [("persist", "fast"), ("data", "bulk")];

fn roles(id: &str) -> &'static [(&'static str, &'static str)] {
    if id == "reference-01" {
        &ROLES[..1]
    } else {
        &ROLES
    }
}

fn volume_size(id: &str) -> &'static str {
    if id == "reference-01" {
        "4096MiB"
    } else {
        "128MiB"
    }
}

fn publish(id: &str, parent: &str, copies: &[CopyIdentity]) -> Result<()> {
    let mut done = Vec::new();
    for (&(role, pool), copy) in roles(id).iter().zip(copies) {
        let published = copy.published(id, role, pool, false)?;
        check!(
            !published || !done.contains(&false),
            "invalid publication order"
        );
        done.push(published);
    }
    for (&(role, pool), (copy, already)) in roles(id).iter().zip(copies.iter().zip(done)) {
        if !already {
            incus(&[
                "storage",
                "volume",
                "rename",
                &format!("local:{pool}"),
                &copy.temporary,
                &format!("{id}-{role}"),
            ])?;
        }
        check!(
            copy.published(id, role, pool, false)?,
            "incomplete volume rename"
        );
    }
    zfs(
        &[
            "set",
            &format!("infrastructure:attempt={}", random()?),
            parent,
        ],
        Stdio::null(),
    )?;
    zfs(
        &["set", "infrastructure:state=reconstructing", parent],
        Stdio::null(),
    )?;
    Ok(())
}

fn attach(id: &str, role: &str, pool: &str) -> Result<()> {
    let volume = format!("{id}-{role}");
    incus(&[
        "config",
        "device",
        "add",
        &format!("local:{id}"),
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
    let id = scope["deployment"].as_str().ok_or("missing deployment")?;
    let root_mib = scope["root_mib"]
        .as_u64()
        .ok_or("unexpected lab recovery plan")?;
    let single = id == "reference-01";
    let volumes = &scope["volumes"];
    let layout = if single {
        !empty_data
            && scope["service"] == "reference"
            && scope["cpu"] == 1
            && scope["memory_mib"] == 512
            && volumes.as_object().is_some_and(|v| v.len() == 1)
            && volumes["persist"]["size_mib"] == 4096
            && volumes["persist"]["backup"] == true
    } else {
        volumes["data"]["backup"].as_bool() == Some(!empty_data)
            && volumes["data"]["pool"] == "bulk"
    };
    check!(
        matches!(scope["service"].as_str(), Some("reference" | "prowlarr"))
            && matches!(
                (id, root_mib),
                ("demo" | "reference-01", 4096) | ("demo" | "second", 2048)
            )
            && (root_mib == 4096 || scope["service"] == "reference")
            && scope["instance"] == id
            && scope["host"] == target
            && m["release"]["image"] == pin
            && layout
            && m["snapshots"]
                .as_array()
                .is_some_and(|v| v.len() == if empty_data || single { 1 } else { 2 })
            && scope["volumes"]["persist"]["pool"] == "fast",
        "unexpected lab recovery plan"
    );
    let lease = quarantine(dir, m, digest, target, mode)?;
    let parent = lease.dataset;
    let point = m["recovery_point"].as_str().ok_or("missing point")?;
    if mode != Mode::Reconstruct {
        check!(
            target_guest(id, root_mib)?.is_none(),
            "recovery target occupied"
        );
    }
    let copies: Vec<CopyIdentity> = if matches!(mode, Mode::Publish | Mode::Reconstruct) {
        let record = local(&parent, "infrastructure:publication")?;
        decode(record.as_bytes())?
    } else {
        if mode != Mode::Populate {
            zfs(
                &["set", "infrastructure:state=populating", &parent],
                Stdio::null(),
            )?;
        }
        let mut copies = Vec::new();
        for &(role, pool) in roles(id) {
            let source = (role == "persist" || !empty_data).then_some(point);
            let volume = prepare_volume(&parent, role, pool, source, volume_size(id))?;
            copies.push(CopyIdentity::new(pool, volume)?);
        }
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
    check!(
        copies.len() == roles(id).len() && copies.windows(2).all(|w| w[0].guid != w[1].guid),
        "invalid publication identities"
    );
    if mode != Mode::Reconstruct {
        publish(id, &parent, &copies)?;
    }
    let attempt = local(&parent, "infrastructure:attempt")?;
    check!(
        attempt.len() == 64 && attempt.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid reconstruction attempt"
    );
    Reconstruction {
        id,
        root_mib,
        parent: &parent,
        digest,
        pin,
        original: &m["instance_id"],
        attempt,
        copies: &copies,
    }
    .finish(dir)?;
    Ok(parent)
}

fn local(parent: &str, key: &str) -> Result<String> {
    zfs(
        &["get", "-Hp", "-s", "local", "-o", "value", key, parent],
        Stdio::null(),
    )
}

fn image_present(pin: &str) -> Result<bool> {
    let rows: Vec<Value> = decode(&incus(&["image", "list", "local:", "--format=json"])?)?;
    let mut found = false;
    for row in rows.iter().filter(|i| i["fingerprint"] == pin) {
        check!(
            !found && row["type"] == "container" && row["auto_update"] == false,
            "unexpected recovery image"
        );
        found = true;
    }
    Ok(found)
}

// The single-guest rehearsal still requires exclusive use of the project.
// In the two-guest fixture only admit a completed, never-started sibling
// whose UUID and attempt match its local quarantine record.
fn target_guest(id: &str, root_mib: u64) -> Result<Option<Value>> {
    let rows: Vec<Value> = decode(&incus(&["list", "local:", "--format=json"])?)?;
    let mut target = None;
    let mut sibling = false;
    for row in rows {
        if row["name"] == id {
            check!(target.replace(row).is_none(), "duplicate recovery target");
            continue;
        }
        let peer = if id == "demo" { "second" } else { "demo" };
        let c = &row["expanded_config"];
        let digest = c["user.infrastructure.recovery"]
            .as_str()
            .ok_or("unknown guest")?;
        check!(
            !sibling
                && root_mib == 2048
                && row["name"] == peer
                && row["project"] == "test"
                && row["type"] == "container"
                && row["status"] == "Stopped"
                && row["ephemeral"] == false
                && row["profiles"] == json!([])
                && row["last_used_at"] == "1970-01-01T00:00:00Z"
                && c["boot.autostart"] == "false"
                && digest.len() == 64
                && digest.bytes().all(|b| b.is_ascii_hexdigit())
                && row["expanded_devices"]
                    == json!({
                        "root":{"type":"disk","path":"/","pool":"fast","size":"2048MiB"},
                        "persist":{"type":"disk","pool":"fast","source":format!("{peer}-persist"),"path":"/persist"},
                        "data":{"type":"disk","pool":"bulk","source":format!("{peer}-data"),"path":"/data"}
                    }),
            "unexpected sibling during reconstruction"
        );
        let parent = format!("{ROOT}/{digest}");
        let uuid = local(&parent, "infrastructure:guest")?;
        let attempt = local(&parent, "infrastructure:attempt")?;
        check!(
            local(&parent, "infrastructure:state")? == "reconstructed"
                && !uuid.is_empty()
                && c["volatile.uuid"] == uuid
                && attempt.len() == 64
                && c["user.infrastructure.attempt"] == attempt,
            "unverified sibling"
        );
        sibling = true;
    }
    Ok(target)
}

struct Reconstruction<'a> {
    id: &'a str,
    root_mib: u64,
    parent: &'a str,
    digest: &'a str,
    pin: &'a str,
    original: &'a Value,
    attempt: String,
    copies: &'a [CopyIdentity],
}

impl Reconstruction<'_> {
    // Check both the guest view and Incus's reverse references before
    // adopting any completed step. Only the ordered disk prefix is valid.
    fn inspect(&self) -> Result<Option<(String, usize)>> {
        let id = self.id;
        let mut guest_state = None;
        let mut attached = 0;
        if let Some(guest) = target_guest(id, self.root_mib)? {
            let config = &guest["expanded_config"];
            let devices = &guest["expanded_devices"];
            let uuid = config["volatile.uuid"]
                .as_str()
                .ok_or("missing guest UUID")?;
            check!(
                guest["name"] == id
                    && guest["project"] == "test"
                    && guest["status"] == "Stopped"
                    && guest["type"] == "container"
                    && guest["ephemeral"] == false
                    && guest["profiles"] == json!([])
                    && guest["last_used_at"] == "1970-01-01T00:00:00Z"
                    && guest
                        .get("snapshots")
                        .is_some_and(|v| v.is_null() || v == &json!([]))
                    && config["boot.autostart"] == "false"
                    && config["volatile.base_image"] == self.pin
                    && config["user.infrastructure.recovery"] == self.digest
                    && config["user.infrastructure.attempt"] == self.attempt
                    && config["limits.cpu"] == "1"
                    && config["limits.memory"] == "512MiB"
                    && !uuid.is_empty()
                    && self.original != uuid
                    && guest["devices"] == *devices
                    && devices["root"]
                        == json!({"type":"disk","path":"/","pool":"fast","size":format!("{}MiB", self.root_mib)}),
                "unexpected or previously started recovery guest"
            );
            for &(role, pool) in roles(id) {
                if devices.get(role).is_none() {
                    break;
                }
                check!(
                    devices[role]
                        == json!({"type":"disk","pool":pool,"source":format!("{id}-{role}"),"path":format!("/{role}")}),
                    "wrong recovery attachment"
                );
                attached += 1;
            }
            check!(
                devices.as_object().is_some_and(|d| d.len() == 1 + attached),
                "unexpected recovery device"
            );
            guest_state = Some((uuid.to_owned(), attached));
        }
        for (i, (&(role, pool), copy)) in roles(id).iter().zip(self.copies).enumerate() {
            check!(
                copy.published(id, role, pool, attached > i)?,
                "missing published volume"
            );
        }
        Ok(guest_state)
    }

    fn finish(&self, dir: &Path) -> Result<()> {
        let id = self.id;
        let mut guest = self.inspect()?;
        let saved = local(self.parent, "infrastructure:guest")?;
        if !saved.is_empty() {
            check!(
                guest.as_ref().is_some_and(|(uuid, _)| uuid == &saved),
                "recovery UUID drift"
            );
        } else {
            check!(
                guest.as_ref().is_none_or(|(_, count)| *count == 0),
                "unbound recovery attachments"
            );
        }
        if !image_present(self.pin)? {
            check!(guest.is_none(), "missing image for existing recovery guest");
            incus(&[
                "image",
                "import",
                dir.join("image").to_str().ok_or("invalid path")?,
                dir.join("image.root").to_str().ok_or("invalid path")?,
                "local:",
            ])?;
            check!(image_present(self.pin)?, "imported image mismatch");
        }
        if guest.is_none() {
            incus(&[
                "init",
                &format!("local:{}", self.pin),
                &format!("local:{id}"),
                "--no-profiles",
                "-s",
                "fast",
                "-d",
                &format!("root,size={}MiB", self.root_mib),
                "-c",
                "boot.autostart=false",
                "-c",
                "limits.cpu=1",
                "-c",
                "limits.memory=512MiB",
                "-c",
                &format!("user.infrastructure.recovery={}", self.digest),
                "-c",
                &format!("user.infrastructure.attempt={}", self.attempt),
            ])?;
            guest = self.inspect()?;
        }
        let (uuid, count) = guest.ok_or("missing initialized guest")?;
        if saved.is_empty() {
            check!(count == 0, "unexpected initial attachments");
            zfs(
                &["set", &format!("infrastructure:guest={uuid}"), self.parent],
                Stdio::null(),
            )?;
        }
        for (index, &(role, pool)) in roles(id).iter().enumerate().skip(count) {
            attach(id, role, pool)?;
            check!(
                self.inspect()?
                    .is_some_and(|(id, n)| id == uuid && n == index + 1),
                "guest changed during attachment"
            );
        }
        zfs(
            &["set", "infrastructure:state=reconstructed", self.parent],
            Stdio::null(),
        )?;
        Ok(())
    }
}
