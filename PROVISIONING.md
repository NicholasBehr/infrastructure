# Decentralized test provisioning

Each installation owns an age identity and a separate SSH reader identity.
The host creates both on first successful bootstrap and keeps them under
`/var/lib/host-provision/keys`. Reboots reuse them. Reinstallation requires
a new pairing and revocation of the prior reader and writers.

This is a test protocol. Use synthetic grants and disposable keys only.
The host stages verified records. The optional [administrative client](ADMIN.md)
creates disposable local Borg repositories, checks escrow and produces the
approval used below. Neither tool installs hosted access, deploys a guest
or authorizes a release.

## Pair one installation

1. On the trusted test console, run `provision init` as root. Verify the
   deployment ID, role and hostname in `/etc/infrastructure/identity`.
   Transfer only the printed age recipient and SSH public key.
2. On the administrative checkout, export that host's `provisioning`
   projection from the reviewed inventory. The example below uses the test
   fixture. Work in a private scratch directory outside version control.
   On x86_64 Linux or Apple Silicon macOS build `path:.#provision` and put
   its bin directory on PATH.
3. Keep the offline approval signer and the index renewal signer separate.
   Use distinct disposable Ed25519 keys. These examples use local key files
   to demonstrate each role. The publisher only needs the approved ciphertext,
   the trusted admin public key and its own signing key.

```sh
# From the checkout, with scratch pointing outside the repository
nix eval --json path:.#lib.testPlans.vm.provisioning >"$scratch/plan.json"
cd "$scratch"
provision plan plan.json
provision approve plan.json "$recipient" 1 admin <grants.json >approval.json
provision renew approval.json admin.pub 1 publisher >bundle.json
shasum -a 256 bundle.json  # or sha256sum bundle.json
```

A synthetic `grants.json` for the example VM follows. Use an empty object
for a gateway. Every assigned deployment needs a separate record or explicit
withdrawal. Use unique test repository, escrow and writer identifiers.

```json
{
  "archive": {"repository":"test-a","escrow":"test-item-a","writer":"test-writer-a"},
  "events": {"repository":"test-b","escrow":"test-item-b","writer":"test-writer-b"}
}
```

4. Transfer the public signer keys and initial bundle. Independently
   authenticate the signer pins and the SHA-256 of the exact initial file
   at the host console. Never obtain all trust inputs from the distribution
   account. On the installed test host run as root:

```sh
provision pair admin.pub publisher.pub "$trusted_digest" bundle.json
provision status
```

Pairing is one-time. Status checks signatures, expiry, installation scope
and ciphertext again. With a lost checkpoint, recover independently and
re-pair. Never reset it to accept an older snapshot.

## Change one deployment

An administrator can replace one synthetic grant or withdraw it using the
previous approval. Unchanged records are copied as ciphertext. A changed
assignment requires a fresh record. Withdraw before removing an assignment.

```sh
printf '%s' '{"archive":null}' |
  provision approve plan.json "$recipient" 2 admin approval.json >next.json
provision renew next.json admin.pub 2 publisher >next-bundle.json
```

Upload and read back the new bundle, then atomically rename it to
`bundle.json` in the paired reader's directory. The administrator can go
offline. The independent publisher can renew the same approval with a higher
generation until the 24-hour approval expires. Each index lasts at most one
hour. Schedule renewals well inside that window and keep clocks synchronized.

## Host distribution

For a local rehearsal use `provision receive next-bundle.json`. For automatic
retrieval provision a dedicated read-only SFTP directory for this installation
and authorize only its reader public key. As root set these two local files:

- `/etc/infrastructure/reader` contains a single `user@hostname` on port 22.
- `/etc/infrastructure/known_hosts` contains the independently verified server
  key in OpenSSH format.

The systemd timer starts after boot and every five minutes with jitter.
Run `systemctl start provision-pull` to request a check now. Inspect
`journalctl -u provision-pull` and `provision status`. No incoming SSH
listener is required on the host. The service skips pulls for unpaired or
offline-only installations. No hosted storage is configured by this repository.

## Trust and failure boundaries

The offline signature covers the complete test assignment, installation
recipient, revision, deadline and all encrypted grants. The separate online
signature covers the approval digest, generation and lease. Host checks
include the installed hostname, role, project, deployment, recipient,
protected volumes, grant bindings and unique credentials. Public metadata
includes deployment and service names. Keep the distribution directory private.

Only a complete verified snapshot replaces the root-only checkpoint, under
a lock and with file and directory sync. Higher generations may renew the
same approval. An altered approval also requires a higher revision. Exact
retries are safe. Malformed input, missing records, rollback and expired
leases cannot refresh authority. A disconnected host cannot discover a
withdrawal until its next pull. The prior snapshot can verify only until
its lease expires. Withdrawal cannot recall a downloaded credential. Fence
the old owner and revoke access separately before moving a deployment.

The design assumes a trusted host clock, local state, publisher and reviewed
admin input. Restoring an old disk image also rolls back local counters.
No external rollback witness, online GitHub signer or production secret
integration is enabled.
