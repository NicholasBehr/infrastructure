# Offline reference deployment

The opt-in Linux lab executor tests initial deployment and restart of a
reference container in the restricted Incus `test` project. Normal host and
administrative packages exclude the executor. The autonomous host timer
continues to report decisions without applying them.

## What the executor trusts

Use a private scratch directory, a trusted Incus CLI and the enrolled
`lab-test` remote. Confirm the expected HTTPS endpoint independently and
inspect only the test project. The remote must use TLS client authentication
and have access to the test ZFS pools. The fixture uses `lc26-reference`,
`fast/lc26-persist` and `bulk/lc26-data`. Check that those names are free.

The package pins the full fingerprint computed over the reference image's
metadata and root filesystem in Incus import order. Import precisely this
image into the test project if absent. Keep track of which resources you
created. Never remove an image that was already present.

```sh
image=$(nix build --no-link --print-out-paths --max-jobs 1 --cores 1 path:.#reference-image)
executor=$(nix build --no-link --print-out-paths --max-jobs 1 --cores 1 path:.#lab-executor)/bin/provision
admin=$(nix build --no-link --print-out-paths --max-jobs 1 --cores 1 path:.#admin)/bin/admin
cat "$image/metadata.tar.xz" "$image/rootfs.tar.xz" | sha256sum
incus image import "$image/metadata.tar.xz" "$image/rootfs.tar.xz" lab-test: --project test
```

## Rehearsal

Set `endpoint` to the independently verified address, including port 443.
The following example keeps disposable signer material in a private directory
outside the checkout. Use only synthetic keys and the default local escrow.

```sh
umask 077
scratch=$(mktemp -d)
nix eval --json path:.#lib.lifecyclePlans > "$scratch/plans"
cd "$scratch"
jq .vm.runtime plans > runtime
mkdir -m 700 state
printf '%s\n' 'test vm incus lab-virtual -' > state/identity
printf '%s\n' "$endpoint" > state/endpoint
age-keygen -o recovery
ssh-keygen -q -t ed25519 -N '' -f signer
ssh-keygen -q -t ed25519 -N '' -f publisher
"$executor" lab state init > recipients
"$admin" init ledger recovery signer
"$admin" pair ledger plans vm "$(head -1 recipients)" signer
"$admin" provision ledger plans signer lc26
"$executor" renew ledger/hosts/vm.json signer.pub 1 publisher > bundle
"$executor" lab state pair signer.pub publisher.pub "$(sha256sum bundle | cut -d' ' -f1)" bundle
"$executor" lab state prepare runtime lc26
"$executor" lab state execute runtime lc26
```

`prepare` is an optional checkpoint for inspection. `execute` can run the
entire operation from scratch. It always checks the actual signed checkpoint,
host identity, runtime projection and current Incus state. A diagnostic report
cannot authorize deployment. The runtime input is locally trusted. Allocation
changes are outside the grant signature. The journal pins the runtime fields
for this deployment. Adding an unrelated guest leaves the journal valid.
Each individual pass requires stable file bytes.

## Interrupted operations and recovery

The private journal at `state/lifecycle-lc26.json` records a random operation
ID, encrypted synthetic credential, input digest and phase. The shared host
lock prevents checkpoint replacement during execution. A separate exclusive
lock serializes attempts for one deployment while allowing different IDs to
progress concurrently. Every Incus call checks the deadline and runtime file.

| Phase | Meaning |
| --- | --- |
| Reserved | Durable intent recorded after checking for conflicting names |
| Created | Stopped, tagged container verified against the pinned image |
| Prepared | Independent filesystem volumes attached and ownership checked |
| Ready | Offline service and persistent credential verified |

On failure the executor retains resources for inspection. Repeat the same
command with the same inputs. It rechecks operation tags, limits, devices,
quotas and exclusive volume attachment. An unchanged approval can receive
a fresh lease with `lab state receive BUNDLE`. Changed credentials, a missing
prepared volume or an unexpected instance require review. Do not remove
the journal to bypass a conflict.

The container has no profiles or network devices. Autostart is disabled.
The guest helper checks loopback isolation, active service state, mount
points and persistent markers. The enrollment token travels over stdin and
is stored root-only on `/persist`. Ready retries verify it without replacing
it. Borg credentials remain outside the guest. A failed health check can
leave the guest running offline. Network release, resize and production
deployment remain disabled.

