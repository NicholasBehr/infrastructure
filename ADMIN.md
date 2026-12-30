# Administrative provisioning and escrow

The administrative client issues test approvals from a reviewed inventory.
Run it on demand from a checkout. Hosts and the index publisher have no
dependency on this executable or on access to the vault. The administrator
still needs to reauthorize before the existing 24-hour approval expires.
This rehearsal does not implement long-term unattended renewal.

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
provision renew state/hosts/vm.json signer.pub 1 publisher > bundle.json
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
Changes to existing assignments, removals, owner moves, reinstallation and
expired approvals require separate reconciliation. The client stops on
these conditions. Do not clear the ledger to bypass a conflict.

## What a successful operation proves

1. The client validates the test inventory and offline signer, locks one
   private local ledger and binds the operation to its predecessor approval.
   Use one authoritative ledger. The lock does not coordinate multiple Macs.
2. Each deployment gets a local append-only Borg 1.x repository using
   `repokey-blake2`, a random passphrase, a new Ed25519 writer key and a
   synthetic probe archive. Pending writer material is age-encrypted.
   The local repository uses filesystem access. The writer key is generated
   for the grant but no SSH authorization is installed or exercised.
3. The client reads back the encrypted recovery record and, when configured,
   the independent 1Password copy. It copies the disposable repository to a
   fresh directory, strips its embedded key, imports the exported key, checks
   the repository ID and extracts the exact probe. This requires space for a
   full copy and is intended only for the small test fixture.
4. Only then does it sign the revised host approval. The host receives the
   repository identifier, escrow reference and encrypted writer payload
   containing the private key, relative locator and Borg passphrase. The
   passphrase permits decryption. Append-only protection on a remote server
   would require independent enforcement there.
5. A retry after interruption resumes the same operation. A pending sibling
   on that host must finish first. Once complete, repeating the ID verifies
   escrow and recovery without rotating keys or increasing the revision.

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
