# Infrastructure

A fresh release history for declarative NixOS hosts and Incus services.
This repository builds test systems and validates inventory and version metadata.
It has no production deployment authority. Existing installations continue
to use [incus-lab](https://github.com/NicholasBehr/incus-lab).

See the [delivery plan](ROADMAP.md) and [acceptance evidence](ACCEPTANCE.md) for rollout gates.

## Operating model

The [signed fleet](FLEET.md) drives the isolated native test runner.
The installed host initializes its own identity. Provisioning, reconciliation
and recovery run in the restricted test harness. The [host controller](FLEET.md#reconciliation-and-execution) runs one pass
per invocation. The test VM can schedule it with a systemd timer. The [native scenarios](BACKUPS.md#repeatable-native-harness)
cover placement, backup, rotation, recovery, occupied host boot trials
with one or two reference guests, replacement-host recovery for both
guests, concurrent backups across two hosts and a Prowlarr migration rehearsal.
Production activation remains disabled.

Git owns non-secret desired state. [The lab inventory](inventory/lab.nix)
is compiled once into installation, runtime and provisioning views.
Instance UUIDs, ZFS GUIDs, encryption keys, incident markers and observed
release checkpoints are local facts. Never commit them as desired state.
See [the authority boundaries](ARCHITECTURE.md) before changing trust or
distribution.

The Rust workspace under `packages/` builds three operator entry points.

| Entry point | Responsibility |
| --- | --- |
| `infra` | Pair, provision, escrow, revoke and recover |
| `infra-host` | Verify fleet state, reconcile, hold and back up within each build's allowed actions |
| `infra-test` | Run the local contract suite or a disposable native scenario |

On the installed Incus test host, `provision init` establishes identity,
the console pins the administrator with `provision trust` and an
unprivileged `provision request` reaches the restricted socket dispatcher.
See [administrative provisioning](ADMIN.md) for the trust boundary. Legacy grants,
renewals and standalone upgrade approvals are confined to regression tests.
The production build has no upgrade activation command.

## Release identity

Each service starts with a proposed first stable version of `1.0.0` under
`services/<name>/VERSION`. These files reserve production versions.
The synthetic reference prereleases described in the
[distribution contract](DISTRIBUTION.md) are test assets only. Versions describe the packaged service and its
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

## Build contracts

The [builder](lib/builds.nix) maps each registered module to one NixOS
configuration and two packages on x86_64 Linux. Deployment inventory selects
a role. Machine IDs, disk choices, quotas and credentials are not build inputs.

| Target | System closure | Distribution artifact |
| --- | --- | --- |
| Gateway host | `gateway-closure` | `gateway-iso` |
| Incus host | `incus-closure` | `incus-iso` |
| Test container | `reference-closure` | `reference-image` |

Inspect a contract with `nix eval --json path:.#lib.contracts.incus`.
Each artifact exposes its package name, derivation path and output store path.
The closure is `nixosConfigurations.<target>.config.system.build.toplevel`.
A test can call `extendModules` on that configuration. A modified configuration
has to be tested separately from the original artifact.

Both ISOs include the [offline host installer](INSTALL.md) and the exact
target closure at `/etc/infrastructure/system`. The installer accepts only
schema 1 test plans on UEFI KVM/QEMU VMs. Gateway uses ext4 and Incus uses
ZFS with a machine-specific host ID supplied at installation.
One Incus ISO supports both a single disk and dedicated mirrored storage.
Both roles use zram plus encrypted disk swap.
The [first boot and enrollment guide](INSTALL.md#first-boot-and-enrollment)
covers machine-local identity, optional DHCP, Tailscale and automatic Incus
pool registration.
The [administrative client](ADMIN.md) verifies independent Borg recovery
and escrow before direct delivery. The [provider](ADMIN.md#restricted-storage-provider)
restricts each host-generated SSH writer to one append-only repository.
See [provisioning](PROVISIONING.md) for installation, withdrawal and replacement.

The reference image exposes `metadata.tar.xz` and `rootfs.tar.xz` as symlinks.
Dereference both when exporting. Import metadata first, then the root filesystem.
The latter contains the closure and selects its init directly. The reference
service requires a mount at `/persist` and touches a readiness file there.
The [offline lifecycle rehearsal](LIFECYCLE.md) uses a separate lab package
to verify ownership, mount persistent volumes, enroll a synthetic credential
and check readiness. The [rotation drill](LIFECYCLE.md#rotate-and-recover-the-offline-fixture)
overlaps local Borg backup with offline root replacement and preserves
later writes during compatible rollback. The reference guest is a test fixture.

The [production upgrade executor](PRODUCTION.md) is packaged separately.
It includes a [decentralized backup runner](BACKUPS.md) with independent Borg
writers per deployment. Both remain disabled pending production qualification.

CI enumerates targets from the flake and compares each artifact check's
derivation against the base commit. New or changed checks build in parallel
across runners. The initial push selects every target. An unchanged target still
costs evaluation time. Shared dependencies can be built again on independent
runners. Each artifact check realizes its closure as a dependency and inspects
the resulting ISO or tar files. CI does not publish artifacts or boot VMs.

### Inspection receipts

Each successful [artifact check](tests/artifact.nix) now returns a JSON
file. Consumers of its previous single-line output should read `.closure`.
The receipt references both store outputs, so keeping a GC root for the
check also keeps the inspected medium and system. A host receipt records
the SHA-256 of the sole ISO. A container receipt records both compressed
file hashes and the Incus fingerprint of metadata followed by rootfs.

The Actions job adds the repository, checked-out commit, Git tree and
check path to the receipt in its job summary. On PRs this identifies the
merge result tested by CI. Keeping Git metadata outside the derivation
allows an unchanged inspection to be reused. These unsigned records are
diagnostic evidence only. They confer no release or installation authority
and the runner's GC root disappears with the runner.

For the reference target the same job runs `lab-inspection` before
writing the summary. It compares the enriched receipt to the original
Nix check output and independently hashes the two compressed files in
metadata-first order. The lifecycle fixture signs the result with a
disposable builder key and exercises the upgrade verifier with simulated
Incus and ZFS. It never starts the image. Changes to this verifier
schedule a reference job even when the image itself is unchanged.

To repeat the test locally with the job's JSON and the matching Nix
check output available in the local store, run

```sh
nix run path:.#lab-inspection -- inspection.json "$(jq -r .check inspection.json)"
```

## Validation

See the [qualification harness](HARNESS.md) for resumable gates and the
[pinned installer](DISTRIBUTION.md#pinned-takeover) for offline release staging.

On x86_64 Linux with Nix flakes enabled, run the checks sequentially.

```sh
nix eval --json path:.#lib.catalog
nix run --max-jobs 1 --cores 1 path:.#infra-test -- local
```

For a subset, append check names, for example `local lifecycle fleet`.
The same command runs in CI. The artifact matrix remains selective.
The native path is separate and requires the restricted test enrollment,
a trusted checkout with a parent commit, and an unprivileged controller.
Use the [native test instructions](BACKUPS.md#repeatable-native-harness).
Do not expose that credential to PR code.

The [compiler](lib/deployment-inventory.nix) and [synthetic tests](tests/deployment-contract)
come from [the deployment design](https://github.com/NicholasBehr/incus-lab/tree/44b4c84270e4d563fe8b19a12d5a273c6bc5bb560f3d060e99e1dad11c7ff24a).
The tests cover inventory rejection, placement, adding a second instance,
resizing, disk changes and separation of installation, runtime and provisioning
data. CI has read-only repository permissions. The [cache rehearsal](tests/cache.py)
uses a private local file cache with a disposable signing key in validation.
Run it from the repository root with Python 3.9+ and Nix after the checks.

```sh
package=$(nix build --no-link --print-out-paths --no-update-lock-file --max-jobs 1 --cores 1 path:.#provision)
variant=$(nix eval --raw --no-update-lock-file path:.#packages.x86_64-linux.lab-backup.outPath)
python3 tests/cache.py "$package" "$variant"
```

Each consumer has an empty store, a separate metadata cache, one pinned
public key and no builders. The temporary signer has no authority outside
the rehearsal. No PR runner can publish to a shared trusted cache. A future
shared cache needs an independently pinned public key, a protected writer
and a policy for rebuilding when an entry is absent or unusable.

## Public cache qualification

Only a push to the dedicated `cachix-test` branch publishes the reference fixture.
The GitHub environment of the same name allows that branch alone. GitHub
does not enforce a reviewer on this plan. Treat write access to this
branch as access to the cache. Restrict the environment's
`CACHIX_AUTH_TOKEN` to the disposable cache and revoke it after testing.

The job checks the split Incus image against its inspection fingerprint
and requires exactly three Nix paths (image, metadata and root filesystem)
before the upload step receives the token. A second runner evaluates the
path independently, rejects an unrelated key, restores without builders
and verifies the signatures and combined fingerprint in an empty store.
Only the synthetic reference image and its two dependencies are approved.
The cache is never a global substituter. Host images, the application
canary, credentials and fleet records stay outside this publication.

The free cache has a 5 GB budget. The [publication check](tests/cache.py)
pins one reviewed image store path so rebuilds cannot silently accumulate.
Before changing it, check current account usage, estimate the incremental
size and confirm the previous image is recoverable from Borg. Keep automatic
publication on PRs and main disabled. Cache eviction must never remove the
only copy of a recovery image.

## Public artifact distribution

See the [distribution contract](DISTRIBUTION.md) for pinned GitHub Release assets,
anonymous downloads, and the boundary between transport and execution.

## CI artifact selection

Pull requests and main pushes run the contract suite. Before scheduling
artifact jobs, the [planner](lib/ci-plan.nix) compares the proposed tree
with the PR base or previous main commit. It evaluates each target and
revision separately to bound evaluator memory. A new target, a changed
closure or distribution artifact, or a changed inspection check schedules
that target. An empty selection skips the matrix. A missing nonzero base
commit fails validation.

For a registered production container, a change to its closure or image
derivation requires a higher service version. A check-only change can run
inspection without bumping the version. Catalog entries cannot disappear
or decrease. The reference container is test-only. The production catalog
currently has no registered container builds.

Every matrix runner still evaluates and realizes its own selected check.
The planner compares derivations and transfers no build outputs. This
initial PR adds all three targets relative to main, so all three remain
selected until the base contains them.

## Migration gates

1. Qualify host installation and container deployment
   using synthetic inventory. Establish independent signing and cache trust.
2. Exercise provisioning, backup, loss of the host and full recovery in an
   isolated test environment. Verify owner fencing and independent escrow.
3. Qualify each service against populated synthetic state. Record compatibility,
   rollback constraints and recovery evidence before its first release.
4. Migrate production only under an explicit operator-approved plan. Retain
   access to legacy artifacts and backups throughout their recovery windows.
