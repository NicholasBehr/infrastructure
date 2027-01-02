// A separately pinned launcher consumes one approved digest. No mutable
// release alias, executable path, or credentials come from the network.
use super::{assets, stage, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
    process::Command,
};

const FILES: [&str; 6] = [
    "kernel",
    "initrd",
    "cmdline",
    "takeover",
    "resolve",
    "SHA256SUMS",
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Bundle {
    role: String,
    files: BTreeMap<String, String>,
}

fn hash(path: &Path, name: &str) -> Result<String> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > assets::limit(name) {
        return Err("unexpected installer file".into());
    }
    let mut hasher = Sha256::new();
    io::copy(&mut File::open(path)?.take(meta.len() + 1), &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

fn role(value: &str) -> Result<()> {
    if !matches!(value, "incus" | "gateway") {
        return Err("unsupported role".into());
    }
    Ok(())
}

pub fn prepare(source: &Path, output: &Path) -> Result<()> {
    let role_name = fs::read_to_string(source.join("role"))?.trim().to_owned();
    role(&role_name)?;
    let mut files = BTreeMap::new();
    for name in FILES {
        files.insert(name.to_owned(), hash(&source.join(name), name)?);
    }
    let bundle = Bundle {
        role: role_name,
        files,
    };
    let bytes = serde_json::to_vec(&bundle)?;
    let pin = format!("{:x}", Sha256::digest(&bytes));
    let tag = format!("kexec-{pin}");
    // Only the fixed files are published. The local plan is never included.
    let tmp = tempfile::tempdir_in(output)?;
    let manifest = tmp.path().join("manifest");
    fs::write(&manifest, &bytes)?;
    let dest = output.join(&tag);
    fs::create_dir(&dest)?;
    for (name, digest) in &bundle.files {
        stage(&tag, name, digest, &source.join(name), &dest)?;
    }
    stage(&tag, "bundle.json", &pin, &manifest, &dest)?;
    println!("{pin}");
    Ok(())
}

fn obtain(pin: &str, dir: &Path, mirror: Option<&Path>) -> Result<Bundle> {
    let tag = format!("kexec-{pin}");
    let fetch = |name: &str, digest: &str| -> Result<()> {
        assets::validate(&tag, name, digest)?;
        let path = dir.join(name);
        if path.try_exists()? {
            if hash(&path, name)? != digest {
                return Err("cached installer mismatch".into());
            }
            return Ok(());
        }
        if let Some(root) = mirror {
            assets::fetch_parts(
                &tag,
                name,
                digest,
                &path,
                assets::limit(name),
                |suffix, limit, file| {
                    let src = root.join(suffix);
                    if !src.symlink_metadata()?.is_file() {
                        return Err("invalid mirror file".into());
                    }
                    io::copy(
                        &mut File::open(src)?.take(limit + 1),
                        &mut File::create(file)?,
                    )?;
                    Ok(())
                },
            )
        } else {
            assets::fetch(&tag, name, digest, &path)
        }
    };
    fetch("bundle.json", pin)?;
    let bundle: Bundle = serde_json::from_slice(&fs::read(dir.join("bundle.json"))?)?;
    role(&bundle.role)?;
    if bundle.files.len() != FILES.len() {
        return Err("unexpected installer inventory".into());
    }
    for name in FILES {
        assets::validate(
            &tag,
            name,
            bundle.files.get(name).ok_or("missing installer member")?,
        )?;
    }
    for name in FILES {
        fetch(name, &bundle.files[name])?;
    }
    for name in ["resolve", "takeover"] {
        fs::set_permissions(dir.join(name), fs::Permissions::from_mode(0o700))?;
    }
    Ok(bundle)
}

fn plan(role: &str, input: &str) -> Result<Vec<u8>> {
    let doc: serde_json::Value = if let Some(path) = input.strip_prefix('@') {
        let mut bytes = Vec::new();
        File::open(path)?.take(16385).read_to_end(&mut bytes)?;
        if bytes.len() > 16384 {
            return Err("oversized plan".into());
        }
        serde_json::from_slice(&bytes)?
    } else {
        if input.is_empty()
            || input.len() > 63
            || !input.as_bytes()[0].is_ascii_lowercase()
            || input.ends_with('-')
            || !input
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err("invalid test host ID".into());
        }
        serde_json::json!({"schema":1,"project":"test","system":role,"id":input,"hostname":input,
            "controlServer":"https://controlplane.tailscale.com","uplinkMac":"auto","ipv6":"discover",
            "storage":{"layout":"single","disk":"auto","fast":[],"bulk":[],"espSize":"1G",
            "swapSize":"4G","sharedMiB":(role=="incus").then_some(49152)}})
    };
    if doc["project"] != "test" || doc["system"] != role || doc["storage"]["layout"] != "single" {
        return Err("expected matching single-disk test plan".into());
    }
    Ok(serde_json::to_vec(&doc)?)
}

// Only the explicitly requested Debian adapter installs packages.
// An already prepared distribution needs no package manager.
fn prerequisites(prepare: bool) -> Result<()> {
    let path = std::env::var_os("PATH").ok_or("missing PATH")?;
    let tools = [
        ("kexec", "kexec-tools"),
        ("cpio", "cpio"),
        ("jq", "jq"),
        ("ip", "iproute2"),
        ("lsblk", "util-linux"),
        ("sha256sum", "coreutils"),
        ("truncate", "coreutils"),
        ("systemctl", "systemd"),
        ("systemd-detect-virt", "systemd"),
    ];
    let mut missing = std::collections::BTreeSet::new();
    for (tool, pkg) in tools {
        if !std::env::split_paths(&path).any(|dir| {
            dir.is_absolute()
                && dir
                    .join(tool)
                    .metadata()
                    .is_ok_and(|m| m.is_file() && m.mode() & 0o111 != 0)
        }) {
            missing.insert(pkg);
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    if !prepare || !Path::new("/etc/debian_version").exists() || missing.contains("systemd") {
        return Err(format!("prepare these prerequisites first: {missing:?}").into());
    }
    for action in ["update", "install"] {
        let mut apt = Command::new("/usr/bin/apt-get");
        apt.env("DEBIAN_FRONTEND", "noninteractive").arg(action);
        if action == "install" {
            apt.args(["-y", "--no-install-recommends"]).args(&missing);
        }
        if !apt.status()?.success() {
            return Err("prerequisite installation failed".into());
        }
    }
    prerequisites(false)
}

pub fn run(mode: &str, pin: &str, input: &str, opts: &[&str]) -> Result<()> {
    let (unattended, opts) = match opts {
        ["--unattended", rest @ ..] if mode == "boot" => (true, rest),
        _ => (false, opts),
    };
    let (prepare, opts) = match opts {
        ["--prepare-debian", rest @ ..] if mode == "boot" => (true, rest),
        _ => (false, opts),
    };
    let mirror = match opts {
        [] => None,
        ["--offline", path] => Some(Path::new(path)),
        _ => return Err("expected optional --offline DIRECTORY".into()),
    };
    assets::validate(&format!("kexec-{pin}"), "bundle.json", pin)?;
    let cwd = fs::canonicalize(".")?;
    let owner = unsafe { libc::geteuid() };
    if mode == "boot" && (owner != 0 || !Path::new("/sys/firmware/efi").is_dir()) {
        return Err("root on a disposable UEFI VM required".into());
    }
    let cache = cwd.join(format!("kexec-cache-{pin}"));
    if !cache.try_exists()? {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(&cache)?;
    }
    for dir in [&cwd, &cache] {
        let meta = dir.symlink_metadata()?;
        if !meta.is_dir() || meta.uid() != owner || meta.mode() & 0o022 != 0 {
            return Err("use a trusted working directory".into());
        }
    }
    let lock = File::open(&cache)?;
    lock.try_lock()?;
    let bundle = obtain(pin, &cache, mirror)?;
    let data = plan(&bundle.role, input)?;
    println!("Verified {} installer {pin}", bundle.role);
    if mode == "verify-installer" {
        return Ok(());
    }
    if unattended {
        let request: serde_json::Value = serde_json::from_slice(&data)?;
        if request["storage"]["disk"] != "auto"
            || request["controlServer"] != "https://controlplane.tailscale.com"
        {
            return Err("unattended requires single disk discovery and test SSH enrollment".into());
        }
    }
    prerequisites(prepare)?;
    // A unique private copy of the plan is the sole mutable input.
    let work = tempfile::tempdir_in(&cache)?;
    for name in FILES {
        fs::hard_link(cache.join(name), work.path().join(name))?;
    }
    fs::write(work.path().join("plan.json"), data)?;
    let status = Command::new(work.path().join("takeover"))
        .arg(if unattended {
            "--boot-unattended"
        } else {
            "--boot-installer"
        })
        .current_dir(work.path())
        .env_clear()
        .env("PATH", std::env::var_os("PATH").ok_or("PATH required")?)
        .status()?;
    if !status.success() {
        return Err("takeover failed, inspect kexec state before retry".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_rehearsal() -> Result<()> {
        let root = tempfile::tempdir()?;
        let src = root.path().join("src");
        fs::create_dir(&src)?;
        for name in FILES {
            fs::write(src.join(name), name)?;
        }
        fs::write(src.join("role"), "gateway")?;
        fs::write(src.join("plan.json"), "private")?;
        prepare(&src, root.path())?;
        let tag = fs::read_dir(root.path())?
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with("kexec-"))
            .unwrap();
        let pin = tag.file_name().into_string().unwrap()[6..].to_owned();
        assert_eq!(fs::read_dir(tag.path())?.count(), 7);
        let dst = tempfile::tempdir()?;
        let fetch = || obtain(&pin, dst.path(), Some(root.path()));
        let part = tag.path().join("initrd.000");
        fs::remove_file(&part)?;
        assert!(fetch().is_err());
        assert!(!dst.path().join("initrd").exists());
        fs::write(&part, "corrupt")?;
        assert!(fetch().is_err());
        fs::write(&part, "initrd")?;
        assert_eq!(fetch()?.role, "gateway");
        fs::remove_dir_all(tag.path())?;
        fetch()?;
        fs::write(dst.path().join("kernel"), "drift")?;
        assert!(fetch().is_err());
        assert!(plan("incus", "bad/host").is_err());
        assert!(plan("incus", "fresh-01").is_ok());
        assert!(plan("gateway", "gateway").is_ok());
        Ok(())
    }
}
