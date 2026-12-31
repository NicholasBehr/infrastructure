// Compiled only into the opt-in lab package. No production or local-socket path.
use super::*;
mod rotation;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
const OP: &str = "user.infrastructure.operation";
const IMAGE: &str = include_str!(env!("REFERENCE_FINGERPRINT"));

fn random() -> Result<String> {
    let mut raw = [0; 32];
    File::open("/dev/urandom")?.read_exact(&mut raw)?;
    Ok(digest(&raw))
}
#[derive(Serialize, Deserialize, PartialEq, Clone, Copy, PartialOrd, Eq, Ord)]
enum Phase {
    Reserved,
    Created,
    Prepared,
    Ready,
}
record!(Journal {
    binding: String,
    operation: String,
    credential: String,
    phase: Phase
});

struct Lab<'a> {
    deadline: u64,
    runtime: &'a Path,
    raw: &'a [u8],
}
impl Lab<'_> {
    fn check(&self) -> Result<()> {
        check!(
            now()? < self.deadline && read(self.runtime)? == self.raw,
            "lease expired or runtime changed"
        );
        Ok(())
    }
    fn call(&self, args: &[&str], input: &[u8]) -> Result<Vec<u8>> {
        self.check()?;
        let mut child = Command::new("incus")
            .args(args)
            .env_remove("INCUS_REMOTE")
            .env_remove("INCUS_PROJECT")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        child.stdin.take().unwrap().write_all(input)?;
        let out = child.wait_with_output()?;
        if !out.status.success() {
            return Err(format!("test Incus {} failed", args[0]).into());
        }
        Ok(out.stdout)
    }
    fn json<T: serde::de::DeserializeOwned>(&self, args: &[&str]) -> Result<T> {
        decode(&self.call(args, b"")?)
    }
    fn preflight(&self, dir: &Path) -> Result<()> {
        let endpoint = fs::read_to_string(dir.join("endpoint"))?;
        let endpoint = endpoint.trim();
        let remotes: Value = self.json(&["remote", "list", "--format", "json"])?;
        let remote = &remotes["lab-test"];
        check!(
            endpoint.starts_with("https://incus-lab.")
                && endpoint.ends_with(":443")
                && remote["Addrs"] == json!([endpoint])
                && remote["Protocol"] == "incus"
                && remote["AuthType"] == "tls"
                && remote["Public"] == false,
            "unexpected test remote"
        );
        self.call(&["project", "show", "lab-test:test"], b"")?;
        let pools: Vec<Value> = self.json(&[
            "storage",
            "list",
            "lab-test:",
            "--project",
            "test",
            "--format",
            "json",
        ])?;
        for name in ["fast", "bulk"] {
            check!(
                pools
                    .iter()
                    .any(|p| p["name"] == name && p["driver"] == "zfs" && p["status"] == "Created"),
                "missing test ZFS pool"
            );
        }
        Ok(())
    }
    fn instance(&self, id: &str, g: &Guest) -> Result<Option<Value>> {
        let list: Vec<Value> =
            self.json(&["list", "lab-test:", "--project", "test", "--format", "json"])?;
        let mut matches = list
            .into_iter()
            .filter(|i| i["name"] == g.name || i["expanded_config"][ID] == id);
        let first = matches.next();
        check!(matches.next().is_none(), "duplicate deployment claim");
        Ok(first)
    }
    fn volume(&self, v: &Volume, source: &str) -> Result<Option<Value>> {
        let list: Vec<Value> = self.json(&[
            "storage",
            "volume",
            "list",
            &format!("lab-test:{}", v.pool),
            "--project",
            "test",
            "--format",
            "json",
        ])?;
        Ok(list
            .into_iter()
            .find(|x| x["type"] == "custom" && x["name"] == source))
    }
}
fn verify_volume(vol: &Value, v: &Volume, op: &str, guest: &str, attached: bool) -> Result<()> {
    let users = if attached {
        json!([format!("/1.0/instances/{guest}?project=test")])
    } else {
        json!([])
    };
    let c = &vol["config"];
    check!(
        vol["project"] == "test"
            && vol["type"] == "custom"
            && vol["content_type"] == "filesystem"
            && c[OP] == op
            && c["size"] == format!("{}MiB", v.size)
            && (c["zfs.block_mode"].is_null() || c["zfs.block_mode"] == "false")
            && vol["used_by"] == users,
        "wrong or shared test volume"
    );
    Ok(())
}
fn volumes(g: &Guest) -> impl Iterator<Item = (&'static str, &Volume)> {
    std::iter::once(("persist", &g.volumes.persist))
        .chain(g.volumes.data.iter().map(|v| ("data", v)))
}