## Rotate and recover the offline fixture

This is a single upgrade between two pinned, data-compatible reference
images. The candidate adds `/etc/reference-generation`. Both images run
the same application and require the same volume format. The lab package
includes both image paths and the Borg executable. The normal host packages
exclude the rotation driver.

Use the initial rehearsal above, with the private `ledger` and `state`
directories next to each other. On the checkout, build the candidate and
compare its fingerprint with the test project's images. Import it only if
absent. Keep both images available throughout the transaction.

```sh
candidate=$(nix build --no-link --print-out-paths --max-jobs 1 --cores 1 path:.#lab-candidate)
cat "$candidate/metadata.tar.xz" "$candidate/rootfs.tar.xz" | sha256sum
incus image import "$candidate/metadata.tar.xz" "$candidate/rootfs.tar.xz" lab-test: --project test
cd "$scratch"
"$executor" lab state rotate runtime lc26
```

The driver uses the verified grant to identify the disposable local Borg
repository, checks its append-only setting and repository ID, and passes
the passphrase on a file descriptor. This exercises filesystem access on
the lab machine. It does not test hosted transport or provide off-site
durability. Keep temporary storage private and allow room for the image
archives, detached volume copies and archive readback.

1. While the original guest runs, store both immutable images as separate
   `image-FINGERPRINT` archives. Extract each and verify the concatenated
   metadata and root filesystem against the expected fingerprint.
2. Gracefully stop the guest. Capture every owned volume under one shutdown
   label and pin the Incus snapshot metadata in `state/rotation-lc26.json`.
   The controller assumes exclusive control of this isolated guest.
3. Start the backup and offline root replacement concurrently. The backup
   worker copies protected snapshots to detached volumes, exports those
   copies and removes only the verified temporary copies. Unprotected data
   stays in the shutdown set and is excluded from Borg. The other worker
   rebuilds the stopped root without force and checks the new image, service,
   mounts, persistent credential and data marker without network access.
4. Join both workers. The backup must extract successfully with matching
   recovery metadata and SHA-256 hashes for every protected export.
   A second shutdown captures the healthy candidate. Restart and verify
   it while recording the second backup. Commit only after both checks.
5. Keep both snapshot sets and both archive pairs. Repeating `rotate`
   after commit audits the two volume archives and snapshot identities.
   Automatic retention and reclamation are outside this rehearsal.

### Failure handling

Ordinary execution is blocked while rotation is pending. Inspect the
journal, guest status and retained volumes. After resolving a failure,
repeat `rotate` with the same inputs and a valid lease. An interrupted
copy may leave an unattached volume named `ID-ROLE-LABEL`. The executor
refuses to adopt it. Inspect its operation tag, project, owner and consumer
list before cleaning up a confirmed test-owned copy.

A failed backup or health check triggers a graceful stop of the isolated
candidate when its identity and lease can still be verified. Loss of access,
interruption or expiry may leave it running offline. Never infer shutdown
from an error message. An interrupted journal does not authorize network
release or data loss.

For explicit rollback of this compatible fixture, run the following.

```sh
"$executor" lab state rollback runtime lc26
"$executor" lab state execute runtime lc26
```

Rollback verifies the pre-upgrade snapshot identities, stops the guest,
rebuilds the previous image and verifies the current volume heads. It
preserves newer writes and blocks another automatic attempt. A service
with incompatible data migrations requires a separate recovery procedure.

For a disaster drill, extract the chosen `ID-pre-SUFFIX` or
`ID-post-SUFFIX` archive in an empty private directory. Verify each
`ROLE.tar` against `recovery.json`, then extract the corresponding
`image-FINGERPRINT` archive and verify its fingerprint. Import the volume
exports as new test volumes and mount them on a separate network-isolated
guest using that exact image. Verify the recovered state before considering
any cutover. Never overwrite the source volumes to perform this drill.

## Cleanup

For cleanup inspect the project, exact instance name, operation tag and all
attached devices immediately before removing the test instance. Shut it
down gracefully. Its custom volumes survive deletion. Check both operation
tags and empty consumer lists before deleting only the fixture volumes.
Remove the image only if this rehearsal imported it and no other test
depends on it. Dispose of the private scratch directory after cleanup.
