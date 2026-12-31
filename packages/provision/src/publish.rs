// Local test publisher. The private checkpoint is authoritative, never the
// delivery directory. Keep it across renewals and outside the reader's view.
use super::*;
use std::os::unix::fs::PermissionsExt;

record!(Publication {
    checkpoint: Checkpoint,
    previous: Option<String>
});

fn output(dir: &Path) -> Result<Option<Vec<u8>>> {
    let path = dir.join("bundle.json");
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(Some(read(path)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        _ => Err("unexpected publication target".into()),
    }
}

fn deliver(out: &Path, data: &[u8]) -> Result<()> {
    atomic(out, "bundle.json", data)?;
    check!(
        output(out)?.as_deref() == Some(data),
        "publication readback failed"
    );
    Ok(())
}

fn locked(state: &Path, host: &str) -> Result<File> {
    check!(
        name(host)
            && state.symlink_metadata()?.is_dir()
            && state.metadata()?.permissions().mode() & 0o077 == 0,
        "expected private publisher directory"
    );
    let lock = File::open(state)?;
    lock.try_lock()?;
    let out = state.join("reader");
    check!(
        out.symlink_metadata()?.is_dir(),
        "expected reader directory"
    );
    Ok(lock)
}

pub(super) fn upload(state: &Path, host: &str, writer: &sftp::Connection) -> Result<()> {
    let _lock = locked(state, host)?;
    let saved: Publication = decode(&read(state.join("publication"))?)?;
    let cp = saved.checkpoint;
    let (a, index) = checked(&cp.bundle, &cp.admin, &cp.publisher, now()?)?;
    let data = encode(&cp.bundle)?;
    check!(
        a.plan.id == host && output(&state.join("reader"))?.as_deref() == Some(&data),
        "wrong host or incomplete publication"
    );
    writer.replace(state, saved.previous.as_deref(), &data, index.expires)
}

pub(super) fn run(state: &Path, host: &str, file: &str, key: &str, pins: &[&str]) -> Result<()> {
    let _lock = locked(state, host)?;
    let out = state.join("reader");
    let path = state.join("publication");
    let visible = output(&out)?;
    let previous = visible.as_deref().map(digest);
    let approval: Signed = decode(&read(file)?)?;
    let (admin, publisher, generation) = match pins {
        [admin, publisher] => {
            check!(
                visible.is_none() && !path.try_exists()?,
                "already initialized"
            );
            (pin(admin)?, pin(publisher)?, 1)
        }
        [] => {
            let saved: Publication = decode(&read(&path)?)?;
            let Checkpoint {
                admin,
                publisher,
                bundle,
            } = saved.checkpoint;
            // Authenticate the expired predecessor at its original issue time.
            // Current authorization is checked separately before signing.
            let index: Index = decode(bundle.index.body.as_bytes())?;
            let (old, index) = checked(&bundle, &admin, &publisher, index.issued)?;
            let next: Approval = verify(&approval, APPROVE, &admin)?;
            let time = now()?;
            next.validate(time)?;
            check!(
                index.issued <= time
                    && old.plan.id == host
                    && next.plan.id == host
                    && old.plan.system == next.plan.system
                    && old.plan.hostname == next.plan.hostname
                    && old.recipient == next.recipient
                    && (old.runtime.is_none() || next.runtime.is_some()),
                "clock or installation changed"
            );
            check!(
                next.revision > old.revision || approval == bundle.approval,
                "stale or conflicting approval"
            );
            let committed = encode(&bundle)?;
            if visible.as_deref() != Some(&committed) {
                check!(previous == saved.previous, "unexpected reader contents");
                // A crash after committing the checkpoint must never cause a
                // second signature for the same generation. Only finish an
                // unexpired identical request. Never expose stale grants.
                if approval == bundle.approval && time < index.expires {
                    deliver(&out, &committed)?;
                    println!("{host} generation {} recovered", index.generation);
                    return Ok(());
                }
            }
            (
                admin,
                publisher,
                index
                    .generation
                    .checked_add(1)
                    .ok_or("generation overflow")?,
            )
        }
        _ => return Err("expected admin and publisher pins for initialization".into()),
    };
    let a: Approval = verify(&approval, APPROVE, &admin)?;
    check!(
        a.plan.id == host && admin != publisher,
        "wrong host or overlapping pins"
    );
    let bundle = issue(approval, &a, generation, key)?;
    let (_, index) = checked(&bundle, &admin, &publisher, now()?)?;
    let data = encode(&bundle)?;
    let checkpoint = Checkpoint {
        admin,
        publisher,
        bundle,
    };
    let record = encode(&Publication {
        checkpoint,
        previous,
    })?;
    atomic(state, "publication", &record)?;
    check!(read(path)? == record, "checkpoint readback failed");
    deliver(&out, &data)?;
    println!("{host} generation {generation} expires {}", index.expires);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monotonic_publication_and_interruption() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        let reader = dir.join("reader");
        fs::create_dir(&reader)?;
        let key = |id: &str| dir.join(id).display().to_string();
        for id in ["admin", "publisher", "other"] {
            super::super::run(
                Command::new(SSH_KEYGEN).args(["-q", "-t", "ed25519", "-N", "", "-f", &key(id)]),
                b"",
            )?;
        }
        initialize(dir)?;
        let mut approval = Approval {
            runtime:Some(reconcile::fixture()),
            plan: decode(br#"{"schema":1,"project":"test","id":"vm","hostname":"fixture","system":"incus","guests":{"first":{"service":"app","protected":["persist"]}}}"#)?,
            recipient: recipient(&dir.join("keys"))?,
            revision: 1, until: now()? + 86400,
            records: BTreeMap::from([("first".into(), None)]),
        };
        let sign_file = |file: &str, a: &Approval| -> Result<()> {
            fs::write(key(file), encode(&sign(&key("admin"), APPROVE, a)?)?)?;
            Ok(())
        };
        let payload=br#"{"host":"vm","deployment":"first","revision":1,"grant":{"repository":"test-repo","writer":"test-writer","escrow":"test-vault"}}"#;
        let cipher = super::super::run(
            Command::new(env!("AGE")).args(["-a", "-r", &approval.recipient]),
            payload,
        )?;
        approval.records.insert("first".into(), Some(cipher));
        sign_file("grant", &approval)?;
        let publish = |file: &str| run(dir, "vm", &key(file), &key("publisher"), &[]);
        let start = || {
            run(
                dir,
                "vm",
                &key("grant"),
                &key("publisher"),
                &[&key("admin.pub"), &key("publisher.pub")],
            )
        };
        assert!(publish("grant").is_err());
        start()?;
        assert!(start().is_err());
        let initial = output(&reader)?.unwrap();
        let host = tempfile::tempdir()?;
        fs::rename(dir.join("keys"), host.path().join("keys"))?;
        let identity = "test vm incus fixture -";
        let file = key("reader/bundle.json");
        receiver(
            host.path(),
            identity,
            &[
                "pair".into(),
                key("admin.pub"),
                key("publisher.pub"),
                digest(&initial),
                file.clone(),
            ],
        )?;
        let lock = File::open(dir)?;
        lock.try_lock()?;
        assert!(publish("grant").is_err());
        drop(lock);
        approval.records.insert("first".into(), None);
        sign_file("conflict", &approval)?;
        assert!(publish("conflict").is_err());
        approval.revision = 2;
        let signed = approval.runtime.take();
        sign_file("downgrade", &approval)?;
        assert!(publish("downgrade").is_err());
        let downgrade = renew(
            &key("downgrade"),
            &pin(&key("admin.pub"))?,
            3,
            &key("publisher"),
        )?;
        fs::write(key("bad"), encode(&downgrade)?)?;
        assert!(receiver(host.path(), identity, &["receive".into(), key("bad")]).is_err());
        approval.runtime = signed;
        sign_file("withdraw", &approval)?;
        assert!(run(dir, "vm", &key("withdraw"), &key("other"), &[]).is_err());
        assert_eq!(output(&reader)?.unwrap(), initial);
        publish("withdraw")?;
        let removed = output(&reader)?.unwrap();
        #[cfg(target_os = "linux")]
        sftp::exercise(dir, host.path(), &initial, &removed)?;
        let state = read(dir.join("publication"))?;
        // Recreate the durable boundary between checkpoint and reader rename.
        atomic(&reader, "bundle.json", &initial)?;
        assert!(publish("grant").is_err());
        publish("withdraw")?;
        assert_eq!(read(dir.join("publication"))?, state);
        assert_eq!(output(&reader)?.unwrap(), removed);
        receiver(host.path(), identity, &["receive".into(), file.clone()])?;
        let cp: Checkpoint = decode(&read(host.path().join("checkpoint"))?)?;
        let (a, index) = verified(host.path(), identity, &cp)?;
        assert_eq!(index.generation, 2);
        assert!(a.records["first"].is_none());
        // Even a newly signed higher generation cannot undo a seen withdrawal.
        let replay = renew(
            &key("grant"),
            &pin(&key("admin.pub"))?,
            99,
            &key("publisher"),
        )?;
        fs::write(key("replay"), encode(&replay)?)?;
        assert!(receiver(host.path(), identity, &["receive".into(), key("replay")]).is_err());
        atomic(&reader, "bundle.json", b"corrupt")?;
        assert!(publish("withdraw").is_err());
        assert_eq!(read(dir.join("publication"))?, state);
        atomic(&reader, "bundle.json", &removed)?;
        let time = now()?;
        TEST_TIME.set(Some(time - 3600));
        assert!(publish("withdraw").is_err());
        TEST_TIME.set(Some(time + 7200));
        publish("withdraw")?;
        receiver(host.path(), identity, &["receive".into(), file])?;
        TEST_TIME.set(None);
        fs::remove_file(dir.join("publication"))?;
        assert!(publish("grant").is_err() && start().is_err());
        Ok(())
    }
}
