use std::{
    collections::HashSet, env, error::Error, fs, io::Read, os::unix::fs::MetadataExt, path::Path,
    process::Command,
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn read(tool: &str, args: &[&str]) -> Result<String> {
    let output = Command::new(tool).args(args).output()?;
    if !output.status.success() {
        return Err(format!("{tool} failed: {}", String::from_utf8_lossy(&output.stderr)).into());
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}
fn run(tool: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(tool).args(args).status()?;
    if !status.success() {
        return Err(format!("{tool} {args:?}: {status}").into());
    }
    Ok(())
}

fn esp_mib(value: &str) -> Result<u64> {
    let (digits, multiplier) = if let Some(n) = value.strip_suffix('G') {
        (n, 1024)
    } else {
        (value.strip_suffix('M').ok_or("invalid ESP unit")?, 1)
    };
    digits
        .parse::<u64>()?
        .checked_mul(multiplier)
        .filter(|v| (256..=8192).contains(v))
        .ok_or_else(|| "ESP must be 256–8192 MiB".into())
}

fn inspect(path: &str, minimum_mib: u64) -> Result<u64> {
    let info = read("lsblk", &["-nrbo", "TYPE,RO,SIZE,MOUNTPOINTS", path])?;
    let fields: Vec<_> = info.split_whitespace().collect();
    if fields.len() != 3
        || fields[..2] != ["disk", "0"]
        || fields[2].parse::<u64>()? < minimum_mib * 1048576
        || !read("wipefs", &["--noheadings", "--output", "TYPE", path])?.is_empty()
    {
        return Err(format!(
            "expected an unused, writable whole disk of at least {minimum_mib} MiB: {path}"
        )
        .into());
    }
    Ok(fs::metadata(path)?.rdev())
}

fn part(disk: &str, index: u8) -> String {
    if disk.starts_with("/dev/disk/") {
        format!("{disk}-part{index}")
    } else {
        format!("{disk}{index}")
    }
}

fn pools(disks: &[&str]) -> Result<()> {
    let mut id = [0u8; 4];
    fs::File::open("/dev/urandom")?.read_exact(&mut id)?;
    if id == [0; 4] {
        return Err("invalid host ID".into());
    }
    fs::write("/etc/hostid", id)?;
    run("modprobe", &["zfs"])?;
    let fast: Vec<_> = disks[..4].iter().map(|d| part(d, 2)).collect();
    let bulk: Vec<_> = disks[4..].iter().map(|d| part(d, 1)).collect();
    for (pool, layout) in [
        (
            "fast",
            vec!["mirror", &fast[0], &fast[1], "mirror", &fast[2], &fast[3]],
        ),
        ("bulk", vec!["raidz1", &bulk[0], &bulk[1], &bulk[2]]),
    ] {
        let mut args = vec![
            "create",
            "-o",
            "ashift=12",
            "-o",
            "cachefile=none",
            "-O",
            "mountpoint=none",
            "-O",
            "compression=lz4",
            pool,
        ];
        args.extend(layout);
        run("zpool", &args)?;
        run("zfs", &["create", &format!("{pool}/incus")])?;
    }
    run("zfs", &["create", "fast/host"])?;
    for (dataset, target) in [
        ("root", "/mnt"),
        ("nix", "/mnt/nix"),
        ("persist", "/mnt/persist"),
    ] {
        let source = format!("fast/host/{dataset}");
        run("zfs", &["create", "-o", "mountpoint=legacy", &source])?;
        fs::create_dir_all(target)?;
        run("mount", &["-t", "zfs", &source, target])?;
    }
    fs::create_dir_all("/mnt/etc")?;
    fs::write("/mnt/etc/hostid", id)?;
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if !(args.len() == 1 || (args.len() == 3 && args[1] == "--apply")) {
        return Err("usage: host-install PLAN.json [--apply DEPLOYMENT_ID]".into());
    }
    let file = fs::canonicalize(&args[0])?;
    let plan = read(
        "jq",
        &[
            "-ser",
            include_str!("plan.jq"),
            file.to_str().ok_or("invalid path")?,
        ],
    )?;
    let fields = plan.lines().collect::<Vec<_>>();
    let &[id, role, esp, ref disks @ ..] = fields.as_slice() else {
        return Err("invalid plan".into());
    };
    if role != fs::read_to_string("/etc/infrastructure/role")?.trim() {
        return Err("wrong installation medium".into());
    }
    let incus = role == "incus";
    let size = esp_mib(esp)?;
    let closure = fs::canonicalize("/etc/infrastructure/system")?;
    if !closure.join("init").is_file() || !Path::new("/sys/firmware/efi").exists() {
        return Err("requires UEFI and embedded system".into());
    }
    let mut seen = HashSet::new();
    let mut checked = Vec::new();
    for (i, d) in disks.iter().enumerate() {
        let min = if i >= 4 { 512 } else { size + 4096 };
        let dev = inspect(d, min)?;
        if !seen.insert(dev) {
            return Err("duplicate physical disk".into());
        }
        checked.push((d, min, dev));
        println!("{d} -> {}", fs::canonicalize(d)?.display());
    }
    println!("test/{id} {role} ESP={esp} target={}", closure.display());
    if args.len() == 1 {
        return Ok(());
    }
    if args[2] != id
        || !matches!(
            read("systemd-detect-virt", &["--vm"])?.as_str(),
            "kvm" | "qemu"
        )
    {
        return Err("requires matching deployment ID and a disposable KVM/QEMU VM".into());
    }
    let _lock = fs::File::create_new("/run/host-install.started")?;
    fs::create_dir_all("/mnt")?;
    if fs::read_dir("/mnt")?.next().is_some()
        || read("findmnt", &["-rn", "-o", "TARGET"])?
            .lines()
            .any(|m| m == "/mnt" || m.starts_with("/mnt/"))
    {
        return Err("installation mountpoint is occupied".into());
    }
    for (i, (disk, min, dev)) in checked.iter().enumerate() {
        if inspect(disk, *min)? != *dev {
            return Err("disk changed".into());
        }
        if i < 4 {
            run(
                "sgdisk",
                &[
                    &format!("-n1:0:+{esp}"),
                    "-t1:ef00",
                    "-n2:0:0",
                    if incus { "-t2:bf01" } else { "-t2:8300" },
                    disk,
                ],
            )?;
        } else {
            run("sgdisk", &["-n1:0:0", "-t1:bf01", disk])?;
        }
    }
    run("udevadm", &["settle"])?;
    for (i, d) in disks.iter().take(4).enumerate() {
        let label = if i == 0 {
            "ESP".into()
        } else {
            format!("ESP{i}")
        };
        run("mkfs.fat", &["-F", "32", "-n", &label, &part(d, 1)])?;
    }
    if incus {
        pools(disks)?;
    } else {
        let root = part(disks[0], 2);
        run("mkfs.ext4", &["-L", "root", &root])?;
        run("mount", &["-t", "ext4", &root, "/mnt"])?;
    }
    fs::create_dir_all("/mnt/boot")?;
    run(
        "mount",
        &[
            "-t",
            "vfat",
            "-o",
            "umask=0077",
            &part(disks[0], 1),
            "/mnt/boot",
        ],
    )?;
    fs::create_dir_all("/mnt/etc/infrastructure")?;
    fs::write("/mnt/etc/infrastructure/deployment", format!("{id}\n"))?;
    run(
        "nixos-install",
        &[
            "--no-root-passwd",
            "--no-channel-copy",
            "--substituters",
            "",
            "--system",
            closure.to_str().unwrap(),
        ],
    )?;
    if !Path::new("/mnt/boot/EFI/BOOT/BOOTX64.EFI").exists() {
        return Err("missing EFI fallback loader".into());
    }
    for d in disks.iter().take(4).skip(1) {
        fs::create_dir_all("/run/esp-copy")?;
        run("mount", &["-t", "vfat", &part(d, 1), "/run/esp-copy"])?;
        run("cp", &["-r", "/mnt/boot/.", "/run/esp-copy/"])?;
        run("umount", &["/run/esp-copy"])?;
    }
    run("umount", &["-R", "/mnt"])?;
    if incus {
        for pool in ["bulk", "fast"] {
            run("zpool", &["export", pool])?;
        }
    }
    println!("Installed {id}. Power off and detach the ISO before booting.");
    Ok(())
}
