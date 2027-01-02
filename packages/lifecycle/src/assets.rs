// Public bytes only. The expected digests come from an independently trusted
// plan. No URL, filename, or executable command comes from the network.
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    process::Command,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub const CHUNK: u64 = 1 << 30;
const ORIGIN: &str = "https://github.com/NicholasBehr/infrastructure/releases/download";

pub fn validate(tag: &str, name: &str, digest: &str) -> Result<()> {
    let hex = |s: &str| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    };
    let Some((kind, id)) = tag.split_once('-') else {
        return Err("invalid release tag".into());
    };
    if !hex(id)
        || !hex(digest)
        || !matches!(
            (kind, name),
            ("image", "metadata.tar.xz" | "rootfs.tar.xz")
                | (
                    "kexec",
                    "bundle.json"
                        | "kernel"
                        | "initrd"
                        | "cmdline"
                        | "takeover"
                        | "resolve"
                        | "SHA256SUMS"
                )
                | ("launcher", "infra-install")
                | ("iso", "host.iso")
                | ("closure", "closure.zst")
                | ("controller", "controller")
        )
        || (kind != "image" && (kind != "kexec" || name == "bundle.json") && id != digest)
    {
        return Err("invalid release pin".into());
    }
    Ok(())
}

// The final digest identifies the last part even at an exact chunk boundary.
fn receive(
    dest: &Path,
    digest: &str,
    limit: u64,
    chunk: u64,
    mut get: impl FnMut(usize, u64, &Path) -> Result<()>,
) -> Result<()> {
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut output = tempfile::NamedTempFile::new_in(parent)?;
    let part = tempfile::NamedTempFile::new_in(parent)?;
    let mut hash = Sha256::new();
    let mut left = limit;
    let mut buf = [0u8; 65536];
    for n in 0..limit.div_ceil(chunk) as usize {
        part.as_file().set_len(0)?;
        let cap = left.min(chunk);
        get(n, cap, part.path())?;
        let mut input = File::open(part.path())?;
        let size = input.metadata()?.len();
        if size == 0 || size > cap {
            return Err("invalid release part size".into());
        }
        loop {
            let count = input.read(&mut buf)?;
            if count == 0 {
                break;
            }
            hash.update(&buf[..count]);
            output.write_all(&buf[..count])?;
        }
        if format!("{:x}", hash.clone().finalize()) == digest {
            output.as_file().sync_all()?;
            output.persist_noclobber(dest)?;
            File::open(parent)?.sync_all()?;
            return Ok(());
        }
        if size != chunk {
            break;
        }
        left -= size;
    }
    Err("release digest mismatch or incomplete download".into())
}

pub fn limit(name: &str) -> u64 {
    match name {
        "metadata.tar.xz" => 1 << 20,
        "bundle.json" | "SHA256SUMS" | "cmdline" => 16384,
        "kernel" => 128 << 20,
        "initrd" => 4 * CHUNK,
        "controller" | "takeover" | "resolve" | "infra-install" => 64 << 20,
        _ => 16 * CHUNK,
    }
}

// The disposable forge and the public mirror use identical relative paths,
// part boundaries and digest checks. Only the transport and byte cap differ.
pub fn fetch_parts(
    tag: &str,
    name: &str,
    digest: &str,
    dest: &Path,
    cap: u64,
    mut get: impl FnMut(&str, u64, &Path) -> Result<()>,
) -> Result<()> {
    validate(tag, name, digest)?;
    receive(
        dest,
        digest,
        cap.min(limit(name)),
        CHUNK,
        |part, size, file| get(&format!("{tag}/{name}.{part:03}"), size, file),
    )
}

pub fn fetch(tag: &str, name: &str, digest: &str, dest: &Path) -> Result<()> {
    fetch_parts(
        tag,
        name,
        digest,
        dest,
        limit(name),
        |suffix, limit, file| {
            let url = format!("{ORIGIN}/{suffix}");
            let ok = Command::new(if Path::new("/run/current-system/sw/bin/curl").is_file() {
                "/run/current-system/sw/bin/curl"
            } else {
                "/usr/bin/curl"
            })
            .env_clear()
            .args([
                "-q",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--location",
                "--max-redirs",
                "3",
                "--fail",
                "--silent",
                "--connect-timeout",
                "15",
                "--max-time",
                "600",
                "--max-filesize",
                &limit.to_string(),
                "--output",
            ])
            .arg(file)
            .arg(url)
            .status()?;
            if !ok.success() {
                return Err("GitHub release asset unavailable".into());
            }
            Ok(())
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pins_and_paths() {
        let id = "a".repeat(64);
        let tag = format!("image-{id}");
        assert!(validate(&tag, "rootfs.tar.xz", &id).is_ok());
        assert!(validate(&tag, "../rootfs.tar.xz", &id).is_err());
        assert!(validate(&format!("iso-{id}"), "host.iso", &"b".repeat(64)).is_err());
        assert!(validate("latest", "host.iso", &id).is_err());
        assert!(validate(&format!("{tag}/.."), "metadata.tar.xz", &id).is_err());
    }
    #[test]
    fn bounded_atomic_parts() -> Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("result");
        for bytes in [b"1234".as_slice(), b"12345", b"12345678"] {
            let hash = format!("{:x}", Sha256::digest(bytes));
            for bad in [b"".as_slice(), b"x", b"123456789", b"4321", b"123"] {
                assert!(
                    receive(&path, &hash, 8, 4, |_, _, p| Ok(std::fs::write(p, bad)?)).is_err()
                );
                assert!(!path.exists());
            }
            let restore = || {
                receive(&path, &hash, 8, 4, |n, _, p| {
                    Ok(std::fs::write(p, bytes.chunks(4).nth(n).unwrap())?)
                })
            };
            restore()?;
            assert_eq!(std::fs::read(&path)?, bytes);
            assert!(restore().is_err());
            std::fs::remove_file(&path)?;
        }
        Ok(())
    }
}
