# Host-local backup runner

The Linux lifecycle package installs `backup-guests` and `lifecycle` together.
No service, timer, production grant or storage connection is enabled. Each host
can capture its enrolled containers without contacting a workstation, 1Password,
a central scheduler or a different host. The unit of ownership is a deployment.
Two copies of the same service need different repositories and writer grants.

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
also requires a current standing grant and signed release evidence.

### Approve a host binding

The runner requires an independently installed Ed25519 administrator pin
in `backup-admin.pub` and a detached OpenSSH signature in `backups.sig`,
both under `/etc/infrastructure`. The signed message is exactly 96 bytes.
Concatenate the three raw SHA-256 digests of the following files in order.

1. `runtime.json` defines placement, resources and policy.
2. `backups.json` identifies the storage endpoint, repositories, guest UUIDs
   and filesystem GUIDs.
3. `backup_known_hosts` pins the SSH server.

All file bytes count, including trailing newlines. The signature namespace
is `infrastructure-test-backup-v1` for simulated and native test runners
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

The native test and fleet runners support [paired writer access](#paired-test-writers).
The legacy file interface expects the writer JSON in
`/run/infrastructure-backup/DEPLOYMENT.json` on private volatile storage,
owned by root with mode 0600. Both interfaces use the same fields from the
administrative client's encrypted grant.

| Field | Binding |
| --- | --- |
| project, host, deployment | Trust domain, current owner and deployment ID |
| repository_id | Exact Borg repository ID recorded in escrow |
| assignment | Service and ordered protected roles, persist followed by data when protected |
| locator | deployments/DEPLOYMENT/repository relative to the SSH account home |
| private_key | Dedicated OpenSSH writer key |
| passphrase | Borg repokey passphrase as 64 lowercase hexadecimal characters |

The credential must match the enrolled scope before the runner opens Borg or
stops the instance. Changing protected roles requires fresh matching escrow and
a new grant. Old test grants lack these bindings. Use a fresh disposable ledger
for this rehearsal and preserve earlier records for their original archives.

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

## Paired test writers

On a disposable Incus test host, install a signed provisioning bundle
with runtime inventory and an actual encrypted test writer grant.
Set `endpoint.paired` to `true` in the test backup enrollment before
signing the registry. The installed `provision` binary and the native
runner must both support this mode. The production build rejects this
test-only field. Existing unpaired fixtures still use the file interface.

The runner calls the provisioning library directly. It holds a shared checkpoint lock
while rechecking the administrator and publisher signatures, current lease,
installation, grant bindings and signed runtime. The runtime JSON must
match the separately approved backup inventory after normalization. A
missing, expired, corrupt, mismatched or withdrawn grant blocks this capture
before shutdown, even if an old file is present. A new pull can refresh the
lease. No disconnected grace period is enabled.

Only the selected writer reaches the in-memory callback. The runner checks it against
the registered repository, deployment and protected roles. It opens two
anonymous files under `/run/infrastructure-backup` on tmpfs and verifies
that each has zero links before writing the SSH key and pinned server
entry. SSH must be able to reopen the runner's descriptors through
`/proc/<pid>/fd`. Stop the entire capture process group on interruption.
The kernel reclaims the files when the last descriptors close, even
after SIGKILL. This does not revoke an authenticated SSH session or
remove a separately installed legacy writer file.

Interrupted staging still requires operator inspection before retry.
Reboot requires the persistent installation keys and
an unexpired checkpoint or a successful pull. No decrypted writer JSON
needs to be restored.

The lease controls admission to a new backup. Once admitted, a capture
can finish after expiry or withdrawal. Revoke provider access and drain
active commands separately when changing owners. The local backup registry
remains a separate approval. Provisioning does not activate a backup timer.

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
in `/etc/infrastructure/runtime.json`. Host-wide writer slots enforce
`backupConnections` across simultaneous invocations, including upgrade captures.
An unavailable slot causes a retryable failure before guest shutdown.
Sharing provider capacity between hosts requires an aggregate allocation.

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
(mode 0700). Key provisioning and unlocking remain installer integration work.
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

The separate Linux `lab-backup` output compiles the same runner for the
`test` project. The project is fixed at build time. The lab executable
requires root on an installed test Incus VM with ID `vm`. Its
`backup-guests capture-due` command requires an isolated running container
and restricts the writer endpoint to `fixture@localhost:2222`. The lab
build also allows the [isolated release drill](#rehearse-release-after-recovery)
and a read-only `verify-capture demo SINCE_NS SHA256` check.
Production packaging does not select this mode.

Use two successive disposable installations without NICs. On the first
create the [reference fixture](ADMIN.md#reconstruct-the-offline-reference-fixture)
using a new test image, volumes and credential. On the second use witnessed
reconstruction. In both cases configure the following before capture.

1. Register the actual instance UUID and filesystem GUIDs in the local
   binding. Use the same service ID, repository ID and release pins across
   the two installations. Use the test project in the runtime and grant.
   Set a nonempty schedule and keep autostart off. Populate the guest's
   deployment, host, service, upgrade, revision and version properties.
2. Mount a private encrypted staging dataset. The drill used a 1 GiB quota
   and a disposable VM-local key. Install the current restricted grant on
   volatile storage. Pin the test SSH host key for `[localhost]:2222`.
3. Outside the VM, use a private scratch directory owned by an unprivileged
   test user. Use the same synthetic SSH configuration as the
   [fleet fixture](tests/fleet.py) with the provider at `provider`, a
   `fixture` entry in `passwd` and `group`, and `sshd.conf` restricted to
   the provider's managed key file. Keep the administrator and witness
   keys outside the VM. Never use an operator login or hosted storage.
4. Install the lab runner and Python test interpreter closures in the
   VM and copy [the transport helper](tests/native-borg.py) to
   `/run/native-borg.py`. Run the following from the provider's parent
   directory with the enrolled remote and explicit test VM name.

```sh
python3 "$checkout/tests/native-borg.py" "lab-test:$vm" "$vm_python" \
  "$vm_runner/bin/backup-guests" "$local_nss_wrapper"
```

The helper listens only on VM loopback for the duration of the capture.
Each SSH session passes through the restricted Incus exec channel to
an isolated `sshd -i` process. The helper reports encrypted SSH bytes in
each direction. The guest never mounts the provider directory. Repeat in
the same window to check deduplication. Verify the original pair outside
the VM, remove the source, and [replace its writer](ADMIN.md#replace-a-lost-test-installation)
before capturing from the restored guest. The transport is for disposable
acceptance tests only. No production timer or service uses it.

### Measure the reference drill

[The recovery fixture](tests/native-recovery.py) automates the local
provider, binding and witness steps above. Use a fresh mode-0700 working
directory with the original 64-byte synthetic token in `credential`.
Put the test admin, age, OpenSSH, Borg and Incus tools on PATH. Use names
`$prefix-source` and `$prefix-target` with the full instance name as
`user.infrastructure.operation`. Only one may exist at a time. Each
installed VM must have only its root disk attached. Prepare the encrypted
staging mount and private volatile grant directory first. The fixture
overwrites test runtime files and pins the nested `demo` guest to the
provided revision and reference image. Use the same pins on both hosts.

```sh
vm="$prefix-$stage" # source first, then target after reconstruction
fixture="$checkout/tests/native-recovery.py"
python3 "$fixture" bind "$stage" "lab-test:$vm" "$revision" "$image" --excluded-data
python3 "$checkout/tests/native-borg.py" "lab-test:$vm" "$vm_python" \
  "$vm_runner/bin/backup-guests" "$local_nss_wrapper"
python3 "$fixture" witness "$stage" "lab-test:$vm" "$revision" "$image" --excluded-data
```

Omit both exclusion flags to protect both volumes. Binding the target
revokes the old writer and rotates the host recipient. Witnessing checks
the archived manifest against the cleaned receipt, signs it with the
separate test key and verifies the staged pair in `$stage-stage/good`.
Keep the scratch directory private. It contains plaintext synthetic escrow.
Remove it after replay and resource cleanup.

The binding also installs the credential as a private VM-local probe file.
The transport checks offline readiness before capture and between staging
samples. The reported interval spans the last passing check before any
failure through the first passing check after the last failure. A null
interval means no failure was observed. Short interruptions and staging
peaks can fall between samples. For host loss, record the last source check
and the first successful replacement check on the same controller clock.
Write a distinct marker after capture to verify the recovery boundary.

### Rehearse paired capture after reboot

Use a separate fresh source installation and scratch directory. Include
`provision` on PATH. Pass `--paired` to both source commands above. The
fixture uses the installed host's public recipient and pairs the initial
bundle with a digest supplied by the test controller. This tests receipt
and persistence with synthetic trust pins. It leaves the host identity
on the VM and creates no loose writer file.

After binding, record the boot ID, checkpoint digest, guest UUID and
payload hashes. Reboot before capture. Require a different boot ID,
unchanged checkpoint and UUID, a current grant and an empty or absent
volatile writer directory. Start the isolated guest, compare both payloads,
prepare fresh encrypted staging and restore the probe and transport helper
under `/run`. Run the transport and witness steps above within the lease.
Check that the writer directory is empty and repeat in the same window
to check deduplication.

Before withdrawal, run [the freshness test](tests/native-freshness.py)
inside this disposable source VM. Use the absolute paths to the VM's
test interpreter and lab executable. The test temporarily changes the
synthetic journal while holding the instance lock and restores its bytes.

```sh
incus exec "lab-test:$prefix-source" --project test -T -- "$vm_python" - "$vm_runner/bin/backup-guests" \
  < "$checkout/tests/native-freshness.py"
```

The verifier shares the rotation worker's checks of the latest point,
live identity, protected volumes, release, timestamp, isolation and exact
receipt bytes. The lab command accepts an isolated scheduled capture
only. It cannot authorize a transition or launch a worker.

Then run once from the same private directory

```sh
python3 "$fixture" withdraw source "lab-test:$prefix-source" "$revision" "$image" --paired
```

This publishes a signed withdrawal and checks that replay fails while
the guest stays running. It exercises local grant removal only. Provider
key revocation is a separate operation. Destroy the disposable VM and
private scratch directory after inspection.

### Rehearse release after recovery

Production builds exclude `release-recovery`. The [fleet test](tests/fleet.py)
simulates failure at each step. The native test build limits release to
`backup-guests release-recovery demo` on the installed test VM. Its sole
guest must be the restored reference container. The runner verifies the
origin tag and the original synthetic token before stopping the guest.

Run the [recovery scenario](#repeatable-native-harness) to coordinate
both installations. It reconstructs offline, rotates the writer and
witnesses a fresh replacement point. The runner verifies the restored
release against the signed fleet before shutdown and rechecks the same
generation while fenced, immediately before permitting network attachment.
The controller checks the previous VM name, UUID and root volume are
absent, checks the SSH policy and verifies both staged points. Only the
public pins and signed evidence go to the replacement.

Inside the networkless VM, stop the unused test Tailscale daemon and
create a managed `br0` with both address families set to `none`. The
runner requires an empty bridge and only loopback and br0 interfaces
before shutdown and again before attachment. Never connect an uplink.

The fixture treats destruction of the previous owner and revocation of its
writer as separate facts. An unreachable machine might still be serving
writes. Revoking SSH access to Borg cannot prevent that. The test signs
the same short-lived permit with the administrator and a separate witness
key. Each role uses a distinct signature namespace. The permit binds the
old UUID and witnessed source manifest to the exact cleaned receipt from
the replacement. The fixture allows five minutes to begin release and
requires the replacement capture to have begun within an hour before
approval. These are test values.

Under the backup lock, the runner checks both signatures, the original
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

Use a fresh paired source as above with both protected volumes. Pass
`--selection-drill` alongside `--paired` during binding and witnessing.
This declares patch policy and network br0. Finish the isolated capture,
witness verification and same-window repeat before connecting the guest
to the empty bridge. Verify its credential while it has only loopback. Keep the outer VM free of NICs throughout.

Inside that disposable VM stop the unused Tailscale daemon and stop demo
gracefully. Confirm only loopback remains. Create a fresh managed br0
with IPv4 and IPv6 addresses set to none. Verify the bridge has no ports,
attach a single eth0 with network br0 and name eth0 to demo, enable guest
autostart and start demo. Check the reference service and both payloads.

Build `path:.#lab-candidate-check` on the controller and set `check` to
its output path. Supply a distinct candidate Git revision and its tree.
Run from the private provider directory.

```sh
python3 "$fixture" select source "lab-test:$prefix-source" "$revision" "$image" \
  --paired --selection-drill --runner "$vm_runner/bin/lifecycle" \
  --check "$check" --candidate-revision "$candidate_revision" --tree "$tree"
```

The controller checks both compressed hashes and the combined fingerprint
before signing synthetic build evidence. The candidate has an extra
generation marker and a test version of
1.0.1. The test generates separate local keys for release publication,
build inspection and administration. Only public keys, signed evidence
and the release index go to the VM. It deliberately signs two negative
cases with disposable keys under production namespaces. Both must fail.
The test leaves a rejected old index on the disposable VM after proving
withdrawal. It does not import the candidate, authorize apply or rotate
a root. Check both live payloads again before removing the test VM.

## Repeatable native harness

Run one scenario from the root of a trusted infrastructure checkout.
Selection and rotation share the installation and backup gates.

```sh
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native install
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native backup
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native selection
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native rotation
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native recovery
```

The Rust driver realizes one target at a time. The disposable fixture checks
the restricted lab endpoint, creates a randomly named networkless VM,
boots the inspected ISO and installs the Git-declared test plan. Backup
adds a reference deployment, pairing, reboot, encrypted staging, restricted
Borg capture, witness, deduplication and lock contention. Selection adds
the isolated bridge, candidate inspection, signature rejection, selection
and withdrawal. Rotation keeps the candidate eligible, imports the
inspected image, supplies the independent deployment grant and invokes
the signed fleet reconciliation path. It checks two recovery points,
both data hashes and a repeat reconciliation. The adjacent Git IDs label the two synthetic releases.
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
the signed Git mirror and paired credentials. No hosted vault or live
production publication is involved.
