# Host-local backup runner

The Linux lifecycle package installs `backup-guests` and `lifecycle` together.
No service, timer, production grant or storage connection is enabled. Each host
can capture its enrolled containers without contacting a workstation, 1Password,
a central scheduler or a different host. The unit of ownership is a deployment.
Two copies of the same service need different repositories and writer grants.

## Paired reference rehearsal

The test controller accepts one explicit `capture-reference` after a committed
reference patch or an explicit adoption on a fresh replacement. It requires its Borg runtime closure and a paired administrator
signature in `/etc/infrastructure/reference-backup.json`. The signature uses
`infrastructure-test-reference-backup-v1` and binds the host, deployment,
repository ID, instance UUID, image fingerprint, SSH server key, account and
test namespace. The [offline harness](tests/paired_backup.py) shows the format.
The default rehearsal routes SSH through pipes to a synthetic provider.

The controller validates the installed binding and placement under the same
locks used by reconciliation. It checks the encrypted repository identity,
archives and verifies the immutable image, stops the guest for a snapshot,
resumes it and verifies the persistent stream and manifest off host. A pending
journal blocks further reconciliation until inspected. A completed point
blocks repeat capture. This test permits only a small synthetic workload
with one 4 GiB fast volume. Hosted backup always requires a one-shot permit.

The provider needs a unique encrypted repository seeded before the first
host write and a fresh append-only SSH grant restricted to that repository.
Never merge divergent copies. Recover from a quiescent copy with the separate
escrow export and trusted manifest digest. The replacement verifies the
signed recovery record and stages the stream in quarantine before creating
the Incus volume. Starting the isolated guest is a separate test action.
The rehearsal supplies the witness independently of Borg. Durable external
receipt retention and automated provider provisioning remain rollout gates.

### Returning a reconstructed guest to reconciliation

Keep the old host powered off. Revoke its writer and drain existing sessions
before granting the replacement access to the same repository. Verify the
isolated restore and its original probe, then pair the new installation and
deliver its fresh writer binding. The Storage Box grant is a separate step.

On the replacement, run the verified reference controller's `adopt` command
from the private restore directory containing `recovered/recovery.json` and
the original `probe`. Supply the signed JSON envelope on stdin. The paired
administrator signs the exact body under `infrastructure-test-reference-adopt-v1`.
The body pins the host, installation, deployment, repository, writer, UUID,
persist filesystem GUID (an unsigned integer), image fingerprint, manifest
digest and probe digest. See [the handoff test](tests/paired_backup.py) for
the field names. The GUID identifies the new filesystem, not its source snapshot.

Adoption checks the local reconstruction receipt, isolation, release, devices
and probe before applying lifecycle labels. It creates no new guest, volume,
upgrade journal or network device. A partial installation requires inspection.
Keep the controller closure rooted. After reboot, verify that the timer brought
the same isolated guest back and that the probe still passes. Authorize a new
capture with a separate backup permit for the replacement. Independently
verify both recovery points before retiring the old disk or any backup.

### Synthetic schedule after adoption

In the disconnected test VM the paired harness can instead install an
administrator-signed `/etc/infrastructure/reference-schedule.json`. Its
signature uses `infrastructure-test-reference-schedule-v1` and covers the
SHA-256 digest of the exact adoption body, the synthetic SSH server key and
the set of UTC backup windows. The only destination is the loopback fixture
on port 2222. Unknown fields, a wrong signature or placement and coexistence
with a manual permit are rejected. Keep this fixture off hosted systems.

After the isolated health check, reconciliation uses the fleet window
calculation, writer lock, capture and receipt code. The latest point must
match the verified scheduled receipt before a later capture can proceed.
A completed window suppresses another upload even if the provider is down.
Remove the fixture schedule to stop future captures. This does not cancel
a running transfer or authorize deletion.

The [paired harness](tests/paired_backup.py) drives the installed systemd
service with two signed catch-up windows after reboot. It stops the timer
during the relay test to make each invocation explicit. It checks the
duplicate pass with the relay disconnected and extracts the original and
both replacement points using the mock escrow.

## Enrollment boundary

