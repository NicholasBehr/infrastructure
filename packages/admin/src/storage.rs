// One administrator-owned OpenSSH policy file for the disposable local provider.
// Never merge with an operator's login keys. The admin ledger lock covers edits.
use super::*;

const FILE: &str = "authorized_keys";
const HEADER: &str = "# infrastructure test writers v1\n";

struct Writer {
    public: String,
    revoked: bool,
}
#[derive(Default)]
pub struct Policy(BTreeMap<String, Writer>);

impl Policy {
    // Revoking a key must still work when the repository is unavailable.
    pub fn validate_paths(&self, root: &Path) -> Result<()> {
        for (id, writer) in &self.0 {
            if !writer.revoked {
                let repo = root.join("deployments").join(id).join("repository");
                check!(
                    repo.canonicalize()? == repo && repo.is_dir(),
                    "repository must be a real directory"
                );
            }
        }
        Ok(())
    }
    fn render(&self, root: &Path) -> Result<String> {
        let mut out = HEADER.to_string();
        let mut keys = BTreeSet::new();
        for (id, w) in &self.0 {
            check!(
                name(id) && keys.insert(&w.public) && public(&w.public)? == w.public,
                "invalid or reused writer"
            );
            let repo = root.join("deployments").join(id).join("repository");
            let path = repo.to_str().ok_or("non-UTF8 repository path")?;
            check!(
                path.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"/._-+".contains(&c)),
                "unsafe forced-command path"
            );
            if w.revoked {
                out.push_str("# revoked ");
            } else {
                out.push_str(&format!(
                    "restrict,command=\"{} serve --append-only --restrict-to-repository {path}\" ",
                    env!("BORG")
                ));
            }
            out.push_str(&format!("{} {id}\n", w.public));
        }
        Ok(out)
    }
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join(FILE);
        check!(
            path.symlink_metadata()?.is_file(),
            "expected private writer policy file"
        );
        let bytes = read(path)?;
        let text = std::str::from_utf8(&bytes)?;
        let mut policy = Self::default();
        for line in text
            .strip_prefix(HEADER)
            .ok_or("unknown writer policy")?
            .lines()
        {
            let mut fields = line.split_ascii_whitespace().rev();
            let id = fields.next().ok_or("missing writer ID")?;
            let key = fields.next().ok_or("missing writer key")?;
            let writer = Writer {
                public: format!("ssh-ed25519 {key}"),
                revoked: line.starts_with("# revoked "),
            };
            check!(
                policy.0.insert(id.to_owned(), writer).is_none(),
                "duplicate writer ID"
            );
        }
        check!(
            policy.render(root)? == text,
            "unexpected writer policy drift"
        );
        Ok(policy)
    }
    pub fn save(&self, root: &Path) -> Result<()> {
        let data = self.render(root)?;
        check!(data.len() <= LIMIT, "writer policy too large");
        atomic(root, FILE, data.as_bytes())?;
        check!(
            read(root.join(FILE))? == data.as_bytes(),
            "writer policy readback failed"
        );
        Ok(())
    }
    pub fn revoked(&self, id: &str) -> bool {
        self.0.get(id).is_some_and(|w| w.revoked)
    }
    pub fn verify(&self, id: &str, fingerprint: &str) -> Result<()> {
        let w = self.0.get(id).ok_or("missing writer authorization")?;
        check!(
            digest(w.public.as_bytes()) == fingerprint,
            "writer key changed"
        );
        Ok(())
    }
    pub fn enable(root: &Path, r: &Recovery) -> Result<()> {
        let mut policy = Self::load(root)?;
        let id = &r.deployment;
        check!(
            r.locator == format!("deployments/{id}/repository"),
            "unexpected repository locator"
        );
        if let Some(w) = policy.0.get(id) {
            check!(
                !w.revoked && w.public == r.writer_public,
                "revoked or conflicting writer"
            );
            return Ok(());
        }
        policy.0.insert(
            id.clone(),
            Writer {
                public: r.writer_public.clone(),
                revoked: false,
            },
        );
        policy.validate_paths(root)?;
        policy.save(root)
    }
    // The policy file is committed once for the whole host. On a retry
    // never undo an emergency revocation of an already installed new key.
    pub fn replace(&mut self, id: &str, old: &str, next: &str) -> Result<()> {
        let w = self.0.get_mut(id).ok_or("unknown writer")?;
        if w.public == next {
            return Ok(());
        }
        check!(
            w.revoked && digest(w.public.as_bytes()) == old,
            "old writer must be revoked"
        );
        w.public = next.to_owned();
        w.revoked = false;
        Ok(())
    }
    pub fn revoke(&mut self, root: &Path, id: &str) -> Result<()> {
        let w = self.0.get_mut(id).ok_or("unknown writer")?;
        w.revoked = true;
        self.save(root)?;
        println!("revoked writer for {id}");
        Ok(())
    }
}
