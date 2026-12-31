# Authority and distribution

The [fleet protocol](FLEET.md) is the replacement under test. It uses a
signed tag and independent public enrollments. GitHub will be trusted for
freshness. The existing installed test flow described below retains its
short leases until the new protocol can safely drive mutations.

The desired state lives in Git. The trust boundary is the right to
change a specific deployment, independent of the right to publish a build.

| Actor | Owns | Cannot do alone |
| --- | --- | --- |
| GitHub Actions | Compile the reviewed inventory, test artifacts, publish immutable outputs and release history | Assign ownership, issue a Borg writer or restore guest data |
| Administrative client | Pair installations, grant deployments, escrow recovery material, revoke and reassign | Turn an unsigned artifact into an eligible release |
| Host controller | Verify, reconcile, serialize local changes, back up and recover | Create new deployment authority or sign releases |

## What crosses the boundary

1. **Desired state.** Compile the same Git declaration into installer,
   host runtime and provisioning views. Published views are transport
   copies. A host never evaluates remote Nix code as root. The lab
   validates its runtime against the signed assignment and the inventory
   used by the backup runner.
2. **Authority.** An administrator grants a deployment to an installation.
   Encrypted records carry per-deployment secrets. The independently renewed
   delivery index binds a generation, digest and short lease to the approved
   bytes. The host rejects a conflicting generation or expired lease.
   The backup registry binds measured local identities and the SSH endpoint.
   The disabled upgrade package uses a standing signed scope with a monotonic
   revision, expiry and explicit withdrawal. It contains no target release.
   Keep the domains distinct so possession of a backup signature cannot
   authorize an upgrade.
3. **Release history.** The release publisher orders versions and withdrawals.
   A build attestation binds the selected fingerprint to the inspection.
   Publishing an artifact never assigns it to a machine. The host selects
   the highest eligible version within the grant, checks the installed
   release, and persists the exact operation before mutation.

These are three logical inputs. A new service version requires no new
administrative signature while the existing authority remains valid.
Changes to the approved placement, resources or protected set require
an updated grant. An absent, stale or conflicting input blocks new work.
An unavailable publisher does not stop a running guest. Keep a local hold
for an exceptional rollback. Withdrawal does not automatically rewind data.

## Data paths

| Data | Bootstrap implementation | Provider integration still required |
| --- | --- | --- |
| Closures, ISOs and images | Nix outputs, inspection receipts, isolated signed cache exercise | Protected cache writes, authenticated substitution and retention |
| Non-secret inventory and release history | Git, compiled views and local signed fixtures | Protected publication of the selected Git revision |
| Encrypted grants and lease | Local publisher and restricted synthetic SFTP | Retire this path after direct provisioning qualifies |
| Guest recovery points | Independent append-only SSH Borg repositories and verified image/data pairs | Provider limits, recovery access, retention and compaction |
| Disaster material | Independent age escrow and simulated vault readback | Authorized test vault and custody qualification |

GitHub Actions uses read-only repository permissions for validation and
[isolated test publication](FLEET.md#github-test-publication). It cannot
publish a trusted release. The paired test receiver understands synthetic
credentials only. The standalone upgrade permit is exercised with disposable
signers. Delivering it with the paired grant, supplying production keys and
activating the timer are separate rollout gates. No hosted provider or
production secret is required for the contract suite.

## Fewer moving parts

There is no central deployment daemon, required Kafka event, workstation
poller, per-upgrade signing round trip, separate release channel or mutable
latest tag. The publisher is a job. Its short lease and the local replay
checkpoint still matter when a grant is withdrawn. No application ingress
depends on the administrative client.

The provisioning library validates the same bytes for the administrative
client and receiver. A paired backup reads its credential directly through
that library. The upgrade path has one process and one transaction per
capture. Rust ownership moves the locked transaction through capture and
verification. Only verified evidence can reach root mutation. OS locks
coordinate competing processes in deployment, instance, writer-slot order.
Writers release their slot before root mutation. Image inspection overlaps
capture. A verified off-host recovery pair still precedes root replacement.
A process crash releases locks, so the durable incident and lifecycle journals
remain mandatory. See [upgrade recovery](PRODUCTION.md#interruption).

## Qualification boundaries

The host code is shared between the fault suite and the installed test
runner. The native build fixes the project at compile time and permits
an explicit subset of commands. It refuses online root mutation. The
older offline reference trial remains an opt-in regression fixture for
overlap and compatible rollback until those behaviors are qualified on
the host executor. It is never a production fallback. The test harness
uses the same inventory and packages across scenarios. Fixture code
provides external systems and fault injection only.
