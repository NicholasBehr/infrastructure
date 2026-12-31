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
    release.validated_version()?;
    let etc = root().join("etc/infrastructure");
    let keys = etc.join("lifecycle");
    let builder = pin(&keys.join("builder.pub"))?;
    #[cfg(feature = "native-test")]
    let keys_to_check = [
        root().join("run/admin.pub"),
        root().join("run/publisher.pub"),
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
    let file = keys.join(format!("{}.build", release.image));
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
            && receipt.repository == scope.repository
            && receipt.target == scope.service
            && receipt.kind == "container"
            && receipt.system == "x86_64-linux"
            && receipt.version == release.version
            && receipt.revision == release.revision
            && hex(&receipt.tree, release.revision.len())
            && receipt.incus_fingerprint == release.image
            && hex(&receipt.metadata_sha256, 64)
            && hex(&receipt.rootfs_sha256, 64)
            && store_name(&receipt.check) == Some(format!("check-{}", scope.service).as_str())
            && store_name(&receipt.artifact) == Some(format!("{}-image", scope.service).as_str())
            && store_name(&receipt.closure).is_some_and(|name| name.starts_with("nixos-system-")),
        "build evidence does not match release"
    );
    Ok(())
}
