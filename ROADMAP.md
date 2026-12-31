# Infrastructure delivery plan

The first development stack contained 12 commits through `bce09b9`.
See the [acceptance ledger](ACCEPTANCE.md) for evidence and remaining gates. Existing installations retain their
original release and recovery authority until a separately approved cutover.

## Target operating model

- Git declares hosts, placements, resources, backup policy and allowed upgrades.
  The inventory names a service, not a moving image tag or a hard-coded version.
  A single signed release history selects an exact eligible version, revision,
  closure and artifact. Journal the selected release before mutation.
- A host is an installation on physical hardware or a VM. Gateway and Incus
  hosts use the same installation and update protocol. Only Incus hosts own
  container deployments. No service VMs or VirtioFS integration are planned.
- An administrator pairs installations and provisions deployments, then goes
  offline. Explicit revocation, reassignment, recovery and exceptional approvals
  remain administrative actions. A release publisher cannot grant deployments.
- Every deployment owns its identity, immutable image history, protected volumes,
  Borg repository and restricted writer. One active owner per deployment.
  Hosts can operate concurrently. Provider connection and storage limits still
  apply across hosts.
- Reinstall hosts from scratch. Re-enroll host Tailscale and Secure Boot identities.
  Recreate Incus, networking, pools and bindings from declarations. Preserve guest
  identity and state through paired image and data recovery. No host root,
  Incus database or blanket host persistence archive is required.
- Poll signed state on a timer. Kafka can later wake the same loop. Installation,
  recovery and Kafka's own upgrade must work with Kafka unavailable.

## Consolidated milestones

| Milestone | Acceptance boundary |
| --- | --- |
| 1. Trust and distribution contracts | One Git lab declaration, shared Rust verification, standing deployment authority, replay protection, isolated cache trust and a reusable native rehearsal. No live publishing. |
| 2. Provider qualification | Prove protected GitHub publication, cache substitution, paired grant delivery, escrow and revocation against isolated provider resources. |
| 3. Guest lifecycle | Exercise the same controller through real root mutation, interruption, recovery and compatible rollback. Retire the standalone offline executor once covered. |
| 4. Disposable hosts | Rebuild an empty host, restore guests, rotate host identities and prove self-upgrade fallback on VM and physical layouts. |
| 5. Migration | Qualify each real workload and recovery pair, then cut over individually with operator approval. |

The numbered workstreams below retain the detailed evidence and open
requirements. They can span several milestones. A passing contract suite
does not close the corresponding provider or rollout gates.

## Signed fleet transition

The new [publication contract](FLEET.md) replaces the proposed hosted
SFTP control plane. Keep the Storage Box for backup and recovery. The
older workstreams below describe the paired test system and historical
evidence. Live SFTP publication, recurring approval renewals and Kafka
delivery are outside the new rollout path. Retain the old tests through
cutover. The Git transport is restricted to disposable remotes while
qualifying it against the same installed test VM.

## Implementation sequence

### 0. Establish a reproducible baseline

- [x] Review the accumulated branch against main, confirm the merge base and run
  the PR workflow on the exact proposed tree. Record local versus hosted results.
  Keep deployment disabled. Preserve the legacy repository and its archives.
- [ ] Define one acceptance matrix for fresh install, normal upgrade, interrupted
  upgrade, host loss, reassignment and rollback. Record image digests, data checks,
  recovery time, transferred bytes, staging space and service downtime.

**Exit gate** — A clean checkout builds both host ISOs and the reference image.
A deliberately unchanged target skips realization. A changed shared dependency
rebuilds all affected targets. No production secrets enter pull request jobs.

### 1. Close the backup contract

- [x] Allow manual-upgrade deployments to back up. Derive the registry and
  protected volumes from installed inventory plus enrollment bindings.
- [ ] Connect authenticated inventory delivery and grant installation.
- [x] Exercise concurrent captures, revocation and historical recovery over
  restricted SSH for two host fixtures running the same service.
- [ ] Honor backup windows, missed executions, retention and host connection
  budgets across scheduled and upgrade captures. Bound total writers by provider
  capacity. Use independent per-deployment locks.
- [x] Check staging capacity and encryption before shutdown. Reject leftovers
  and stream readback without a second full copy.
- [ ] Provision and unlock staging during setup. Measure full send and verification at realistic sizes. Evaluate streaming or bounded
  staging if full readback exceeds the budget. Handle interrupted staging safely.
- [ ] Keep every referenced image and recovery pair. Separate retention decisions
  from privileged compaction. Preserve the latest complete shutdown set until its
  replacement passes health and post-upgrade backup. Alert on orphaned streams,
  full disks, missing backups, unresolved operations and expiring credentials.
