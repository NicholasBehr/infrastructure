// Test-domain protocol. Only the isolated native runner may execute its decisions.
use super::*;
use serde_json::{json, Value};
use std::collections::BTreeSet;
mod git;
const REPO: &str = "NicholasBehr/infrastructure";
const ENROLL: &str = "infrastructure-test-enrollment-v1";
type Map<T> = BTreeMap<String, T>;
record!(Enrollment {
    repository:String, subject:String, host:String, installation:String,
    generation:u64, active:bool, assignment:String,
    repository_id:Option<String>, writer:Option<String>
});
record!(pub Build {
    schema:u32, target:String, kind:String, system:String, closure:String, artifact:String,
    #[serde(rename="isoSha256")] iso:Option<String>,
    #[serde(rename="metadataSha256")] metadata:Option<String>,
    #[serde(rename="rootfsSha256")] rootfs:Option<String>,
    #[serde(rename="incusFingerprint")] image:Option<String>
});
record!(pub Release {version:String,revision:String,build:Build});
record!(Catalog {releases:Vec<Release>,withdrawn:BTreeSet<String>});
record!(Contents {hosts:Map<Value>,enrollments:Map<Signed>,catalog:Map<Catalog>});
record!(Snapshot {schema:u32,repository:String,project:String,revision:String,generation:u64,previous:Option<String>,contents:Contents});

fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}
pub fn version(s: &str) -> Result<[u64; 3]> {
    let mut parts = s.split('.');
    let mut out = [0; 3];
    for n in &mut out {
        let part = parts.next().ok_or("invalid version")?;
        *n = part.parse()?;
        check!(part == n.to_string(), "noncanonical version");
    }
    check!(parts.next().is_none(), "invalid version");
    Ok(out)
}
fn store(s: &str) -> bool {
    s.strip_prefix("/nix/store/")
        .and_then(|v| v.split_once('-'))
        .is_some_and(|(hash, name)| {
            hash.len() == 32
                && hash
                    .bytes()
                    .all(|b| b"0123456789abcdfghijklmnpqrsvwxyz".contains(&b))
                && !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+-._?=".contains(&b))
        })
}
impl Build {
    fn identity(&self) -> Result<&str> {
        let id = match (&self.iso, &self.image, &self.metadata, &self.rootfs) {
            (Some(i), None, None, None) if self.kind == "host" => i,
            (None, Some(i), Some(m), Some(r))
                if self.kind == "container" && hex(m, 64) && hex(r, 64) =>
            {
                i
            }
            _ => return Err("invalid artifact evidence".into()),
        };
        check!(
            self.system == "x86_64-linux"
                && self.schema == 1
                && store(&self.artifact)
                && store(&self.closure)
                && hex(id, 64),
            "invalid inspection"
        );
        Ok(id)
    }
}
impl Catalog {
    fn validate(&self, target: &str, len: usize, prev: Option<&Self>) -> Result<()> {
        let mut ids = BTreeSet::new();
        let mut versions = BTreeSet::new();
        for r in &self.releases {
            check!(
                r.build.target == target
                    && hex(&r.revision, len)
                    && ids.insert(r.build.identity()?.to_owned())
                    && versions.insert(version(&r.version)?),
                "ambiguous release"
            );
        }
        check!(
            name(target) && !ids.is_empty() && self.withdrawn.is_subset(&ids),
            "invalid catalog"
        );
        if let Some(old) = prev {
            check!(
                self.releases.starts_with(&old.releases)
                    && old.withdrawn.is_subset(&self.withdrawn),
                "release history conflict"
            );
        }
        Ok(())
    }
}
// Quotas may change independently. Placement, owner, identity, upgrade ceiling,
// pool selection and protection remain administrative decisions.
fn assignment(runtime: &Value, id: &str) -> Result<String> {
    let host = &runtime["id"];
    let mut projection = json!([
        host,
        runtime["hostname"],
        runtime["system"],
        runtime["upgrade"]
    ]);
    if host != id {
        let g = &runtime["guests"][id];
        check!(!g.is_null(), "missing assignment");
        let v = &g["volumes"];
        projection = json!([
            projection,
            id,
            g["name"],
            g["service"],
            g["upgrade"],
            v["persist"]["pool"],
            v["data"]["pool"],
            v["data"]["backup"]
        ]);
    }
    Ok(digest(&encode(&projection)?))
}
fn validate_runtime(id: &str, runtime: &Value) -> Result<()> {
    let typed: reconcile::Runtime = serde_json::from_value(runtime.clone())?;
    let plan = typed.projection()?;
    reconcile::validate_inventory(runtime, &plan)?;
    check!(id == plan.id, "host mismatch");
    let budget = &runtime["budget"];
    let value = |v: &Value| {
        v.as_u64()
            .filter(|n| *n > 0 && *n <= u32::MAX.into())
            .ok_or("invalid allocation")
    };
    let mut used = [0u64; 4];
    for g in runtime["guests"]
        .as_object()
        .ok_or("missing guests")?
        .values()
    {
        used[0] += value(&g["cpu"])?;
        used[1] += value(&g["memoryMiB"])?;
        used[2] += value(&g["rootMiB"])?;
        for v in g["volumes"]
            .as_object()
            .ok_or("missing volumes")?
            .values()
            .filter(|v| !v.is_null())
        {
            used[if v["pool"] == "fast" { 2 } else { 3 }] += value(&v["sizeMiB"])?;
        }
    }
    if plan.system == "incus" {
        for (used, max) in used.into_iter().zip([
            &budget["cpu"],
            &budget["memoryMiB"],
            &budget["diskMiB"]["fast"],
            &budget["diskMiB"]["bulk"],
        ]) {
            check!(used <= value(max)?, "capacity exceeded");
        }
    }
    Ok(())
}
impl Snapshot {
    fn validate(&self, pin: &str, prior: Option<&Snapshot>) -> Result<Map<Enrollment>> {
        check!(
            self.schema == 1
                && self.repository == REPO
                && self.project == "test"
                && self.generation > 0,
            "wrong publication domain"
        );
        let c = &self.contents;
        let old = prior.map(|p| &p.contents);
        if let Some(o) = old {
            check!(
                o.enrollments
                    .keys()
                    .all(|id| c.enrollments.contains_key(id))
                    && o.catalog.keys().all(|k| c.catalog.contains_key(k)),
                "missing history"
            );
        }
        for (k, v) in &c.catalog {
            v.validate(k, self.revision.len(), old.and_then(|o| o.catalog.get(k)))?;
        }
        let mut entries = Map::new();
        let mut unique = BTreeSet::new();
        for (id, signed) in &c.enrollments {
            let e: Enrollment = verify(signed, ENROLL, pin)?;
            check!(
                e.repository == REPO
                    && e.subject == *id
                    && name(id)
                    && name(&e.host)
                    && hex(&e.installation, 64)
                    && hex(&e.assignment, 64)
                    && e.generation > 0,
                "wrong enrollment"
            );
            if let Some(last) = old.and_then(|o| o.enrollments.get(id)) {
                let p: Enrollment = decode(last.body.as_bytes())?;
                check!(p == e || e.generation > p.generation, "enrollment replay");
            }
            if e.active {
                let host = c.hosts.get(&e.host).ok_or("missing owner")?;
                check!(assignment(host, id)? == e.assignment, "assignment changed");
                if id == &e.host {
                    check!(
                        e.writer.is_none()
                            && e.repository_id.is_none()
                            && unique.insert(("host", e.installation.clone())),
                        "invalid host enrollment"
                    );
                } else {
                    for (kind, key) in [("writer", &e.writer), ("repository", &e.repository_id)] {
                        let k = key.as_ref().ok_or("missing binding")?;
                        check!(
                            hex(k, 64) && unique.insert((kind, k.clone())),
                            "shared credential"
                        );
                    }
                }
            }
            entries.insert(id.clone(), e);
        }
        let mut subjects = BTreeSet::new();
        let mut names = BTreeSet::new();
        // One provider per fleet. Older single-host plans reserved one slot.
        let mut provider = None;
        let mut reserved = 0u64;
        for (host, runtime) in &c.hosts {
            let limit = match runtime.get("providerConnections") {
                None => 1,
                Some(value) => value.as_u64().ok_or("invalid provider capacity")?,
            };
            check!(
                (1..=i32::MAX as u64).contains(&limit) && provider.get_or_insert(limit) == &limit,
                "inconsistent provider capacity"
            );
            if runtime["system"] == "incus" {
                let slots = runtime["backupConnections"]
                    .as_u64()
                    .ok_or("missing backup allocation")?;
                check!(
                    slots > 0 && slots <= limit - reserved,
                    "backup allocation exceeds provider capacity"
                );
                reserved += slots;
            }
            validate_runtime(host, runtime)?;
            let guests = runtime["guests"].as_object().ok_or("missing guests")?;
            for id in std::iter::once(host).chain(guests.keys()) {
                let (target, kind, n, policy) = if id == host {
                    (
                        &runtime["system"],
                        "host",
                        &runtime["hostname"],
                        &runtime["upgrade"],
                    )
                } else {
                    let g = &guests[id];
                    (&g["service"], "container", &g["name"], &g["upgrade"])
                };
                check!(
                    subjects.insert(id)
                        && names.insert(n.as_str().ok_or("missing name")?)
                        && matches!(policy.as_str(), Some("manual" | "patch" | "minor")),
                    "duplicate identity or invalid policy"
                );
                if let Some(e) = entries.get(id).filter(|e| e.active) {
                    check!(
                        e.host == *host
                            && entries
                                .get(host)
                                .is_some_and(|h| h.active && h.installation == e.installation),
                        "inactive or wrong owner"
                    );
                    let catalog = c
                        .catalog
                        .get(target.as_str().ok_or("missing target")?)
                        .ok_or("missing release evidence")?;
                    check!(
                        catalog.releases.iter().all(|r| r.build.kind == kind),
                        "wrong release kind"
                    );
                }
            }
        }
        Ok(entries)
    }
}

