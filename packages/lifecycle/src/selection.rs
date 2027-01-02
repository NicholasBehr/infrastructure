// Selection constrains an independently authorized plan. It never grants execution.
use super::*;
pub(super) mod build;
#[cfg(feature = "native-test")]
pub(super) use build::stage;

pub(super) enum Gate {
    BeforeFence,
    Isolated,
}

#[cfg(feature = "fixture")]
pub(super) use legacy::{admit, run, verify};

#[cfg(feature = "fixture")]
mod legacy {
    use super::*;
    #[derive(Serialize, Deserialize, PartialEq)]
    #[serde(deny_unknown_fields)]
    struct Index {
        schema: u32,
        repository: String,
        service: String,
        generation: u64,
        issued: u64,
        expires: u64,
        releases: Vec<Release>,
        withdrawn: BTreeSet<String>,
    }

    impl Index {
        fn current(&self) -> Result<()> {
            let time = now()?;
            require!(
                self.schema == 1
                    && self.generation > 0
                    && self.issued <= time
                    && time < self.expires
                    && self.expires - self.issued <= 3600,
                "invalid release lease"
            );
            Ok(())
        }

        fn advance(&self, old: &Self) -> Result<()> {
            require!(
                self == old
                    || (self.generation > old.generation
                        && self.issued >= old.issued
                        && self.repository == old.repository
                        && self.service == old.service
                        && self.releases.starts_with(&old.releases)
                        && old.withdrawn.is_subset(&self.withdrawn)),
                "release history conflict"
            );
            Ok(())
        }

        fn select(&self, installed: &Release, policy: &str) -> Result<Option<&Release>> {
            let mut versions = BTreeMap::new();
            let mut images = BTreeSet::new();
            for release in &self.releases {
                require!(
                    versions
                        .insert(release.validated_version()?, release)
                        .is_none()
                        && images.insert(&release.image),
                    "ambiguous release"
                );
            }
            require!(
                versions.get(&installed.validated_version()?) == Some(&installed),
                "installed release does not match history"
            );
            require!(
                self.withdrawn.iter().all(|image| images.contains(image)),
                "unknown withdrawal"
            );
            for candidate in versions.into_values().rev() {
                if !self.withdrawn.contains(&candidate.image)
                    && eligible(installed, candidate, policy)?
                {
                    return Ok(Some(candidate));
                }
            }
            Ok(None)
        }
    }

    pub(crate) fn run(dir: &Path, id: &str) -> Result<()> {
        prepare_directory(dir)?;
        let lock = File::open(dir)?;
        lock.try_lock()?;
        let journal = dir.join("current.json");
        let started = journal.try_exists()?;
        if started {
            let last: Journal = serde_json::from_slice(&read(&journal)?)?;
            require!(last.phase.resolved(), "unresolved transition");
        }
        let (scope, installed) = backup::installed(id)?;
        let (index, candidate) = review(dir, &scope, &installed, started)?;
        let paused = held(dir)?;
        let selected = candidate.filter(|_| !paused);
        if let Some(release) = &selected {
            build::verify(&scope, release)?;
            index.current()?;
        }
        println!(
            "{}",
            serde_json::json!({"deployment":id,"service":scope.service,
        "generation":index.generation,"installed":installed,"policy":scope.upgrade,
        "held":paused,"selected":selected})
        );
        Ok(())
    }

