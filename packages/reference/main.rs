// Synthetic offline enrollment for the reference container only.
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    process::Command,
};

fn mounted(path: &str) -> std::io::Result<bool> {
    Ok(fs::read_to_string("/proc/self/mountinfo")?
        .lines()
        .any(|line| line.split_whitespace().nth(4) == Some(path)))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let (mode, data) = match args.as_slice() {
        [mode, data] if mode == "rebuild-data" && data == "data" => (mode, true),
        [mode, data]
            if matches!(mode.as_str(), "enroll" | "verify")
                && matches!(data.as_str(), "persist" | "data") =>
        {
            (mode, data == "data")
        }
        _ => return Err("invalid reference check".into()),
    };
    if !mounted("/persist")?
        || mounted("/data")? != data
        || fs::read_dir("/sys/class/net")?
            .any(|entry| entry.map_or(true, |e| e.file_name() != "lo"))
        || !Command::new("/run/current-system/sw/bin/systemctl")
            .args(["is-active", "--quiet", "reference.service"])
            .status()?
            .success()
        || !Path::new("/persist/reference-ready").is_file()
    {
        return Err("reference service is not ready offline".into());
    }
    let mut secret = Vec::new();
    std::io::stdin().take(65).read_to_end(&mut secret)?;
    if secret.len() != 64 || !secret.iter().all(u8::is_ascii_hexdigit) {
        return Err("bad test credential".into());
    }
    let path = Path::new("/persist/reference-token");
    if mode == "enroll" && !path.try_exists()? {
        let pending = Path::new("/persist/.reference-token.pending");
        if !pending.try_exists()? {
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(pending)?;
            file.write_all(&secret)?;
            file.sync_all()?;
        }
        if !pending.symlink_metadata()?.is_file() || fs::read(pending)? != secret {
            return Err("pending token conflict".into());
        }
        fs::hard_link(pending, path)?;
        fs::remove_file(pending)?;
        File::open("/persist")?.sync_all()?;
    }
    let meta = path.symlink_metadata()?;
    if !meta.is_file()
        || meta.uid() != 0
        || meta.permissions().mode() & 0o777 != 0o600
        || fs::read(path)? != secret
    {
        return Err("credential verification failed".into());
    }
    if data {
        let marker = Path::new("/data/reference-ready");
        if mode == "rebuild-data" && fs::read_dir("/data")?.next().is_some() {
            return Err("expected an empty replacement data volume".into());
        }
        if (mode == "enroll" || mode == "rebuild-data") && !marker.try_exists()? {
            let mut f = File::create_new(marker)?;
            f.write_all(b"reference-v1")?;
            f.sync_all()?;
            File::open("/data")?.sync_all()?;
        }
        if !marker.symlink_metadata()?.is_file() || fs::read(marker)? != b"reference-v1" {
            return Err("data probe failed".into());
        }
    }
    println!("reference-ready");
    Ok(())
}
