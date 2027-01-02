# Authority and distribution

The [fleet protocol](FLEET.md) uses signed Git publication and independent
public enrollments. The native harness supplies an isolated mirror. GitHub
freshness and production distribution remain rollout gates.

The desired state lives in Git. The trust boundary is the right to
change a specific deployment, independent of the right to publish a build.

| Actor | Owns | Cannot do alone |
| --- | --- | --- |
| GitHub Actions | Compile the reviewed inventory, test artifacts, publish immutable outputs and release history | Assign ownership, issue a Borg writer or restore guest data |
| Administrative client | Pair installations, grant deployments, escrow recovery material, revoke and reassign | Turn an unsigned artifact into an eligible release |
| Host controller | Verify, reconcile, serialize local changes, back up and recover | Create new deployment authority or sign releases |

## What crosses the boundary

1. Git carries public inventory, signed deployment assignments, the release
   catalog and withdrawals. The host pins its installation, administrator,
   publisher, first generation and Git object. It persists a replay checkpoint.
2. A private administrative session carries the signed Borg binding and
   passphrase after escrow verification. The deployment writer is generated
   on the receiving host. Its private key never crosses the channel.
3. The signed backup registry pins SSH host keys and either binds observed
   Incus UUIDs and ZFS GUIDs or explicitly permits the named installation to
   record them once on first placement. The signed Git inventory supplies
   policy and allocations. The registry binds provider and installation facts.
   The controller checks repository, writer and observed storage identities. An independently signed build
   receipt must match the selected image before mutation.
4. Recovery requires proof of the previous owner's removal, a new writer and
   a verified replacement backup. A separate administrator and fence witness
   authorize network release.

The installed image has no SFTP reader or approval renewal timer. The native
runner blocks new work if it cannot verify the publication. A local mirror
cannot establish provider freshness. Test credentials and administrative
keys stay outside Git, the ISO and the guest root.

## Concurrency

The upgrade path has one process and one transaction per
capture. Rust ownership moves the locked transaction through capture and
verification. Only verified evidence can reach root mutation. OS locks
coordinate competing processes in deployment, instance, writer-slot order.
Writers release their slot before root mutation. Image inspection overlaps
capture. A verified off-host recovery pair still precedes root replacement.
A process crash releases locks, so the durable incident and lifecycle journals
remain mandatory. See [upgrade recovery](PRODUCTION.md#interruption).

### Cross-host simplification review

One signed fleet shares one provider budget. Git assigns fixed slots to
each Incus host. The compiler and signed publication verifier reject
overcommit. Each host enforces its share with its existing file locks.
A failed host cannot retain another host's slots. A quiet host also cannot
lend them. This tradeoff keeps scheduling local and removes the need for a
distributed lease service, heartbeats or a coordinator in the backup path.

A valid snapshot bounds one generation. Hosts can be on different
generations. [Drain or fence the old allocation](BACKUPS.md#provider-capacity)
before reassigning it. Provider enforcement is the last line of defense.
Keep a separate headroom allowance for recovery and maintenance.

The single-host and split-host tests use one two-guest declaration and
the same compiler. CI and the VM trial publish the same two-host fixture.
The SSH test relay measures overlap and injects refusal. It supplies no
runtime scheduling policy. Keep the simulated fault suite for interruption
coverage and the VM trial for real filesystem, process and transport behavior.

## Qualification boundaries

The host code is shared between the fault suite and the installed test
runner. The native build fixes the project at compile time and permits
an explicit subset of commands. It refuses online root mutation. The standalone
offline executor has been retired. The shared transaction keeps the pre-upgrade
pair and shutdown snapshots. Automatic root rollback remains disabled. The test harness
uses the same inventory and packages across scenarios. Fixture code
provides external systems and fault injection only.
