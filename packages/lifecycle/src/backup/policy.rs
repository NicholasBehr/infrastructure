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
    guests: BTreeMap<String, Guest>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enrollment {
    endpoint: Endpoint,
    deployments: Vec<Binding>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    deployment: String,
    network: String,
    service_id: String,
    repository_id: String,
    #[cfg(feature = "native-test")]
    first_install: Option<String>,
    uuid: String,
    guids: BTreeMap<String, u64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Guest {
    name: String,
    host: String,
    service: String,
    upgrade: String,
    cpu: u32,
    #[serde(rename = "memoryMiB")]
    memory_mib: u32,
    #[serde(rename = "rootMiB")]
    root_mib: u32,
    volumes: BTreeMap<String, Option<Disk>>,
    backup: Policy,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Disk {
    pool: String,
    #[serde(rename = "sizeMiB")]
    size_mib: u32,
    backup: Option<bool>,
}
impl Runtime {
    pub fn load() -> Result<(Registry, Self)> {
        let etc = root().join("etc/infrastructure");
        #[cfg(feature = "native-test")]
        let inventory = serde_json::to_vec(fleet::local()?.runtime())?;
        #[cfg(not(feature = "native-test"))]
        let inventory = read(&etc.join("runtime.json"))?;
        let bindings = read(&etc.join("backups.json"))?;
        let known = read(&etc.join("backup_known_hosts"))?;
        approve_inventory(&etc, &inventory, &bindings, &known)?;
        let runtime: Self = serde_json::from_slice(&inventory)?;
        #[cfg(feature = "native-test")]
        require!(runtime.connections == 1, "test provider connection limit");
        let mut enrollment: Enrollment = serde_json::from_slice(&bindings)?;
        enrollment.endpoint.known_hosts = known;
        #[cfg(feature = "fixture")]
        if enrollment.endpoint.paired {
            let value: Value = serde_json::from_slice(&inventory)?;
            // The simulated runner exercises prod inventory against test-only grants.
            #[cfg(feature = "fixture")]
            let value = {
                let mut test = value;
                test["project"] = json!("test");
                test
            };
            enrollment.endpoint.runtime_digest =
                format!("{:x}", Sha256::digest(serde_json::to_vec(&value)?));
        }
        let identity = fs::read_to_string(etc.join("identity"))?;
        let fields: Vec<_> = identity.split_whitespace().collect();
        require!(
            runtime.schema == 1
                && runtime.project == PROJECT
                && runtime.system == "incus"
                && fields.len() == 5
                && fields[..4] == [PROJECT, &runtime.id, "incus", &runtime.hostname]
                && runtime.connections > 0
                && runtime.guests.len() == enrollment.deployments.len(),
            "invalid backup inventory"
        );
        let mut deployments = Vec::new();
        let mut seen = BTreeSet::new();
        for binding in enrollment.deployments {
            let g = runtime
                .guests
                .get(&binding.deployment)
                .ok_or("unassigned backup enrollment")?;
            require!(
                g.host == runtime.id && g.name != runtime.hostname,
                "wrong guest placement"
            );
            #[cfg(feature = "native-test")]
            let binding = if let Some(ref installation) = binding.first_install {
                require!(
                    binding.deployment == "demo"
                        && runtime.id == "vm"
                        && binding.uuid.is_empty()
                        && binding.guids.is_empty()
                        && installation
                            == &provision::digest(&read(Path::new(
                                "/var/lib/host-provision/keys/reader.pub"
                            ))?),
                    "invalid first placement enrollment"
                );
                let mut first = binding;
                // Only the installer may consume a vacant identity. The normal
                // supplied() path rejects missing UUIDs and zero GUIDs.
                if let Some(facts) = placement::facts(&first.repository_id, &first.service_id)? {
                    first.uuid = facts.uuid;
                    first.guids = facts.guids;
                } else {
                    first.guids = g
                        .volumes
                        .iter()
                        .filter(|(_, v)| v.is_some())
                        .map(|(k, _)| (k.clone(), 0))
                        .collect();
                }
                first
            } else {
                require!(
                    !binding.uuid.is_empty(),
                    "explicit first placement required"
                );
                binding
            };
            let mut volumes = BTreeMap::new();
            for (role, disk) in &g.volumes {
                let Some(disk) = disk else {
                    require!(role == "data", "missing volume declaration");
                    continue;
                };
                let backup = match role.as_str() {
                    "persist" if disk.backup.is_none() => true,
                    "data" => disk.backup.ok_or("missing data policy")?,
                    _ => return Err("invalid volume policy".into()),
                };
                let guid = *binding.guids.get(role).ok_or("missing enrolled volume")?;
                require!(
                    (cfg!(feature = "native-test") && binding.uuid.is_empty() && guid == 0)
                        || seen.insert(guid),
                    "duplicate enrolled filesystem"
                );
                volumes.insert(
                    role.clone(),
                    Volume {
                        pool: disk.pool.clone(),
                        size_mib: disk.size_mib,
                        backup,
                        guid,
                    },
                );
            }
            require!(
                volumes.len() == binding.guids.len(),
                "unexpected enrolled volume"
            );
            let scope = Scope {
                schema: runtime.schema,
                project: runtime.project.clone(),
                repository: "NicholasBehr/infrastructure".into(),
                host: runtime.id.clone(),
                deployment: binding.deployment,
                instance: g.name.clone(),
                service: g.service.clone(),
                upgrade: g.upgrade.clone(),
                cpu: g.cpu,
                memory_mib: g.memory_mib,
                root_mib: g.root_mib,
                volumes,
                network: binding.network,
                uuid: binding.uuid,
                repository_id: binding.repository_id,
                service_id: binding.service_id,
            };
            runtime.policy(&scope)?;
            deployments.push(scope);
        }
        Ok((
            Registry {
                endpoint: enrollment.endpoint,
                deployments,
            },
            runtime,
        ))
    }
    pub fn policy(&self, s: &Scope) -> Result<&Policy> {
        let p = &self
            .guests
            .get(&s.deployment)
            .ok_or("missing runtime guest")?
            .backup;
        require!(
            (!p.windows.is_empty() || s.upgrade == "manual")
                && valid_windows(&p.windows)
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
        writer_slot(self.connections)
    }
}

pub(super) fn writer_slot(connections: usize) -> Result<File> {
    for i in 0..connections {
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(journals().join(format!(".writer-{i}")))?;
        // The isolated provider permits one session. Wait without
        // taking a sibling's instance lock or cancelling its work.
        #[cfg(feature = "native-test")]
        if connections == 1 {
            file.lock()?;
            return Ok(file);
        }
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err("host writer budget busy".into())
}
const WINDOWS: [&str; 4] = ["night", "morning", "afternoon", "evening"];
pub(super) fn valid_windows(windows: &BTreeSet<String>) -> bool {
    windows.iter().all(|w| WINDOWS.contains(&w.as_str()))
}

impl Policy {
    pub fn due(&self, seconds: u64) -> Option<u64> {
        due(&self.windows, seconds)
    }
}

pub(super) fn due(windows: &BTreeSet<String>, seconds: u64) -> Option<u64> {
    let latest = seconds / 21600;
    (latest.saturating_sub(3)..=latest)
        .rev()
        .find(|slot| windows.contains(WINDOWS[(slot % 4) as usize]))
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
