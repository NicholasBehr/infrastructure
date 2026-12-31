# Signed fleet publication

This is a test-domain implementation. The public GitHub repository name in
the payload is an identity check. The transport accepts only an absolute
or relative local bare test repository with an
`infrastructure-test-remote` marker. The native VM reads a networkless
mirror supplied by the harness. No GitHub token, live signing identity,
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
object at the accepted generation fails. An accepted installation
withdrawal advances the floor before refusing the host. A lost checkpoint
requires explicit re-pairing. Even with the same tag, local Incus state is
observed again. For a running guest, the planner checks the locally
paired writer against the signed public fingerprint without opening a
Borg connection. A backup separately checks the remote repository ID
and encryption mode. Withdrawing a candidate removes it from selection.
A guest already running a withdrawn image requires review. Revoking a
deployment blocks selection and leaves the instance and data intact.

## Reconciliation and execution

The printed plan remains advisory. The fixture and native test binaries
accept `infra-host reconcile demo`. The operation runs synchronously once.
Under the deployment lock it recomputes the choice from a verified Git
checkpoint, compares both complete releases, policy, assigned storage,
writer and resources with the independently approved transaction, then
binds the accepted fleet generation into its journal and backup receipts.
An unresolved operation cannot switch admission modes on retry. The
transaction checks the publication again after capture, before fencing,
before rebuilding and before network release. A changed generation stops
the operation even for unrelated changes. Inspect the journal before
recovery. No timer or production command is enabled.

The native runner accepts only the test VM and its reference deployment.
It requires the existing signed grant, build receipt, release index and
paired backup scope as independent checks. Its Git mirror is local to the
VM and cannot prove provider freshness. An isolated bridge and the
reference application's private data probe guard network release.

## Direct delivery rehearsal

The optional administrative client has a separate local test transport.
Use a fresh provider initialized with `--test-vault` and a private host
directory. The test harness supplies a simulated op executable. Do not
point the rehearsal at a real vault or use a production identity.

1. `infra direct-init DIR HOST ID ADMIN.pub` creates a per-deployment key
   in the receiving directory and prints a digest of the public pairing.
   Pin this value through the trusted test harness.
2. `infra direct ROOT PLANS KEY HOST ID DIR PIN` initializes local Borg
   with the public writer, escrows the recovery record and verifies the
   exported key against a copy of the repository. An ambiguous vault
   response can be retried against the same provider. A missing or changed
   item blocks delivery.
3. A private subprocess pipe carries the signed credential to the receiver.
   It verifies the administrator, persists one immutable binding and signs
   the receipt using its own writer. Only then can the provider enable
   that public key. A revoked key stays revoked.

The key remains on the receiving side. The simulator shares a filesystem
and OS principal across both roles. This models a private channel without
proving remote isolation. The provider still holds an encrypted recovery
copy and operation markers. The native backup runner still uses the older
paired credential while the direct transport is being qualified.

## GitHub test publication

The branch-restricted `fleet-test` environment runs the isolated workflow
on selected pushes to `decentralized-backups`. The job validates the
publication contract and inspects the Incus ISO and reference image.
It uses fresh disposable signers and synthetic enrollments. The tag
targets a synthetic merge. Its release records carry the checked-out
GitHub commit. The publisher passes a Git bundle of at most 64 KiB
and the public pins, tag ID and digest through Actions job outputs.
The workflow retains no downloadable artifact. A separate runner verifies
the bundle with the Rust reader and compares
the inventory and release revisions to its checkout.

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
- Replace test grant delivery with direct host provisioning and verified
  external escrow. Preserve provider-side writer revocation.
- Revalidate each pinned operation before disruptive changes and network
  release. Rehearse recovery, offline backup policy and key rotation before
  retiring legacy approvals, timers or signatures.