fn owned(raw: Value, g: &Guest, id: &str, operation: &str, image: &str) -> Result<Instance> {
    let i: Instance = serde_json::from_value(raw.clone())?;
    let c = &i.expanded_config;
    check!(
        i.project == "test"
            && i.name == g.name
            && i.kind == "container"
            && raw["ephemeral"] == false
            && raw["profiles"] == json!([])
            && field(c, OWNER) == g.host
            && field(c, ID) == id
            && field(c, SERVICE) == "reference"
            && field(c, OP) == operation
            && field(c, "volatile.base_image") == image
            && field(c, "boot.autostart") == "false"
            && c.keys().all(|key| key.starts_with("volatile.")
                || key.starts_with("image.")
                || matches!(
                    key.as_str(),
                    OWNER | ID | SERVICE | OP | "boot.autostart" | "limits.cpu" | "limits.memory"
                ))
            && field(c, "limits.cpu") == g.cpu.to_string()
            && field(c, "limits.memory") == format!("{}MiB", g.memory_mib)
            && i.disk("/", "fast", "")
                .is_some_and(|d| field(d, "size") == format!("{}MiB", g.root_mib)),
        "instance ownership, isolation or resources changed"
    );
    for (role, d) in &i.expanded_devices {
        if role == "root" {
            check!(
                d.len() == 4 && field(d, "type") == "disk" && field(d, "path") == "/",
                "invalid root device"
            );
            continue;
        }
        let (_, v) = volumes(g)
            .find(|(r, _)| *r == role)
            .ok_or("unexpected device")?;
        check!(
            field(d, "type") == "disk"
                && field(d, "path") == format!("/{role}")
                && field(d, "source") == format!("{id}-{role}")
                && field(d, "pool") == v.pool
                && d.len() == 4,
            "unexpected mount"
        );
    }
    Ok(i)
}

pub(crate) fn dispatch(dir: &Path, args: &[&str]) -> Result<()> {
    check!(
        dir.metadata()?.permissions().mode() & 0o077 == 0,
        "private fixture directory required"
    );
    let identity = fs::read_to_string(dir.join("identity"))?;
    let [mode, runtime, id] = args else {
        check!(
            matches!(
                args,
                ["init"] | ["pair", _, _, _, _] | ["receive", _] | ["status"]
            ),
            "invalid lab command"
        );
        return receiver(
            dir,
            &identity,
            &args.iter().map(|x| x.to_string()).collect::<Vec<_>>(),
        );
    };
    check!(
        matches!(*mode, "prepare" | "execute" | "rotate" | "rollback"),
        "expected prepare, execute, rotate or rollback"
    );
    // Keep the checkpoint stable but permit independent deployments to overlap.
    let lock = File::open(dir)?;
    lock.try_lock_shared()?;
    let cp: Checkpoint = decode(&read(dir.join("checkpoint"))?)?;
    let (a, index) = verified(dir, &identity, &cp)?;
    let path = Path::new(runtime);
    let raw = read(path)?;
    if let Some(bound) = &a.runtime {
        check!(
            &decode::<Value>(&raw)? == bound,
            "runtime differs from signed inventory"
        );
    }
    let runtime: Runtime = decode(&raw)?;
    check!(
        runtime.projection()? == a.plan && runtime.system == "incus",
        "unapproved runtime"
    );
    let grant = a
        .records
        .get(*id)
        .and_then(Option::as_ref)
        .ok_or("missing or withdrawn grant")?;
    let g = &runtime.guests[*id];
    check!(
        g.service == "reference"
            && g.cpu <= 2
            && (256..=1024).contains(&g.memory_mib)
            && (2048..=8192).contains(&g.root_mib)
            && volumes(g).all(|(_, v)| v.size <= 1024),
        "only bounded reference fixtures supported"
    );
    let deployment_lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(dir.join(format!("lifecycle-{id}.lock")))?;
    deployment_lock.try_lock()?;
    let lab = Lab {
        deadline: index.expires,
        runtime: path,
        raw: &raw,
    };
    lab.preflight(dir)?;
    // Pin only this assignment across passes. Adding a sibling does not rotate this guest.
    let binding = digest(&encode(&(
        &a.recipient,
        grant,
        id,
        IMAGE.trim(),
        &decode::<Value>(&raw)?["guests"][*id],
        fs::read_to_string(dir.join("endpoint"))?,
    ))?);
    let filename = format!("lifecycle-{id}.json");
    let save = |j: &Journal| atomic(dir, &filename, &encode(j)?);
    let mut j: Journal = if dir.join(&filename).try_exists()? {
        let existing: Journal = decode(&read(dir.join(&filename))?)?;
        check!(existing.binding == binding, "operation inputs changed");
        existing
    } else {
        check!(
            matches!(*mode, "prepare" | "execute"),
            "deployment journal required"
        );
        check!(lab.instance(id, g)?.is_none(), "refusing to adopt instance");
        for (role, v) in volumes(g) {
            check!(
                lab.volume(v, &format!("{id}-{role}"))?.is_none(),
                "refusing to adopt volume"
            );
        }
        let credential = run(
            Command::new(env!("AGE")).args(["-a", "-r", &a.recipient]),
            random()?.as_bytes(),
        )?;
        let journal = Journal {
            binding,
            operation: random()?,
            credential,
            phase: Phase::Reserved,
        };
        save(&journal)?;
        journal
    };
    if matches!(*mode, "rotate" | "rollback")
        || dir.join(format!("rotation-{id}.json")).try_exists()?
    {
        check!(
            j.phase == Phase::Ready,
            "enroll the fixture before rotation"
        );
        let payload: Payload = decode(
            run(
                Command::new(env!("AGE"))
                    .args(["-d", "-i"])
                    .arg(dir.join("keys/age")),
                grant.as_bytes(),
            )?
            .as_bytes(),
        )?;
        return rotation::run_transaction(&lab, dir, g, id, &j, &payload.grant, mode);
    }
    execute(
        &lab,
        g,
        id,
        &mut j,
        save,
        dir,
        *mode == "prepare",
        IMAGE.trim(),
    )
}