Install a trusted, root-controlled registry at `/etc/infrastructure/backups.json`.
Its `endpoint` object has `host`, `user` and a numeric `port`. Its `deployments`
array contains one binding per local deployment. Each binding has exactly
`deployment`, `network`, `service_id`, `repository_id`, `uuid` and `guids`.
The UUID identifies the instance. The GUID map binds each declared role to
its numeric ZFS filesystem GUID, including data excluded from offsite backup.
The runner joins these bindings to the installed runtime inventory by deployment
ID. Placement, service, instance name, resources, volume policy, schedule,
retention and upgrade eligibility come from that inventory. Regenerate old
full-scope registries before testing. Extra binding fields are rejected.
The runner checks installed host identity and live release pins. Rotation
also requires active enrollment and signed release evidence.

### Approve a host binding

The runner requires an independently installed Ed25519 administrator pin
in `backup-admin.pub` and a detached OpenSSH signature in `backups.sig`,
both under `/etc/infrastructure`. The native VM reads policy and allocations
from the verified Git publication. Its `infrastructure-test-binding-v2`
signature covers the raw SHA-256 digests of `backups.json` and
`backup_known_hosts` in that order (64 bytes). It refuses more than one
provider session. Never translate a v1 signature into a v2 binding.

The compatibility fixture and inactive production build use the original
96-byte message.
Concatenate the three raw SHA-256 digests of the following files in order.

1. `runtime.json` defines placement, resources and policy.
2. `backups.json` identifies the storage endpoint, repositories, guest UUIDs
   and filesystem GUIDs.
3. `backup_known_hosts` pins the SSH server.

All file bytes count, including trailing newlines. The signature namespace
is `infrastructure-test-backup-v1` for the compatibility fixture
and `infrastructure-prod-backup-v1` for the production build. A missing or
mismatched signature prevents capture. SSH uses a private copy of the
verified host keys. Install the signature last when replacing these files.
A mixed set fails closed during installation.

After reconstruction, keep autostart disabled and all NICs detached.
Review the replacement UUID and filesystem GUIDs, including unprotected
data, against the intended deployment before approving a new registry.
The test helper signs synthetic measurements automatically and supplies
its own temporary pin. Production requires separate trusted pin delivery,
review and freshness enforcement. A valid signature authenticates one
set of files. It cannot establish the newest generation, revoke an earlier
approval with identical live identities, or authorize network release.
The writer grant remains independently restricted by the repository.

## Direct test writers

The native runner reads the deployment's private directory under
`/var/lib/host-provision/writers`. It checks ownership, file types,
permissions, the peer and the pinned signer. The signed registry, runtime,
current fleet assignment and actual public key must agree. Repository,
service and protected roles must match before opening Borg. Credentials
are not included in Git, build inputs or the guest filesystem.

