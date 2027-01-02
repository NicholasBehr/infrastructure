// Test-only transport. The isolated VM has a loopback forge and no provider
// credentials. Never derive a URL or a builder trust pin from a publication.
use super::*;

pub(super) fn enabled() -> Result<bool> {
    Ok(Path::new("/var/lib/host-provision/fleet/pull").try_exists()?)
}

pub(super) fn fetch(name: &str, limit: u64, destination: &Path) -> Result<()> {
    let status = Command::new(env!("CURL"))
        .env_clear()
        .args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--max-time",
            "120",
            "--max-filesize",
            &limit.to_string(),
            "--output",
        ])
        .arg(destination)
        .arg(format!("http://127.0.0.1:8080/{name}"))
        .status()?;
    let size = destination.metadata()?.len();
    require!(
        status.success() && size > 0 && size <= limit,
        "incomplete publication download"
    );
    Ok(())
}
