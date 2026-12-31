// Read-only test host controller. Reports are observations, never authority to act.
use super::*;
#[cfg(feature = "lab")]
pub(super) mod executor;
use serde_json::{json, Value};
use std::collections::BTreeSet;

#[derive(Deserialize)]
pub(super) struct Runtime {
    schema: u32,
    project: String,
    id: String,
    system: String,
    hostname: String,
    guests: BTreeMap<String, Guest>,
}
#[derive(Deserialize)]
struct Guest {
    host: String,
    name: String,
    service: String,
    cpu: u32,
    #[serde(rename = "memoryMiB")]
    memory_mib: u32,
    #[serde(rename = "rootMiB")]
    root_mib: u32,
    volumes: Volumes,
}
#[derive(Deserialize)]
struct Volumes {
    persist: Volume,
    data: Option<Volume>,
}
#[derive(Deserialize)]
struct Volume {
    pool: String,
    #[serde(rename = "sizeMiB")]
    size: u32,
    backup: Option<bool>,
}

impl Runtime {
    pub(super) fn projection(&self) -> Result<Plan> {
        let mut names = BTreeSet::new();
        let mut guests = BTreeMap::new();
        for (id, g) in &self.guests {
            check!(
                g.host == self.id
                    && name(&g.name)
                    && g.name != self.hostname
                    && names.insert(&g.name)
                    && g.cpu > 0
                    && g.memory_mib > 0
                    && g.root_mib > 0,
                "invalid guest placement or resources"
            );
            let mut protected = vec!["persist".to_string()];
            for v in std::iter::once(&g.volumes.persist).chain(&g.volumes.data) {
                check!(
                    v.size > 0 && matches!(v.pool.as_str(), "fast" | "bulk"),
                    "invalid volume"
                );
            }
            check!(
                g.volumes.persist.backup.is_none(),
                "unexpected persist backup override"
            );
            if let Some(data) = &g.volumes.data {
                if data.backup.ok_or("missing data backup policy")? {
                    protected.push("data".into());
                }
            }
            guests.insert(
                id.clone(),
                Assignment {
                    service: g.service.clone(),
                    protected,
                },
            );
        }
        let p = Plan {
            schema: self.schema,
            project: self.project.clone(),
            id: self.id.clone(),
            hostname: self.hostname.clone(),
            system: self.system.clone(),
            guests,
        };
        p.validate()?;
        Ok(p)
    }
}

pub(super) fn validate_inventory(value: &Value, plan: &Plan) -> Result<()> {
    // Only the public inventory projection may travel with encrypted grants.
    fn fields(v: &Value, allowed: &[&str]) -> Result<()> {
        check!(
            v.as_object()
                .is_some_and(|m| m.keys().all(|k| allowed.contains(&k.as_str()))),
            "unexpected public inventory field"
        );
        Ok(())
    }
    fields(
        value,
        &[
            "schema",
            "project",
            "id",
            "system",
            "hostname",
            "guests",
            "budget",
            "backupConnections",
            "upgrade",
        ],
    )?;
    if !value["budget"].is_null() {
        fields(&value["budget"], &["cpu", "memoryMiB", "diskMiB"])?;
        fields(&value["budget"]["diskMiB"], &["fast", "bulk"])?;
    }
    for guest in value["guests"]
        .as_object()
        .ok_or("missing guests")?
        .values()
    {
        fields(
            guest,
            &[
                "name",
                "host",
                "service",
                "cpu",
                "memoryMiB",
                "rootMiB",
                "volumes",
                "backup",
                "upgrade",
            ],
        )?;
        fields(&guest["volumes"], &["persist", "data"])?;
        fields(&guest["volumes"]["persist"], &["sizeMiB", "pool"])?;
        if !guest["volumes"]["data"].is_null() {
            fields(&guest["volumes"]["data"], &["sizeMiB", "pool", "backup"])?;
        }
        if !guest["backup"].is_null() {
            fields(&guest["backup"], &["windows", "retention"])?;
            fields(
                &guest["backup"]["retention"],
                &["last", "daily", "weekly", "monthly", "yearly"],
            )?;
        }
    }
    let runtime: Runtime = serde_json::from_value(value.clone())?;
    check!(
        &runtime.projection()? == plan,
        "signed runtime differs from assignment"
    );
    Ok(())
}

