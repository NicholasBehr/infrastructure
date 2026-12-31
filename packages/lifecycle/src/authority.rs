use super::*;

pub fn name(id: &str) -> bool {
    id.len() <= 63
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && !id.ends_with('-')
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
pub fn hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
pub fn version(s: &str) -> Result<[u64; 3]> {
    let mut numbers = [0; 3];
    let mut parts = s.split('.');
    for n in &mut numbers {
        let p = parts.next().ok_or("invalid version")?;
        *n = p.parse()?;
        require!(n.to_string() == p, "noncanonical version");
    }
    require!(parts.next().is_none(), "invalid version");
    Ok(numbers)
}
#[derive(Serialize, Deserialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub image: String,
    pub revision: String,
    pub version: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Volume {
    pub pool: String,
    pub guid: u64,
    pub size_mib: u32,
    pub backup: bool,
}
#[derive(Serialize, Deserialize)]
pub struct Plan {
    #[serde(flatten)]
    pub scope: Scope,
    issued: u64,
    expires: u64,
    pub generation: u64,
    pub before: Release,
    pub after: Release,
}
impl std::ops::Deref for Plan {
    type Target = Scope;
    fn deref(&self) -> &Scope {
        &self.scope
    }
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub schema: u32,
    pub project: String,
    pub repository: String,
    pub service_id: String,
    pub repository_id: String,
    pub host: String,
    pub deployment: String,
    pub service: String,
    pub instance: String,
    pub uuid: String,
    pub upgrade: String,
    pub network: String,
    pub cpu: u32,
    pub memory_mib: u32,
    pub root_mib: u32,
    pub volumes: BTreeMap<String, Volume>,
}
impl Release {
    pub fn validated_version(&self) -> Result<[u64; 3]> {
        require!(
            hex(&self.image, 64) && (hex(&self.revision, 40) || hex(&self.revision, 64)),
            "invalid release pin"
        );
        version(&self.version)
    }
}

pub fn eligible(before: &Release, after: &Release, policy: &str) -> Result<bool> {
    let old = before.validated_version()?;
    let next = after.validated_version()?;
    Ok(before.image != after.image
        && before.revision != after.revision
        && next > old
        && old[0] == next[0]
        && (policy == "minor" || policy == "patch" && old[1] == next[1]))
}

impl Plan {
    pub fn valid_time(&self) -> Result<()> {
        let now = now()?;
        require!(
            self.issued <= now && now < self.expires && self.expires - self.issued <= 3600,
            "expired or invalid approval"
        );
        Ok(())
    }
    fn validate(&self, id: &str, identity: &str) -> Result<()> {
        self.scope.validate(id, identity)?;
        require!(self.generation > 0, "invalid generation");
        require!(
            eligible(&self.before, &self.after, &self.upgrade)?,
            "upgrade outside installed policy"
        );
        Ok(())
    }
}
impl Scope {
    pub fn validate(&self, id: &str, identity: &str) -> Result<()> {
        let fields: Vec<_> = identity.split_whitespace().collect();
        require!(
            self.schema == 1
                && matches!(self.upgrade.as_str(), "manual" | "patch" | "minor")
                && self.project == PROJECT
                && self.repository == "NicholasBehr/infrastructure"
                && id == self.deployment
                && hex(&self.service_id, 32)
                && hex(&self.repository_id, 64)
                && fields.len() == 5
                && fields[..3] == [PROJECT, &self.host, "incus"]
                && [
                    &self.host,
                    &self.deployment,
                    &self.instance,
                    &self.service,
                    &self.network
                ]
                .iter()
                .all(|v| name(v))
                && self.host != id
                && name(fields[3])
                && self.uuid.len() == 36
                && [8, 13, 18, 23]
                    .iter()
                    .all(|&i| self.uuid.as_bytes()[i] == b'-')
                && hex(&self.uuid.replace('-', ""), 32)
                && self.cpu > 0
                && self.root_mib > 0
                && self.memory_mib > 0,
            "wrong deployment scope"
        );
        require!(
            self.volumes.get("persist").is_some_and(|v| v.backup),
            "missing protected persistence"
        );
        let mut seen = BTreeSet::new();
        for (role, v) in &self.volumes {
            require!(
                matches!(role.as_str(), "persist" | "data")
                    && matches!(v.pool.as_str(), "fast" | "bulk")
                    && v.guid != 0
                    && seen.insert(v.guid)
                    && v.size_mib > 0,
                "invalid volume binding"
            );
        }
        Ok(())
    }
}
pub(super) fn pin(path: &Path) -> Result<String> {
    let key = fs::read_to_string(path)?;
    let mut fields = key.split_ascii_whitespace();
    require!(fields.next() == Some("ssh-ed25519"), "Ed25519 pin required");
    let public = fields.next().ok_or("missing signer key")?;
    require!(
        public.len() == 68
            && public
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"+/".contains(&b)),
        "invalid signer pin"
    );
    Ok(format!("ssh-ed25519 {public}"))
}
pub fn authorize(id: &str) -> Result<(Plan, String)> {
    let signed = signed_plan(id)?;
    signed.0.valid_time()?;
    Ok(signed)
}

