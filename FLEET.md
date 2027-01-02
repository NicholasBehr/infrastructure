# Signed fleet publication

This is a test-domain implementation. The public GitHub repository name in
the payload is an identity check. The verifier accepts a marked bare test repository
or a Git bundle. The native VM pairs once against a staged bundle.
For rotation it pulls subsequent publications from a loopback forge. No GitHub token, live signing identity,
Storage Box account or 1Password item is needed.

## Run the gates

From a trusted checkout on x86_64 Linux run

```sh
nix run --max-jobs 1 --cores 1 path:.#infra-test -- local publication
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native selection
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native rotation
```

Both native commands require the restricted Incus test enrollment.
The first uses disposable Ed25519 signers and artificial inspection data.
The native scenarios use the same fixture builder with inspected ISO and container
outputs. Its Git revisions are test labels. Neither establishes production
provenance.

## Administrative transaction

The administrative client has no local database for Git operations.
`infra fleet reserve REMOTE KEY SUBJECT...` creates one signed intent on
`refs/heads/provisioning` from the observed main commit. It pushes with
an explicit must-be-absent condition. Treat an error or lost reply as
ambiguous. `infra fleet pending REMOTE ADMIN.pub` verifies the remote
intent from a clean process. A reservation is never a capability to run
a service. Do not steal an existing reservation based on elapsed time.
Fence the old executor before explicit takeover. Provider locks still
protect shared external state.

`infra fleet enroll RUNTIME ID INSTALLATION GENERATION active|revoked KEY [REPOSITORY_ID WRITER]`
emits a signed public record for a host or a deployment. RUNTIME is one
compiled host runtime, excluding installer inputs. The test installation
ID is the SHA-256 digest of its SSH reader public key file. WRITER is the
digest of the normalized public writer key. Only guests have the two
backup bindings. The signed assignment covers the owner, service,
instance, pools, backup coverage and upgrade policy. CPU, memory and
volume sizes remain inventory decisions. Reservation and enrollment
signatures use distinct test domains.

`infra fleet stage REMOTE ADMIN.pub RESERVATION_OID BATCH` requires the
exact signed reservation tip and unchanged base. BATCH maps the reserved
subjects to signed enrollment records. It writes a new commit on the
temporary branch, changing only `enrollments/test.json`. The harness
emulates a forge squash merge and deletes the expected branch tip. The
client has no command to merge into main. The publisher requires exact
agreement with the enrollment map on the target main commit, even if a
pending record has a valid signature. The test pending command inspects
the initial reservation only. After submission, inspect the submitted
commit and its parent before acting on an interrupted operation.

## Publication and observation

`infra fleet publish REMOTE CONTENTS KEY ADMIN.pub PUBLISHER.pub` emits a
signed SSH annotated tag targeting the observed main commit. CONTENTS
contains public host runtimes, signed enrollments and catalogs of inspected
releases. No private key belongs in the document. The test publisher
accepts supplied qualification evidence. Restrict this command to
disposable signers. It cannot establish that an arbitrary caller built the
claimed software.

Tag names use `state/` followed by a 20-digit generation. The exact tag
object ID binds the predecessor. Each successor must preserve prior
release identities and withdrawals, preserve enrollment tombstones and
advance the generation for any changed enrollment. Unknown subjects have
no authority. A publisher cannot authorize an owner by changing inventory
alone. Tag creation is followed by independent readback.

The test host starts with a trusted installation ID, both public keys and
an independently supplied generation and tag object ID. Subsequent calls
need only the remote and private checkpoint directory. The host verifies
the chain from the pinned tag through any missed generations. A changed
object at the accepted generation fails. The host also compares each
tag's enrollment map with the records in its exact commit. The advertised
main tip must include the latest tagged commit in its history. If main has
advanced without changing enrollments, the previous publication remains
usable. If the map has changed, hosts block new decisions until the publisher
signs the merged state. A rejected observation leaves the checkpoint intact.
An accepted installation
withdrawal advances the floor before refusing the host. A lost checkpoint
requires explicit re-pairing. Even with the same tag, local Incus state is
observed again. For a running guest, the planner checks the locally
host-generated writer against the signed public fingerprint without opening a
Borg connection. A backup separately checks the remote repository ID
and encryption mode. Withdrawing a candidate removes it from selection.
A guest already running a withdrawn image requires review. Revoking a
deployment blocks selection and leaves the instance and data intact.

