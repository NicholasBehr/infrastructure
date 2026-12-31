# Decentralized test provisioning

Each installation owns an age identity and a separate SSH reader identity.
The host creates both on first successful bootstrap and keeps them under
`/var/lib/host-provision/keys`. Reboots reuse them. Reinstallation requires
a new pairing and revocation of the prior reader and writers.

This is a test protocol. Use synthetic grants and disposable keys only.
The host stages verified records. The optional [administrative client](ADMIN.md)
creates disposable local Borg repositories, checks escrow and produces the
approval used below. Neither tool installs hosted access, deploys a guest
or authorizes a release.

## Pair one installation

1. On the trusted test console, run `provision init` as root. Verify the
   deployment ID, role and hostname in `/etc/infrastructure/identity`.
   Transfer only the printed age recipient and SSH public key.
2. On the administrative checkout, export the compiled host entry from
   the reviewed inventory. The example below uses the test
   fixture. Work in a private scratch directory outside version control.
   On x86_64 Linux or Apple Silicon macOS build `path:.#provision` and put
   its bin directory on PATH.
3. Keep the offline approval signer and the index renewal signer separate.
   Use distinct disposable Ed25519 keys. These examples use local key files
   to demonstrate each role. The publisher only needs the approved ciphertext,
   the trusted admin public key, its own key pair and durable private state
   for each installation. Keep administrator and publisher keys separate.

```sh
# From the checkout, with scratch pointing outside the repository
nix eval --json path:.#lib.testPlans.vm >"$scratch/plan.json"
cd "$scratch"
provision plan plan.json
provision approve plan.json "$recipient" 1 admin <grants.json >approval.json
mkdir -m 700 vm-publication vm-publication/reader
provision publish vm-publication vm approval.json publisher admin.pub publisher.pub
shasum -a 256 vm-publication/reader/bundle.json
```

A synthetic `grants.json` for the example VM follows. Use an empty object
for a gateway. Every assigned deployment needs a separate record or explicit
withdrawal. Use unique test repository, escrow and writer identifiers.

```json
{
  "archive": {"repository":"test-a","escrow":"test-item-a","writer":"test-writer-a"},
  "events": {"repository":"test-b","escrow":"test-item-b","writer":"test-writer-b"}
}
```

4. Transfer the public signer keys and initial bundle. Independently
   authenticate the signer pins and the SHA-256 of the exact initial file
   at the host console. Never obtain all trust inputs from the distribution
   account. On the installed test host run as root:

```sh
provision pair admin.pub publisher.pub "$trusted_digest" bundle.json
provision status
```

Pairing is one-time. Status checks signatures, expiry, installation scope
and ciphertext again. Only first initialization creates `keys/unpaired`.
An invalid bundle leaves it intact. After verification the receiver removes
the marker and syncs the keys directory before committing the checkpoint.
Rebooting never recreates the marker for existing keys.

If the checkpoint is lost, or the first commit fails after consuming the
marker, fence the old installation, revoke its reader and writers, then
use the replacement installation procedure with new keys. Never recreate
the marker manually. Existing paired installations can continue renewing.
Older unpaired test installations without the marker need fresh keys too.
This protects against checkpoint deletion. A full filesystem rollback,
including the keys directory, requires independent provider fencing.

## Change one deployment

An administrator can replace one synthetic grant or withdraw it using the
previous approval. Unchanged records are copied as ciphertext. A changed
assignment requires a fresh record. Withdraw before removing an assignment.

```sh
printf '%s' '{"archive":null}' |
  provision approve plan.json "$recipient" 2 admin approval.json >next.json
provision publish vm-publication vm next.json publisher
```

