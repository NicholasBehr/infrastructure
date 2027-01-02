// A local plan is advisory. Deletion needs a complete independent inventory of
// the repository, including points from hosts whose journals no longer exist.
use super::*;

fn bucket(kind: &str, seconds: i64) -> Result<i64> {
    let mut tm = std::mem::MaybeUninit::<libc::tm>::uninit();
    // gmtime_r initializes tm on success and keeps no reference to either input.
    let t = unsafe {
        require!(
            !libc::gmtime_r(&seconds, tm.as_mut_ptr()).is_null(),
            "invalid capture time"
        );
        tm.assume_init()
    };
    Ok(match kind {
        "daily" => seconds / 86400,
        "weekly" => (seconds / 86400 + 3) / 7,
        "monthly" => i64::from(t.tm_year) * 12 + i64::from(t.tm_mon),
        "yearly" => i64::from(t.tm_year),
        _ => return Err("unknown retention period".into()),
    })
}
pub fn report(scope: &Scope, p: &policy::Policy) -> Result<()> {
    // A later manual or rotation capture can displace the point still
    // needed to prove this window complete, even with last = 1.
    let scheduled = match p.due(now()?) {
        Some(slot) => scope.completed_window(slot)?,
        None => None,
    };
    let prefix = format!("{PROJECT}-{}-backup-guests-", scope.instance);
    let mut records = vec![];
    for entry in fs::read_dir(journals())? {
        let entry = entry?;
        if !entry.file_name().to_string_lossy().starts_with(&prefix) {
            continue;
        }
        let record: Value = serde_json::from_slice(&read(&entry.path().join("state.json"))?)?;
        let point = record["recovery_point"].as_str().ok_or("missing point")?;
        let image = record["binding"]["image"].as_str().ok_or("missing image")?;
        require!(
            record["phase"] == "cleaned"
                && record["project"] == PROJECT
                && record["instance"] == scope.instance
                && record["binding"]["service_id"] == scope.service_id
                && record["binding"]["repository_id"] == scope.repository_id
                && entry.file_name().to_str()
                    == Some(&format!("{PROJECT}-{}-{point}", scope.instance))
                && hex(image, 64),
            "unrecognized capture history"
        );
        let stamp = record["since"]
            .as_str()
            .ok_or("missing time")?
            .parse::<u128>()?;
        records.push((
            stamp,
            point.to_string(),
            image.to_string(),
            record["rotation"] != false,
        ));
    }
    records.sort_by(|a, b| b.cmp(a));
    let mut periods = BTreeMap::<&str, BTreeSet<i64>>::new();
    let mut keep = BTreeSet::new();
    let mut review = BTreeSet::new();
    let mut images = BTreeSet::new();
    for (i, (stamp, point, image, rotation)) in records.into_iter().enumerate() {
        let mut retain = i == 0 || rotation || scheduled.as_ref() == Some(&point);
        for (kind, count) in &p.retention {
            if kind == "last" {
                retain |= i < *count as usize;
                continue;
            }
            let used = periods.entry(kind).or_default();
            let key = bucket(kind, (stamp / 1_000_000_000).try_into()?)?;
            if used.len() < *count as usize && used.insert(key) {
                retain = true;
            }
        }
        if retain {
            keep.insert(point);
            images.insert(image);
        } else {
            review.insert(point);
        }
    }
    println!(
        "{}",
        json!({"keep":keep,"images":images,"review":review,"advisory":true})
    );
    Ok(())
}
#[test]
fn utc_boundaries() {
    assert_eq!(
        bucket("weekly", 3 * 86400).unwrap() + 1,
        bucket("weekly", 4 * 86400).unwrap()
    );
    for period in ["daily", "monthly", "yearly"] {
        assert_ne!(
            bucket(period, 1609459199).unwrap(),
            bucket(period, 1609459200).unwrap()
        );
    }
}
