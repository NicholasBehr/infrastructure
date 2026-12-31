# Production container upgrades

The Linux host package `path:.#lifecycle` handles a patch or minor upgrade
of one enrolled, running container. It is disabled on all hosts. The host timer
still reports decisions only. Initial deployment, host updates, major migrations,
restore, and deletion are outside this command.

## Activation prerequisites

Before enabling any caller, integrate protected distribution, qualify
the [host-local backup runner](BACKUPS.md), and qualify each service's offline health check.
The existing test provisioning bundle cannot authorize an upgrade. No production
signer, credential, backup registry or timer is installed by this package.

The executor runs as root. It resolves Incus and ZFS from
`/run/current-system/sw/bin` with a clean environment and uses only the local
Incus remote in project `prod`. Keep the client configuration, host identity,
approvals and state on trusted, root-controlled paths. Keep lifecycle and
backup journals on durable storage across reboots. After host replacement,
re-enroll and reconcile retained recovery records before issuing new approvals.

## Standing authority and local execution

Use `infra-host` for host operations. The `lifecycle` and `backup-guests`
names are compatibility entry points. The service is disabled. Production
pins, grant issuance, authenticated distribution and revocation latency
still require qualification. The installed lab controller only observes.

The executor reads the installed five-field identity with prefix
`prod HOST incus`. Under `/etc/infrastructure/lifecycle`, pin independent
Ed25519 keys for the administrator, release publisher and builder.
The administrator authorizes a placement once per grant revision.
The publisher never signs individual host operations.

The test suite constructs a standing permit in `DEPLOYMENT.grant` and
a detached `DEPLOYMENT.grant.sig` over the exact file bytes. Use the
SSHSIG namespace `infrastructure-test-deployment-v1` for fixtures.
The disabled production package requires its own
`infrastructure-prod-deployment-v1` domain. Backup signatures alone
cannot grant mutation authority. The previous pair of upgrade
signatures cannot grant access through this interface.

| Field | Meaning |
| --- | --- |
| scope | Exact enrolled deployment scope, including policy and measured identities |
| revision | Positive administrator generation, strictly increasing for changes |
| issued, expires | Unix seconds, at most 30 days apart |
| enabled | False withdraws permission and advances the local replay floor |

The scope carries the installed project, repository, host, deployment,
service, instance, UUID, network, service and repository IDs, CPU,
memory, root size, disk roles, pools, backup flags, quotas and GUIDs.
The host compares it to the independently authenticated runtime and
enrollment. Changing those constraints needs reauthorization. Versions,
image IDs and per-operation choices have no place in this permit.

The release catalog supplies the highest eligible candidate. The host
derives the plan under its deployment lock, pins the before and after
releases, grant revision, catalog generation and local generation in
`current.json`, and verifies its digest on resume. A newer candidate
cannot silently redirect an in-flight operation. A missing pinned plan
in a legacy journal requires review. Preserve `grant.json` and
`releases.json` with the journal. A host that loses trusted checkpoints
must be re-enrolled before use.

Both images must already be present and pinned. Use no profiles, one local
eth0, and independent ZFS custom filesystem volumes named
`DEPLOYMENT-persist` and optionally `DEPLOYMENT-data`. Only data may opt out
of offsite capture. The executor validates the actual guest, labels, disks,
mounts, exclusive use, dataset GUIDs and root snapshot inventory. It rejects
unexpected devices. It does not import images or change resource allocations.

## Release selection and execution

`lifecycle select DEPLOYMENT` reports the installed release and the highest
eligible candidate from one service history. It reads the signed backup
inventory and checks the online guest, including the enrolled UUID, storage
and upgrade label. It refuses unresolved backup incidents and lifecycle
transitions. It acquires the deployment lock, records accepted history
and issues no guest mutations. No timer invokes it.

The local input under `/etc/infrastructure/lifecycle` is `SERVICE.releases`
with a detached `SERVICE.releases.sig` from the pinned publisher, distinct
from both administrator pins. The SSHSIG namespace is
`infrastructure-prod-releases-v1`. The simulated fixture uses
`infrastructure-test-releases-v1`. The index has these fields.

