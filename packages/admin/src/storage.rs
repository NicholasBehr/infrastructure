// One administrator-owned OpenSSH policy file for the disposable local provider.
// Never merge with an operator's login keys. The admin ledger lock covers edits.
use super::*;

const FILE: &str = "authorized_keys";
const HEADER: &str = "# infrastructure test writers v2\n";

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
            let exe = env::current_exe()?;
            let command = exe.to_str().ok_or("non-UTF8 admin path")?;
            let path = root.to_str().ok_or("non-UTF8 provider path")?;
            for value in [command, path] {
                check!(
                    value
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"/._-+".contains(&c)),
                    "unsafe forced-command path"
                );
            }
            if w.revoked {
                out.push_str("# revoked ");
            } else {
                out.push_str(&format!(
                    "restrict,command=\"{command} serve-writer {path} {id} {}\" ",
                    digest(w.public.as_bytes())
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
    pub fn active(&self, id: &str) -> Option<&str> {
        self.0
            .get(id)
            .filter(|w| !w.revoked)
            .map(|w| w.public.as_str())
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
        // Deny new sessions first, even when an existing writer is busy.
        drained(root, id)?;
        println!("revoked writer for {id}");
        Ok(())
    }
}

// Lock the stable deployment directory, never the replaceable policy inode.
// A shared holder must reread policy *after* acquiring its lock. Once the
// disabled policy is durable, one exclusive acquisition proves all commands
// admitted under the old key have exited.
fn deployment(root: &Path, id: &str) -> Result<File> {
    check!(name(id), "invalid deployment");
    let dir = root.join("deployments").join(id);
    check!(
        dir.canonicalize()? == dir && dir.is_dir(),
        "invalid deployment directory"
    );
    Ok(File::open(dir)?)
}

pub fn drained(root: &Path, id: &str) -> Result<()> {
    deployment(root, id)?
        .try_lock()
        .map_err(|_| "writer disabled but sessions not drained")?;
    Ok(())
}

pub fn serve(root: &Path, id: &str, fingerprint: &str) -> Result<()> {
    use std::os::unix::process::CommandExt;
    let guard = deployment(root, id)?;
    guard.lock_shared()?;
    let policy = Policy::load(root)?;
    policy.verify(id, fingerprint)?;
    check!(!policy.revoked(id), "writer revoked");
    let repo = root.join("deployments").join(id).join("repository");
    check!(
        repo.canonicalize()? == repo && repo.is_dir(),
        "invalid repository"
    );
    // Pass the lock into Borg itself so killing a supervising process cannot
    // leave an untracked server. Never execute the client's command string.
    rustix::io::fcntl_setfd(&guard, rustix::io::FdFlags::empty())?;
    Err(Command::new(env!("BORG"))
        .args(["serve", "--append-only", "--restrict-to-repository"])
        .arg(repo)
        .exec()
        .into())
}
