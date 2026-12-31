# Administrative provisioning and escrow

The administrative client issues test approvals from a reviewed inventory.
Run it on demand from a checkout. Hosts and the index publisher have no
dependency on this executable or on access to the vault. Test approvals
default to 24 hours. An explicit extension permits up to 30 days of
independent index renewal for an unchanged installation.

## Local rehearsal

Use disposable keys and a private scratch directory outside version control.
Build on x86_64 Linux or evaluate the Apple Silicon macOS package. Have
`age-keygen` and `ssh-keygen` on PATH. In a real pairing, obtain the recipient
from the enrolled installation over an authenticated channel. The following
example simulates that console with a separate key.

```sh
umask 077
scratch=$(mktemp -d)
export PATH="$(nix build --no-link --print-out-paths path:.#admin)/bin:$(nix build --no-link --print-out-paths path:.#provision)/bin:$PATH"
nix eval --json path:.#lib.testPlans > "$scratch/plans.json"
cd "$scratch"
age-keygen -o recovery
age-keygen -o vm
ssh-keygen -q -t ed25519 -N '' -f signer
ssh-keygen -q -t ed25519 -N '' -f publisher
admin init state recovery signer
admin list state plans.json
admin pair state plans.json vm "$(age-keygen -y vm)" signer
admin provision state plans.json signer
# Enter archive at the prompt. An explicit ID also works.
admin provision state plans.json signer events
mkdir -m 700 vm-publication vm-publication/reader
provision publish vm-publication vm state/hosts/vm.json publisher signer.pub publisher.pub
```

`admin pair` records an installation recipient and signs an initial approval
with all assignments withdrawn. It does not pair the receiver remotely.
Give the index publisher only the current signed approval and the admin
public key. Follow [receiver pairing and distribution](PROVISIONING.md)
for the initial bundle and subsequent generations. Keep the two signers
separate. Never distribute the state directory or commit it to Git.

`admin list` reports local status. It does not query the vault or inspect
running instances. Select a deployment ID, even when several assignments
refer to the same service. Provisioning one newly added assignment leaves
other additions withdrawn and carries forward existing ciphertext unchanged.
Use the explicit replacement command below after a test host reinstall.
Changes to existing assignments, removals, owner moves and expired approvals
require separate reconciliation. The client stops on
these conditions. Do not clear the ledger to bypass a conflict.

## Review runtime changes

The compiled host entry supplies public runtime inventory and the
provisioning projection. Pairing and new grants sign both. Review the
complete host entry whenever adding a deployment. Installation details
and private writer material must stay outside the public runtime.

For a resource-only change, regenerate the reviewed plans and compare
them with the current signed runtime. The example assumes revision 3.

```sh
jq '.body | fromjson | {revision, runtime}' state/hosts/vm.json
jq '.vm.runtime' plans.json
admin update-runtime state plans.json vm 3 signer
```

This advances the revision without changing the deadline, installation
recipient, encrypted grants or withdrawals. It also allows a legacy
approval to adopt a signed runtime. A changed assignment needs a separate
provisioning operation. A deadline extension cannot approve changed
allocations. Publish the new approval using the existing publisher state.

## Extend a reviewed installation

Before leaving the test admin offline, review each host in the same
ledger, including gateways. One expired approval blocks normal inventory
operations across the ledger. Run the following for a paired host after
provisioning its deployments. The example assumes revision 3.

```sh
admin list state plans.json
jq '.body | fromjson | {plan, recipient, revision, until}' state/hosts/vm.json
admin extend state plans.json vm 3 signer
```

Compare the recipient, inventory and expected revision with the reviewed
installation. The command signs the next revision with a deadline 30 days
from now. It preserves all encrypted records and withdrawals. An outdated
revision, changed provisioning plan, revoked writer, unfinished deployment
or expired approval blocks extension. If the response was lost, inspect the
revision and deadline before retrying.

Give the independent publisher the updated signed host file. Continue
issuing short-lived indexes with increasing generations. Fresh provisioning
or replacement creates another 24-hour approval. Review again before
extending it. Extension does not renew a release signature or replace a
writer. The 30-day window is a test choice. A publisher can withhold a
newer withdrawal from an offline host, so fence the prior owner and
revoke its storage access independently.

## What a successful operation proves

1. The client validates the test inventory and offline signer, locks one
   private local ledger and binds the operation to its predecessor approval.
   Use one authoritative ledger. The lock does not coordinate multiple Macs.