- [x] Bind the locked rotation worker to the exact verified capture receipt
  and current transition. Reject stale or substituted evidence using the
  real runner with synthetic Incus and ZFS state.
- [x] Verify locked freshness of a scheduled point on a native isolated
  guest. Exercise contention and changed receipt bytes after waiting.
- [ ] Qualify the signed online rotation and locked worker handoff on
  native storage, including isolation and release. Retain the verified
  offsite requirement before production root replacement. Overlap independent
  checks and uploads across deployments. Measure the isolated post-upgrade
  window before considering a different release gate.

**Exit gate** — A real disposable Incus/ZFS host sends protected volumes to
restricted synthetic SSH Borg writers. Wrong keys, wrong repository, missing
mounts, quota exhaustion and shared volumes fail safely. A stopped guest stays
stopped. A running guest resumes before volume upload. One failed writer does
not block other deployments. Confirm retention by restoring an older retained pair.

### 2. Prove disaster recovery from an empty host

- [x] Inspect a signed test manifest offline, plan, stage and reverify the
  exact release and protected streams with the Rust client. Exercise escrow
  without the original admin ledger and recover after writer revocation.
- [x] Bind the selected test point to the original repository and deployment.
  Document selection after suspected journal or writer compromise.
- [ ] Qualify independent witness publication, key custody, point history
  and freshness. Issue short-lived recovery access separately from writers.
  Implement explicit release after fenced import and health checks.
- [x] Receive witnessed test streams into fresh isolated ZFS datasets and
  verify snapshot GUIDs, read-only state and replay refusal.
- [x] Rebuild the protected reference fixture after source VM deletion with
  fresh Incus volumes, a new UUID, no NICs and autostart disabled. Verify
  its original token and payload after reboot and stage a second test point.
- [x] Exercise explicit empty-data reconstruction for the reference service
  after source deletion. Verify the original credential and protected data.
- [x] Exercise scheduled backup with replacement credentials and same-window
  deduplication on the SSH fixture.
- [x] Combine native scheduled capture, restricted off-host SSH, source loss,
  witnessed recovery and a replacement writer for protected reference data.
- [x] Repeat the integrated run with excluded data and measure the outage.
- [x] Validate new volume and instance identities against a newly authorized
  binding on a reinstalled host. Keep networking and autostart disabled.
- [x] Rehearse explicit release in the fleet simulator with signed origin and
  replacement evidence. Reject uncertain ownership and duplicate identities.
  Exercise failure after stopping, NIC attachment, start and autostart changes.
- [x] Verify source VM and disk removal, rejected writer access, replacement
  backup and signed release to a real empty bridge on a networkless test VM.
- [x] Run the protected reference deployment through signed fleet recovery
  after deleting the original VM, disk and staged copy. Verify fresh
  enrollment, escrow retrieval, both volume hashes, a replacement capture
  and explicit release on an isolated bridge with `infra-test native recovery`.
- [ ] Run application and persistence checks offline for production workloads, fence the prior owner,
  revoke obsolete writer access, establish replacement credentials, verify a
  fresh backup and explicitly release the guest. Preserve newer writes for
  review on point-in-time recovery. Never automatically overwrite live volumes.
- [x] Resume a partial two-volume receive on an isolated replacement host.
  Reverify the existing snapshot, reconstruct from the complete set and
  confirm a new backup with both protected roles.
- [x] Recover from failure during the second Incus volume copy. Preserve the
  detached first attempt and retry from verified snapshots before publishing
  final volume names.
- [x] Resume between final volume renames after a forced VM power cut.
  Reject a conflicting record and verify both filesystem GUIDs after reboot.
- [x] Resume after lost image import and guest creation replies, power loss
  after persist attachment and interruption after data attachment. Verify
  the original attempt, stopped guest UUID, both roles and replay refusal.
- [ ] Stop and resume at every durable boundary. Test corrupted input, missing
  images, partial receive, lost host journals, stale grants, an unreachable prior
  owner and duplicate guest identity. Uncertain ownership blocks network release.

**Exit gate** — Destroy only a disposable source host. Recover a populated
reference deployment on a new installation using inventory, escrow, trusted
release material and off-host storage. No original host disk, Incus database,
admin ledger or Kafka. Verify data, guest identity, service health and a subsequent
backup. Repeat with protected and excluded data. Record actual loss window and
recovery time. This is the first end-to-end milestone.

### 3. Finish provisioning and trust distribution