fn execute(
    lab: &Lab<'_>,
    g: &Guest,
    id: &str,
    j: &mut Journal,
    save: impl Fn(&Journal) -> Result<()>,
    dir: &Path,
    prepare_only: bool,
    image: &str,
) -> Result<()> {
    let target = format!("lab-test:{}", g.name);
    let inspect = || -> Result<Instance> {
        owned(
            lab.instance(id, g)?.ok_or("instance disappeared")?,
            g,
            id,
            &j.operation,
            image,
        )
    };
    if lab.instance(id, g)?.is_none() {
        check!(j.phase == Phase::Reserved, "missing owned root");
        lab.call(
            &[
                "init",
                &format!("lab-test:{}", IMAGE.trim()),
                &target,
                "--project",
                "test",
                "--no-profiles",
                "--storage",
                "fast",
                "--device",
                &format!("root,size={}MiB", g.root_mib),
                "-c",
                "boot.autostart=false",
                "-c",
                &format!("limits.cpu={}", g.cpu),
                "-c",
                &format!("limits.memory={}MiB", g.memory_mib),
                "-c",
                &format!("{OWNER}={}", g.host),
                "-c",
                &format!("{ID}={id}"),
                "-c",
                &format!("{SERVICE}=reference"),
                "-c",
                &format!("{OP}={}", j.operation),
            ],
            b"",
        )?;
    }
    let mut i = inspect()?;
    if j.phase < Phase::Prepared {
        check!(i.status == "Stopped", "unprepared instance running");
        j.phase = Phase::Created;
        save(&j)?;
        for (role, v) in volumes(g) {
            let source = format!("{id}-{role}");
            let attached = i.expanded_devices.contains_key(role);
            if lab.volume(v, &source)?.is_none() {
                check!(!attached, "missing attached volume");
                lab.call(
                    &[
                        "storage",
                        "volume",
                        "create",
                        &format!("lab-test:{}", v.pool),
                        &source,
                        "--project",
                        "test",
                        &format!("size={}MiB", v.size),
                        &format!("{OP}={}", j.operation),
                    ],
                    b"",
                )?;
            }
            verify_volume(
                &lab.volume(v, &source)?.ok_or("missing volume")?,
                v,
                &j.operation,
                &g.name,
                attached,
            )?;
            if !attached {
                lab.call(
                    &[
                        "config",
                        "device",
                        "add",
                        &target,
                        role,
                        "disk",
                        &format!("pool={}", v.pool),
                        &format!("source={source}"),
                        &format!("path=/{role}"),
                        "--project",
                        "test",
                    ],
                    b"",
                )?;
            }
        }
        i = inspect()?;
    }
    check!(
        matches!(i.compare(id, g), "running" | "stopped"),
        "unready device configuration"
    );
    for (role, v) in volumes(g) {
        verify_volume(
            &lab.volume(v, &format!("{id}-{role}"))?
                .ok_or("volume disappeared")?,
            v,
            &j.operation,
            &g.name,
            true,
        )?;
    }
    if j.phase < Phase::Prepared {
        j.phase = Phase::Prepared;
        save(&j)?;
    }
    if prepare_only {
        println!("{id} prepared");
        return Ok(());
    }
    let secret = run(
        Command::new(env!("AGE"))
            .args(["-d", "-i"])
            .arg(dir.join("keys/age")),
        j.credential.as_bytes(),
    )?;
    if i.status == "Stopped" {
        lab.call(&["start", &target, "--project", "test"], b"")?;
    }
    // Never replace a credential after enrollment.
    let action = if j.phase == Phase::Ready {
        "verify"
    } else {
        "enroll"
    };
    for _ in 0..30 {
        let current = inspect()?;
        check!(
            current.compare(id, g) == "running",
            "guest not running offline"
        );
        if let Ok(out) = lab.call(
            &[
                "exec",
                &target,
                "--project",
                "test",
                "-T",
                "--",
                "/run/current-system/sw/bin/reference-check",
                action,
                if g.volumes.data.is_some() {
                    "data"
                } else {
                    "persist"
                },
            ],
            secret.as_bytes(),
        ) {
            if out == b"reference-ready\n" {
                lab.check()?;
                if j.phase != Phase::Ready {
                    j.phase = Phase::Ready;
                    save(&j)?;
                }
                println!("{id} ready offline");
                return Ok(());
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Err("offline readiness failed; inspect retained fixture".into())
}

#[test]
fn exclusive_filesystem_required() -> Result<()> {
    let v = Volume {
        size: 128,
        pool: "fast".into(),
        backup: None,
    };
    let mut vol = json!({"type":"custom","content_type":"filesystem","project":"test","config":{"size":"128MiB",(OP):"ours"},"used_by":[]});
    let validate = |item: &Value, attached| verify_volume(item, &v, "ours", "example", attached);
    validate(&vol, false)?;
    assert!(validate(&vol, true).is_err());
    vol["used_by"] = json!(["/1.0/instances/example?project=test"]);
    validate(&vol, true)?;
    for (field, value) in [
        ("project", json!("prod")),
        ("content_type", json!("block")),
        (
            "used_by",
            json!([
                "/1.0/instances/example?project=test",
                "/1.0/instances/other?project=test"
            ]),
        ),
    ] {
        let mut bad = vol.clone();
        bad[field] = value;
        assert!(validate(&bad, true).is_err());
    }
    for (field, value) in [(OP, "other"), ("size", "64MiB"), ("zfs.block_mode", "true")] {
        let mut bad = vol.clone();
        bad["config"][field] = json!(value);
        assert!(validate(&bad, true).is_err());
    }
    Ok(())
}
#[test]
fn reject_foreign_or_networked_instance() -> Result<()> {
    let runtime: Runtime = serde_json::from_value(fixture())?;
    let g = &runtime.guests["first"];
    let mut item = instance();
    item["ephemeral"] = json!(false);
    item["profiles"] = json!([]);
    let config = &mut item["expanded_config"];
    config[SERVICE] = json!("reference");
    config[OP] = json!("ours");
    config["volatile.base_image"] = json!(IMAGE.trim());
    config["boot.autostart"] = json!("false");
    let check = |value| owned(value, g, "first", "ours", IMAGE.trim());
    check(item.clone())?;
    for (key, value) in [
        (OP, "foreign"),
        ("volatile.base_image", "other"),
        ("security.privileged", "true"),
    ] {
        let mut bad = item.clone();
        bad["expanded_config"][key] = json!(value);
        assert!(check(bad).is_err());
    }
    item["expanded_devices"]["eth0"] = json!({"type":"nic"});
    assert!(check(item).is_err());
    Ok(())
}
