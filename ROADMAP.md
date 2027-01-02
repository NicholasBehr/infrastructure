# Infrastructure delivery plan

The first development stack contained 12 commits through `bce09b9`.
See the [acceptance ledger](ACCEPTANCE.md) for evidence and remaining gates. Existing installations retain their
original release and recovery authority until a separately approved cutover.

## After the cloud recovery rehearsal

The [third installation](ACCEPTANCE.md#successive-replacements-from-one-retained-point)
completed isolated recovery, signed adoption, reboot and continued backup
to the original repository. Preserve both recovery points, escrow and
independent journal evidence.

[Anonymous retrieval](ACCEPTANCE.md#anonymous-incus-installer-retrieval)
and [unattended cloud-init installation](INSTALL.md#unattended-disposable-vm)
passed on disposable cloud VMs. Next, qualify QR login and
[remote recovery](ADMIN.md#remote-reference-recovery) on the updated
test system. The [local harness](HARNESS.md) continues to
exercise both roles without publishing.

Before another live replacement, preserve the [ownership checkpoint](ADMIN.md#recover-an-imported-deployment-after-losing-the-mac)
and independent latest digest outside the administering machine. Confirm a
fresh client can recover without access to that machine. Recurring backup
after adoption is limited to the synthetic loopback provider. Qualifying
a hosted schedule requires a separate bounded exercise and revocation
check. Never reuse a one-shot hosted permit as standing authority.

Separate rollout gates include protected release freshness and revocation,
physical boot and recovery, and per-workload migration approval. The historical
workstreams below do not authorize activation.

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
| 2. Provider qualification | Prove protected GitHub publication, cache substitution, direct credential delivery, escrow and revocation against isolated provider resources. |
| 3. Guest lifecycle | Exercise the same controller through real root mutation, interruption, recovery and compatible rollback. Retire the standalone offline executor once covered. |
| 4. Disposable hosts | Rebuild an empty host, restore guests, rotate host identities and prove self-upgrade fallback on VM and physical layouts. |
| 5. Migration | Qualify each real workload and recovery pair, then cut over individually with operator approval. |
| 6. Consolidation | Retire the duplicate executor and publisher, separate bindings from Git allocations, bound builds and transfers, schedule reconciliation, qualify independent guests, recurring host updates, encrypted staging and shared application recovery. |

The numbered workstreams below retain the detailed evidence and open
requirements. They can span several milestones. A passing contract suite
does not close the corresponding provider or rollout gates.

## Milestone 4 qualification

The [acceptance ledger](ACCEPTANCE.md) records the test boundary and results.
Use the [native harness](BACKUPS.md#repeatable-native-harness) for each gate.

| Stage | Gate | Scenario |
| --- | --- | --- |
| 4.1 | One host controller, continuous observation, locks and holds | rotation |
| 4.2 | Empty host, signed first enrollment, offline health and first backup before release | rotation |
| 4.3 | Independently verified artifact import and signed guest upgrade | rotation |
| 4.4 | Scheduled backup and receipt-based duplicate suppression | rotation |
| 4.5 | Fresh host, replaced writer, witnessed restore and authorized release | recovery |
| 4.6 | Interrupted admission, pinned resume, authority loss and rejection of damaged artifacts | rotation, recovery, selection |
| 4.7 | Shared harness and one-shot host patch, fallback and promotion for both roles | host-gateway, host-incus |

The isolated VM gate uses synthetic credentials and a local mirror. Physical
firmware, live provider freshness, production activation, guest draining on
occupied hosts and recovery from a pre-userspace boot hang remain rollout
requirements. At this stage only the test reference workload was eligible for mutation.

## Milestone 5 qualification

1. Use one deployment lock and keep scheduled backups active during upgrade holds.
2. Verify the signed Git bundle in CI and on the VM. Publish only the inspected
   reference image to the test cache and substitute on a separate runner.
3. Prove writer replacement and recovery on the authorized test Storage Box.
   Keep the vault and tailnet synthetic.
4. Exercise autonomous reconciliation on a disposable VM. Production polling,
   durable publication authority and host-facing freshness remain separate gates.
5. Refuse unknown guests and rehearse draining a verified reference guest
   through fallback and promotion with `native occupied`. General fleet
   draining, physical hardware and firmware remain open.
6. Run `nix run path:.#infra-test -- native canary` for the isolated Prowlarr
   upgrade and paired recovery on a replacement VM. Require separate approval for
   each workload before migration. This fixture never enters the release catalog.

## Milestone 6 consolidation

| Gate | Evidence required |
| --- | --- |
| 6.1 | One Rust executor for native rotation. Remove the old SFTP publisher, standalone executor and their build edges. Preserve escrow and revocation regressions. |
| 6.2 | Change an allocation through the verified Git snapshot while the administrative binding, writer, instance and storage stay intact. Refuse unsafe drift. |
| 6.3 | Build the trusted publication inputs together, keep PR jobs read-only and do not expand the public cache allowlist. |
| 6.4 | Run a one-shot controller from systemd. Withhold publication, resume a pinned transition and reconcile after cold boot. |
| 6.5 | Separate worker concurrency from writer slots. Exercise independent outcomes with two signed deployments and one slot. |
| 6.6 | Reject interrupted preparation, test fallback and confirm three successive patches on one gateway. Use the current recovery pair on an occupied Incus host. |
| 6.7 | Let the VM prepare encrypted staging. Prove a cold boot cannot unlock the prior dataset and can back up again. |
| 6.8 | Use the same backup, reconstruction and upgrade code for populated Prowlarr and the reference fixture. |

## Native concurrency

Extend the simulated 6.5 check with `native multi`. Require independent
upgrades, observed contention on one writer slot and fallback and promotion
with both reference deployments on the same disposable host.

The [two-guest recovery trial](ACCEPTANCE.md#two-guest-disaster-recovery)
uses `native multi-recovery` to restore both deployments after deleting the
source host. The [cross-host trial](ACCEPTANCE.md#cross-host-backups)
uses `native cross-host` to verify concurrent backup, independent failure
and offline recovery with a local two-slot provider. Hosted provider limits,
physical hardware, production signing and live enrollment remain open.

## Production readiness

Use the [trust and activation gates](PRODUCTION.md#production-readiness-decision)
before introducing live authority. The signed fleet protocol and the
disposable host checks remain in the test domain.

## Signed fleet transition

The new [publication contract](FLEET.md) replaces the proposed hosted
SFTP control plane. Keep the Storage Box for backup and recovery. The
older workstreams below describe the paired test system and historical
evidence. Live SFTP publication, recurring approval renewals and Kafka
delivery are outside the new rollout path. Keep compatibility coverage for historical escrow and recovery formats. The Git transport is restricted to disposable remotes while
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
- [ ] Qualify protected inventory distribution and direct writer installation.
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

- [x] Retire host SFTP polling, approval renewal and the separate signed
  deployment grant and release index from the native workflow. Keep
  historical failure cases in explicit fixtures.
- [x] Use direct delivery with a per-deployment key created on the receiving
  host. Require independent escrow and a signed acknowledgement. Restrict
  the writer to the assigned append-only repository.
- [x] Check the active signed fleet against the current installation, writer,
  local registry and release before native rotation or recovery release.
- [ ] Qualify hosted session revocation, owner moves, external escrow and
  recovery after loss of the administrative client.
- [ ] Prove the protected GitHub freshness contract. Define a bounded backup
  policy during a provider outage. Preserve running workloads on uncertainty.

**Exit gate** — Two enrolled hosts work independently with the administrative
machine offline. A publisher cannot create a deployment. Revoked writers
lose access and replay cannot re-enable a moved guest.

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

- [x] Connect verified desired state, runtime inventory, release selection and
  local observation to the journaled reference executor. Recheck authority
  under lock. Exercise dry-run and a local pause control.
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
- [x] Exercise signed closure selection, one-shot boot, health confirmation
  and automatic userspace fallback on empty gateway and Incus VMs.
- [ ] Qualify remote closure delivery, occupied-host draining, physical
  firmware, early boot failure and independent rescue access.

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

## Deferred Incus management and observation

Reuse the lab's native Incus CLI and operator UI over Tailscale Serve.
Forward raw TCP 443 to loopback 8443 so Incus terminates TLS and authenticates
each client certificate. Verify certificate renewal and revocation. Keep
SSH operator-only and leave the API disabled until qualification.

Project restriction alone still permits writes. Before granting T3 access,
verify the pinned Incus version can enforce read-only access to the disposable
test project. Exercise allowed status reads and denied mutations, exec,
console, file access and sensitive configuration reads on a disposable VM.
Keep operator and agent identities separate. Defer a custom status service
unless a concrete monitoring need remains.

## Installed host access

Target locked interactive root login for both installation modes after
qualifying rescue, recovery diagnostics and signed maintenance operations.
Keep the privileged service identities needed by systemd, Incus and ZFS.
Test the effective Tailscale SSH policy independently from the password
lock. Inventory hypervisor agent access separately. The manual installer
still sets a local root password for existing test procedures.