- [x] Extend unchanged test installations explicitly for 30 days. Verify
  two receivers renew hourly leases beyond 24 hours without the admin key
  and reject cross-host bundles and renewals past the signed deadline.
- [ ] Bind release policy to revocable installation and deployment grants.
  Distribute and revoke standing authority through the paired host channel.
  Keep short-lived independently signed indexes with monotonic generations
  and a bootstrap trust pin.
- [x] Test a missed withdrawal across lease expiry and renewal. Refuse
  initial bundle replay after receiver checkpoint loss with retained keys.
- [x] Provision unique restricted test writers after escrow and disaster probe
  verification. Replace a test installation under its original logical host ID
  with a new recipient and fresh SSH writers. Verify historical recovery.
- [x] Reject new commands on an authenticated SSH connection and block
  replacement while an old Borg command holds the local deployment lock.
- [ ] Qualify withdrawal, hosted session revocation, host moves and recovery
  after loss of the administrative client. Separate distribution readers, Borg
  writers and maintenance credentials.
- [x] Publish signed test bundles locally with a private generation checkpoint
  and atomic reader file. Exercise interrupted delivery, stale grant replay,
  conflicting revisions, key mismatch, clock rollback and a publisher outage.
- [x] Exercise signed bundle updates over local OpenSSH SFTP with independent
  reader and uploader keys, host pinning, staged readback, missed generations,
  retry after rename and refusal of unexpected remote changes.
- [x] Include the compiled public runtime in the administrator signature.
  Rehearse publication and renewal for both host roles with disposable keys.
  Reject altered allocations, crossed hosts and loss of the runtime binding.
- [ ] Publish approved ciphertext, runtime inventory and signed indexes atomically
  through a protected GitHub Actions job. Pin SFTP host keys. Verify readback,
  reject replay, handle clock skew, and define outage behavior. A stale lease
  blocks new changes. Preserve running guests. Define a bounded policy for
  continuing existing backups through a publisher outage.
- [x] Request a writer at capture time from a signed test checkpoint and
  repeat a real Borg backup after simulated loss of volatile credentials.
- [x] Reboot a paired test VM, capture with a current lease, inspect logs,
  verify the archived pair and reject replay after grant withdrawal.
- [x] Kill a paired capture during SSH startup in the fleet fixture. Check
  anonymous credential cleanup and require staging inspection before retry.

**Exit gate** — With the administrative machine offline beyond the old approval
lifetime, two enrolled test hosts renew independently. An unauthorized publisher
cannot add a deployment. Revoked readers and writers lose access. A replayed
bundle cannot re-enable a moved guest. Exercise synthetic storage first.

### 4. Complete release CI and distribution

- [x] Select changed artifact checks before scheduling matrix jobs in the
  shared workflow. Require SemVer increases on changed production guest
  derivations and exercise the policy with synthetic catalog entries.
- [x] Exercise signed substitution of the provisioning closure into an empty
  store using disposable local trust. Reject an unrelated key, missing
  signature, truncated archive and a different lab build.
- [ ] Reuse identical store paths across runners through a trusted binary cache. Modified test
  configurations are distinct builds. Independent runners do not share a store by
  default. Measure cold and warm builds and an inventory-only change.
- [x] Record inspected closure and artifact paths, ISO hashes or Incus
  fingerprints, and the tested commit and tree in unsigned CI summaries.
- [ ] Test the exact release artifact in isolated VMs and containers. Keep
  privileged tests separate from untrusted PR code. Promote the tested outputs
  by digest rather than rebuilding them. Publish signed closure paths, artifact
  hashes, compatibility policy and immutable release history from protected CI.
- [x] Exercise manual, patch and minor admission on signed upgrade plans.
  Block major and cross-repository transitions. Support a durable local
  upgrade hold while allowing scheduled backups on healthy deployments.
- [x] Select the highest eligible version from a signed local service
  history. Track withdrawals and reject replay per deployment. Exercise
  the advisory command with simulated live state and disposable keys.
- [x] Exercise signed selection of a second inspected reference image
  on a native test host with an isolated bridge. Reject production
  namespaces, honor withdrawal and reject replay without changing the guest.
- [x] Require a current signed release stream alongside standing
  deployment authority. Recheck selection before fencing and reject withdrawn
  images before rebuild and network release in the simulated executor.
- [x] Cancel a pre-fencing transition under both locks after operator
  inspection. Preserve the generation floor and resume scheduled backups
  with the original guest online.
- [x] Require independent signed build evidence for the selected container
  and recheck it during upgrades. Exercise the host verifier with a real
  reference inspection receipt and a disposable builder key.