| Field | Rule |
| --- | --- |
| schema, repository, service | 1, NicholasBehr/infrastructure, enrolled service name |
| generation | Positive, strictly increasing for changes |
| issued, expires | Unix seconds, current lease of at most one hour |
| releases | Append-only array of version, image and revision records, including the exact installed release |
| withdrawn | Cumulative array of ineligible image fingerprints from that history |

Versions and fingerprints must be unique. A backport can appear after
a newer minor version. Selection compares numeric version components.
Patch stays within the current minor series. Minor stays within the
current major. Manual policy, a local hold or no eligible update yields
`selected: null`. A hold still permits recording a withdrawal. Withdrawal
does not stop a running instance or choose a downgrade.

Keep `releases.json` beside the deployment journal. It is the local replay
boundary. The first observation trusts a currently valid signed index.
Loss or rollback of this file requires independent verification of current
history before further use. Checkpoints are local to each deployment.

### Mandatory release checks

`apply` now requires the signed release stream in addition to the
standing deployment grant. Installations with only a transition plan cannot start
a new upgrade. The selector does not download images or grant execution
authority. Both images must still be pinned in Incus. The stream binds
version, revision and fingerprint. Both selection and execution require
separate signed build evidence for the candidate.

| Boundary | Required release evidence |
| --- | --- |
| Admission | The exact planned target is the highest eligible selection. |
| PreBackup retry, completion of pre-backup and locked worker before fencing | The checkpoint still exists and the target is still the highest eligible selection. |
| Before rebuild, after post-backup and before network release | The checkpoint still exists and the pinned target remains in history without withdrawal. |

Each check reads and verifies the local signed stream again, enforces
its lease and monotonic history, and rechecks the active grant and inventory. A newer
eligible version after fencing cannot redirect the operation or strand
the guest by itself. Withdrawal is effective when observed locally.
Distribution delay and changes after the final check are outside this
guarantee.

If selection changes during pre-backup the old guest stays online. A
PreBackup journal can remain unresolved and block scheduled backups.
Inspect it and any runner incident before proceeding. Do not clear the
checkpoint or replay a superseded approval. After fencing, a failed check
keeps the network disconnected. Inspect the journal phase, installed root,
volume snapshots and offsite points before recovery. No automatic downgrade
or journal reset is provided.

### Build evidence

Install a separate Ed25519 pin `builder.pub` in the lifecycle directory.
It must differ from both administrator keys and the release publisher.
For each candidate provide `FINGERPRINT.build` and `FINGERPRINT.build.sig`
in that directory. The SSHSIG namespace is `infrastructure-prod-build-v1`.
The fixture uses disposable keys and `infrastructure-test-build-v1`.

