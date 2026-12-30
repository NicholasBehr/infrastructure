use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub windows: BTreeSet<String>,
    pub retention: BTreeMap<String, u32>,
}
#[derive(Deserialize)]
pub struct Runtime {
    schema: u32,
    project: String,
    id: String,
    system: String,
    hostname: String,
    #[serde(rename = "backupConnections")]
    pub connections: usize,
    guests: BTreeMap<String, Value>,
}
impl Runtime {
    pub fn load(registry: &Registry) -> Result<Self> {
        let etc = root().join("etc/infrastructure");
        let runtime: Self = serde_json::from_slice(&read(&etc.join("runtime.json"))?)?;
        let identity = fs::read_to_string(etc.join("identity"))?;
        let fields: Vec<_> = identity.split_whitespace().collect();
        require!(
            runtime.schema == 1
                && runtime.project == "prod"
                && runtime.system == "incus"
                && fields.len() == 5
                && fields[..4] == ["prod", &runtime.id, "incus", &runtime.hostname]
                && runtime.connections > 0
                && runtime.guests.len() == registry.deployments.len(),
            "invalid backup inventory"
        );
        for scope in &registry.deployments {
            runtime.policy(scope)?;
        }
        Ok(runtime)
    }
    pub fn policy(&self, s: &Scope) -> Result<Policy> {
        let g = self
            .guests
            .get(&s.deployment)
            .ok_or("missing runtime guest")?;
        require!(
            g["name"] == s.instance
                && g["host"] == s.host
                && g["service"] == s.service
                && g["upgrade"] == s.upgrade
                && g["cpu"] == s.cpu
                && g["memoryMiB"] == s.memory_mib
                && g["rootMiB"] == s.root_mib,
            "deployment inventory drift"
        );
        let volume = |role: &str| {
            s.volumes.get(role).map(|v| {
                let mut val = json!({"pool":v.pool,"sizeMiB":v.size_mib});
                if role == "data" {
                    val["backup"] = json!(v.backup);
                }
                val
            })
        };
        require!(
            g["volumes"] == json!({"persist":volume("persist"),"data":volume("data")}),
            "volume inventory drift"
        );
        let p: Policy = serde_json::from_value(g["backup"].clone())?;
        require!(
            (!p.windows.is_empty() || s.upgrade == "manual")
                && p.windows.iter().all(|w| WINDOWS.contains(&w.as_str()))
                && !p.retention.is_empty()
                && p.retention.iter().all(|(key, n)| *n > 0
                    && matches!(
                        key.as_str(),
                        "last" | "daily" | "weekly" | "monthly" | "yearly"
                    )),
            "invalid backup schedule"
        );
        Ok(p)
    }
    // Locks are shared by all runner invocations on this host, including upgrade captures.
    pub fn slot(&self) -> Result<File> {
        for i in 0..self.connections {
            let file = File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(journals().join(format!(".writer-{i}")))?;
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(std::fs::TryLockError::WouldBlock) => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err("host writer budget busy".into())
    }
}
const WINDOWS: [&str; 4] = ["night", "morning", "afternoon", "evening"];
impl Policy {
    pub fn due(&self, seconds: u64) -> Option<u64> {
        let latest = seconds / 21600;
        (latest.saturating_sub(3)..=latest)
            .rev()
            .find(|slot| self.windows.contains(WINDOWS[(slot % 4) as usize]))
    }
}
#[test]
fn catch_up() {
    let p = Policy {
        windows: BTreeSet::from(["morning".into()]),
        retention: BTreeMap::new(),
    };
    assert_eq!(p.due(86400), Some(1));
    assert_eq!(p.due(86400 + 21600), Some(5));
}