// Cancellation authenticates an existing journal even after its lease ends.
// Only authorize() supplies a plan for execution.
pub(super) fn signed_plan(id: &str) -> Result<(Plan, String)> {
    let etc = root().join("etc/infrastructure");
    let dir = etc.join("lifecycle");
    let body = read(&dir.join(format!("{id}.json")))?;
    let admin = pin(&dir.join("admin.pub"))?;
    let publisher = pin(&dir.join("publisher.pub"))?;
    require!(admin != publisher, "independent pins required");
    for (role, key) in [("admin", admin), ("publisher", publisher)] {
        verify_signature(
            &body,
            role,
            &key,
            &format!("infrastructure-prod-{role}-upgrade-v1"),
            &dir.join(format!("{id}.{role}.sig")),
        )?;
    }
    let plan: Plan = serde_json::from_slice(&body)?;
    plan.validate(id, &fs::read_to_string(etc.join("identity"))?)?;
    // Renewing both signatures may extend the lease on an identical transition.
    let mut binding = serde_json::to_value(&plan)?;
    let fields = binding.as_object_mut().ok_or("invalid approval")?;
    fields.remove("issued");
    fields.remove("expires");
    Ok((
        plan,
        format!("{:x}", Sha256::digest(serde_json::to_vec(&binding)?)),
    ))
}

pub(super) fn verify_signature(
    body: &[u8],
    role: &str,
    key: &str,
    namespace: &str,
    signature: &Path,
) -> Result<()> {
    let tmp = tempfile::tempdir()?;
    fs::write(tmp.path().join("allowed"), format!("{role} {key}\n"))?;
    let mut child = Command::new(env!("SSH_KEYGEN"))
        .env_clear()
        .current_dir(tmp.path())
        .args([
            "-Y", "verify", "-n", namespace, "-I", role, "-f", "allowed", "-s",
        ])
        .arg(signature)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    child.stdin.take().unwrap().write_all(body)?;
    require!(child.wait()?.success(), "invalid authorization signature");
    Ok(())
}

pub fn approve_inventory(etc: &Path, runtime: &[u8], bindings: &[u8], known: &[u8]) -> Result<()> {
    let domain = if cfg!(any(feature = "fixture", feature = "native-test")) {
        "test"
    } else {
        "prod"
    };
    let mut body = Vec::with_capacity(96);
    for file in [runtime, bindings, known] {
        body.extend_from_slice(&Sha256::digest(file));
    }
    verify_signature(
        &body,
        "admin",
        &pin(&etc.join("backup-admin.pub"))?,
        &format!("infrastructure-{domain}-backup-v1"),
        &etc.join("backups.sig"),
    )
}