2. Each deployment gets a local append-only Borg 1.x repository using
   `repokey-blake2`, a random passphrase, a new Ed25519 writer key and a
   synthetic probe archive. Pending writer material is age-encrypted.
   Repository initialization and disaster recovery use local filesystem
   access. Backup writers use the restricted SSH policy below.
3. The client reads back the encrypted recovery record and, when configured,
   the independent 1Password copy. It copies the disposable repository to a
   fresh directory, strips its embedded key, imports the exported key, checks
   the repository ID and extracts the exact probe. This requires space for a
   full copy and is intended only for the small test fixture.
4. Only then does it sign the revised host approval. The host receives the
   repository identifier, escrow reference and encrypted writer payload
   containing the private key, relative locator, Borg passphrase and the
   original project, host, deployment, repository ID and assignment. The
   passphrase permits decryption. Append-only protection on a remote server
   would require independent enforcement there.
5. A retry after interruption resumes the same operation. A pending sibling
   on that host must finish first. Once complete, repeating the ID verifies
   escrow and recovery without rotating keys or increasing the revision.

## Restricted storage provider

The disposable provider owns exactly one file, `state/authorized_keys`.
Use a fresh test ledger for this contract. Older test ledgers lack the policy
and writer fingerprints, so the client refuses them. Keep the ledger at its
original absolute path. Use only letters, digits, slash, dot, dash, plus and
underscore in the path because OpenSSH passes the forced command to a shell.
The provider never edits a user's login keys or starts a listening service.

After escrow verification the client stages the new signed approval privately.
It then atomically installs and reads back the writer policy before replacing
the current host approval. An interrupted operation can leave an authorized
key with a staged approval. Resume the same deployment or revoke the writer.
The deployment receipt pins the public key digest. Missing authorizations,
duplicate keys and unexpected policy syntax block normal provisioning.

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

The host grant carries a relative locator beneath
the provider root. Each deployment has a different repository, even when
two hosts run the same service. Uploads to different repositories can run
concurrently. Borg's own repository lock still applies within one repository.

The writer can read and decrypt its backups and can logically remove archives.
Append-only operation preserves underlying transactions for independent
recovery. Keep maintenance credentials separate and investigate unexpected
changes before compaction. This policy provides no quota or retention service.

### Emergency revocation

```sh
admin revoke-writer state signer archive
admin list state plans.json
```

Revocation requires the pinned administrative signer and the local policy.
It works without the inventory, current approval, recovery key, vault or
mounted repository. It atomically replaces the entry with a disabled comment
and preserves sibling access. Repeating the command is safe. Provisioning a
revoked ID stops. A replacement installation requires a separate approval.

The disabled policy blocks new logins and new commands on existing
multiplexed connections. Borg commands already admitted may finish.
If the exclusive lock check fails, the command exits unsuccessfully with
`writer disabled but sessions not drained`. Leave the key disabled, fence
the former owner, end or wait for its active commands and repeat revocation.
Replacement checks for outstanding commands before preparing grants and
again when resuming a pending replacement. It never kills a transfer.
A stuck command can block replacement indefinitely.

Revoke grants separately. The old host may still know the passphrase.
The local lock does not cover direct repository access or hosted providers.
The test ledger and policy share a trust boundary. Restoring an old policy can restore access.

### Replace a lost test installation

Use the same logical host ID, private ledger, unchanged inventory and valid
approval. Fence the old installation and end outstanding sessions before
authorizing its successor. Verify the new installation recipient independently.
This local example assumes both deployments in the example above should resume.

```sh
admin revoke-writer state signer archive
admin revoke-writer state signer events
age-keygen -o replacement
admin replace-host state plans.json vm "$(age-keygen -y replacement)" signer archive events
admin list state plans.json
```

Name every currently granted deployment exactly once. Each listed deployment
gets a new restricted SSH key. Previously withdrawn assignments stay withdrawn.
If any old grant should remain disabled, stop and reconcile ownership first.
The client refuses an active old writer, a pending deployment, a reused or
retired recipient and any assignment drift. It verifies each escrow and Borg
probe before signing the next host revision. Deliver that approval to the
index publisher and pair the replacement receiver with a fresh trust pin.

A signed journal holds the proposed encrypted grants and public key changes.
The client updates receipts and the host approval before enabling all new keys
in one provider policy replacement. Publish only after successful completion.
While an operation is pending, normal administration stops. To authorize
completion, repeat the exact command with the same inventory bytes before
expiry. Emergency revocation remains available. A retry preserves a revocation
of a new key already installed. If authorization is in doubt, do not resume.
Inspect the ledger and provider separately. The procedure requires the ledger
and cannot recover an expired approval.