## Reconciliation and execution

After pairing, the isolated host accepts these controller commands.

| Command | Effect |
| --- | --- |
| `infra-host reconcile --dry-run` | Verify the mirror, advance the replay checkpoint and report observed state and decisions without changing guests or lifecycle journals. |
| `infra-host reconcile` | Run one host pass and emit a JSON report with an outcome for each deployment. |

The test VM enables `infra-reconcile.timer` by installing the native
controller at `/var/lib/infrastructure-lifecycle/controller`. The timer
starts 15 seconds after boot and runs again 30 seconds after each pass
finishes. Each pass acquires the controller lock and exits. No executable
is installed there by the ISO. Host boot trials remain explicitly staged.

A new publication may grow CPU and memory without a new enrollment.
The controller verifies the original guest and disk identities under the
deployment and instance locks, then applies the two Incus limits together.
Shrinks, storage drift and changes during a hold require review.

Use `infra-host hold demo`, `held demo` and `unhold demo` to control
upgrades under the deployment lock. A held healthy guest remains eligible
for scheduled backup of its installed release even when a patch is available.
A held missing or fenced guest and a pending transition remain paused.

Each pass reads the signed local mirror and observes Incus again even at the
same generation. A missing mirror stops the pass. The host accepts no plan
JSON or deployment selector. Workers share the backup runner's bounded queue
implementation. Two to four workers can progress independently of the
provider session budget. The native lab allows a single Borg writer slot. A failed guest
does not cancel its siblings. A current guest
takes a backup only when its policy window lacks a verified receipt.
Review, blocked and failed outcomes make the pass fail. Only the pre-backup
and post-backup phases can resume with a matching journal binding and fleet
generation. Other interruptions require inspection.

Before an upgrade the worker locks the deployment, checks that the observed
root, selected release and fleet generation still match and recomputes the
highest compatible release from the signed fleet. It verifies the active installation, writer fingerprint,
Borg repository, resource declarations, live scope and independent build
receipt. The journal and both backup receipts bind the chosen generation.
A changed generation or missing enrollment blocks further mutation. The host
rechecks before fencing, rebuild and network release. No additional grant,
release index or lease renewal is required.

### Initial placement and release

A missing instance alone never authorizes creation. The native test requires
an explicit signed first-install binding for this installation, an empty
project and no existing deployment volumes, placement claim or backup history.
The first pass verifies the writer, imports the signed image, claims placement
and creates an isolated root with its exclusive filesystems. Offline health
and enrollment must pass before the host records the instance UUID, filesystem
GUIDs and a one-use activation record. A partial placement needs inspection.