pub fn admin(args: &[String]) -> Result<()> {
    let words = args.iter().map(String::as_str).collect::<Vec<_>>();
    match words.as_slice() {
        ["reserve", remote, key, ids @ ..] => git::Remote::open(remote)?.reserve(key, ids),
        ["stage", remote, pubkey, oid, items] => {
            git::Remote::open(remote)?.stage(&pin(pubkey)?, oid, items)
        }
        ["pending", remote, admin] => git::Remote::open(remote)?.inspect(&pin(admin)?),
        ["enroll", runtime, id, installation, generation, state, key, credentials @ ..] => {
            let runtime: Value = decode(&read(runtime)?)?;
            let host = runtime["id"].as_str().ok_or("missing host")?;
            validate_runtime(host, &runtime)?;
            let (repository_id, writer) = match credentials {
                [] if id == &host => (None, None),
                [repo, writer] if id != &host && hex(repo, 64) && hex(writer, 64) => {
                    (Some(repo.to_string()), Some(writer.to_string()))
                }
                _ => return Err("expected deployment bindings".into()),
            };
            let generation = generation.parse()?;
            check!(
                generation > 0 && hex(installation, 64) && matches!(*state, "active" | "revoked"),
                "invalid enrollment"
            );
            let entry = Enrollment {
                repository: REPO.into(),
                host: host.into(),
                subject: id.to_string(),
                installation: installation.to_string(),
                generation,
                active: *state == "active",
                assignment: assignment(&runtime, id)?,
                repository_id,
                writer,
            };
            println!("{}", serde_json::to_string(&sign(key, ENROLL, &entry)?)?);
            Ok(())
        }
        ["publish", remote, input, key, admin, publisher] => {
            git::Remote::open(remote)?.publish(input, key, &pin(admin)?, &pin(publisher)?)
        }
        _ => Err("expected fleet reserve|pending|enroll|stage|publish".into()),
    }
}
record!(CheckpointV1 {
    generation: u64,
    oid: String,
    host: String,
    installation: String,
    admin: String,
    publisher: String
});
pub struct VerifiedHost {
    generation: u64,
    host: String,
    state: Snapshot,
    entries: Map<Enrollment>,
}
impl VerifiedHost {
    pub fn installation(&self) -> &str {
        &self.entries[&self.host].installation
    }
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn runtime(&self) -> &Value {
        &self.state.contents.hosts[&self.host]
    }
    pub fn binding(&self, id: &str) -> Option<(&str, &str)> {
        let e = self.entries.get(id)?;
        if !e.active || e.host != self.host {
            return None;
        }
        Some((e.repository_id.as_deref()?, e.writer.as_deref()?))
    }
    pub fn releases(&self, service: &str) -> impl Iterator<Item = (&Release, bool)> {
        self.state
            .contents
            .catalog
            .get(service)
            .into_iter()
            .flat_map(|c| {
                c.releases.iter().map(|r| {
                    (
                        r,
                        c.withdrawn
                            .contains(r.build.identity().expect("validated evidence")),
                    )
                })
            })
    }
}
// Pairing pins the independently supplied first tag. Checking an unchanged
// generation still requires an authenticated observation of the remote tip.
pub fn pull(args: &[&str]) -> Result<VerifiedHost> {
    let [remote, dir, rest @ ..] = args else {
        return Err("expected remote and checkpoint directory".into());
    };
    let dir = Path::new(dir);
    let lock = File::open(dir)?;
    lock.try_lock()?;
    let cp = dir.join("fleet.json");
    let mut floor: CheckpointV1 = match rest {
        [] => decode(&read(&cp)?)?,
        [host, installation, admin, publisher, generation, oid]
            if !cp.try_exists()? && name(host) && hex(installation, 64) =>
        {
            CheckpointV1 {
                host: host.to_string(),
                installation: installation.to_string(),
                admin: pin(admin)?,
                publisher: pin(publisher)?,
                generation: generation.parse()?,
                oid: oid.to_string(),
            }
        }
        _ => return Err("invalid pairing or already paired".into()),
    };
    let remote = git::Remote::open(remote)?;
    let (state, entries, oid) =
        remote.latest(floor.generation, &floor.oid, &floor.admin, &floor.publisher)?;
    remote.check_main(&state)?;
    let owner = entries.get(&floor.host).ok_or("missing installation")?;
    // Persist a verified withdrawal even when the installation no longer qualifies.
    if !cp.try_exists()? {
        check!(
            owner.host == floor.host && owner.installation == floor.installation && owner.active,
            "pairing denied"
        );
    }
    if !cp.try_exists()? || floor.oid != oid {
        floor.generation = state.generation;
        floor.oid = oid;
        atomic(dir, "fleet.json", &encode(&floor)?)?;
    }
    check!(
        owner.host == floor.host && owner.installation == floor.installation && owner.active,
        "installation withdrawn"
    );
    Ok(VerifiedHost {
        generation: state.generation,
        host: floor.host,
        state,
        entries,
    })
}
impl VerifiedHost {
    pub fn observe(&self, rows: &[Value]) -> Result<Map<&'static str>> {
        reconcile::observations(self.runtime(), rows)
    }
}