The original disaster record remains byte-identical. Its writer public key
describes initial enrollment. The current writer fingerprint is in the
deployment receipt. The repository, Borg key and passphrase remain unchanged.
This procedure cannot recall decryption material from a compromised host.
New repository lineage and independent incident response are required if that
material was exposed. Keep witness pins independent of all writer keys.

### Acceptance test

The Linux `admin` check runs OpenSSH over pipes with a synthetic user, a
pinned server key and no network listener. Two clients decrypt their grants
and concurrently create archives. The check verifies repository IDs,
append-only transaction logs, cross-repository denials using the correct
target passphrase, policy drift, emergency revocation, continued sibling
access and offline recovery after revocation.

This is a local provider contract. No hosted storage account is configured.
A hosted adapter would need its own authorization management, server identity
pinning and an acceptance test for the provider's actual restrictions.
Never copy these local Nix paths or the admin ledger to a hosted account.

## Escrow contract

By default the only record is `state/deployments/ID/recovery.age`. Keep an
independent copy and protect the recovery identity separately. This default
tests recovery locally and provides no off-site durability.

The optional `admin init state recovery signer --test-vault VAULT_ID` mode
also requires 1Password readback. It invokes the trusted `op` on PATH under
the administrator's current account. Use only an explicitly authorized,
isolated synthetic vault. The flag selects a vault by immutable ID and
cannot determine whether that vault is safe to use. CI substitutes a fake
CLI and does not need an account. Live CLI compatibility remains unverified.

Each secure note is titled `infrastructure/test/ID/borg-v1`. Its concealed
`recovery` field is JSON containing schema 1, project, deployment, host,
assignment with protected volumes, operation ID, repository ID and locator,
encryption mode, passphrase, encrypted Borg key export, writer public key and
expected probe content. It contains no writer private key, maintenance
credential, approval signer or host identity. Preserve old records across
service releases. Repository access and the repository itself must survive
independently of this record.

The client records creation intent before invoking `op item create` through
stdin. It pins the returned item ID, checks for a unique title and compares
the full concealed record. On a lost response it can adopt the single
matching item only with prior intent and exact readback. A missing item
after intent, duplicates, replacement or mismatch block approval. Inspect
the vault and the ledger before resolving an uncertain operation. There is
no automatic delete, overwrite or second creation attempt.

## Recovery without the ledger

For a local rehearsal, move the repository and encrypted record to an
isolated location, then run the following with the separate recovery key.

```sh
admin recover recovery offline.age offline-repository
```

For a vault-only drill, pipe the exact concealed JSON value to
`admin recover-json offline-repository` on stdin. This path needs neither
the age key nor the ledger. Never pass plaintext recovery data in arguments
or print it to a terminal. Both commands work on a copy and verify the
synthetic probe only. With standard Borg tools the same record supplies
the exported key for `borg key import` and the passphrase for extraction.
No guest data restore, hosted storage authorization or production migration
is performed.

## Stage a test recovery point without the administrative ledger

Use an isolated copy of a disposable Borg repository. Supply the original test
escrow JSON on stdin, the independently trusted recovery point ID and SHA-256
of the exact manifest, and a **new** destination directory. For example, from
a private scratch directory containing synthetic records run

```sh
age -d -i recovery offline.age |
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
age -d -i recovery offline.age | admin recovery witness.pub point.json plan
age -d -i recovery offline.age | admin recovery witness.pub point.json stage offline recovered
age -d -i recovery offline.age | admin recovery witness.pub point.json verify recovered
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
age -d -i recovery offline.age | admin recovery witness.pub point.json receive recovered vm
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
age -d -i recovery offline.age |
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

## Reconstruct the offline reference fixture

On a freshly installed, networkless, single-disk test VM use this **instead
of** the standalone receive step. Create the same quarantine parent first.
Supply a staged pair, the pinned witness key, the installed test host ID and
the independently expected full reference image fingerprint. The command
runs inside the disposable VM. Its local Incus project must be empty.

```sh
age -d -i recovery offline.age |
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
age -d -i recovery offline.age |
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
age -d -i recovery offline.age |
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
age -d -i recovery offline.age |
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

The rehearsal supports only the reference container named `demo`, deployment
`demo`, with protected persist on fast and data on bulk. By default both roles
must be protected. It assumes 128 MiB
shifted filesystem volumes, a 4096 MiB root, one CPU and 512 MiB memory.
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
age -d -i recovery offline.age |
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
