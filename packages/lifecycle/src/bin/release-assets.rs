// Stage an inspected, pinned file for a draft release or fetch it by digest.
// Only explicit boot executes the verified takeover. No publishing credentials.
#[path = "../assets.rs"]
mod assets;
mod installer;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
fn stage(tag: &str, name: &str, digest: &str, input: &Path, dir: &Path) -> Result<()> {
    assets::validate(tag, name, digest)?;
    let mut source = File::open(input)?;
    let size = source.metadata()?.len();
    if size == 0 || size > assets::limit(name) || !source.metadata()?.is_file() {
        return Err("invalid release file".into());
    }
    let mut buf = [0u8; 65536];
    let mut hash = Sha256::new();
    let work = tempfile::tempdir_in(dir)?;
    for i in 0..size.div_ceil(assets::CHUNK) {
        let mut file = File::create_new(work.path().join(format!("{name}.{i:03}")))?;
        let mut part = (&mut source).take(assets::CHUNK);
        loop {
            let n = part.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            file.write_all(&buf[..n])?;
        }
        file.sync_all()?;
    }
    if format!("{:x}", hash.finalize()) != digest || source.metadata()?.len() != size {
        return Err("release file does not match pin".into());
    }
    for part in std::fs::read_dir(work.path())? {
        let part = part?;
        std::fs::hard_link(part.path(), dir.join(part.file_name()))?;
    }
    Ok(())
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["stage-installer", source, out] => installer::prepare(Path::new(source), Path::new(out)),
        [mode @ ("verify-installer" | "boot"), pin, input, opts @ ..] => {
            installer::run(mode, pin, input, opts)
        }
        ["stage", tag, name, digest, input, dir] => {
            stage(tag, name, digest, Path::new(input), Path::new(dir))
        }
        ["fetch", tag, name, digest, dest] => assets::fetch(tag, name, digest, Path::new(dest)),
        _ => Err(
            "expected stage TAG NAME SHA256 SOURCE DIRECTORY, fetch TAG NAME SHA256 DESTINATION, stage-installer BUNDLE OUTPUT, or boot|verify-installer SHA256 HOST|@PLAN [--unattended] [--prepare-debian] [--offline DIRECTORY]"
                .into(),
        ),
    }
}