- [x] Recompute the reference artifact hashes and exercise the simulated
  upgrade verifier in the same job as inspection, using disposable keys.
- [ ] Establish protected CI signing and verify evidence from that builder. Require
  explicit migration approval for major and cross-repository transitions.
  Preserve holds across replacement and roll back to a selected recovery
  pair without an automatic re-upgrade.

**Exit gate** — Trace a deployed fingerprint to a tested artifact and commit.
Reject unsigned, stale and mismatched artifacts. A failed build cannot advance
the release index. Restore an older image after cache eviction.

### 5. Turn reconciliation into an autonomous guest lifecycle

- [ ] Connect verified desired state, runtime inventory, release selection and
  local observation to a journaled executor. Require ownership and authorization
  again immediately before mutation. Keep dry-run and a local pause control.
- [ ] Implement initial container deployment, exclusive volumes, quotas, Tailscale
  enrollment, service secrets, offline checks, first verified backup and network
  release. Keep instance creation distinct from restore. Existing state must
  never be mistaken for an empty deployment.
- [ ] Integrate upgrades, compatible rollback, safe growth, controlled moves,
  withdrawal and explicit retirement. Preserve volumes on removal. Shrink,
  destructive migration, ownership conflict and ambiguous recovery require review.
- [ ] Coordinate host updates, snapshots, backups and guest changes. Bound
  parallelism by memory, I/O and provider capacity. Add retries with backoff,
  operation IDs, alerting, backup age, release lag and recovery status.

**Exit gate** — Provision once, then deploy, upgrade, interrupt, recover, move
and retire a reference deployment on two hosts without routine admin access.
Repeated reconciliation makes no changes. No duplicate identity is online.

### 6. Qualify disposable hosts and self-upgrades

- [ ] Extend the test-only installer to signed production plans, physical machines
  and VMs. Keep one inspect/apply flow, explicit disk confirmation, fresh disk
  checks and a separate recovery path for surviving pools. Qualify single and
  dedicated layouts, EFI replicas, zram, disk swap, degraded boot and disk repair.
- [ ] Finish Secure Boot key enrollment, host Tailscale re-enrollment, network
  policies, gateway routing and Incus management boundaries. Verify physical
  device support without making machine-specific inventory a closure input.
- [ ] Implement signed closure staging and host self-upgrades for gateway and
  Incus. Check guest operations before reboot, retain the previous bootable
  generation, verify health after reboot and support fallback and rescue access.

**Exit gate** — Both roles install and self-upgrade in disposable VMs. A failed
boot returns to a known-good generation. Qualify representative physical
hardware separately before production use. No live machine is reformatted
during development.

### 7. Port services and migrate deliberately

- [ ] Implement shared service requirements for mounts, persistence, Tailscale-only
  ingress, readiness, migrations, storage permissions and secret injection.
  Build a dependency map before choosing migration order.
- [ ] Port the 12 reserved services. Track each independently from module through
  populated offline upgrade, recovery drill, legacy import, cutover and review.
  Candidates are home-assistant, immich, jellyfin, kafka, media-library,
  nextcloud, paperless, prowlarr, radarr, recyclarr, sonarr and t3code.
- [ ] Start with one low-dependency canary selected from verified dependencies.
  Keep the development environment and recovery access available until a
  replacement has been proven. Test large media, databases, external mounts,
  hardware access and pending background work where applicable.
- [ ] Inventory actual legacy installations with the operator. Preserve original
  versions, identities, images, archives and credentials. Test a legacy import
  into isolated storage. The proposed 1.0.0 versions begin a separate lineage.
- [ ] Obtain explicit cutover approval per wave. Take a final verified legacy
  point, fence old writers, migrate, verify, observe and then expand. Document
  the disposition of writes after cutover. Retire legacy systems only after
  recovery and retention requirements are satisfied.

**Exit gate** — Each migrated deployment has an independently recoverable pair,
a tested rollback or forward-recovery procedure, monitored backups and a named
owner. Complete another clean-host restore after migration.

## Parallel work and decisions

Start phases 1 and 2 as a connected recovery project. The distribution and CI
tracks can proceed independently once release and authority schemas are agreed.
Host qualification can use synthetic releases in parallel. Integrate these
tracks in phase 5 before any production canary. Delay irreversible changes until
the relevant gates pass.

Before rollout, record per-service recovery time and data loss objectives,
backup windows, staging budgets, retention, provider connection limits, signer
custody, outage behavior, hardware targets, migration order and rollback owners.
Hosted acceptance needs a separately authorized disposable target with explicit
storage and transfer limits. Production access and cutovers remain operator work.
