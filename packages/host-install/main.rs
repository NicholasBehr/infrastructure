mod handoff;
mod ipv6;
use std::{
    collections::HashSet,
    env,
    error::Error,
    fs,
    io::{IsTerminal, Read},
    os::unix::fs::MetadataExt,
    path::Path,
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

fn size_mib(value: &str, max: u64) -> Result<u64> {
    let (digits, multiplier) = if let Some(n) = value.strip_suffix('G') {
        (n, 1024)
    } else {
        (value.strip_suffix('M').ok_or("invalid ESP unit")?, 1)
    };
    digits
        .parse::<u64>()?
        .checked_mul(multiplier)
        .filter(|v| (256..=max).contains(v))
        .ok_or_else(|| "invalid partition size".into())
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

fn pools(disks: &[&str], n: usize, shared: u64) -> Result<()> {
    let mut id = [0u8; 4];
    fs::File::open("/dev/urandom")?.read_exact(&mut id)?;
    if id == [0; 4] {
        return Err("invalid host ID".into());
    }
    fs::write("/etc/hostid", id)?;
    run("modprobe", &["zfs"])?;
    let fast: Vec<_> = disks[..n].iter().map(|d| part(d, 3)).collect();
    let bulk: Vec<_> = disks[n..].iter().map(|d| part(d, 1)).collect();
    let mut layouts = if n == 1 {
        vec![("system", vec![fast[0].as_str()])]
    } else {
        vec![
            (
                "system",
                vec!["mirror", &fast[0], &fast[1], "mirror", &fast[2], &fast[3]],
            ),
            ("bulk", vec!["raidz1", &bulk[0], &bulk[1], &bulk[2]]),
        ]
    };
    for (pool, layout) in layouts.drain(..) {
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
    run("zfs", &["create", "system/incus/fast"])?;
    if n == 1 {
        run("zfs", &["set", &format!("quota={shared}M"), "system/incus"])?;
        run("zfs", &["create", "system/incus/bulk"])?;
    } else {
        run("zfs", &["create", "bulk/incus/bulk"])?;
    }
    run("zfs", &["create", "system/host"])?;
    for (dataset, target) in [
        ("root", "/mnt"),
        ("nix", "/mnt/nix"),
        ("persist", "/mnt/persist"),
    ] {
        let source = format!("system/host/{dataset}");
        run("zfs", &["create", "-o", "mountpoint=legacy", &source])?;
        fs::create_dir_all(target)?;
        run("mount", &["-t", "zfs", &source, target])?;
    }
    fs::create_dir_all("/mnt/etc")?;
    fs::write("/mnt/etc/hostid", id)?;
    Ok(())
}

fn main() -> Result<()> {
    let mut args: Vec<_> = env::args().skip(1).collect();
    let takeover = args.is_empty();
    if takeover {
        handoff::verify()?;
        args.push(handoff::FILE.into());
    }
    if !(args.len() == 1
        || (args.len() == 3 && matches!(args[1].as_str(), "--apply" | "--apply-console")))
    {
        return Err("usage: host-install PLAN.json [--apply|--apply-console DEPLOYMENT_ID]".into());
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
    let &[id, role, hostname, mac, control, esp, swap, shared, network, ref disks @ ..] =
        fields.as_slice()
    else {
        return Err("invalid plan".into());
    };
    if network != "-" {
        ipv6::render(network)?;
    }
    if role != fs::read_to_string("/etc/infrastructure/role")?.trim() {
        return Err("wrong installation medium".into());
    }
    if mac != "-" {
        let mut matches = 0;
        for entry in fs::read_dir("/sys/class/net")? {
            if fs::read_to_string(entry?.path().join("address"))?.trim() == mac {
                matches += 1;
            }
        }
        if matches != 1 || mac == "00:00:00:00:00:00" {
            return Err("expected exactly one matching uplink".into());
        }
    }
    let incus = role == "incus";
    let n = match disks.len() {
        1 => 1,
        7 if incus => 4,
        _ => return Err("invalid disk count".into()),
    };
    let size = size_mib(esp, 8192)?;
    let swap = size_mib(swap, 1048576)?;
    if n == 4 && swap % 2 != 0 {
        return Err("mirrored swap needs even MiB".into());
    }
    let per_disk = if n == 4 { swap / 2 } else { swap };
    let shared = shared.parse::<u32>()? as u64;
    let closure = fs::canonicalize("/etc/infrastructure/system")?;
    if !closure.join("init").is_file() || !Path::new("/sys/firmware/efi").exists() {
        return Err("requires UEFI and embedded system".into());
    }
    let mut seen = HashSet::new();
    let mut checked = Vec::new();
    let mut replacement = None;
    if takeover && disks.len() != 1 {
        return Err("single disk required".into());
    }
    for (i, d) in disks.iter().enumerate() {
        let min = if i >= n {
            512
        } else {
            size + per_disk + 4096 + shared + shared.div_ceil(16) + 2
        };
        let dev = if takeover {
            replacement = Some(handoff::inspect(d, min)?);
            fs::metadata(d)?.rdev()
        } else {
            inspect(d, min)?
        };
        if !seen.insert(dev) {
            return Err("duplicate physical disk".into());
        }
        checked.push((d, min, dev));
        println!("{d} -> {}", fs::canonicalize(d)?.display());
    }
    println!(
        "test/{id} {role} hostname={hostname} uplink={mac} ipv6={network} control={control} ESPs={n} ESP={esp} swap={swap}MiB target={}",
        closure.display()
    );
    if !takeover && args.len() == 1 {
        return Ok(());
    }
    if (!takeover && args[2] != id)
        || !matches!(
            read("systemd-detect-virt", &["--vm"])?.as_str(),
            "kvm" | "qemu"
        )
    {
        return Err("requires matching deployment ID and a disposable KVM/QEMU VM".into());
    }
    let unattended = replacement.as_ref().is_some_and(|t| t.unattended);
    if unattended && control != "https://controlplane.tailscale.com" {
        return Err("unattended installation requires the test enrollment console".into());
    }
    let console = if takeover {
        !unattended
    } else {
        args[1] == "--apply-console"
    };
    if console && !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
        return Err("console setup requires an interactive terminal".into());
    }
    if let Some(target) = &replacement {
        if !unattended {
            target.confirm(disks[0])?;
        }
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
    if let Some(target) = replacement {
        target.prepare(disks[0], checked[0].1)?;
    }
    for (i, (disk, min, dev)) in checked.iter().enumerate() {
        if inspect(disk, *min)? != *dev {
            return Err("disk changed".into());
        }
        if i < n {
            run(
                "sgdisk",
                &[
                    &format!("-n1:0:+{esp}"),
                    "-t1:ef00",
                    &format!("-n2:0:+{per_disk}M"),
                    "-t2:8301",
                    "-n3:0:0",
                    if incus { "-t3:bf01" } else { "-t3:8300" },
                    disk,
                ],
            )?;
        } else {
            run("sgdisk", &["-n1:0:0", "-t1:bf01", disk])?;
        }
    }
    run("udevadm", &["settle"])?;
    for (i, d) in disks.iter().take(n).enumerate() {
        let label = if i == 0 {
            "ESP".into()
        } else {
            format!("ESP{i}")
        };
        run("mkfs.fat", &["-F", "32", "-n", &label, &part(d, 1)])?;
    }
    if incus {
        pools(disks, n, shared)?;
    } else {
        let root = part(disks[0], 3);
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
    fs::write("/mnt/etc/hostname", format!("{hostname}\n"))?;
    fs::write(
        "/mnt/etc/infrastructure/identity",
        format!("test {id} {role} {hostname} {control}\n"),
    )?;
    if mac != "-" {
        if network != "-" {
            fs::write("/mnt/etc/infrastructure/ipv6", format!("{network}\n"))?;
        }
        fs::create_dir_all("/mnt/etc/systemd/network")?;
        fs::write("/mnt/etc/systemd/network/10-uplink.network",format!("[Match]\nMACAddress={mac}\n\n[Network]\nDHCP=ipv4\nIPv6AcceptRA=no\n\n[DHCPv4]\nUseHostname=no\n"))?;
    }
    let mut manifest = String::new();
    for d in &disks[..n] {
        let uuid = |i| read("blkid", &["-s", "PARTUUID", "-o", "value", &part(d, i)]);
        manifest.push_str(&format!("{} {}\n", uuid(1)?, uuid(2)?));
    }
    fs::write("/mnt/etc/infrastructure/storage", manifest)?;
    if incus {
        let bulk = if n == 1 {
            "system/incus/bulk"
        } else {
            "bulk/incus/bulk"
        };
        fs::write(
            "/mnt/etc/infrastructure/pools",
            format!("fast=system/incus/fast\nbulk={bulk}\n"),
        )?;
        let guid = |dataset| read("zfs", &["get", "-Hp", "-o", "value", "guid", dataset]);
        fs::write(
            "/mnt/etc/infrastructure/pool-guids",
            format!("{} {}\n", guid("system/incus/fast")?, guid(bulk)?),
        )?;
        if n == 4 {
            fs::write("/mnt/etc/infrastructure/dedicated", "1\n")?;
        }
    }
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
    if unattended {
        run("nixos-enter", &["--root", "/mnt", "-c", "passwd -l root"])?;
        fs::write("/mnt/etc/infrastructure/unattended", "1\n")?;
    }
    if console {
        println!("Set a fresh local test password for the installed root console.");
        run(
            "nixos-enter",
            &[
                "--root",
                "/mnt",
                "-c",
                "/nix/var/nix/profiles/system/sw/bin/passwd root",
            ],
        )?;
    }
    run("umount", &["-R", "/mnt"])?;
    if incus {
        if n == 4 {
            run("zpool", &["export", "bulk"])?;
        }
        run("zpool", &["export", "system"])?;
    }
    if unattended {
        println!("Installed {id}. Rebooting with locked root.");
        run("systemctl", &["--no-block", "reboot"])?;
    } else if takeover {
        println!("Installed {id}. Reboot from disk.");
    } else {
        println!("Installed {id}. Power off and detach the ISO before booting.");
    }
    Ok(())
}
