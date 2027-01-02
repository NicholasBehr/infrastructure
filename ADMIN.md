# Administrative provisioning and escrow

Use `path:.#admin` for the test-domain `infra` client. The [signed fleet
protocol](FLEET.md) covers reservation, enrollment and publication.
`infra-test native recovery` demonstrates the private session with a mock vault.
No real vault or hosted repository is required.

## 1Password inventory

The paired test environment with one Storage Box uses the following items.

| Item title | Type | Purpose |
| --- | --- | --- |
| `infrastructure-admin-signer-v1` | SSH Key | Sign provisioning requests and approvals. |
| `infrastructure-storage-box-v1` | SSH Key | Storage administration, hostname, username and port. |
| `infrastructure-borg-<deployment>-v1` | Secure Note | Independent recovery material for one deployment. |

Choose a dedicated test vault by immutable ID. The vault isolates environments.
Use a single administrator at a time. The optional escrow probe is disposable.
Keep trusted manifest digests and independent witness keys separate from the
writer. Host writer private keys stay on the installation that generated them.

**Test cutover.** Use a fresh provider directory and empty test vault. The
direct client no longer accepts the old ledger, slash-separated item titles
or concealed JSON records. Keep the previous client and its matching records
for any old recovery points. The one-way import below leaves all original records intact.
The offline compatibility fixtures still exercise the old protocol.

### Recover an existing test deployment from local escrow

When the original vault item is unavailable, use the new test state with
its pinned vault, the original age identity and the old deployment directory
containing `recovery.age` and `repository`. Supply the deployment and the
64-character Borg repository ID from an independent provisioning receipt.

```sh
infra import-escrow STATE IDENTITY OLD_DEPLOYMENT_DIR DEPLOYMENT REPOSITORY_ID
```

The client verifies the probe in a private copy using the exported key before
creating the native Secure Note. It reads the item back and repeats recovery
using only the saved fields and the repository. Host and writer authority
stay with the original installation. No repository is uploaded or activated.
Keep the original state and the new state's `import-DEPLOYMENT` receipt.
After a lost response, repeat the same command to verify the saved item.
If it is missing or conflicts with the receipt, stop and inspect the vault.
The command never overwrites an item or retries an uncertain create.

## Recover an imported deployment after losing the Mac

An encrypted cold copy and the deployment's Secure Note suffice for
`recover-point`. A writer replacement also needs the most recent ownership
history. Keep one administrative client active, and keep the old client
fenced if it becomes available again.

After **each acknowledged imported handoff**, export a new checkpoint before
allowing provider access. Keep the file and signed recovery witness in a
durable private location outside the workstation. Record the printed SHA-256
in a separate trusted location with the deployment's latest ownership record.
Do not put vault identifiers or provider records in the public repository.

```sh
infra export-handoff state receipt.json handoff.checkpoint
```

The agent signs the current public peer, delivery receipt, retired writer
history, vault identity and escrow digest. The file contains no Borg export,
passphrase, probe or private key. A checkpoint covers the signed point used
for handoff or a signed point captured by that destination. Preserve the
independently verified manifest digest for every recovery point as well.

On a clean Mac with the original 1Password agent available, use the existing
signer only. Check its fingerprint against the independent pairing evidence.
Use a fresh state directory, the trusted latest checkpoint digest, a signed
recovery witness and a quiescent encrypted repository copy.

```sh
umask 077
infra init state @1password --existing-test-vault "$VAULT_ID" > admin.pub
ssh-keygen -lf admin.pub
infra recover-handoff state handoff.checkpoint "$LATEST_SHA256" point.json cold-copy recovered
```