type Map = BTreeMap<String, String>;
#[derive(Deserialize)]
struct Instance {
    project: String,
    name: String,
    #[serde(rename = "type")]
    kind: String,
    status: String,
    expanded_config: Map,
    expanded_devices: BTreeMap<String, Map>,
}
const OWNER: &str = "user.infrastructure.host";
const ID: &str = "user.infrastructure.deployment";
const SERVICE: &str = "user.infrastructure.service";
fn field<'a>(map: &'a Map, key: &str) -> &'a str {
    map.get(key).map(String::as_str).unwrap_or("")
}
impl Instance {
    fn disk(&self, path: &str, pool: &str, source: &str) -> Option<&Map> {
        let mut disks = self
            .expanded_devices
            .values()
            .filter(|d| field(d, "type") == "disk" && field(d, "path") == path);
        let d = disks.next()?;
        (disks.next().is_none() && field(d, "pool") == pool && field(d, "source") == source)
            .then_some(d)
    }
    fn compare(&self, id: &str, g: &Guest) -> &'static str {
        let c = &self.expanded_config;
        if self.kind != "container"
            || self.name != g.name
            || field(c, OWNER) != g.host
            || field(c, ID) != id
            || field(c, SERVICE) != g.service
        {
            return "conflict";
        }
        let Some(root) = self.disk("/", "fast", "") else {
            return "storage-drift";
        };
        if self
            .disk(
                "/persist",
                &g.volumes.persist.pool,
                &format!("{id}-persist"),
            )
            .is_none()
        {
            return "storage-drift";
        }
        match &g.volumes.data {
            Some(v) if self.disk("/data", &v.pool, &format!("{id}-data")).is_none() => {
                return "storage-drift"
            }
            None if self
                .expanded_devices
                .values()
                .any(|d| field(d, "path") == "/data") =>
            {
                return "storage-drift"
            }
            _ => {}
        }
        if field(c, "limits.cpu") != g.cpu.to_string()
            || field(c, "limits.memory") != format!("{}MiB", g.memory_mib)
            || field(root, "size") != format!("{}MiB", g.root_mib)
        {
            return "resource-drift";
        }
        match self.status.as_str() {
            "Running" => "running",
            "Stopped" => "stopped",
            _ => "transitional",
        }
    }
}

fn observe(runtime: &Runtime, instances: &[Instance]) -> Result<BTreeMap<String, &'static str>> {
    let mut states = BTreeMap::new();
    for i in instances {
        check!(i.project == "test", "unexpected Incus project");
        if field(&i.expanded_config, OWNER) == runtime.id {
            let id = field(&i.expanded_config, ID);
            check!(name(id), "invalid managed instance ID");
            if !runtime.guests.contains_key(id) {
                states.insert(id.to_string(), "orphan");
            }
        }
    }
    for (id, g) in &runtime.guests {
        let mut matches = instances.iter().filter(|i| {
            i.name == g.name
                || (field(&i.expanded_config, OWNER) == runtime.id
                    && field(&i.expanded_config, ID) == id)
        });
        let state = match (matches.next(), matches.next()) {
            (None, None) => "missing",
            (Some(i), None) => i.compare(id, g),
            _ => "conflict",
        };
        states.insert(id.clone(), state);
    }
    Ok(states)
}

fn local_instances() -> Result<Vec<Instance>> {
    let tmp = tempfile::tempdir()?;
    let out = Command::new("/run/current-system/sw/bin/incus")
        .env_clear()
        .env("INCUS_CONF", tmp.path())
        .env("HOME", tmp.path())
        .args(["list", "local:", "--project", "test", "--format", "json"])
        .output()?;
    check!(
        out.status.success(),
        "cannot observe local Incus test project"
    );
    decode(&out.stdout)
}

pub fn inspect(runtime: &str, instances: &str) -> Result<Vec<u8>> {
    let runtime: Runtime = decode(&read(runtime)?)?;
    runtime.projection()?;
    encode(&observe(
        &runtime,
        &decode::<Vec<Instance>>(&read(instances)?)?,
    )?)
}

