# Host-local backup runner

The Linux lifecycle package installs `backup-guests` and `lifecycle` together.
No service, timer, production grant or storage connection is enabled. Each host
can capture its enrolled containers without contacting a workstation, 1Password,
a central scheduler or a different host. The unit of ownership is a deployment.
Two copies of the same service need different repositories and writer grants.

## Enrollment boundary

Install a trusted, root-controlled registry at `/etc/infrastructure/backups.json`.
Its `endpoint` object has `host`, `user` and a numeric `port`. Its `deployments`
array uses the [upgrade scope](PRODUCTION.md#approval) for each local assignment.
Omit generation, issued, expires, before and after. The registry binds deployment,
host, service, instance, UUID, resource policy, dataset GUIDs, repository ID and
escrowed service ID. The runner verifies the installed identity and reads release
pins from the live instance. Rotation also requires a matching signed upgrade.

The receiver must materialize the corresponding writer JSON as
`/run/infrastructure-backup/DEPLOYMENT.json` on private volatile storage,
owned by root with mode 0600. The fields match the administrative client payload
inside the encrypted grant.

| Field | Binding |
| --- | --- |
| locator | deployments/DEPLOYMENT/repository relative to the SSH account home |
| private_key | Dedicated OpenSSH writer key |
| passphrase | Borg repokey passphrase as 64 lowercase hexadecimal characters |

The existing administrative grants are test-only. Production grant delivery,
revocation and registry installation still need integration. Never store a
decrypted grant in Git or a Nix derivation. Pin the SSH host key in
`/etc/infrastructure/backup_known_hosts`. The production executable uses
SSH with strict host verification and the dedicated key. Only the fixture build
can select a local test repository. The server must independently restrict each
key to append-only Borg access to its one repository. A client cannot establish
server enforcement by inspecting a repository ID. Keep recovery and compaction
credentials off hosts. Enforce a single active owner per repository when moving
a deployment. Local locks do not coordinate different hosts.

## Capture

* `backup-guests capture-all` checks the exact set of production container names
  against the registry. Unknown, missing, ephemeral or VM instances fail the
  inventory check. Up to two workers run independently. A busy or failed
  deployment makes the batch fail while other workers can continue.
* `backup-guests capture INSTANCE` targets one enrolled instance. It also
  supports an already stopped instance and leaves it stopped.
* The executor uses `rotation-capture` and `with-lock` internally. Only the
  paired lifecycle executable and its two transition workers are accepted.

Each capture checks the Borg repository ID and repokey-blake2 encryption. It
exports the immutable split Incus image if absent, archives it separately and
checks the digest of the extracted metadata followed by the extracted rootfs.
The digest must equal the full installed image fingerprint.

The runner journals intent before stopping the guest. It snapshots all protected
custom filesystems while stopped and records their ZFS snapshot GUIDs. A running
guest resumes before volume export and upload. An offline upgrade candidate
remains isolated throughout. The archive excludes host files, mutable guest
roots, external mounts and unprotected data. Nested datasets are unsupported.

Each protected snapshot becomes a full, non-recursive ZFS send stream. Streams
are staged in a private directory under the journal root. Provision encrypted
local storage for two copies of the protected streams per active worker during
readback, plus image staging, Borg caches and snapshot headroom. A crash can
leave plaintext staging files. Inspect these during incident recovery. This
implementation prioritizes full verification and has no incremental send mode.

## Recovery points

| Borg archive | Contents |
| --- | --- |
| image-FINGERPRINT | image and image.root in Incus fingerprint order |
| streams-POINT | persist.zfs and optionally data.zfs |
| POINT | recovery.json with identities, release, scope, snapshot set, stream archive and SHA-256 hashes |

A stream archive alone is incomplete. The manifest is published only after
both the image and every protected stream have been extracted and verified.
The runner checks the manifest by extraction, removes only its own GUID-checked
capture snapshots and records a cleaned local receipt. The lifecycle shutdown
set remains separate. No archive pruning or compaction is implemented.

For recovery, verify the manifest against the expected deployment and escrow
record. Verify both image parts and each stream before receiving into fresh,
isolated datasets. Never receive over live data. The archive format requires
ZFS on the recovery host. A restore executor and a real ZFS receive drill are
still outstanding.

## Interrupted operations

The runner holds an exclusive per-instance flock under
`/var/lib/incus-backup/journals`. A worker inherits the same lock through exec.
The runner requires a fresh cleaned receipt for the same scope, live release,
protected volumes and isolation state before it starts a transition.

Inspect `INSTANCE.pending`, the lifecycle journal, current guest state,
snapshot GUIDs and any published archives after a failure. A failure during
quiescence may leave a guest stopped. After reconciling the incident, an
operator can run `backup-guests resolve INSTANCE OPERATION` with the exact
operation or recovery_point field from that marker. This preserves the marker
as audit evidence. Resolution does not start a guest, remove snapshots,
authorize release, change a lifecycle phase or turn a failed capture into a
successful receipt.

## Verification boundary

The lifecycle flake check runs the real runner and executor with synthetic
Incus and ZFS commands and real encrypted disposable Borg storage. It exercises
routine capture, both upgrade points, archive extraction, stopped guests,
repository mismatch, lock contention and incident handling. The separate admin
check covers restricted SSH writers. Production SSH integration, real ZFS
send/receive and a full host-loss recovery exercise remain rollout gates.
