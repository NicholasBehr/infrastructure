use std::{
    collections::HashSet, env, error::Error, fs, os::unix::fs::MetadataExt, path::Path,
    process::Command,
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn invoke(tool: &str, args: &[&str]) -> Result<String> {
    let out = Command::new(tool).args(args).output()?;
    if !out.status.success() {
        return Err(format!("{tool} {args:?}: {}", String::from_utf8_lossy(&out.stderr)).into());
    }
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}

fn devices(text: &str) -> Result<(Vec<String>, Vec<String>)> {
    let mut seen = HashSet::new();
    let (mut boot, mut swap) = (vec![], vec![]);
    for line in text.lines() {
        let (a, b) = line.split_once(' ').ok_or("bad storage manifest")?;
        for id in [a, b] {
            if id.len() != 36
                || !id.bytes().enumerate().all(|(i, c)| {
                    if [8, 13, 18, 23].contains(&i) {
                        c == b'-'
                    } else {
                        c.is_ascii_hexdigit()
                    }
                })
                || !seen.insert(id.to_ascii_lowercase())
            {
                return Err("invalid or duplicate partition UUID".into());
            }
        }
        boot.push(format!("/dev/disk/by-partuuid/{a}"));
        swap.push(format!("/dev/disk/by-partuuid/{b}"));
    }
    if !matches!(boot.len(), 1 | 4) {
        return Err("unexpected system disk count".into());
    }
    Ok((boot, swap))
}

fn sync(boot: &[String], write: bool) -> Result<()> {
    let source = invoke(
        "findmnt",
        &["-nro", "SOURCE", "--mountpoint", "/boot", "-t", "vfat"],
    )?;
    if fs::metadata(source)?.rdev() != fs::metadata(&boot[0])?.rdev()
        || !Path::new("/boot/EFI/BOOT/BOOTX64.EFI").is_file()
    {
        return Err("wrong or incomplete primary ESP".into());
    }
    for esp in boot {
        if !Path::new(esp).exists() {
            return Err(format!("missing ESP {esp}").into());
        }
    }
    let dir = "/run/infrastructure-esp";
    fs::create_dir_all(dir)?;
    for esp in &boot[1..] {
        invoke(
            "mount",
            &[
                "-t",
                "vfat",
                "-o",
                if write { "umask=0077" } else { "ro,umask=0077" },
                esp,
                dir,
            ],
        )?;
        let result = (|| -> Result<()> {
            let mut args = vec![
                "-rc",
                "--delete-after",
                "--exclude=/loader/random-seed",
                "/boot/",
                dir,
            ];
            if write {
                invoke("rsync", &args)?;
                invoke("sync", &["-f", dir])?;
            }
            args.insert(0, "--dry-run");
            args.insert(0, "--itemize-changes");
            if !invoke("rsync", &args)?.is_empty() {
                return Err(format!("out of sync: {esp}").into());
            }
            Ok(())
        })();
        invoke("umount", &[dir])?;
        result?;
    }
    Ok(())
}

fn swap(parts: &[String], start: bool) -> Result<()> {
    for (i, pair) in parts.chunks(2).enumerate() {
        let md = format!("/dev/md{}", 120 + i);
        let name = format!("host-swap{i}");
        let mapper = format!("/dev/mapper/{name}");
        if !start {
            if Path::new(&mapper).exists() {
                if fs::read_to_string("/proc/swaps")?
                    .lines()
                    .skip(1)
                    .filter_map(|s| s.split_whitespace().next())
                    .any(|d| fs::canonicalize(d).ok() == fs::canonicalize(&mapper).ok())
                {
                    invoke("swapoff", &[&mapper])?;
                }
                invoke("cryptsetup", &["close", &name])?;
            }
            if Path::new(&format!("/run/{name}.md")).exists() {
                invoke("mdadm", &["--stop", &md])?;
                fs::remove_file(format!("/run/{name}.md"))?;
            }
            continue;
        }
        let mut active = vec![];
        for part in pair {
            if !Path::new(part).exists() {
                eprintln!("missing swap member {part}");
                continue;
            }
            if invoke("lsblk", &["-dnro", "PARTTYPE", part])?
                != "8da63339-0007-60c0-c436-083ac8230908"
            {
                return Err(format!("wrong swap partition type: {part}").into());
            }
            active.push(part.as_str());
        }
        let dev = match active.as_slice() {
            [a, b] => {
                // Ephemeral array: neither member contains useful data from a previous boot.
                invoke(
                    "mdadm",
                    &[
                        "--build",
                        &md,
                        "--level=1",
                        "--raid-devices=2",
                        "--assume-clean",
                        "--run",
                        a,
                        b,
                    ],
                )?;
                fs::write(format!("/run/{name}.md"), "")?;
                &md
            }
            [a] => *a,
            _ => return Err("no swap member available".into()),
        };
        invoke(
            "cryptsetup",
            &[
                "open",
                "--type",
                "plain",
                "--cipher",
                "aes-xts-plain64",
                "--key-size",
                "512",
                "--key-file",
                "/dev/urandom",
                dev,
                &name,
            ],
        )?;
        invoke("mkswap", &[&mapper])?;
        invoke("swapon", &["--priority", "10", &mapper])?;
    }
    Ok(())
}

fn main() -> Result<()> {
    let (boot, parts) = devices(&fs::read_to_string("/etc/infrastructure/storage")?)?;
    match env::args().nth(1).as_deref() {
        Some("sync") => sync(&boot, true),
        Some("verify") => sync(&boot, false),
        Some("start") => swap(&parts, true),
        Some("stop") => swap(&parts, false),
        _ => Err("expected sync, verify, start or stop".into()),
    }
}
