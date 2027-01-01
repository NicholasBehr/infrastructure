# Deployment provisioning

The current test contract uses [signed public enrollments](FLEET.md) and
[direct delivery](ADMIN.md). The installed gateway and Incus roles initialize
a local Ed25519 identity through `provision-identity.service`. A reboot
checks the existing key pair. A reinstall creates a new installation.
Tailscale enrollment remains a [separate step](INSTALL.md#first-boot-and-enrollment).

The [SSH provisioning interface](ADMIN.md#provision-over-tailscale-ssh)
handles the first three steps for a disposable Incus installation and local
test provider. A root console pairs the signer once. Subsequent deliveries
use the unprivileged SSH account and the fixed host receiver.

## Initial enrollment

1. Review the Git inventory and pin the host public identity out of band.
2. Generate the deployment writer on that host. Verify its public pairing
   digest through the trusted administrative session.
3. Create the deployment repository, verify escrow and recover the Borg probe.
   Deliver the signed binding and verify the writer's receipt before authorizing
   it on the provider.
4. Sign the installation and deployment records. Publish reviewed state
   through the fleet protocol. Pin the initial publication independently.
5. For a new deployment, sign a first-install binding naming the installation
   and storage endpoint. The host records the newly created UUID and filesystem
   GUIDs after offline enrollment. For a restored deployment the registration
   must name the actual UUID and GUIDs. A missing guest cannot turn a restore
   into a new installation. See [initial placement](FLEET.md#initial-placement-and-release).

## Autonomous host reconciliation

`infra-host fleet` reports decisions. `infra-host reconcile` recomputes the
choice under lock on the isolated native host. The host uses its local writer
and stored checkpoint without a workstation renewal. No production timer
or live Git fetch is enabled. A missing mirror blocks new captures and
upgrades. A cached mirror alone cannot prove GitHub freshness.

## Withdrawal and replacement

Revoke the public assignment and disable the provider writer independently.
Fence the previous owner. Drain admitted commands before enabling a new
writer. Restore the witnessed image and data offline, then bind the fresh
installation and writer. Preserve the original repository and disaster record.
See [the recovery gate](BACKUPS.md#repeatable-native-harness).

## Retired interfaces

The public host image has no `pair`, `pull`, `receive`, `renew`, `publish` or
`reconcile` subcommand on `provision`. SFTP distribution, encrypted host grants
and expiring approval indexes remain in isolated compatibility tests. There
is no automatic conversion of an old checkpoint or in-flight journal.
