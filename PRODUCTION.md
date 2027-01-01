# Production container upgrade gates

Production activation remains disabled. `path:.#lifecycle` provides status,
hold controls and backup tooling. The retired standalone `apply`, `select`
and `enrollment` operations cannot activate an installation. The compatibility
fixture retains historical journal and signature tests.

## Production readiness decision

**Blocked.** Keep all live signing, host activation and migration disabled.
Passing the disposable rehearsals qualifies the test protocol only.
The following gates distinguish a repeatable check from the external
authority or evidence still needed for a production decision.

| Boundary | Current check | Required before rollout |
| --- | --- | --- |
| Git authority | Signed tags, exact committed enrollments, ancestry, withdrawals and replay checkpoints | Protect main and the publication namespace. Restrict reservation writes. Verify a stale host sees a new revocation through an authenticated GitHub observation. |
| Signer custody | Distinct disposable administrator and publisher keys in one job | Pin independently controlled production identities during installation. Rehearse key rotation and loss of a signer. Keep the first trusted checkpoint outside the bundle. |
| Build evidence | Separate runner compares the signed fixture to the revision and Nix output paths | Bind inspected bytes to the approved workflow and revision. Verify provenance and recovery retention independently of cache eviction. |
| Host admission | Installer accepts test plans. The default lifecycle binary omits autonomous commands. | Qualify production plans, boot trust, enrollment and rollback on approved hardware. No change to the test project selector grants production authority. |
| Escrow and access | Mock vault, synthetic network identity, per-deployment restricted Borg writers | Test independent vault recovery, enrollment and revocation with isolated live accounts before production credentials are introduced. |
| Service recovery | Independent VM restores with synthetic data | Confirm workload-specific recovery objectives, migration compatibility, offline health and operator approval for each cutover. |

Start with a read-only review of GitHub branch and tag protections, who
may change workflows, environment deployment policies and signer custody.
A branch allowlist by itself does not review changes to code on that branch.
Changing repository controls is a separate administrative action.

Repeat `infra-test local install publication lifecycle` and
`infra-test native selection` from the trusted checkout. The native scenario
checks the default executable as root on an isolated installation while a
valid test publication is paired. Keep the backup and hold interfaces
separate from the disabled autonomous executor.

## Activation prerequisites

Qualify the protected publication, trusted cache, provider revocation,
[backup runner](BACKUPS.md), offline health and recovery for each candidate
workload before production use. Keep root-owned state, trusted public pins
and journals on durable storage. Never use test signers or a test mirror
as production authority.

## Standing authority and local execution

The [native test contract](FLEET.md#reconciliation-and-execution) uses
signed installation and deployment enrollments. The runtime, signed
backup binding, verified catalog entry and independent builder evidence
must agree. The application publisher cannot change ownership.

## Release selection and execution

The native harness invokes `infra-host reconcile`. It verifies the
installed root against release history, chooses the highest eligible
compatible version under the enrolled policy and persists the generation
and operation binding before starting backup. Unknown or withdrawn roots
require review. An interrupted operation retains its original authorization
and cannot switch to a different candidate or admission protocol.

### Mandatory release checks

Verify live instance identity, storage, resources, network and repository
before mutation. Recheck signed fleet state before capture, fencing, rebuild
and release. Preserve the previous root and shutdown snapshots. A changed
generation blocks the in-flight operation.

### Build evidence

The native runner independently verifies the builder signature, target,
platform, revision, version, artifact paths, digests and Incus fingerprint
before accepting a candidate. The synthetic builder and networkless mirror
only exercise the test protocol.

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

1. The executor locks the deployment. During PreBackup the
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

Only PreBackup and PostBackup allow an automatic retry under current release authorization. The pinned enrollment and generation must remain valid.
A committed generation is idempotent while no newer target is eligible. All other interrupted phases require operator
inspection. Treat Released as potentially serving real traffic even if the
command returned an error. Never rewind volumes automatically. Preserve newer
writes and the old image, shutdown snapshots and matching offsite archives.
Snapshot retirement and manual incident resolution still require operator
procedures. Monitor free space before further rotations.

### Cancel a transition before fencing

The cancellation command is limited to the historical fault fixture.
Preserve unresolved real journals and recovery pairs for inspection.
Never rewrite an old grant into a fleet enrollment to resume a transaction.

## Verification boundary

The lifecycle flake check builds both binaries. Only the fixture build accepts
a redirected test root. Tests use real SSH signatures, inherited file locks and disposable encrypted
Borg storage. Incus and ZFS commands are simulated in the flake check. A separate restricted Incus
rehearsal exercised the two-volume offline rebuild and persistence checks.
End-to-end backup, restore, physical host failure and network release remain
qualification work before rollout.
