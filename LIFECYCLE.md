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
leave the guest running offline. No network release, application upgrade,
resize, backup, rollback or automatic deletion is implemented here.

For cleanup inspect the project, exact instance name, operation tag and all
attached devices immediately before removing the test instance. Shut it
down gracefully. Its custom volumes survive deletion. Check both operation
tags and empty consumer lists before deleting only the fixture volumes.
Remove the image only if this rehearsal imported it and no other test
depends on it. Dispose of the private scratch directory after cleanup.
