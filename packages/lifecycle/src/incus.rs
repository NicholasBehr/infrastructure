use super::*;
use serde_json::{json, Value};

#[derive(Copy, Clone, PartialEq)]
pub enum State {
    Online,
    Fenced,
    StoppedOnline,
    Isolated,
}
fn command(binary: &str, args: &[&str]) -> Result<Vec<u8>> {
    let out = tool(binary).args(args).output()?;
    if !out.status.success() {
        return Err(format!("{binary} {} failed", args[0]).into());
    }
    Ok(out.stdout)
}
pub fn incus(args: &[&str]) -> Result<()> {
    command("incus", args)?;
    Ok(())
}
pub fn list(args: &[&str]) -> Result<Vec<Value>> {
    Ok(serde_json::from_slice(&command("incus", args)?)?)
}
pub fn zfs(args: &[&str]) -> Result<String> {
    Ok(String::from_utf8(command("zfs", args)?)?.trim().into())
}
pub fn guid(dataset: &str) -> Result<u64> {
    Ok(zfs(&["get", "-Hp", "-o", "value", "guid", dataset])?.parse()?)
}
fn disabled(value: &Value) -> bool {
    value.is_null() || value == "false"
}
impl Scope {
    fn target(&self) -> String {
        format!("local:{}", self.instance)
    }
}
impl Plan {
    fn label(&self) -> String {
        format!("shutdown-{}", self.generation)
    }
}
impl Scope {
    pub fn source(&self, role: &str) -> String {
        format!("{}-{role}", self.deployment)
    }
    pub fn recovery(&self, point: &str, release: &Release) -> Result<()> {
        require!(
            point.starts_with("backup-guests-")
                && point
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-'),
            "unsafe recovery point"
        );
        let path = root()
            .join("var/lib/incus-backup/journals")
            .join(format!("{PROJECT}-{}-{point}/state.json", self.instance));
        let record: Value = serde_json::from_slice(&read(&path)?)?;
        let binding = &record["binding"];
        require!(
            record["schema_version"] == 1
                && record["project"] == PROJECT
                && record["phase"] == "cleaned"
                && record["window"].is_null()
                && record["instance"] == self.instance
                && record["instance_id"] == self.uuid
                && record["instance_kind"] == "container"
                && record["recovery_point"] == point
                && record["original_status"] == "Running"
                && binding["service_id"] == self.service_id
                && binding["repository_id"] == self.repository_id
                && binding["revision"] == release.revision
                && binding["image"] == release.image,
            "wrong recovery pair"
        );
        let snapshots = record["snapshots"]
            .as_array()
            .ok_or("missing backup volumes")?;
        let mut expected: BTreeSet<_> = self
            .volumes
            .iter()
            .filter(|(_, v)| v.backup)
            .map(|(role, v)| (v.pool.as_str(), self.source(role)))
            .collect();
        for item in snapshots {
            require!(
                item["snapshot"] == point
                    && expected.remove(&(
                        item["pool"].as_str().unwrap_or(""),
                        item["volume"].as_str().unwrap_or("").to_owned()
                    )),
                "unexpected backup member"
            );
        }
        require!(expected.is_empty(), "incomplete protected volume set");
        Ok(())
    }
}
impl Plan {
    pub fn images(&self) -> Result<()> {
        let all = list(&[
            "image",
            "list",
            "local:",
            "--project",
            PROJECT,
            "--format",
            "json",
        ])?;
        for r in [&self.before, &self.after] {
            require!(
                all.iter().any(|i| i["fingerprint"] == r.image
                    && i["type"] == "container"
                    && i["auto_update"] == false),
                "missing pinned image"
            );
        }
        Ok(())
    }
}
impl Scope {
    pub fn dataset(&self, role: &str) -> Result<String> {
        let (ds, observed) = self.dataset_identifier(role)?;
        require!(observed == self.volumes[role].guid, "wrong filesystem");
        Ok(ds)
    }
    pub(super) fn dataset_identifier(&self, role: &str) -> Result<(String, u64)> {
        let v = &self.volumes[role];
        let pools = list(&[
            "storage",
            "list",
            "local:",
            "--project",
            PROJECT,
            "--format",
            "json",
        ])?;
        let pool = pools
            .iter()
            .find(|p| p["name"] == v.pool)
            .ok_or("missing storage pool")?;
        let cfg = &pool["config"];
        let base = cfg["zfs.pool_name"]
            .as_str()
            .or(cfg["source"].as_str())
            .ok_or("missing pool dataset")?;
        require!(
            pool["driver"] == "zfs"
                && pool["status"] == "Created"
                && disabled(&cfg["volume.zfs.remove_snapshots"])
                && matches!(
                    (v.pool.as_str(), base),
                    ("fast", "system/incus/fast")
                        | ("bulk", "system/incus/bulk" | "bulk/incus/bulk")
                ),
            "unsafe storage pool"
        );
        let source = self.source(role);
        let volumes = list(&[
            "storage",
            "volume",
            "list",
            &format!("local:{}", v.pool),
            "--project",
            PROJECT,
            "--format",
            "json",
        ])?;
        let vol = volumes
            .iter()
            .find(|i| i["name"] == source && i["type"] == "custom")
            .ok_or("missing custom volume")?;
        let c = &vol["config"];
        require!(
            vol["project"] == PROJECT
                && vol["content_type"] == "filesystem"
                && vol["used_by"]
                    == json!([format!(
                        "/1.0/instances/{}?project={PROJECT}",
                        self.instance
                    )])
                && disabled(&c["zfs.block_mode"])
                && disabled(&c["zfs.remove_snapshots"])
                && c["size"] == format!("{}MiB", v.size_mib),
            "wrong or shared storage"
        );
        let ds = format!("{base}/custom/{PROJECT}_{source}");
        require!(
            zfs(&["get", "-Hp", "-o", "value", "type", &ds])? == "filesystem",
            "wrong filesystem"
        );
        let observed = guid(&ds)?;
        Ok((ds, observed))
    }
    fn nic(&self) -> Value {
        json!({"type":"nic","name":"eth0","network":self.network})
    }
    pub(super) fn labels<'a>(&'a self, r: &'a Release) -> [(&'static str, &'a str); 6] {
        [
            ("user.service.revision", &r.revision),
            ("user.infrastructure.version", &r.version),
            ("user.infrastructure.host", &self.host),
            ("user.infrastructure.service", &self.service),
            ("user.infrastructure.deployment", &self.deployment),
            ("user.infrastructure.upgrade", &self.upgrade),
        ]
    }
    pub fn check(&self, r: &Release, state: State) -> Result<()> {
        self.check_instance(r, state, false)
    }
    pub(super) fn check_instance(
        &self,
        r: &Release,
        state: State,
        reconstructed: bool,
    ) -> Result<()> {
        let all = list(&["list", "local:", "--project", PROJECT, "--format", "json"])?;
        let mut matches = all.iter().filter(|row| {
            row["name"] == self.instance
                || row["expanded_config"]["user.infrastructure.deployment"] == self.deployment
        });
        let row = matches.next().ok_or("missing deployment")?;
        let online = matches!(state, State::Online | State::StoppedOnline);
        let c = &row["expanded_config"];
        require!(
            matches.next().is_none()
                && row["name"] == self.instance
                && row["project"] == PROJECT
                && row["type"] == "container"
                && row["ephemeral"] == false
                && row["profiles"] == json!([])
                && row
                    .get("snapshots")
                    .is_some_and(|v| v.is_null() || v == &json!([]))
                && row["status"]
                    == if matches!(state, State::Fenced | State::StoppedOnline) {
                        "Stopped"
                    } else {
                        "Running"
                    }
                && c["volatile.uuid"] == self.uuid
                && c["volatile.base_image"] == r.image
                && self.labels(r).iter().all(|(key, value)| if reconstructed {
                    c[*key].is_null()
                } else {
                    c[*key] == *value
                })
                && c["limits.cpu"] == self.cpu.to_string()
                && c["limits.memory"] == format!("{}MiB", self.memory_mib)
                && c["boot.autostart"] == if online { "true" } else { "false" }
                && disabled(&c["security.privileged"])
                && c["raw.lxc"].is_null()
                && c["snapshots.schedule"].is_null()
                && c["user.service.restoring"].is_null()
                && c["user.service.failed-upgrade"].is_null(),
            "instance scope, release or configuration drift"
        );
        require!(
            list(&[
                "snapshot",
                "list",
                &self.target(),
                "--project",
                PROJECT,
                "--format",
                "json"
            ])?
            .is_empty(),
            "root snapshots prevent replacement"
        );
        let unprotected = self.volumes.get("data").is_some_and(|v| !v.backup);
        require!(
            if unprotected {
                c["user.service.data-backup"] == "false"
            } else {
                c["user.service.data-backup"].is_null()
            },
            "data policy drift"
        );
        let d = &row["expanded_devices"];
        require!(
            row["devices"] == *d
                && d.as_object()
                    .is_some_and(|v| v.len() == 1 + self.volumes.len() + usize::from(online))
                && d["root"]
                    == json!({"type":"disk","path":"/","pool":"fast","size":format!("{}MiB",self.root_mib)})
                && (!online || d["eth0"] == self.nic()),
            "unexpected root or network configuration"
        );
        for (role, v) in &self.volumes {
            require!(
                d[role]
                    == json!({"type":"disk","path":format!("/{role}"),"pool":v.pool,"source":self.source(role)}),
                "incorrect volume mount"
            );
            self.dataset(role)?;
        }
        Ok(())
    }
}
impl Plan {
    pub fn snapshot(&self, role: &str) -> Result<u64> {
        let v = &self.volumes[role];
        let ds = self.dataset(role)?;
        require!(
            zfs(&["get", "-Hp", "-o", "value", "mounted", &ds])? == "no",
            "filesystem still mounted"
        );
        incus(&[
            "storage",
            "volume",
            "snapshot",
            "create",
            &format!("local:{}", v.pool),
            &self.source(role),
            &self.label(),
            "--project",
            PROJECT,
        ])?;
        guid(&format!("{ds}@snapshot-{}", self.label()))
    }
    pub fn validate_set(&self, set: &BTreeMap<String, u64>) -> Result<()> {
        require!(
            self.volumes.keys().eq(set.keys()),
            "incomplete shutdown set"
        );
        for (role, v) in &self.volumes {
            let ds = self.dataset(role)?;
            let snap = format!("{ds}@snapshot-{}", self.label());
            let rows = list(&[
                "storage",
                "volume",
                "snapshot",
                "list",
                &format!("local:{}", v.pool),
                &self.source(role),
                "--project",
                PROJECT,
                "--format",
                "json",
            ])?;
            require!(
                rows.iter().any(|row| row["name"]
                    == format!("{}/{}", self.source(role), self.label())
                    && row["expires_at"].is_null())
                    && set[role] != 0
                    && guid(&snap)? == set[role]
                    && zfs(&[
                        "list",
                        "-H",
                        "-t",
                        "snapshot",
                        "-d",
                        "1",
                        "-s",
                        "createtxg",
                        "-o",
                        "name",
                        &ds
                    ])?
                    .lines()
                    .last()
                        == Some(snap.as_str()),
                "shutdown snapshot missing, expiring or superseded"
            );
        }
        Ok(())
    }
}
impl Scope {
    pub fn stop(&self) -> Result<()> {
        incus(&[
            "stop",
            &self.target(),
            "--project",
            PROJECT,
            "--timeout",
            "90",
        ])
    }
    pub fn start(&self) -> Result<()> {
        incus(&["start", &self.target(), "--project", PROJECT])
    }
}
impl Plan {
    pub fn fence(&self) -> Result<()> {
        incus(&[
            "config",
            "set",
            &self.target(),
            "boot.autostart=false",
            "--project",
            PROJECT,
        ])?;
        self.stop()?;
        incus(&[
            "config",
            "device",
            "remove",
            &self.target(),
            "eth0",
            "--project",
            PROJECT,
        ])
    }
    pub fn rebuild(&self) -> Result<()> {
        incus(&[
            "rebuild",
            &format!("local:{}", self.after.image),
            &self.target(),
            "--project",
            PROJECT,
        ])?;
        incus(&[
            "config",
            "set",
            &self.target(),
            &format!("user.service.revision={}", self.after.revision),
            &format!("user.infrastructure.version={}", self.after.version),
            "--project",
            PROJECT,
        ])
    }
    pub fn health(&self) -> Result<()> {
        self.check(&self.after, State::Isolated)?;
        for attempt in 0..60 {
            self.valid_time()?;
            if incus(&[
                "exec",
                &self.target(),
                "--project",
                PROJECT,
                "-T",
                "--",
                "/run/current-system/sw/bin/systemctl",
                "is-active",
                "--quiet",
                "multi-user.target",
            ])
            .is_ok()
            {
                break;
            }
            require!(attempt < 59, "offline boot timed out");
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        self.check(&self.after, State::Isolated)?;
        self.valid_time()?;
        #[cfg(feature = "native-test")]
        {
            backup::recovery_release::fenced_bridge(&self.scope)?;
            backup::recovery_release::health(&self.scope)?;
        }
        #[cfg(not(feature = "native-test"))]
        incus(&[
            "exec",
            &self.target(),
            "--project",
            PROJECT,
            "-T",
            "--",
            "/run/current-system/sw/bin/guest-offline-check",
        ])?;
        self.check(&self.after, State::Isolated)
    }
}
impl Scope {
    pub fn release(&self) -> Result<()> {
        incus(&[
            "config",
            "device",
            "add",
            &self.target(),
            "eth0",
            "nic",
            "name=eth0",
            &format!("network={}", self.network),
            "--project",
            PROJECT,
        ])?;
        // A failed start must not silently become a successful release on reboot.
        self.start()?;
        incus(&[
            "config",
            "set",
            &self.target(),
            "boot.autostart=true",
            "--project",
            PROJECT,
        ])
    }
}
impl Plan {
    pub fn contain(&self) {
        if self.check(&self.after, State::Isolated).is_ok() {
            let _ = self.stop();
        }
    }
}

#[cfg(any(feature = "native-test", feature = "reference-test"))]
impl Scope {
    // Call only after the first-install claim is durable.
    pub fn create_reference(&mut self, selected: &Release) -> Result<BTreeMap<String, u64>> {
        let scope = self;
        require!(
            PROJECT == "test" && scope.service == "reference" && scope.uuid.is_empty(),
            "invalid first placement"
        );
        incus(&[
            "init",
            &format!("local:{}", selected.image),
            &scope.target(),
            "--project",
            PROJECT,
            "--no-profiles",
            "-s",
            "fast",
            "-d",
            &format!("root,size={}MiB", scope.root_mib),
            "-c",
            &format!("limits.cpu={}", scope.cpu),
            "-c",
            &format!("limits.memory={}MiB", scope.memory_mib),
            "-c",
            "boot.autostart=false",
            "-c",
            &format!("user.infrastructure.host={}", scope.host),
            "-c",
            &format!("user.infrastructure.deployment={}", scope.deployment),
            "-c",
            "user.infrastructure.service=reference",
            "-c",
            &format!("user.infrastructure.upgrade={}", scope.upgrade),
            "-c",
            &format!("user.service.revision={}", selected.revision),
            "-c",
            &format!("user.infrastructure.version={}", selected.version),
        ])?;
        let rows = list(&["list", "local:", "--project", PROJECT, "--format", "json"])?;
        let [row] = rows.as_slice() else {
            return Err("unexpected placement inventory".into());
        };
        require!(
            row["name"] == scope.instance && row["status"] == "Stopped",
            "unexpected initial instance"
        );
        scope.uuid = row["expanded_config"]["volatile.uuid"]
            .as_str()
            .ok_or("missing initial UUID")?
            .into();
        let mut guids = BTreeMap::new();
        for role in ["persist", "data"] {
            if !scope.volumes.contains_key(role) {
                continue;
            }
            let disk = &scope.volumes[role];
            incus(&[
                "storage",
                "volume",
                "create",
                &format!("local:{}", disk.pool),
                &scope.source(role),
                &format!("size={}MiB", disk.size_mib),
                "security.shifted=true",
                "--project",
                PROJECT,
            ])?;
            incus(&[
                "config",
                "device",
                "add",
                &scope.target(),
                role,
                "disk",
                &format!("pool={}", disk.pool),
                &format!("source={}", scope.source(role)),
                &format!("path=/{role}"),
                "--project",
                PROJECT,
            ])?;
            let (_, guid) = scope.dataset_identifier(role)?;
            scope.volumes.get_mut(role).ok_or("unknown role")?.guid = guid;
            guids.insert(role.to_string(), guid);
        }
        Ok(guids)
    }
}