const REPORT: &str = "reconciliation.json";
pub fn invalidate(dir: &Path) -> Result<()> {
    if dir.join(REPORT).try_exists()? {
        fs::remove_file(dir.join(REPORT))?;
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}
pub fn reconcile(dir: &Path, identity: &str, runtime: &Path) -> Result<()> {
    let result = cycle(dir, identity, runtime, local_instances);
    if result.is_err() {
        invalidate(dir)?;
    }
    result
}
fn cycle(
    dir: &Path,
    identity: &str,
    path: &Path,
    scan: impl FnOnce() -> Result<Vec<Instance>>,
) -> Result<()> {
    let cp: Checkpoint = decode(&read(dir.join("checkpoint"))?)?;
    let (a, index) = verified(dir, identity, &cp)?;
    let raw = match &a.runtime {
        Some(value) => encode(value)?,
        None => read(path)?,
    };
    let runtime: Runtime = decode(&raw)?;
    check!(
        runtime.projection()? == a.plan,
        "runtime differs from approved assignment"
    );
    let instances = if runtime.system == "incus" {
        scan()?
    } else {
        vec![]
    };
    let mut guests = BTreeMap::new();
    for (id, state) in observe(&runtime, &instances)? {
        let granted = a.records.get(&id).is_some_and(Option::is_some);
        let decision = match (granted, state) {
            (false, "missing") => "hold",
            (false, _) | (_, "conflict" | "storage-drift" | "orphan") => "review",
            (true, "missing") => "needs-install",
            (true, "stopped") => "needs-start",
            (true, "resource-drift") => "needs-resize",
            (true, "running") => "monitor",
            _ => "wait",
        };
        guests.insert(
            id,
            json!({"granted":granted,"observed":state,"decision":decision}),
        );
    }
    let report = encode(
        &json!({"schema":1,"project":"test","host":runtime.id,"system":runtime.system,
        "generation":index.generation,"revision":a.revision,"expires":index.expires,
        "approval":index.digest,"runtime":digest(&raw),"guests":guests}),
    )?;
    check!(
        (a.runtime.is_some() || read(path)? == raw) && now()? < index.expires,
        "runtime changed or lease expired during reconciliation"
    );
    let target = dir.join(REPORT);
    if !target.try_exists()? || fs::read(target)? != report {
        atomic(dir, REPORT, &report)?;
    }
    println!("{}", std::str::from_utf8(&report)?);
    Ok(())
}

#[cfg(test)]
pub(super) fn fixture() -> Value {
    json!({"schema":1,"project":"test","id":"vm","hostname":"fixture","system":"incus",
        "guests":{"first":{"name":"example","service":"app","host":"vm","cpu":1,
            "memoryMiB":512,"rootMiB":4096,"volumes":{"persist":{"pool":"fast","sizeMiB":128},"data":null}}}})
}
#[cfg(test)]
fn instance() -> Value {
    json!({"project":"test","name":"example","type":"container","status":"Running",
        "expanded_config":{(OWNER):"vm",(ID):"first",(SERVICE):"app","limits.cpu":"1","limits.memory":"512MiB"},
        "expanded_devices":{"root":{"path":"/","type":"disk","size":"4096MiB","pool":"fast"},
            "persist":{"path":"/persist","type":"disk","pool":"fast","source":"first-persist"}}})
}
#[cfg(test)]
pub(super) fn test_cycle(dir: &Path, identity: &str, granted: bool) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let runtime = dir.join("runtime");
    let report = dir.join(REPORT);
    let decision = || -> Result<Value> {
        let raw = read(&report)?;
        assert!(!std::str::from_utf8(&raw)?.contains("test-writer"));
        let data: Value = decode(&raw)?;
        Ok(data["guests"]["first"]["decision"].clone())
    };
    fs::write(&runtime, encode(&fixture())?)?;
    {
        cycle(dir, identity, &runtime, || Ok(vec![]))?;
        assert_eq!(decision()?, if granted { "needs-install" } else { "hold" });
        let original = File::open(&report)?;
        cycle(dir, identity, &runtime, || Ok(vec![]))?;
        assert_eq!(original.metadata()?.ino(), report.metadata()?.ino());
    }
    cycle(dir, identity, &runtime, || {
        Ok(vec![serde_json::from_value(instance())?])
    })?;
    assert_eq!(decision()?, if granted { "monitor" } else { "review" });
    let mut changed = fixture();
    changed["guests"]["first"]["volumes"]["data"] =
        json!({"pool":"bulk","sizeMiB":512,"backup":true});
    fs::write(&runtime, encode(&changed)?)?;
    assert!(cycle(dir, identity, &runtime, || panic!(
        "scan before validating backup scope"
    ))
    .is_err());
    fs::write(&runtime, encode(&fixture())?)?;
    let mut changed = fixture();
    changed["guests"]["first"]["service"] = json!("wrong");
    assert!(cycle(dir, identity, &runtime, || {
        fs::write(&runtime, encode(&changed)?)?;
        Ok(vec![])
    })
    .is_err());
    assert!(cycle(dir, identity, &runtime, || panic!(
        "scan before validating runtime"
    ))
    .is_err());
    assert!(reconcile(dir, identity, &runtime).is_err());
    assert!(!report.exists());
    fs::write(&runtime, encode(&fixture())?)?;
    cycle(dir, identity, &runtime, || Ok(vec![]))?;
    Ok(())
}
#[test]
fn observation_boundaries() -> Result<()> {
    let mut runtime: Runtime = serde_json::from_value(fixture())?;
    let check_state = |value: Value| -> Result<_> {
        let actual = serde_json::from_value(value)?;
        Ok(observe(&runtime, &[actual])?["first"])
    };
    assert_eq!(check_state(instance())?, "running");
    let mut i = instance();
    i["status"] = json!("Stopped");
    assert_eq!(check_state(i.clone())?, "stopped");
    i["expanded_config"]["limits.cpu"] = json!("2");
    assert_eq!(check_state(i.clone())?, "resource-drift");
    i["expanded_devices"]["persist"]["source"] = json!("foreign");
    assert_eq!(check_state(i.clone())?, "storage-drift");
    i["expanded_config"][OWNER] = json!("foreign");
    assert_eq!(check_state(i.clone())?, "conflict");
    i["project"] = json!("prod");
    assert!(check_state(i).is_err());
    let items: Vec<Instance> = serde_json::from_value(json!([instance(), instance()]))?;
    assert_eq!(observe(&runtime, &items)?["first"], "conflict");
    runtime.guests.clear();
    assert_eq!(observe(&runtime, &items)?["first"], "orphan");
    Ok(())
}

#[cfg(feature = "fleet")]
pub(super) fn observations(
    runtime: &Value,
    rows: &[Value],
) -> Result<BTreeMap<String, &'static str>> {
    observe(
        &serde_json::from_value(runtime.clone())?,
        &decode::<Vec<Instance>>(&encode(&rows)?)?,
    )
}
