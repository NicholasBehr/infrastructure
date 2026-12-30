# Infrastructure

A fresh release history for declarative NixOS hosts and Incus services.
This repository currently validates deployment contracts and version metadata.
It has no production deployment authority. Existing installations continue
to use [incus-lab](https://github.com/NicholasBehr/incus-lab).

## Release identity

Each service starts with a proposed first stable version of `1.0.0` under
`services/<name>/VERSION`. These files reserve versions. There are no published
images or release tags yet. Versions describe the packaged service and its
deployment contract independently of the upstream application version.

Compare versions only within a single repository and service. Each service
can have multiple deployments with independent placement, quotas, identities
and backup histories. Changing one deployment's allocation does not change
the service version.

The [legacy snapshot](migration/incus-lab.json) records the source versions
on the original main branch at the recorded commit. It is neither a list
of installed versions nor authorization to migrate. Preserve the original
repository, revision, image fingerprint, deployment ID and recovery point
for every existing installation. Recover using the original image and
data pair. Treat switching repositories as an explicit migration, even
when both version strings happen to be equal.

## Validation

On x86_64 Linux with Nix flakes enabled, run the checks sequentially.

```sh
nix eval --json path:.#lib.catalog
nix build --no-link --max-jobs 1 --cores 1 path:.#checks.x86_64-linux.versions
nix build --no-link --max-jobs 1 --cores 1 path:.#checks.x86_64-linux.inventory
```

The [compiler](lib/deployment-inventory.nix) and [synthetic tests](tests/deployment-contract)
come from [the deployment design](https://github.com/NicholasBehr/incus-lab/tree/44b4c84270e4d563fe8b19a12d5a273c6bc5bb560f3d060e99e1dad11c7ff24a).
The tests cover inventory rejection, placement, adding a second instance,
resizing, disk changes and separation of installation, runtime and provisioning
data. CI has read-only repository permissions and no custom artifact cache.

## Migration gates

1. Bring up the common host closure and ISO pipeline and one reference container
   using synthetic inventory. Establish independent signing and cache trust.
2. Exercise provisioning, backup, loss of the host and full recovery in an
   isolated test environment. Verify owner fencing and independent escrow.
3. Qualify each service against populated synthetic state. Record compatibility,
   rollback constraints and recovery evidence before its first release.
4. Migrate production only under an explicit operator-approved plan. Retain
   access to legacy artifacts and backups throughout their recovery windows.