Deliver only `vm-publication/reader/bundle.json` to the paired reader.
The administrator can go offline. The independent publisher can renew the same approval with a higher
generation until the signed approval expires. Direct approvals last 24
hours. The [admin extension](ADMIN.md#extend-a-reviewed-installation)
allows a reviewed installation to renew for 30 days. Each index lasts at
most one hour and ends no later than the administrator's deadline.
Schedule renewals well inside that window and keep clocks synchronized.

After an outage a host can accept a fresh index using its retained
checkpoint even if the preceding lease has expired. Once the host has
observed a withdrawal it rejects older approvals even with a higher
publisher generation. A host that missed the withdrawal still trusts the
previous approval until its deadline if the publisher continues renewing
it. Revoking provider access and fencing the previous owner remain separate
steps. Checkpoint loss requires a replacement installation.

## Local publisher

Use one private directory per installation on a trusted local filesystem.
Only the publisher may write there. The initial call takes both independently
verified public pins and creates generation 1. Reuse the directory without
the pins for subsequent calls. For example, repeat the following command
with the current signed approval before its hourly lease expires.

```sh
provision publish vm-publication vm next.json publisher
```

The publisher locks that directory and verifies the previous signatures at
the original issue time. This allows a fresh lease after an outage. It
checks the proposed approval against the current clock, installation
recipient, host identity and prior revision. A renewal of the same revision
must carry the identical signed approval. A replacement installation needs
a separately authenticated pairing and a new private directory.

The publisher increments the generation, verifies both signatures, writes
and reads back its private `publication` checkpoint, then atomically replaces
and reads back `reader/bundle.json`. A failed command may have committed
the checkpoint. Retry with the same approval and no pin arguments. If the
reader still holds the exact predecessor, a retry can finish delivery of
the same unexpired signed bytes. An expired lease or newer approval takes
a new generation. Unexpected reader contents block publication.

Keep the checkpoint out of reader storage. Missing state, clock rollback or
divergent files require inspection. Recover the latest trusted checkpoint
independently. Restoring both directories from an old snapshot can roll back
publisher history. Never bootstrap over a lost publisher history. The
low-level `renew` command used by protocol tests accepts arbitrary generation
numbers and does not enforce publisher history.

## Deliver to a synthetic SFTP server

The local publisher and transport are separate. Use only a disposable
test server with synthetic keys. The test assumes one publisher per
installation directory and an OpenSSH server with file sync and atomic
rename over an existing file. Bind the reader and uploader to the same
directory with separate permissions. Give the reader read-only access.
Keep both identities separate from Borg and the signing keys. Restrict
each account to its own files on the server. A start directory alone
does not confine an SFTP account.

Seed the remote `bundle.json` during trusted initial pairing. Authenticate
the bundle digest at the host console. The delivery command only updates
an existing file. Before issuing another generation, run it once against
the seeded bundle to record the initial confirmed digest.

In a private publisher configuration directory called `transport`, put
the destination `user@hostname` in `writer`, the independently verified
OpenSSH server key entry in `known_hosts` and the private upload key in
`upload`. The transport uses port 22. Protect these files from changes
by the distribution account.

```sh
provision deliver vm-publication vm transport
```

After each local publication run the same command. Under the publisher
lock it verifies the current signed checkpoint, host, lease and local
bundle. It compares the remote file against the last confirmed or pending
delivery in `vm-publication/delivery`. It records the intended transition,
uploads to a digest-specific pending file, reads it back and rechecks the
remote predecessor and lease before renaming. Final readback confirms
delivery. SFTP does not provide a conditional rename. Never run a second
publisher with a separate copy of the state.

Retry a failed transfer with the same state. An exact match at the
destination completes the receipt without another rename. A later valid
generation can skip missed renewals after an outage. An abandoned pending
file may remain when a later generation supersedes it. Ignore pending
files on the receiver. On unexpected contents or lost state, stop and
reconcile against trusted evidence. Do not reset the delivery receipt.

The signed inventory and encrypted assignments travel in the same bundle.
The command does not configure GitHub credentials. Hosted provider
semantics still need independent qualification.

## Host distribution

For a local rehearsal use `provision receive vm-publication/reader/bundle.json`.
For automatic
retrieval provision a dedicated read-only SFTP directory for this installation
and authorize only its reader public key. As root set these two local files:

- `/etc/infrastructure/reader` contains a single `user@hostname` on port 22.
- `/etc/infrastructure/known_hosts` contains the independently verified server
  key in OpenSSH format.

The systemd timer starts after boot and every five minutes with jitter.
Run `systemctl start provision-pull` to request a check now. Inspect
`journalctl -u provision-pull` and `provision status`. No incoming SSH
listener is required on the host. The service skips pulls for unpaired or
offline-only installations. No hosted storage is configured by this repository.

## Autonomous host reconciliation

Both host roles run `provision-reconcile.timer` after boot and every five
minutes. The controller runs independently of SFTP, so an offline rehearsal
can use a paired checkpoint while its lease remains valid. A gateway verifies
its installation and reports an empty set of guests without calling Incus.
An Incus host queries its local `test` project. The service permits Unix
sockets only and uses a fresh Incus client configuration.

### Signed runtime inventory

Export the complete compiled host entry for `provision approve` or the
full compiled inventory for `admin`. The administrator signs the public
runtime settings alongside the assignment and encrypted records. The
installation plan stays out of the bundle. Keep secrets out of runtime
fields. They are readable by anyone with access to the bundle.

The publisher and receiver check that the runtime projects to the same
test host, role, deployment IDs, services and protected volumes as the
approval. They reject a later approval that drops an existing runtime.
The receiver commits both in one checkpoint. The read-only controller
uses that signed inventory even if a different runtime file exists locally.
The opt-in lab executor also checks that its explicit runtime input matches
the signed JSON value before acting. The [paired test backup runner](BACKUPS.md#paired-test-writers)
also requires its own signed registry and a matching local runtime input.
It requests a verified writer at repository open, including on the first
capture after reboot.

To change allocations with the same assignment, see
[administrative runtime review](ADMIN.md#review-runtime-changes). After
receiving the next published generation, inspect the observation.

```sh
systemctl start provision-reconcile.service
journalctl -u provision-reconcile.service -n 10
cat /var/lib/host-provision/reconciliation.json
```

Legacy test approvals created from a provisioning projection alone still
read `/etc/infrastructure/runtime.json` through the trusted local channel.
These approvals do not authenticate allocations. Upgrade old test receivers
before introducing the runtime field. Old binaries reject unknown fields.

### Interpret the report

The report includes the approval and runtime digests, generation, revision,
expiry and per-deployment observations. It contains no grant material.
Identical results leave the file untouched. A new checkpoint or a failed
reconciliation invalidates the prior report. A crash can leave an older
snapshot on disk. Check its expiry and the service journal for freshness.
Every pass recomputes its decisions from current inputs.

| Observation | Decision |
| --- | --- |
| Withdrawn and absent | `hold` |
| Granted and absent | `needs-install` |
| Matching stopped container | `needs-start` |
| Matching running container | `monitor` |
| Different CPU, memory or root size | `needs-resize` |
| Other instance status | `wait` |
| Existing withdrawn guest, orphan, conflict or storage drift | `review` |

A matching container has the inventory name and three Incus configuration
keys, `user.infrastructure.host`, `user.infrastructure.deployment` and
`user.infrastructure.service`. Its root disk uses `fast`. Mounts at
`/persist` and optional `/data` must refer to `ID-persist` and `ID-data`
on the declared pools. Limits and root size use literal MiB values.
Unrelated instances are ignored. A name collision or duplicate claim
requires review. No instance is adopted or deleted.

For an offline comparison, `provision inspect runtime.json instances.json`
accepts Incus list JSON and prints observations only. It does not access
the host checkpoint or write a report. Keep raw instance JSON private.

This bootstrap controller is read-only with respect to Incus. Its report
is diagnostic and cannot authorize lifecycle actions. A running observation
does not certify application health, volume quotas, writer access, image
provenance or backup readiness. Host upgrades and guest mutations remain outside this stage.

## Trust and failure boundaries

The offline signature covers the complete test assignment, installation
recipient, revision, deadline, included runtime and all encrypted grants.
The separate online
signature covers the approval digest, generation and lease. Host checks
include the installed hostname, role, project, deployment, recipient,
protected volumes, grant bindings and unique credentials. Public metadata
includes deployment and service names. Keep the distribution directory private.

Only a complete verified snapshot replaces the root-only checkpoint, under
a lock and with file and directory sync. Higher generations may renew the
same approval. An altered approval also requires a higher revision. Exact
retries are safe. Malformed input, missing records, rollback and expired
leases cannot refresh authority. A disconnected host cannot discover a
withdrawal until its next pull. The prior snapshot can verify only until
its lease expires. Withdrawal cannot recall a downloaded credential. Fence
the old owner and revoke access separately before moving a deployment.

The design assumes a trusted host clock, local state, publisher and reviewed
admin input. Restoring an old disk image also rolls back local counters.
No external rollback witness, online GitHub signer or production secret
integration is enabled.
