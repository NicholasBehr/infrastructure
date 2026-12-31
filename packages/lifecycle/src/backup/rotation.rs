// Private constructors and consuming transitions keep one exclusive OS lock
// alive across capture, revalidation, mutation and durable incident cleanup.
use super::*;

pub(crate) struct Rotation<'a> {
    run: &'a Run,
    post: bool,
    _lock: File,
    pending: PathBuf,
}
pub(crate) struct Captured<'a> {
    transaction: Rotation<'a>,
    since: u128,
    digest: String,
}
pub(crate) struct Verified<'a> {
    transaction: Rotation<'a>,
    point: String,
}

impl<'a> Rotation<'a> {
    pub(crate) fn begin(run: &'a Run, post: bool) -> Result<Self> {
        let id = &run.plan.instance;
        let lock = instance_lock(id)?;
        lock.lock()?;
        let pending = journals().join(format!("{id}.pending"));
        require!(
            !pending.try_exists()?,
            "unresolved backup or lifecycle incident"
        );
        Ok(Self {
            run,
            post,
            _lock: lock,
            pending,
        })
    }
    pub(crate) fn capture(self) -> Result<Captured<'a>> {
        let since = nanos()?;
        let p = &self.run.plan;
        let digest = self.capture_pair(p)?;
        Ok(Captured {
            transaction: self,
            since,
            digest,
        })
    }
    fn capture_pair(&self, plan: &Plan) -> Result<String> {
        // The failure suite simulates only the immutable pair, never the lock
        // or the worker. The integrated fixture uses the real Borg path.
        #[cfg(feature = "fixture")]
        if root().join("mock-capture").exists() {
            let out = tool("mock-capture").arg(&plan.instance).output()?;
            require!(out.status.success(), "capture failed");
            let digest = std::str::from_utf8(&out.stdout)?.trim_end();
            require!(hex(digest, 64), "malformed fixture receipt");
            return Ok(digest.to_owned());
        }
        let (registry, runtime) = supplied()?;
        let scope = registry
            .deployments
            .iter()
            .find(|s| s.instance == plan.instance)
            .ok_or("unregistered instance")?;
        require!(json!(scope) == json!(plan.scope), "changed deployment");
        let _slot = runtime.slot()?;
        let (_, digest) = scope.capture(&registry.endpoint, &self.pending, true, None, None)?;
        finish(&self.pending)?;
        Ok(digest)
    }
}
impl Captured<'_> {
    pub(crate) fn execute(self) -> Result<()> {
        let tx = self.transaction;
        let run = tx.run;
        let p = &run.plan;
        let post = tx.post;
        selection::verify(
            &run.dir,
            p,
            if post {
                Gate::Isolated
            } else {
                Gate::BeforeFence
            },
        )?;
        let binding = p.binding()?;
        require!(binding == run.binding, "approval changed during backup");
        let required = if post { State::Isolated } else { State::Online };
        let point = p.fresh_capture(
            self.since,
            &self.digest,
            CaptureUse::Rotation {
                binding: &binding,
                required,
            },
        )?;
        let action = if post { "release" } else { "rotate" };
        save(
            &tx.pending,
            &json!({"operation":format!("lifecycle-{}",nanos()?),"point":point,"action":action,"binding":binding}),
        )?;
        let verified = Verified {
            transaction: tx,
            point,
        };
        if let Err(error) = run.locked(&verified) {
            if run
                .current()
                .is_ok_and(|j| matches!(j.phase, Phase::Checking | Phase::Releasing))
            {
                p.contain();
            }
            return Err(error);
        }
        finish(&verified.transaction.pending)
    }
}
impl Verified<'_> {
    pub(crate) fn post(&self) -> bool {
        self.transaction.post
    }
    pub(crate) fn point(&self) -> &str {
        &self.point
    }
}