The first command refuses a missing signer. The second verifies both
signatures, the pinned checkpoint, vault item and repository. It checks the
exported Borg key, probe, image, manifest and volume streams before saving
the reservation atomically. The `recovered` directory contains plaintext.
Use the [staged restore](#restore-a-staged-reference-without-transferring-borg-credentials)
procedure. Retain the trusted administrator-only provider baseline for
subsequent grant management.

Recovery restores no provider grants or delivery acknowledgements. The
printed `capture_writer`, `previous_host` and `previous_public_key` identify
the arguments for the [explicit replacement](#hand-off-an-imported-deployment-on-an-external-provider).
Verify revocation and drain sessions first. The previous peer cannot receive
credentials again through this restored reservation. A retry cannot overwrite
a populated reservation or staging destination. Inspect interrupted work
before resuming.

A signature does not establish freshness. If a more recent reservation might
exist, a delivery was interrupted or the current independent pin is missing,
stop at read-only archive recovery. A new client cannot discover an omitted
later handoff on its own. This test path covers imported deployments only.

## Keep the administrative signer in 1Password

Set up the [1Password SSH agent](https://developer.1password.com/docs/ssh/agent/config/)
and set `SSH_AUTH_SOCK` to its socket. Include the dedicated test vault in
the agent configuration. Use a private working directory outside the repo.

For **new state only**, with a fresh state path,
run the following.

```sh
infra init state @1password --test-vault "$VAULT_ID" > admin.pub
ssh-keygen -lf admin.pub
```

Initialization looks up `infrastructure-admin-signer-v1`. On a miss it
requests a native Ed25519 SSH Key item. It checks agent possession with a
fresh challenge before writing state and emits only the public key. If the
agent needs configuration, retry using the same item. Keep the storage key
separate. Compare the fingerprint through the trusted console before pairing.

When reusing an already pinned administrative signer, import that exact key
into the selected vault under the signer title before initialization. Check
its public fingerprint independently. Creating a new key requires new trust.

Pass `@1password` in place of the signer path for `provision-ssh`, `direct`,
`direct-session` or `revoke-writer`. The client selects the public key pinned
in state and verifies each agent signature. These commands never generate a
replacement. For manual `ssh-keygen -Y sign` steps, use the public file with
`-f admin.pub` and the same agent. Keep private keys outside the checkout.
The local provider directory still holds the synthetic repository, public
key pins, operation digests and writer authorization history. Preserve it.

## Verify a test Storage Box from the Mac

Run `infra storage-access STATE` in the private working directory with the
same state directory used for `provision-ssh`. The state must already specify
a dedicated test vault. Use one administrator at a time. Keep key files and
state outside the checkout. The 1Password CLI handles account authentication.

Enable the [1Password SSH agent](https://developer.1password.com/docs/ssh/agent/config/)
and make the dedicated vault or specific item available to it. Set
`SSH_AUTH_SOCK` to that agent's socket. The client ignores SSH configuration
files so an IdentityAgent directive by itself is insufficient.

Run this before creating a Storage Box.

```sh
infra storage-access state
```

1. If the item is absent, the client asks [1Password CLI](https://developer.1password.com/docs/cli/ssh-keys/)
   to generate an Ed25519 SSH Key named `infrastructure-storage-box-v1`.
   Its hostname and username are `pending`. The port is 23.
2. Copy the displayed public key and select it during Storage Box creation.
   Enable SSH access. You can stop at this point and rerun the same command
   later. Until verification succeeds, the command returns a nonzero status.
3. Enter the assigned hostname. The client derives the username, uses the
   public identity with the agent and pins the provider's
   [Ed25519 host key](https://docs.hetzner.com/storage/storage-box/general/).
   It lists the access file over SFTP. This establishes read access only.
4. After SFTP succeeds, open the existing item in the 1Password app.
   The CLI cannot edit SSH Key items. Update the two existing fields
   `hostname` and `username` using the displayed values. Leave `port` and
   the SSH key unchanged. Save, then press Enter in the terminal.
   The client rechecks the item ID, public key and endpoint. If interrupted
   after saving, rerun the same command. A failed connection leaves the
   original key pending.

Later runs recheck access first. Successful checks skip enrollment prompts.
1Password can still require operator authentication or approval. If interrupted,
rerun the same command. A failed probe shows the same public key for review
and allows a retry. Check the provider and agent configuration before adding
a key again. An ambiguous or unreadable item stops enrollment. The client
never rotates the key automatically.

This command makes no provider changes. It does not move the local repository
or grant a host access. Keep the administrative credential out of deployment
recovery items and off hosts. Each deployment uses its own restricted writer.

## Qualify escrow on an Apple Silicon Mac

Use a clean checkout with no credentials in the source tree. Authenticate
the local 1Password CLI and create an empty disposable vault named
`Infrastructure Test` in the intended account. Run once, with one administrator.

```sh
nix run 'path:.#admin' -- qualify-escrow --create-test-item
```

The client resolves the vault name to an ID, requires an empty item list,
and leaves one synthetic Secure Note named
`infrastructure-borg-escrow-probe-v1`. It repeats escrow with the
same operation, discards the temporary administrator directory, reads
the record again and restores a probe from a local Borg copy after
removing its embedded key. No hosted backup or real deployment is involved.

A successful run prints `PASS: escrow, retry and independent Borg recovery`.
If a run fails after creation, inspect the test item before retrying.
A new run refuses a populated vault. Remove the synthetic item manually
when finished. Keep vault JSON and recovery fields private.

## Provision over Tailscale SSH

This test path needs an Incus host built with `infra-provision.socket`.
An older installation must first boot the new closure. Neither the gateway
nor the Mac listens for requests. The host opens a local Unix socket only.
The account `admin` remains outside sudo and the Incus groups.

### Pair once per installation

Use a fresh test signing key and the same signer used by `infra init`.
Keep the provider ledger outside the checkout.
The commands below assume the client, SSH and 1Password tools are on PATH, a
private working directory and a verified SSH host key in known_hosts.
Use the exact hostname from the provisioning plan. The client ignores
SSH configuration aliases and requires strict host-key checking.

On the Mac use the public file from initialization. Set HOST to the test hostname.

```sh
ssh-keygen -lf admin.pub
ssh -T -F /dev/null -oStrictHostKeyChecking=yes "admin@$HOST" 'umask 077; cat > signer.pub' < admin.pub
```

At the trusted root console, read the staged **public** key as the
unprivileged account. Compare the displayed SHA256 fingerprint to the Mac
before typing `PAIR`. The host refuses replacement of a different pin.

```sh
runuser -u admin -- cat /home/admin/signer.pub | provision trust
```

Record the printed installation pin on the Mac. It is the SHA-256 digest of
the installation's exact `reader.pub` file. This is separate from the SSH
transport host key. Reinstalling requires a fresh pairing.

### Provision a deployment

Set HOST_ID and DEPLOYMENT to inventory IDs, INSTALLATION_PIN to the
console digest, and use the compiled inventory with the deployment assigned
to that host. The administrator's signature authorizes writer provisioning.
The independent fleet publication still controls placement and activation.

```sh
infra provision-ssh state plans.json @1password "$HOST_ID" "$DEPLOYMENT" "$INSTALLATION_PIN"
infra list state plans.json
```

The client signs a fresh challenge for the host, installation and deployment.
The installation signs its response containing the public writer. Only then
does the client initialize the local synthetic Borg repository, verify escrow
and recover the probe. It sends the signed delivery over a second SSH pipe
and verifies the writer receipt before enabling the local provider policy.
Retry with the same ledger and command after an interrupted exchange.
Conflicting bindings are refused. No hosted writer is enabled by this test.

The SSH session and `admin` account are trusted during delivery because
the signed payload includes the repository passphrase. The writer private
key stays on the host. No command takes a caller-selected host path, shell
command or service name for privileged execution. The socket supports only
signed preparation and delivery. It cannot grant trust, activate a guest,
replace or revoke a writer, run a backup, or restore data.

The opt-in `python3 -B tests/provision-socket.py` rehearsal runs on two successive
networkless lab-test VMs. It substitutes loopback OpenSSH and a mock vault
for Tailscale and 1Password. It exercises the actual client, console pairing,
systemd socket, Borg recovery and signed acknowledgement. After the patch it
backs up over a local SSH transport, removes the source VM and reconstructs
the guest on a fresh host using the escrow export and a witnessed manifest.

## Direct provisioning

`infra list ROOT PLANS` reports each deployment's writer as unprovisioned,
incomplete, authorized or revoked. This reflects the provider policy.
Confirm placement and current enrollment against the signed fleet separately.

`direct-init DIR HOST ID ADMIN.pub` runs on the receiving machine. The
administrator receives only the public peer record and checks the pairing
digest through a trusted channel. The local `direct` rehearsal uses a
subprocess. The native harness uses `direct-session ROOT PLANS SIGNER HOST
ID PUBLIC_DIR PIN` over private pipes. Its first output line contains
a secret. Never send it to a terminal, log or command argument.

Pass the message on stdin to `direct-accept DIR/ID` on the verified host.
Return its signed acknowledgement to the sender on stdin and close the
pipe. The sender verifies the exact binding and writer before enabling
access. Only the final public receipt belongs in enrollment tooling.
The host retains its private key and immutable binding under a private
deployment directory. Preserve the separate disaster record.

## Review runtime changes

Review changes in Git and refresh enrollment for the updated runtime.
The signed registry must match the installation's observed resources.

## Extend a reviewed installation

There is no periodic extension. Publish a new signed enrollment on change.
A missing or revoked assignment blocks new work.

## Restricted storage provider

The disposable provider owns exactly one file, `state/authorized_keys`.
Use a fresh test ledger for this contract. Older test ledgers lack the policy
and writer fingerprints, so the client refuses them. Keep the ledger at its
original absolute path. Use only letters, digits, slash, dot, dash, plus and
underscore in the path because OpenSSH passes the forced command to a shell.
The provider never edits a user's login keys or starts a listening service.

The sender enables a writer after receiving a valid acknowledgement.
A missing acknowledgement leaves the previous policy unchanged. A retry
must use the same peer and escrow record. Unexpected policy syntax or a
duplicate writer aborts provisioning.

Every active entry uses OpenSSH `restrict` and forces the local Rust
`serve-writer` command with the deployment ID and writer fingerprint.
Each command takes a shared lock on the deployment directory, checks the
current policy and key again and passes the lock into the pinned Borg
executable running `serve --append-only --restrict-to-repository` with
one absolute repository path. The provider needs the same pinned admin
build for the life of the rehearsal. The v2 test policy rejects v1 files
and changed executable paths. Start with a fresh disposable fixture.
Keep deployment directories stable and on a local filesystem with working
advisory locks. Do not rename or recreate them while serving writers.

The host binding carries a relative locator beneath
the provider root. Each deployment has a different repository, even when
two hosts run the same service. Uploads to different repositories can run
concurrently. Borg's own repository lock still applies within one repository.

The writer can read and decrypt its backups and can logically remove archives.
Append-only operation preserves underlying transactions for independent
recovery. Keep maintenance credentials separate and investigate unexpected
changes before compaction. This policy provides no quota or retention service.

### Emergency revocation

`infra revoke-writer ROOT SIGNER ID` disables new commands immediately.
A busy deployment returns an error after the policy change. Leave the
key disabled and wait for admitted commands to drain. Revoke the fleet
assignment separately. The former host may retain the passphrase.

### Replace a lost test installation

After fencing and revoking the old writer, use a fresh host peer and
append `--replace-revoked OLD_WRITER_DIGEST` to the private session.
Replacement checks the disabled fingerprint and the deployment lock.
It preserves the original vault item and repository. A lost final response
can be retried with the same pairing. A retired public key cannot be reused.
The [recovery runner](BACKUPS.md#rehearse-release-after-recovery) checks
ownership, a fresh backup and independent evidence before network release.

### Move a deployment between test hosts

1. Pin the final backup and verify the independently witnessed manifest.
   Stop and fence the source. Keep it fenced through handoff.
2. Revoke the writer and drain admitted sessions. Record its SHA-256 digest
   from the previous receipt. Revocation cannot erase a known passphrase.
3. Move the same deployment ID to exactly one new inventory owner. Preserve
   the service and protected volumes. Pair the new installation separately.
4. Reconstruct offline on the target. Append `--from-host SOURCE_ID` to
   `reconstruct-reference` after the image pin, before any `--empty-data`.
   The signed capture host must match SOURCE_ID, and the local identity must
   match the requested target. The original manifest remains unchanged.
5. Provision the fresh peer using the new host ID and installation pin.
   Append `--replace-revoked OLD_WRITER_DIGEST` to `provision-ssh` or
   `direct-session`. Never reuse the source writer key.
6. Verify readiness, a fresh backup and independent evidence before network
   release. This test client does not implement automatic live cutover.

### Hand off an imported deployment on an external provider

An imported escrow receipt has no local provider or local writer record.
Only after the old host is fenced, its provider grant removed, sessions
drained and a new login denied, use the Mac's signed recovery proof and
the encrypted cold copy downloaded after revocation. Keep the import
receipt and use the same signer and test vault as the import state.
Check the installation pin on the new console before running this command.

```sh
infra provision-ssh STATE PLANS @1password TARGET DEPLOYMENT INSTALLATION_PIN \
  --replace-revoked OLD_WRITER_DIGEST --from-import SIGNED_POINT COLD_COPY
```

The old digest is an explicit operator acknowledgement of revocation.
The client verifies it against the signed manifest and checks the exact
archived bytes, repository key, probe, assignment and replacement peer.
Before sending the Borg passphrase it reserves that specific peer and
manifest under `STATE/import-DEPLOYMENT/handoff`. A retry must match them.
A different installation is refused by default. If the acknowledgement is
lost, retry with identical inputs. Never remove the reservation to work
around a mismatch.

For a subsequent replacement, first fence the last destination, remove its
external grant, drain existing sessions and verify the administrator-only
baseline. Keep the signed point's capture writer in `--replace-revoked`.
Append the following arguments to the import command using the immediately
preceding destination's host ID and canonical public key from its delivery
output, without a comment.

```sh
--supersede-revoked PREVIOUS_HOST "ssh-ed25519 PREVIOUS_PUBLIC_KEY"
```

This is an explicit operator assertion of revocation. It does not contact
the provider. The client reconstructs the previous peer digest even for an
older reservation without a saved acknowledgement. It accepts the same
witnessed recovery point or a point captured by that previous writer.
It retires the previous peer and reserves the successor in one atomic
update before private delivery. Each successor has a separate receipt.
Only the active receipt can authorize adoption, permits or grant edits.
If the previous key cannot be verified, stop and preserve the ledger.

The signed delivery contains the Borg passphrase needed by the backup runner.
The Storage Box management key and the administrator signing key remain
with the agent. The receipt reports the new writer public key after proof
of possession. An external grant still requires an independently checked
provider change. The local policy and the downloaded repository stay
unchanged. Never use a local serve-writer command on the Storage Box.

## Escrow contract

The direct client creates one Secure Note with string fields for deployment,
service, protected roles, repository ID, relative locator, storage item title,
encryption and operation ID. The passphrase, Borg key export and probe are
separate concealed fields. The storage field names the single Storage Box
item. It does not grant provider access. Neither host nor writer belongs in
the note. The archived manifest records the capture host and writer digest.

The client commits a digest before submitting the fields to 1Password over
stdin. It verifies the item ID, unique title, field types, values and probe
before enabling a writer. After a lost response it accepts only a matching
item. An unresolved or missing item requires inspection. Never retry by
deleting the ledger. Direct enrollment needs no local age identity.

## Recovery without the ledger

Use the exact item ID and vault ID from the independent recovery inventory.
Pipe the full item directly into the recovery command. Keep shell tracing off.
Use a trusted machine with a private, quiescent copy of the Borg repository.

```sh
op item get "$ITEM_ID" --vault "$VAULT_ID" --format=json |
  infra recover-json offline-repository
```

This verifies the probe after importing the exported key into a copy. It
does not start a guest or change storage permissions. Keep the original
repository intact. The remaining examples assume the same trusted shell.
Never install vault credentials on a replacement host. For an isolated
rehearsal transfer the required synthetic input over a private pipe.

## Stage a test recovery point without the administrative ledger

Use an isolated copy of a disposable Borg repository. Supply the original test
escrow JSON on stdin, the independently trusted recovery point ID and SHA-256
of the exact manifest, and a **new** destination directory. For example, from
a private scratch directory containing synthetic records run

```sh
op item get "$ITEM_ID" --vault "$VAULT_ID" --format=json |
  admin recover-point offline "$point" "$trusted_manifest_sha256" recovered
```

The command imports the escrow key into a private repository copy after
removing its embedded key. It verifies the original enrollment probe, scope,
deployment, snapshot membership, manifest digest, image fingerprint and
stream hashes. It extracts fixed members through stdout. Archive paths and
permissions never control the recovery filesystem. A failed operation may
leave a partial directory. Only accept a successful command with a VERIFIED
file containing the trusted digest. Never obtain that trusted digest solely
from an untrusted repository under recovery.

This tool accepts test escrow and test manifests only. It does not issue a
production grant, import datasets, replace live files, move an identity or
release networking. The complete repository copy, extracted image and ZFS
streams need private storage. Keep the original repository intact.

## Recover from an independently witnessed test point

Keep a history of signed manifests outside the writer's control. Pin the
witness public key separately from the repository and the host. Each record
contains the exact UTF-8 manifest in `body` and an OpenSSH armored `signature`
over those bytes in namespace `infrastructure-test-recovery-v1`. The writer
key cannot serve as its own witness. Tests simulate a separate witness.
Production witness enrollment, publication and custody remain open.

If the host journal or writer is suspect, obtain the point history from the
independent archive. Select a known-good record from before the suspected
incident and compare its deployment, original repository, revision and image
with the expected release history. A signature alone proves neither freshness
nor application integrity. If the archive or pinned key is unavailable, stop.
Do not sign a manifest retrieved from the suspect repository to fill a gap.

Use a private scratch directory with no concurrent writers. For each command
supply the original synthetic escrow on stdin. Only staging needs the Borg copy.

```sh
op item get "$ITEM_ID" --vault "$VAULT_ID" --format=json | admin recovery witness.pub point.json plan
op item get "$ITEM_ID" --vault "$VAULT_ID" --format=json | admin recovery witness.pub point.json stage offline recovered
op item get "$ITEM_ID" --vault "$VAULT_ID" --format=json | admin recovery witness.pub point.json verify recovered
```

Planning authenticates metadata offline. Staging checks the escrow probe and
the exact signed manifest before extracting the selected image and streams.
Verification recomputes the fingerprint and stream hashes and checks both
the stored manifest and completion marker. It rejects missing files, extra
entries and symbolic links. Repeat verification after moving files and before
import. None of these commands authorizes a receive, attachment or network
release. A historical point may predate newer writes. Preserve them separately.

## Receive into quarantine on a disposable test host

This additional test-only step requires an installed Incus test host and
native ZFS. Use a fresh VM without production storage or networking. Create
the dedicated parent once on that VM and supply the installed deployment
ID as the last argument. Keep the witness key pin independent of the staged
files. Use private, immutable inputs and only trusted, non-recursive full
filesystem sends made by the runner.

```sh
zfs create -o canmount=off -o mountpoint=none system/host/recovery
op item get "$ITEM_ID" --vault "$VAULT_ID" --format=json | admin recovery witness.pub point.json receive recovered vm
```

The command rechecks the staged pair and the target's test identity. It
claims a new directory in the ZFS namespace using the manifest SHA-256.
It receives each protected role with mounting disabled and read-only mode,
then checks the filesystem, snapshot name, GUID and absence of descendants.
No force, rollback, overwrite or mount operation is used. A successful
result names the quarantine dataset. Networking remains disabled.

Inspect the **local** `infrastructure:state` property of the manifest dataset.
Only a complete set advances from `receiving` to `verified`. Ordinary receive
always requires a new dataset. To continue an inspected, interrupted import
on the same test VM, use the original immutable staging directory and proof.

```sh
op item get "$ITEM_ID" --vault "$VAULT_ID" --format=json |
  admin recovery witness.pub point.json resume-receive recovered vm
```

Resume works at filesystem boundaries. It verifies the witness, escrow,
staged image and all streams again. It checks every existing filesystem
and snapshot before receiving any missing role. A conflicting descendant,
wrong snapshot GUID, missing fence, inherited state or concurrent operation
blocks the attempt. A truncated stream that left no dataset can be resent
in full. If a partial dataset remains without its exact snapshot, preserve
it for inspection and use a fresh VM. The client never rolls back, deletes
or overwrites an existing dataset. A verified point rejects further resume.

Verification grants no permission to attach, start or release a guest.
The trial assumes trusted test streams. It provides no sandbox for hostile
ZFS inputs. The [native interruption test](tests/native-resume.py) requires
a fresh offline VM, an empty quarantine root and both protected roles.
Include a 2 MiB file in persist and an 8 MiB file in data. The test limits
individual output files to 4 MiB during its first reconstruction attempt.
Run it from `/run/source-stage` with the absolute admin executable and
pinned image fingerprint as arguments, the test proof and escrow in that
directory, staged files under `good` and the witness pin in `/run/witness.pub`.
It deliberately leaves evidence in the disposable VM.

## Signed recovery and replacement writer commands

The following test-only flow assumes a private working directory, an initialized
v2 state, the pinned 1Password SSH agent, and an independently verified source
receipt. Use the recovery item from the selected vault and a quiescent encrypted
copy. The source digest must come from the backup journal or an independent
witness. Never obtain it from the unverified copy.

```sh
set -eu
umask 077
op item get "$item" --vault "$vault" --format=json |
  infra recover-signed state cold-copy "$point" "$manifest" recovered > point.json
```

The client validates the exact archive and payload before asking the agent
to sign the original manifest bytes. An interrupted signature may leave the
verified output directory. Inspect it before choosing a new destination.
Use the staged restore instructions below, then verify offline health,
the original probe checksum, the replacement UUID and the new persist
filesystem GUID at the console. Keep the old host fenced. Revoke and drain
the old writer before the imported handoff. Save the acknowledged JSON
output of `provision-ssh ... --replace-revoked ... --from-import ...` in
`receipt.json`. Keep the original deployment escrow and repository.

```sh
infra authorize-adoption state receipt.json point.json "$uuid" "$guid" "$probe_sha256" > adopt.json
infra backup-permit state receipt.json adopt.json "$prefix" > permit.json
```

The acknowledged receipt supplies the replacement installation pin. Earlier
receipts without this pin cannot authorize adoption. Preserve those records
for recovery and obtain a fresh verified delivery on the next replacement. The prefix is the
existing private test namespace (`lab-` and 32 hex characters). These
signatures grant separate actions. Transfer only those public envelopes.
Use the verified test controller and the [adoption procedure](BACKUPS.md#returning-a-reconstructed-guest-to-reconciliation).
Install the backup permit only when ready for the separate capture.

### Temporary append-only access

Use only a dedicated test account with one administrator, no concurrent
editors and a trusted byte-for-byte administrator-only baseline. Keep the
baseline outside the repository. Use the assigned hostname from the
enrolled Storage Box item. Review the policy locally against a fresh
download of the current authorization file before authorizing changes.

```sh
infra writer-policy state receipt.json grant "$prefix" baseline current > proposed
infra writer-access state receipt.json grant "$prefix" baseline "$hostname" --apply
# After the approved test, revoke even if the backup failed.
infra writer-access state receipt.json revoke "$prefix" baseline "$hostname" --apply
```

The client checks the reserved peer, pinned provider key, administrator
identity and exact remote bytes. It accepts only the baseline and that
baseline plus one restricted writer. It stages a unique file, sets mode
0600, renames it and verifies access in a fresh SFTP session. SFTP has no
atomic compare-and-swap. A second editor can race the update. Stop on
drift or an ambiguous result and inspect the remote file and any reported
temporary path before retrying. Removing a key does not terminate active
sessions. Confirm the writer is denied and prior sessions have drained.

## Restore a staged reference without transferring Borg credentials

For the single-volume test deployment `reference-01`, first run the
escrow-backed `recovery ... verify` on the Mac. Independently pin the witness
public key, source manifest SHA-256, Borg repository ID and image fingerprint
before accepting any files on the new test host. Keep the recovery item,
private keys and encrypted repository on the Mac. Only transfer the witness
public key, signed manifest and verified staging directory over a private link.
The extracted volume contains plaintext. Use a private root-owned copy on
the target and verify the witness fingerprint through the console.

```sh
infra restore-reference witness.pub point.json "$manifest" "$repository" verify recovered
infra restore-reference witness.pub point.json "$manifest" "$repository" \
  reconstruct-reference recovered "$target" "$fingerprint" --from-host "$source"
```

Use the same empty quarantine parent and explicit startup checks described
below. The manifest digest must come from the source receipt, independently
of the transfer. This command cannot extract archives. The pinned deployment
contract requires a test reference guest with only a protected persist volume.
It checks the same writer separation, release, volume and file evidence as the
escrow-backed command. Reconstruction leaves the container stopped and
isolated. It grants no backup access.

## Reconstruct the offline reference fixture

On a freshly installed, networkless, single-disk test VM use this **instead
of** the standalone receive step. Create the same quarantine parent first.
Supply a staged pair, the pinned witness key, the installed test host ID and
the independently expected full reference image fingerprint. The command
runs inside the disposable VM. Start with an empty local Incus project.

```sh
op item get "$ITEM_ID" --vault "$VAULT_ID" --format=json |
  admin recovery witness.pub point.json reconstruct-reference recovered vm "$fingerprint"
```

If the standalone receive or resume step already completed, substitute
`reconstruct-verified-reference` for `reconstruct-reference` with the same
arguments. It requires the exact verified set and checks it again without
receiving streams. Both paths hold a single VM-local recovery lock through
Incus reconstruction. While the manifest dataset is in `populating`, the
client copies both roles into uniquely named, detached Incus volumes.
The sources are read-only clones outside the verified manifest subtree.
Once both copies finish and unmount, the client records their identities
and advances to `publishing`. It renames each volume separately and checks
the results. It enters `reconstructing` before importing the pinned image
and attaching the volumes to a new stopped guest. It records
`reconstructed` after checking the guest.

After an interrupted copy, inspect the local state property, remaining
mounts, detached volumes, free space and running processes. Only proceed
on an isolated host with no concurrent writers, no guest and state
`populating`. For that case alone, use the same proof, image pin and
data policy with the following command.

```sh
op item get "$ITEM_ID" --vault "$VAULT_ID" --format=json |
  admin recovery witness.pub point.json resume-reference recovered vm "$fingerprint"
```

This rechecks the verified snapshots and recopies both roles into fresh
volumes. Every attempt needs space for another pair. Previous copies and
clones remain available for inspection. The client never adopts or clears
a partial copy.

### Resume publication of the two final volume names

If the local state is `publishing`, restore the original private staging
directory and witness pin if they were on volatile storage. Check that the
guest is absent and no other writer is active. Keep the original data
policy, including `--empty-data` when applicable.

```sh
op item get "$ITEM_ID" --vault "$VAULT_ID" --format=json |
  admin recovery witness.pub point.json resume-publication recovered vm "$fingerprint"
```

The manifest dataset's local `infrastructure:publication` property records
the two temporary names and filesystem GUIDs in persist, data order.
The client checks both pools before making changes. Each role must have
exactly one matching name, either temporary or final, with the recorded
GUID. Both filesystems must still be unmounted, detached and free of
descendants. Recovery accepts only the expected order. It can complete
both renames, skip the already completed persist rename or verify two
completed renames. It never overwrites a conflicting volume.

This procedure assumes a trusted, isolated test host. GUIDs identify
filesystems and cannot prove that a writer left the contents unchanged.
If identities, attachments or local state are uncertain, preserve the VM
for inspection. Do not rename volumes manually to satisfy the checks.

### Resume reconstruction of a stopped reference guest

When the local state is `reconstructing`, re-supply the original verified
pair, escrow, witness pin, image fingerprint and data policy. Inspect pending
Incus operations first. Wait for an active import or device change to finish
before deciding whether to retry. No other writer may operate on the host.

```sh
op item get "$ITEM_ID" --vault "$VAULT_ID" --format=json |
  admin recovery witness.pub point.json resume-reconstruction recovered vm "$fingerprint"
```

Use `--empty-data` again for an explicitly excluded data volume. Recovery
rechecks both published GUIDs and attachment references in the local Incus
database. It imports the pinned image only if missing and there is no
guest. An existing image must be a container with automatic updates off.

The client records a random attempt ID on the quarantine dataset before
initializing the guest. Incus receives the attempt ID and manifest digest
as part of initialization. If the reply is lost, only the expected stopped,
never-started guest with these tags and no attached custom volumes can
supply the initial UUID. The client records this UUID before attaching
persist, then data. A retry checks the guest and each volume's owner and
continues with the first missing disk. A missing bound guest, changed UUID,
unexpected device, out-of-order attachment or evidence of a prior start
blocks reconstruction. A completed point rejects further attempts.

This test procedure trusts the installed host and its local recovery
properties. A guest already created by an older build without an attempt
ID cannot be adopted safely. Preserve an ambiguous VM for inspection and
use a fresh recovery target.

[The power-cut fixture](tests/native-publication.py) runs in the same
staging layout as the short receive test on a separate, fresh disposable
VM. It accepts `interrupt` or `resume` before the admin path and image pin.
The first phase pauses its own administrator during the first rename.
It creates `/run/recovery-held` only after checking the two volume identities.
The external controller must verify that marker and the disposable VM's
ownership and disk before cutting power. After a new boot, restore the
volatile inputs and run the second phase. It tests rejection of a changed
GUID, restores the test record, resumes publication and checks replay refusal.

For a separate reconstruction drill, use `reconstruct` and `finish` as
the two fixture phases. The fixture interrupts the client after import
and initialization, pauses during the persist attachment, and signals
the controller with the same marker. After reboot it tests UUID drift,
interrupts the client after data attachment and checks finalization.

The single-guest fixture uses `demo` with a 4096 MiB root. The
`multi-recovery` fixture uses two reference deployments, `demo` and
`second`, with 2048 MiB roots. The signed manifest binds each name and
root size. Both layouts use one CPU, 512 MiB memory and 128 MiB shifted
filesystem volumes with persist on fast and data on bulk.

Reconstruct both guests before starting either. The quarantine lock
serializes reconstruction. The second restore accepts only a never-started,
stopped sibling with the expected disks, no network or profiles, disabled
autostart and a completed quarantine record matching its UUID and attempt.
Use trusted test streams and a private scratch directory without concurrent
writers. Only the test fixture has been qualified for this file copy procedure.

The final checks require a new instance UUID, the expected image, no
profiles and disk-only devices with autostart disabled. The administrator
never starts the guest. Failure can leave temporary mounts.

For a separate offline health test, verify the fence, start the guest and
supply the original 64-byte synthetic token to `reference-check verify data`
on stdin. Compare the payload digest with the independent source measurement.
Do not enroll another token during recovery. No production binding, ownership
transfer, grant renewal or network release is implemented here.

### Explicitly excluded reference data

Check the offline plan. A value of `false` for `data_protected` means the
signed manifest explicitly opts out. A null value means the role is absent.
For the reference service only, a protected persist stream and a signed
exclusion allow reconstruction with a fresh empty bulk volume. The escrow
must agree. Missing streams for protected roles remain fatal.

```sh
op item get "$ITEM_ID" --vault "$VAULT_ID" --format=json |
  admin recovery witness.pub point.json reconstruct-reference recovered vm "$fingerprint" --empty-data
```

The replacement has no data archive, clone or restored payload for this
role. Start it only after checking the offline fence. Pipe the original
synthetic credential to `reference-check rebuild-data data` inside the guest.
This checks the existing identity and requires an empty data mount before
creating the disposable readiness marker. It cannot enroll an identity.
Use `reference-check verify data` for subsequent checks. Other services
must define their own safe initialization behavior.

For a reproducible test archive, use [the test helper](tests/stage-reference.py)
in a new private scratch directory on the test client. Supply the split
image files `image` and `image.root`, original instance UUID in `uuid`, and
the source snapshot stream and numeric GUID in `persist.zfs` and
`persist.guid`. Use snapshot name `snapshot-backup-guests-1-1`. For protected
data include `data.zfs` and `data.guid`. Run the helper with the test revision
and add `--excluded-data` only for an opted-out volume. It requires the admin
client, Borg, OpenSSH and age. It creates a disposable local repository,
synthetic escrow and witness keys. The `bundle` directory contains plaintext
test escrow. Keep it private. Supply `witness.pub` independently, and remove
all scratch material after the drill.

## First offline reference placement

Only use this qualification on a clean disposable Incus test installation.
The installed host already has the provisioning socket and a dormant
`infra-reconcile.timer`. The `reference-controller` package is the lifecycle
executor compiled for one isolated initial deployment. It has no command for
online activation, host upgrades, guest replacement, or production. It uses
the existing lifecycle and backup locks, Incus checks and image importer.
The signed intent permits starting the same isolated guest again after reboot.
Stop the timer and wait for the service to finish before maintenance.

The desired resources and release live in [reference.json](packages/lifecycle/src/reference.json).
The operator verifies the controller transfer by SHA-256 over an independent
channel, then uses the paired Mac signer to authorize this exact plan for one
installation and one provisioned writer. The paired signer cannot change the
image or resources embedded in the controller. This is a pinned bootstrap
experiment. It neither polls GitHub for fleet updates nor authorizes network
release. The Mac's Borg repository still contains only the enrollment probe.

Build `path:.#reference-controller` and use `bin/lifecycle check-release` for
an explicit hosted read of the existing public fixture. The host downloads
the pinned controller directly from GitHub Releases.
The Mac signs the byte-exact `reference.json` from the matching checkout.
The console compares the pinned digest on a root-owned copy in a
new private directory before making it executable. Never execute an admin-writable file.

On the Mac, supply HOST_ID and INSTALLATION_PIN from pairing and REPO_ID
and WRITER_ID from the public receipt. Sign the following byte sequence.
Do not reformat the JSON or strip its trailing newline.

```sh
{
  printf '["%s","%s","%s","%s",' "$HOST_ID" "$INSTALLATION_PIN" "$REPO_ID" "$WRITER_ID"
  cat reference.json
  printf ']'
} | ssh-keygen -Y sign -f signer -n infrastructure-test-first-install-v1 > intent.sig
```

Transfer the detached signature through the admin account.
From the trusted console in the verified controller directory run
`runuser -u admin cat ~admin/intent.sig | ./controller install` once.
The existing timer reconciles every 30 seconds. Review
`journalctl -u infra-reconcile -n 20` and
`incus list local: --project test`. Expect a running container with no NIC,
an exclusive filesystem on fast, a stable instance UUID and ZFS GUID,
and a successful reference check. Do not remove a placement claim to retry.
A partial claim, missing guest after placement or identity mismatch requires
inspection. Never discard a volume to make the first-install checks pass.

The controller downloads the [pinned GitHub assets](DISTRIBUTION.md) without
credentials. It checks both archive hashes and the combined Incus fingerprint.
The networkless VM rehearsal
supplies the same two archives locally and exercises the same importer.
Run `python3 -B tests/provision-socket.py` to qualify the path using the
restricted test remote, synthetic keys, loopback SSH and the mock vault.

### Authorize one isolated reference patch

This disposable experiment has no offsite guest recovery point. Use it only
for the networkless synthetic reference. The original installation signature
continues to authorize only the original root. A second signature binds
[the exact patch](packages/lifecycle/src/reference-patch.json) to the SHA-256
of that installation signature. It covers the 1.0.0 to 1.0.1 transition,
including the candidate fingerprint, source revision and both archive hashes.

On the Mac, inspect the patch in the matching checkout and set PATCH to its
absolute path. In the private directory with the original intent.sig and signer,
run the following with the paired host's Tailscale name in HOST_ID.

```sh
(
  set -eu
  umask 077
  test -s intent.sig && test -s "$PATCH" || exit 1
  {
    printf '["%s",' "$(shasum -a 256 intent.sig | cut -d' ' -f1)"
    cat "$PATCH"
    printf ']'
  } | ssh-keygen -Y sign -f signer -n infrastructure-test-reference-patch-v1 > patch.sig
  ssh "admin@$HOST_ID" 'umask 077; cat > patch.sig' < patch.sig
)
```

Verify the replacement test controller digest independently as for initial
placement. Run the following on the root console using the verified copy.
The controller must be in a private root-owned directory. If reconciliation
holds the lock, wait until it finishes before enabling the patch.

```sh
runuser -u admin cat ~admin/patch.sig | ./controller enable-patch
journalctl -u infra-reconcile -n 20 --no-pager
```

The existing timer fetches the candidate while the old guest runs. Invalid
artifacts prevent shutdown. The fast pool must have at least 4096 MiB
available after staging to accommodate a full second root. This preflight
does not reserve capacity against other writers. The controller retains
both images, stops the guest gracefully, snapshots the exclusive persist volume, checks the snapshot
and authority again, then rebuilds the root and verifies the original probe
offline. Expect a Committed journal and stable instance and volume identities.
The next timer pass verifies the same root without creating a second snapshot.
The guest never receives a NIC. The controller does not follow a moving tag.

After an interrupted transition, stop the timer and wait for any active
service invocation to end. Preserve the deployment's current.json, both
images, shutdown snapshot, placement record and current volume. Inspect the
recorded phase, actual fingerprint, guest state and volume GUID before choosing
a recovery action. No automatic rollback, deletion or replay is authorized.

## Remote reference recovery

Only new Incus test images containing [the socket](systems/remote.nix)
support this path. The original provisioning socket still handles only
writer pairing. Verify both sockets with the paired admin account and
use a strict, previously verified SSH destination. No general sudo or
Incus group membership is needed. A host with only the original socket
needs a new system installation or a trusted out-of-band upgrade.

For a new deployment without existing data, the signed first-install
intent described above can be piped to `infra remote-request install`
over SSH. The installed controller retrieves the pinned reference image.
Never use that operation to recover an existing deployment.

For replacement, recover and independently verify the exact 1.0.1
reference point locally, including the witness signature and journal
digest. Revoke the old writer, fence its host, and complete the imported
handoff to obtain the current receipt. Do not grant provider access yet.
Use a private directory on the Mac. Set HOST to the paired target and
PROBE to the independently recorded SHA-256 of the original guest's
reference token. This is distinct from the Borg repository probe.

```sh
set -eo pipefail
umask 077
ssh -T -o StrictHostKeyChecking=yes "admin@$HOST" \
  'systemctl is-active infra-provision.socket && systemctl is-active infra-remote.socket'
infra stream-recovery state receipt.json point.json recovered "$PROBE" |
  ssh -T -o StrictHostKeyChecking=yes "admin@$HOST" 'infra remote-request restore'
```

The stream contains plaintext synthetic recovery data. Never print, log
or retain it. The signed grant binds the installation, writer, repository,
host, manifest and probe. The receiver accepts exactly three length-prefixed
members in fixed order, checks their digests against the signed manifest,
and uses the same quarantine and reconstruction checks as local recovery.
The host starts the networkless guest with autostart disabled. Check for
`remote-ok`, the expected manifest and probe, and fresh UUID and persist
GUID. Keep the GUID as a decimal string to avoid floating point rounding.
Supply the returned UUID and GUID in the next command.

```sh
infra authorize-adoption state receipt.json point.json "$UUID" "$GUID" "$PROBE" > adopt.json
ssh -T -o StrictHostKeyChecking=yes "admin@$HOST" 'infra remote-request adopt' < adopt.json
ssh -T -o StrictHostKeyChecking=yes "admin@$HOST" 'systemctl is-active infra-reconcile.timer'
```

Adoption validates the actual local identities, health and persisted
probe before installing the reconciliation timer. Confirm the timer
after a normal reboot. A disconnected session or a missing acknowledgement
is an unknown outcome. Inspect the host before retrying. A partially
published guest stays isolated. There is no remote cleanup or shell action.

For a separately authorized bounded capture only, grant the replacement
writer using the exact provider baseline and confirm the remaining quota.
Pipe the signed one-shot permit to the paired host. Preserve the returned
point and digest independently. Revoke and verify the writer even after
an interrupted capture, then check both generations independently.

```sh
infra backup-permit state receipt.json adopt.json "$PREFIX" |
  ssh -T -o StrictHostKeyChecking=yes "admin@$HOST" 'infra remote-request capture'
```

The receiver passes the permit on stdin. It does not install a standing
provider grant or enable recurring hosted transfers. Scheduled captures
remain confined to the local fixture.