SSH opens an anonymous temporary file for the private key and a second one
for the pinned host keys. The host key and binding persist across reboot.
Protect this directory as a secret. Re-enroll after host loss. Replacement
requires revocation of the previous writer and a new key. The independent
disaster record remains valid. See [provider restrictions](ADMIN.md#restricted-storage-provider).

The old paired and file-based fixtures exercise previously issued credentials
in isolation. The native test executable has no credential fallback.

## Capture

* `backup-guests capture-all` checks the exact set of production container names
  against the registry. Unknown, missing, ephemeral or VM instances fail the
  inventory check. The host inventory sets the worker limit. A busy or failed
  deployment makes the batch fail while other workers can continue.
* `backup-guests capture INSTANCE` targets one enrolled instance. It also
  supports an already stopped instance and leaves it stopped. Manual upgrade
  policy allows capture and does not authorize an automatic upgrade.
* `backup-guests capture-due` checks the most recent configured six-hour
  UTC window in the last day. Night starts at 00 UTC, morning at 06,
  afternoon at 12 and evening at 18. Missed windows coalesce into one
  capture. Under the instance lock the runner checks the saved window
  against the exact SHA-256 of its cleaned journal, scope, point and
  scheduled slot before skipping work. Later manual or rotation captures
  can advance the latest pointer independently. A future window or a
  missing or damaged matching journal fails the batch before shutdown.
  Older window files without a point and digest fail for the remainder
  of that window. A manual capture is still available. A later due slot
  supersedes the old file after successful capture. This local consistency
  check does not establish offsite availability or protect against a
  privileged writer replacing both files.
  Empty schedules have no automatic capture. No timer is enabled yet.
* `backup-guests retention-plan INSTANCE` groups completed local receipts by
  last count and UTC days, Monday-based weeks, months and years. It protects
  all rotation receipts, the newest complete point and the scheduled
  point used to skip the current window. The same instance lock and
  receipt validation apply to scheduling and retention. A damaged active
  receipt blocks the report. After the window expires or the deployment
  scope changes, ordinary retention rules apply to that scheduled point.
  The report is advisory.
  A lost host may have older archives unknown to local journals. Never use a
  local report alone as authorization to delete offsite data.
* The host calls the same capture implementation directly for upgrades.
  The public worker and lock-handoff commands have been removed.

The runner cross-checks the enrollment against the generated runtime inventory
from the signed fleet in the native VM and `/etc/infrastructure/runtime.json`
for the older format. Host-wide writer slots enforce
`backupConnections` across simultaneous invocations, including upgrade captures.
The single-slot native runner queues contenders before shutdown. A
nonblocking slot search reports a retryable failure when all slots are busy.

### Provider capacity

Set `providerConnections` at the inventory root to the number of SSH
sessions available for automated backup after reserving maintenance and
recovery headroom. Each Incus host reserves `backupConnections`, including
empty hosts. Both settings default to one. Gateways consume no slots.
The compiler rejects a sum above the budget. The signed fleet verifier
also rejects inconsistent limits, invalid allocations and overcommit.
The isolated native runner supports one slot per host.

To transfer a slot, publish a reduction first. Confirm that the old host
has adopted it and drained old work, or fence its access and close existing
sessions. Only then publish the increase on the receiving host. An offline
host may retain an older allocation. A Git commit alone cannot reclaim live
sessions. A stale allocation must never be counted as free capacity.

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
are staged on a dedicated encrypted ZFS dataset below `system/host/` mounted
directly at `/var/lib/incus-backup/staging`. Use private root-owned directories
(mode 0700). The native VM creates one 1 GiB dataset per boot. A random
raw key is generated under /run and removed after creation. The runner
checks the mount source against the current boot ID and rejects stale or
foreign mounts. Prior boot datasets remain locked until VM disposal.
Production key management and reclamation remain open.
Files are readable while unlocked. Interrupted staging blocks that instance
until its files have been inspected and cleared.

Budget the sum of protected quotas plus 128 MiB per active worker. The runner
checks free space before shutdown and streams Borg readback through SHA-256
without staging a second copy. Allow additional capacity for image export,
caches, snapshots and stream overhead. Concurrent jobs can exhaust free space
after the check. No reservation or incremental send is implemented.

## Recovery points

| Borg archive | Contents |
| --- | --- |
| image-FINGERPRINT | image and image.root in Incus fingerprint order |
| streams-POINT | persist.zfs and optionally data.zfs |
| POINT | recovery.json with identities, release, scope, snapshot set, stream archive and SHA-256 hashes |

A stream archive alone is incomplete. The manifest is published only after
both the image and every protected stream have been extracted and verified.
The runner checks the manifest by extraction, removes only its own GUID-checked
capture snapshots and records a cleaned local receipt with the exact manifest digest. Preserve that
digest independently of the host and storage writer for trusted recovery. The lifecycle shutdown
set remains separate. No archive pruning or compaction is implemented.

For recovery, verify the manifest against the expected deployment and escrow
record. Verify both image parts and each stream before receiving into fresh,
isolated datasets. Never receive over live data. The archive format requires
ZFS on the recovery host. The admin client stages verified files.
The [test receive command](ADMIN.md#receive-into-quarantine-on-a-disposable-test-host)
restores signed points into isolated ZFS datasets. The test client can
[reconstruct the reference fixture](ADMIN.md#reconstruct-the-offline-reference-fixture)
in a fresh Incus database. General attachment and network release remain open.

## Interrupted operations

The runner holds an exclusive per-instance flock under
`/var/lib/incus-backup/journals`. A worker inherits the same lock through exec.
The runner requires a fresh cleaned receipt for the same scope, live release,
protected volumes and isolation state before it starts a transition.
For rotation the completed local receipt includes the signed plan's
`transition` binding and the verified offsite manifest digest. The
executor passes the SHA-256 of this exact receipt from capture to the
locked runner. A different latest point, altered receipt or changed
binding fails before a worker starts. The digest guards the gap between
locks on a trusted host. It provides no independent evidence against a
compromised host. Scheduled output and archived manifests are unchanged.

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
repository mismatch, lock contention and incident handling. The fleet
check runs concurrent host fixtures through restricted SSH writers and exercises
revocation and historical recovery. See the [qualification ledger](ACCEPTANCE.md)
for separate native ZFS trials and the remaining integrated recovery gate.

## Native scheduled capture rehearsal

Use the [repeatable harness](#repeatable-native-harness). The backup
scenario registers the direct writer, reboots, verifies the same public
peer and guest identity, then publishes the signed fleet and performs a
scheduled capture. It checks deduplication and the locked receipt. The
selection scenario additionally exercises withdrawal, writer mismatch
and revoked enrollment. The native runner accepts only the isolated
reference fixture and the restricted synthetic SSH endpoint.

### Rehearse release after recovery

On the installed test VM, `infra-host reconcile` handles recovery release
for the restored reference container. The deployment remains isolated until
the host sees the reconstruction marker, active enrollment, matching signed
release and explicit permission from both the administrator and witness.
The [fleet test](tests/fleet.py) retains a separate fixture command to
simulate interruption at each step. Production builds disable release.

Run the [recovery scenario](#repeatable-native-harness) to coordinate
both installations. An administrator stages the witnessed recovery pair
from Borg and initiates offline reconstruction. The test sends the synthetic
escrow record to the reconstruction command over standard input. It rotates
the writer and witnesses a fresh replacement point. The harness verifies
that the previous VM name, UUID and root volume are absent, checks the SSH
policy and verifies both staged points before signing a release permit.

The scenario checks that reconciliation without a permit or without the
signed mirror leaves the guest isolated. With both present, a dry run
reports `release-recovery` and the original manifest digest. An executing
pass rechecks the restored release and fleet generation before shutdown
and while fenced, immediately before permitting network attachment.
The next dry run must report `current`.

Inside the networkless VM, stop the unused test Tailscale daemon and
create a managed `br0` with both address families set to `none`. The
runner checks the bridge before shutdown and again before attachment.
A single guest requires an empty bridge. With two guests, the controller
serializes the release steps and checks any attached sibling against its
enrollment, instance UUID, configured NIC and actual bridge port. Never
connect an uplink.

The fixture treats destruction of the previous owner and revocation of its
writer as separate facts. An unreachable machine might still be serving
writes. Revoking SSH access to Borg cannot prevent that. The test signs
the same short-lived permit with the administrator and a separate witness
key. Each role uses a distinct signature namespace. The permit binds the
old UUID and witnessed source manifest to the exact cleaned receipt from
the replacement. The fixture allows five minutes to begin release and
requires the replacement capture to have begun within an hour before
approval. These are test values.

Under the deployment and backup locks, the runner checks both signatures, the original
witness signature, deployment and repository continuity, the latest
receipt, the live isolated guest and its offline health. It records a
pending incident before stopping the guest. After verifying the stopped
fence, it marks the recovery point spent before the NIC can return.
It starts the guest, enables autostart, verifies the online state and
records completion. A failed operation blocks backups and further
release attempts until inspection. Acknowledging the incident cannot
make a spent point reusable. Once networking may have returned, preserve
any new writes. Never infer that the guest stayed offline from an error.

The synthetic signers attest destruction and revocation in the test.
A real deployment still needs independently verifiable fencing evidence,
a trusted history of current owners and a way to invalidate active
sessions. A host-local journal cannot prevent replay after disk loss.

### Rehearse signed selection on a networkless host

The harness provides a local bare Git mirror and independently inspected
artifact evidence. A separate grant file or release index cannot authorize
a transition. The selector considers only the active signed fleet.
The native rotation scenario rechecks the same generation under lock.

## Repeatable native harness

Run one scenario from the root of a trusted infrastructure checkout.
Selection and rotation share the installation and backup gates.

```sh
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native install
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native backup
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native selection
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native rotation
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native recovery
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native multi-recovery
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native cross-host
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native host-gateway
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native host-incus
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native canary
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native occupied
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native multi
```

The cross-host scenario runs two networkless VMs with one signed publication,
two independent writers and a shared restricted SSH provider. Its first pass
requires both uploads to reach 1 MiB while their sessions are open together.
A second pass denies SSH access to one host. The other must still complete
a fresh point. The denied host must preserve its last point, leave the
window due and catch up once access returns. The harness then removes the
sources and restores each deployment offline on a fresh installation.

The multi scenario provisions two reference deployments on the same VM.
Each has a separate writer, repository, token and pair of volumes. The
controller runs both workers with a single local Borg slot. The harness
checks for a blocked waiter and a single holder in the kernel lock table,
holds one deployment through its sibling's upgrade, then selects the same
new image for both. The occupied boot trial checks both recovery points.
This measures contention within one host. Independent hosts need their
own share of the provider connection budget.

The canary creates three Prowlarr tags using its loopback API. It uses
the same signed inventory, deployment writer, ZFS streams, Borg recovery
pair and replacement release gates as the reference scenario. A replacement
VM verifies the restored application and then applies a signed hardening
update through the Rust controller. The test checks configuration, tags,
volume identity and SQLite integrity. Both images use the same upstream
version. The provider and vault are disposable local fixtures.

The Rust driver realizes one target at a time. The disposable fixture checks
the restricted lab endpoint, creates a randomly named networkless VM,
boots the inspected ISO and installs the Git-declared test plan. Backup
adds a reference deployment, direct delivery, reboot, encrypted staging, restricted
Borg capture, witness, deduplication and lock contention. Selection adds
the isolated bridge, candidate inspection, selection
and withdrawal. Rotation starts with an empty host, provisions the writer
and supplies signed evidence and artifact bytes. The controller places
the guest, verifies its first backup before network release and imports
the next published patch. The harness interrupts the provider at admission
and checks the resumed binding, two upgrade recovery points, both data
hashes and a repeat reconciliation. The [host trials](INSTALL.md#isolated-host-boot-trials)
exercise failed and successful boots on empty installations. The adjacent Git IDs label the two synthetic releases.
They do not establish production provenance. Each run checks the VM and
attached disks again before deletion. Cleanup refuses unexpected devices
or ownership. If interrupted, inspect the printed resource names before
manual cleanup. The lower-level drills above are available for
fault diagnosis and recovery qualification.


Recovery uses two sequential installs. The first host backs up the reference
image and both ZFS volumes through restricted SSH to an encrypted Borg
repository outside the VM. The harness writes a marker after capture,
discards the staged copy and deletes the source. It reads synthetic escrow
from the mock vault and retrieves the witnessed pair again. The new host
must recover the original token and both payloads without the later marker,
obtain a new writer and installation identity, and complete another backup
before release onto a bridge with no uplink. The test controller supplies
the signed Git mirror and direct session. No hosted vault or live
production publication is involved.

The `multi-recovery` scenario applies this sequence to two deployments
of the same service. Each has an independent escrow item, repository,
witnessed manifest, writer and release permit. The test swaps both sets of
signed permits and requires both guests to remain isolated. It then checks
that each valid permit releases only its intended recovery point and that
both deployments converge. Each guest has its own capture time. Applications
requiring a shared transaction across guests need additional coordination.

## Replacing a hosted writer

Fence the old host and stop its backup jobs. Revoke its SSH public key,
close any existing SSH transports including multiplexed control connections,
and verify the old identity cannot reconnect. Removal from authorized_keys
only affects new authentication. Require evidence that the old host cannot
continue using an existing session before enabling a replacement writer.
If this cannot be established, keep takeover blocked. Verify the replacement
against the existing encrypted recovery point and retain independent
maintenance access.