    pub(crate) fn admit(dir: &Path, grant: Grant, prior: Option<&Journal>) -> Result<Option<Plan>> {
        let scope = grant.scope;
        let (before, state) = scope.live()?;
        require!(state == State::Online, "expected online guest");
        let (index, candidate) = review(dir, &scope, &before, prior.is_some())?;
        let Some(after) = candidate else {
            require!(
                prior.is_some_and(|j| j.phase == Phase::Committed
                    && j.plan.as_ref().is_some_and(|p| p.after == before)),
                "no eligible release"
            );
            return Ok(None);
        };
        if let Some(j) = prior {
            let old = j
                .plan
                .as_ref()
                .ok_or("legacy transaction requires inspection")?;
            require!(
                j.phase != Phase::Cancelled
                    || grant.revision > old.grant_revision
                    || after != old.after,
                "cancelled transition"
            );
        }
        build::verify(&scope, &after)?;
        index.current()?;
        let generation = match prior {
            Some(j) => j
                .generation
                .checked_add(1)
                .ok_or("generation overflow")?
                .max(grant.revision),
            None => grant.revision,
        };
        let plan = Plan {
            scope,
            before,
            after,
            generation,
            grant_revision: grant.revision,
            catalog_generation: index.generation,
            #[cfg(any(feature = "fixture", feature = "native-test"))]
            fleet_generation: None,
        };
        plan.validate(
            &plan.deployment,
            &fs::read_to_string(root().join("etc/infrastructure/identity"))?,
        )?;
        plan.valid_time()?;
        Ok(Some(plan))
    }

    // The transaction holds the deployment lock across capture and mutation.
    // Require the prior checkpoint once the operation has entered its journal.
    pub(crate) fn verify(dir: &Path, plan: &Plan, gate: Gate) -> Result<()> {
        #[cfg(any(feature = "fixture", feature = "native-test"))]
        if let Some(generation) = plan.fleet_generation {
            require!(
                fleet::authorize(plan)? == generation,
                "fleet changed during transition"
            );
        }
        let (index, candidate) = review(dir, &plan.scope, &plan.before, true)?;
        require!(
            index.generation >= plan.catalog_generation
                && index.releases.contains(&plan.after)
                && !index.withdrawn.contains(&plan.after.image),
            "release absent or withdrawn"
        );
        require!(
            matches!(gate, Gate::Isolated) || candidate.as_ref() == Some(&plan.after),
            "plan is not the current selection"
        );
        build::verify(&plan.scope, &plan.after)?;
        index.current()?;
        plan.valid_time()
    }

    fn review(
        dir: &Path,
        scope: &Scope,
        installed: &Release,
        started: bool,
    ) -> Result<(Index, Option<Release>)> {
        let etc = root().join("etc/infrastructure");
        let keys = etc.join("lifecycle");
        let publisher = pin(&keys.join("publisher.pub"))?;
        require!(
            publisher != pin(&etc.join("backup-admin.pub"))?
                && publisher != pin(&keys.join("admin.pub"))?,
            "independent publisher required"
        );
        let path = keys.join(format!("{}.releases", scope.service));
        let body = read(&path)?;
        let domain = if cfg!(any(feature = "fixture", feature = "native-test")) {
            "test"
        } else {
            "prod"
        };
        verify_signature(
            &body,
            "publisher",
            &publisher,
            &format!("infrastructure-{domain}-releases-v1"),
            &path.with_extension("releases.sig"),
        )?;
        let index: Index = serde_json::from_slice(&body)?;
        index.current()?;
        require!(
            index.repository == scope.repository && index.service == scope.service,
            "wrong release stream"
        );
        let checkpoint = dir.join("releases.json");
        let changed = if checkpoint.try_exists()? {
            let old = serde_json::from_slice(&read(&checkpoint)?)?;
            index.advance(&old)?;
            index != old
        } else {
            require!(!started, "missing release checkpoint");
            true
        };
        let candidate = index.select(installed, &scope.upgrade)?.cloned();
        index.current()?;
        if changed {
            backup::save(&checkpoint, &serde_json::to_value(&index)?)?;
        }
        Ok((index, candidate))
    }
}

#[cfg(not(feature = "fixture"))]
pub(super) fn verify(_dir: &Path, plan: &Plan, _gate: Gate) -> Result<()> {
    build::verify(&plan.scope, &plan.after)?;
    plan.valid_time()
}