The next pass verifies the record against live storage and the same fleet
generation. It takes an isolated Borg backup, checks its receipt and health,
stops the guest and verifies the empty test bridge. The host consumes the
activation record before attaching the NIC. A pending incident blocks further
mutation. Recovery uses a separate dual-signed [release permit](BACKUPS.md#rehearse-release-after-recovery).

### Artifact delivery

Both initial deployment and upgrade use a local, untrusted inbox under
`/var/lib/host-provision/artifacts/<fingerprint>`. The host compares the
builder receipt with the signed catalog and streams the two image parts
through SHA-256 before import. It checks the combined Incus fingerprint
again in the local image list. The test driver supplies bytes and evidence.
The controller selects the release and performs the import.

The test VM keeps its checkpoint under `/var/lib/host-provision/fleet`.
Only the test reference deployment can be rotated. Legacy selection,
approval and replay cases remain available to the isolated fault suite.

## Autonomous download in the VM

The test harness starts an HTTP fixture bound to `127.0.0.1:8080` inside
the networkless VM. Only public test artifacts belong in its directory.
With `/var/lib/host-provision/fleet/pull` present, the native runner
fetches a fresh bundle at each authority check. Failure blocks the pass
even if a prior mirror remains. A checkpoint prevents going backwards.
Serving the same valid generation indefinitely remains possible.

The selected fingerprint determines the receipt, detached signature
and the [numbered image parts](DISTRIBUTION.md#addresses). The lab
forge and the reference controller share the Rust part reader, including
strict tag validation, bounded reads, digest checks and atomic placement.
Their endpoints and the builder pin are independent of those files. The runner limits the bundle to 16 MiB, the metadata
and each evidence file to 1 MiB and the root archive to 512 MiB. It
compares the signed release, signed inspection and image bytes before
import and rechecks authority before admission. Interrupted work reuses
the pinned journal. The fixture simulates publication availability and
does not establish production GitHub freshness or cache retention.

## Direct delivery rehearsal

The [private session](ADMIN.md#direct-provisioning) carries one signed
binding over the restricted Incus connection. The actual writer key stays
on the VM. The controller simulates the provider and vault. Git contains
public fingerprints and signed assignments. Scheduled captures verify the
assignment and writer before starting Borg. A release withdrawal can block
an upgrade while an active deployment remains eligible for backup.

## GitHub test publication

The branch-restricted `fleet-test` environment runs the isolated workflow
on selected pushes to `decentralized-backups`. One Nix build of
`lab-fleet-inputs` roots the publication contract, administrative tool,
inventory and inspected Incus and reference receipts on that runner.
The publisher never imports unsigned PR artifacts. Unchanged dependencies
can be reused in that store. A separate clean runner may rebuild them.
It uses fresh disposable signers and synthetic enrollments. The tag
targets a synthetic merge. Its release records carry the checked-out
GitHub commit. The publisher passes a Git bundle of at most 64 KiB
and the public pins, tag ID and digest through Actions job outputs.
The workflow retains no downloadable artifact. A separate runner verifies
the bundle directly with the Rust reader and compares
the inventory, release revisions and expected fixture versions to its
checkout. It independently evaluates the Nix contracts for both targets
and checks platform, kind, closure and artifact store paths. The verifier
does not rebuild the ISO or image to reproduce their content digests.

Native tests atomically replace the local mirror with the same Git bundle
format. The Rust reader limits input to 16 MiB and fetches into a private
object database. Both transports use the same tag, chain and checkpoint
checks. A bundle alone cannot establish freshness.

Trust here is scoped to one Actions run. Both disposable signers originate
in the same job. No cross-run continuity, GitHub artifact attestation,
protected main publication, release cache upload or host-facing tag is
implied. Keep repository write permissions disabled for this workflow.

## Native recovery

Rotation and recovery share the Rust verifier for installation identity,
enrollment, writer, service, resources and release membership. Recovery
permits a known, available older root even if a newer patch exists. A
withdrawn or unrecognized root stays isolated. A signed recovery permit
also binds evidence of the previous owner’s removal and the new backup.
The native test runner requires the same fleet generation at admission
and immediately before attaching the isolated network.

## Cutover gates

- Bind publication to reviewed inventory, merged enrollments and verified
  artifact receipts from the protected main workflow. Compare with the
  last successful publication and test concurrent and out-of-order runs.
- Protect main, the temporary reservation and immutable state tags. Rehearse
  squash merge, lost responses, explicit cleanup and emergency fencing.
- Use read-only GitHub authentication on hosts. GitHub is trusted to report
  the freshest publication. A previously unseen withdrawal can be concealed
  by a stale provider. Never infer freshness from a local mirror in service.
  Stop admitting new mutations when freshness cannot be established.
- Qualify direct delivery with a real isolated escrow provider. Preserve provider-side writer revocation.
- Revalidate each pinned operation before disruptive changes and network
  release. Rehearse recovery, offline backup policy and key rotation before
  enabling production execution.