The signed JSON contains the container [inspection receipt](README.md#inspection-receipts)
fields plus the catalog `version`. The builder must independently verify
the tested commit, tree, version, artifact and check result before signing.
Never sign an untrusted PR summary. PR jobs have no signing authority.

The host verifies the signature, repository, service, architecture, kind,
version, revision and Incus fingerprint. It checks the syntax of the
tree ID, store paths and component hashes. It never dereferences remote
store paths. The combined fingerprint identifies the pinned Incus image.
The host relies on the builder for the mapping to source, closure and
component hashes. Protected builder setup and qualification are still
required before activation.

A missing or invalid proof fails selection without falling back to an
older candidate. Execution rechecks the pinned candidate at every release
gate, even after fencing. A newer candidate cannot replace it during the
operation. Preserve proofs for in-flight transitions. Continue publishing
withdrawals through the independently signed release stream.

## Local upgrade hold

Run `lifecycle hold DEPLOYMENT` on the owning host before maintenance or
a planned restore. Check `lifecycle held DEPLOYMENT` for a JSON boolean.
Use `lifecycle unhold DEPLOYMENT` after checking the desired version and
recovery state. The two changes are idempotent and return the resulting
boolean. They require host administrator access and work without a live
release approval. Clearing a hold grants no upgrade authority.

Hold changes take the deployment lock without waiting. A busy result
means the change did not take effect. Inspect the active operation before
retrying. A successful hold blocks new upgrades and PreBackup retries
before any guest commands. An isolated PostBackup operation can finish
under its existing approval and health checks. Incident handling and
committed generation replay are unchanged. A hold does not cancel a
running operation or disable scheduled backups on a healthy deployment.
An unresolved journal still blocks normal backups.

The marker is an empty directory at
`/var/lib/infrastructure-lifecycle/DEPLOYMENT/hold`. The marker survives
a reboot on persistent storage. Reapply holds on replacement hosts before
enabling reconciliation. This local control does not protect a deployment
that moves to a different host or loses its state directory.

## Recovery and release

1. `lifecycle apply DEPLOYMENT` locks the deployment. During PreBackup the
   executor checks both images while the runner captures a fresh recovery point.
   The old service can resume during upload. The offsite point predates final
   shutdown, so later writes may exist only in the local shutdown set.
2. The same process retains the exclusive instance lock and verifies
   the receipt and live bindings, disables autostart, stops gracefully, removes
   eth0 and takes a shutdown snapshot of every owned volume. The journal records
   each snapshot GUID. The worker checks the complete set before rebuilding.
3. The candidate boots without a NIC. The executor waits for systemd and runs
   `/run/current-system/sw/bin/guest-offline-check` inside the guest. This hook
   must verify application readiness, dependencies, migrations and persistent
   state offline. A process merely running is insufficient.
4. PostBackup obtains a second verified recovery point for the isolated
   candidate. Under lock the worker repeats health checks, stops the guest
   and verifies the original shutdown set is still current. Released is written
   **before** restoring eth0. The executor starts the guest before enabling
   autostart. A failed start leaves autostart disabled. If enabling autostart
   fails, the guest may already be serving writes. Inspect it before doing
   anything else. Committed requires a successful start, configuration
   verification and backup runner completion.

Each phase owns its exclusive instance lock in Rust. Capture consumes
the lock-owning transaction and returns a value carrying the exact receipt
digest and start time. Only successful verification can construct the
private value required for mutation. It owns the lock through incident
finalization. A different process cannot pass a point in an environment
variable or invoke an internal worker. Independent deployments can proceed
in parallel within the host connection budget. The provider slot is
released after capture. Durable markers remain necessary across crashes.

## Interruption

Use `lifecycle status DEPLOYMENT` to inspect the last durable transition,
including both recovery IDs when available. The journal lives at
`/var/lib/infrastructure-lifecycle/DEPLOYMENT/current.json`. Preserve it and
the backup runner's marker. Resolve any backup incident through the runner
after inspecting the actual guest and storage.

Only PreBackup and PostBackup allow an automatic retry under current release authorization. The pinned grant must remain valid.
A committed generation is idempotent while no newer target is eligible. All other interrupted phases require operator
inspection. Treat Released as potentially serving real traffic even if the
command returned an error. Never rewind volumes automatically. Preserve newer
writes and the old image, shutdown snapshots and matching offsite archives.
Snapshot retirement and manual incident resolution still require operator
procedures. Monitor free space before further rotations.

### Cancel a transition before fencing

When a release is withdrawn, superseded or abandoned in PreBackup, use
`lifecycle status DEPLOYMENT` and inspect the guest, backup journal and
staging area. Keep the pinned journal and grant.
Resolve any independent backup incident through the backup runner after
inspection. Confirm the original root is online and the guest has never
entered fencing for this operation. Then use the exact `binding` from the
inspected journal.

```sh
lifecycle cancel-prebackup DEPLOYMENT BINDING
```

This administrator action takes the deployment and instance locks without
waiting. It checks the signed grant, pinned generation and binding, the signed backup inventory, current root, UUID and volumes.
An expired grant can identify the abandoned operation. It cannot authorize
execution. A missing or changed grant, pending backup incident, wrong root,
recorded lifecycle recovery point, shutdown snapshot or later phase blocks
cancellation. No guest, archive, staging file or backup incident is modified.

The journal moves to `Cancelled` and retains the generation and binding.
Selection and scheduled backups can proceed subject to their usual checks.
Any existing hold remains. A subsequent transition requires a strictly
higher generation and valid authorization. Preserve the release checkpoint.
Older binaries cannot read the new journal phase. Upgrade the executor and
backup runner together before using this command.

## Verification boundary

The lifecycle flake check builds both binaries. Only the fixture build accepts
a redirected test root. Tests use real SSH signatures, inherited file locks and disposable encrypted
Borg storage. Incus and ZFS commands are simulated in the flake check. A separate restricted Incus
rehearsal exercised the two-volume offline rebuild and persistence checks.
End-to-end backup, restore, physical host failure and network release remain
qualification work before rollout.
