// The builder attests the inspected artifact. Only the release index can
// establish current eligibility, and only the plan can authorize mutation.
use super::*;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Receipt {
    schema: u32,
    repository: String,
    target: String,
    kind: String,
    system: String,
    version: String,
    revision: String,
    tree: String,
    check: String,
    closure: String,
    artifact: String,
    metadata_sha256: String,
    rootfs_sha256: String,
    incus_fingerprint: String,
}

// Paths are evidence only. Never open a remote builder's store paths.
fn store_name(path: &str) -> Option<&str> {
    let (hash, name) = path.strip_prefix("/nix/store/")?.split_once('-')?;
    (hash.len() == 32
        && hash
            .bytes()
            .all(|b| b"0123456789abcdfghijklmnpqrsvwxyz".contains(&b))
        && !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-._?=".contains(&b)))
    .then_some(name)
}

pub(crate) fn verify(scope: &Scope, release: &Release) -> Result<()> {
    evidence(&scope.repository, &scope.service, release).map(|_| ())
}

fn evidence(repository: &str, service: &str, release: &Release) -> Result<Receipt> {
    evidence_from(
        repository,
        service,
        release,
        &root().join("etc/infrastructure/lifecycle"),
    )
}

fn evidence_from(
    repository: &str,
    service: &str,
    release: &Release,
    source: &Path,
) -> Result<Receipt> {
    release.validated_version()?;
    let etc = root().join("etc/infrastructure");
    let keys = etc.join("lifecycle");
    let builder = pin(&keys.join("builder.pub"))?;
    #[cfg(feature = "native-test")]
    let keys_to_check = [
        root().join("var/lib/host-provision/fleet/admin.pub"),
        root().join("var/lib/host-provision/fleet/publisher.pub"),
        etc.join("backup-admin.pub"),
    ];
    #[cfg(not(feature = "native-test"))]
    let keys_to_check = [
        keys.join("admin.pub"),
        keys.join("publisher.pub"),
        etc.join("backup-admin.pub"),
    ];
    for other in keys_to_check {
        require!(builder != pin(&other)?, "independent builder required");
    }
    let file = source.join(format!("{}.build", release.image));
    let body = read(&file)?;
    let namespace = if cfg!(any(feature = "fixture", feature = "native-test")) {
        "infrastructure-test-build-v1"
    } else {
        "infrastructure-prod-build-v1"
    };
    verify_signature(
        &body,
        "builder",
        &builder,
        namespace,
        &file.with_extension("build.sig"),
    )?;
    let receipt: Receipt = serde_json::from_slice(&body)?;
    require!(
        receipt.schema == 1
            && receipt.repository == repository
            && receipt.target == service
            && receipt.kind == "container"
            && receipt.system == "x86_64-linux"
            && receipt.version == release.version
            && receipt.revision == release.revision
            && hex(&receipt.tree, release.revision.len())
            && receipt.incus_fingerprint == release.image
            && hex(&receipt.metadata_sha256, 64)
            && hex(&receipt.rootfs_sha256, 64)
            && store_name(&receipt.check) == Some(format!("check-{}", service).as_str())
            && store_name(&receipt.artifact) == Some(format!("{}-image", service).as_str())
            && store_name(&receipt.closure).is_some_and(|name| name.starts_with("nixos-system-")),
        "build evidence does not match release"
    );
    Ok(receipt)
}

// The mirror supplies untrusted bytes. Only the two signed digests and the
// combined Incus fingerprint identify an import. Never follow a receipt path.
#[cfg(feature = "native-test")]
pub(crate) fn stage(
    service: &str,
    release: &Release,
    fleet: &provision::fleet::VerifiedHost,
) -> Result<()> {
    // Workers sharing a release must observe the first import before
    // deciding to fetch the same bytes. Different fingerprints stay independent.
    require!(hex(&release.image, 64), "invalid fingerprint");
    let import_lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(
            root()
                .join("run/infrastructure-lifecycle")
                .join(format!("{}.import", release.image)),
        )?;
    import_lock.lock()?;
    let pull = distribution::enabled()?;
    let keys = root().join("etc/infrastructure/lifecycle");
    let pending = tempfile::tempdir_in(&keys)?;
    if pull {
        for suffix in ["build", "build.sig"] {
            let file = format!("{}.{suffix}", release.image);
            distribution::fetch(&file, 1 << 20, &pending.path().join(&file))?;
        }
    }
    let receipt = evidence_from(
        "NicholasBehr/infrastructure",
        service,
        release,
        if pull { pending.path() } else { &keys },
    )?;
    require!(
        fleet.releases(service).any(|(r, withdrawn)| !withdrawn
            && r.revision == release.revision
            && r.version == release.version
            && r.build.image.as_ref() == Some(&release.image)
            && r.build.closure == receipt.closure
            && r.build.artifact == receipt.artifact
            && r.build.metadata.as_ref() == Some(&receipt.metadata_sha256)
            && r.build.rootfs.as_ref() == Some(&receipt.rootfs_sha256)),
        "publication and build disagree"
    );
    if pull {
        for suffix in ["build.sig", "build"] {
            let name = format!("{}.{suffix}", release.image);
            fs::rename(pending.path().join(&name), keys.join(name))?;
        }
        File::open(&keys)?.sync_all()?;
    }
    if present(release)? {
        return Ok(());
    }
    let dir = root()
        .join("var/lib/host-provision/artifacts")
        .join(&release.image);
    let scratch;
    let dir = if pull {
        scratch = tempfile::tempdir_in(root().join("var/lib/host-provision"))?;
        let tag = format!("image-{}", release.image);
        for (part, pin) in [
            ("metadata.tar.xz", &receipt.metadata_sha256),
            ("rootfs.tar.xz", &receipt.rootfs_sha256),
        ] {
            crate::assets::fetch_parts(
                &tag,
                part,
                pin,
                &scratch.path().join(part),
                512 << 20,
                distribution::fetch,
            )?;
        }
        scratch.path().to_owned()
    } else {
        dir
    };
    import(
        &dir,
        release,
        receipt.metadata_sha256,
        receipt.rootfs_sha256,
    )
}
#[cfg(any(feature = "native-test", feature = "reference-test"))]
pub(crate) fn present(release: &Release) -> Result<bool> {
    Ok(list(&[
        "image",
        "list",
        "local:",
        "--project",
        PROJECT,
        "--format",
        "json",
    ])?
    .iter()
    .any(|i| {
        i["fingerprint"] == release.image && i["type"] == "container" && i["auto_update"] == false
    }))
}
#[cfg(any(feature = "native-test", feature = "reference-test"))]
pub(crate) fn verify_parts(
    dir: &Path,
    release: &Release,
    metadata: String,
    rootfs: String,
) -> Result<()> {
    let meta = dir.join("metadata.tar.xz");
    let data = dir.join("rootfs.tar.xz");
    let mut fingerprint = Sha256::new();
    let mut buf = [0u8; 65536];
    for (path, digest) in [(&meta, metadata), (&data, rootfs)] {
        require!(
            path.symlink_metadata()?.is_file(),
            "expected regular artifact"
        );
        let mut file = File::open(path)?;
        let mut part = Sha256::new();
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            part.update(&buf[..n]);
            fingerprint.update(&buf[..n]);
        }
        require!(
            format!("{:x}", part.finalize()) == digest,
            "artifact digest mismatch"
        );
    }
    require!(
        format!("{:x}", fingerprint.finalize()) == release.image,
        "artifact fingerprint mismatch"
    );
    Ok(())
}

#[cfg(any(feature = "native-test", feature = "reference-test"))]
pub(crate) fn import(
    dir: &Path,
    release: &Release,
    metadata: String,
    rootfs: String,
) -> Result<()> {
    verify_parts(dir, release, metadata, rootfs)?;
    let meta = dir.join("metadata.tar.xz");
    let data = dir.join("rootfs.tar.xz");
    incus(&[
        "image",
        "import",
        meta.to_str().ok_or("metadata path")?,
        data.to_str().ok_or("rootfs path")?,
        "local:",
        "--project",
        PROJECT,
    ])?;
    require!(present(release)?, "image import not confirmed");
    Ok(())
}
