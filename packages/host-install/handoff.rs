use super::*;
use std::os::unix::fs::OpenOptionsExt;
pub const FILE: &str = "/run/plan.json";
#[derive(PartialEq)]
pub struct Target {
    digest: String,
    device: u64,
    canonical: std::path::PathBuf,
    layout: String,
    signatures: String,
    pub unattended: bool,
}
fn erase_mode(cmd: &str, digest: &str) -> Result<bool> {
    let mut modes = cmd
        .split_whitespace()
        .filter(|s| s.split('=').next() == Some("infrastructure.erase"));
    match (modes.next(), modes.next()) {
        (None, None) => Ok(false),
        (Some(m), None) if m.strip_prefix("infrastructure.erase=") == Some(digest) => Ok(true),
        _ => Err("ambiguous or mismatched erase authorization".into()),
    }
}
pub fn verify() -> Result<(String, u64, bool)> {
    let cmd = fs::read_to_string("/proc/cmdline")?;
    let mut pins = cmd
        .split_whitespace()
        .filter_map(|s| s.strip_prefix("infrastructure.plan="));
    let (digest, size) = pins
        .next()
        .and_then(|s| s.split_once(':'))
        .ok_or("missing takeover pin")?;
    if pins.next().is_some()
        || !fs::symlink_metadata(FILE)?.is_file()
        || digest.len() != 64
        || read("sha256sum", &[FILE])?.split_whitespace().next() != Some(digest)
    {
        return Err("changed takeover plan".into());
    }
    Ok((digest.into(), size.parse()?, erase_mode(&cmd, digest)?))
}
pub fn inspect(disk: &str, min: u64) -> Result<Target> {
    let (digest, expected, unattended) = verify()?;
    if unattended {
        let devices = read("lsblk", &["-dnro", "TYPE"])?;
        if devices.lines().filter(|s| s.trim() == "disk").count() != 1 {
            return Err("unattended takeover requires exactly one disk".into());
        }
    }
    if !disk.starts_with("/dev/disk/by-id/") || expected < min * 1048576 {
        return Err("takeover requires a stable, sufficiently large disk".into());
    }
    let canonical = fs::canonicalize(disk)?;
    let device = fs::metadata(&canonical)?.rdev();
    let layout = read(
        "lsblk",
        &[
            "-nrbo",
            "KNAME,TYPE,RO,RM,SIZE,MAJ:MIN,START,FSTYPE,MOUNTPOINTS",
            disk,
        ],
    )?;
    for (i, line) in layout.lines().enumerate() {
        let cols = line.split_whitespace().collect::<Vec<_>>();
        if cols.len() < 6
            || cols[1] != if i == 0 { "disk" } else { "part" }
            || cols[2..4] != ["0", "0"]
            || (i == 0 && cols[4].parse::<u64>()? != expected)
            || fs::read_dir(format!("/sys/class/block/{}/holders", cols[0]))?
                .next()
                .is_some()
        {
            return Err("disk changed or has active dependents".into());
        }
    }
    if layout.is_empty() || !read("lsblk", &["-nrbo", "MOUNTPOINTS", disk])?.is_empty() {
        return Err("mounted or missing takeover disk".into());
    }
    // O_EXCL on Linux block devices rejects active filesystem, swap and dm claims.
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(0x80)
        .open(&canonical)
        .map_err(|_| "disk is in use or unavailable")?;
    let signatures = read(
        "wipefs",
        &["-n", "--noheadings", "--output", "TYPE,OFFSET,UUID", disk],
    )?;
    Ok(Target {
        digest,
        canonical,
        device,
        layout,
        signatures,
        unattended,
    })
}
impl Target {
    pub fn confirm(&self, disk: &str) -> Result<()> {
        let code = &self.digest[..8];
        println!(
            "Plan SHA256 {}\n{disk} -> {}\n{}\n{}",
            self.digest,
            self.canonical.display(),
            self.layout,
            self.signatures
        );
        println!("ERASE ALL DATA on this disk and install the displayed plan? Type ERASE {code} to proceed:");
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        if answer.trim_end() != format!("ERASE {code}") {
            return Err("cancelled before disk changes".into());
        }
        Ok(())
    }
    pub fn prepare(self, disk: &str, min: u64) -> Result<()> {
        run("udevadm", &["settle"])?;
        if inspect(disk, min)? != self {
            return Err("takeover target changed".into());
        }
        let path = self.canonical.to_str().ok_or("invalid path")?;
        run("timeout", &["15", "wipefs", "--lock=yes", "--all", path])?;
        run("udevadm", &["settle"])?;
        if super::inspect(disk, min)? != self.device {
            return Err("replacement disk changed".into());
        }
        Ok(())
    }
}
