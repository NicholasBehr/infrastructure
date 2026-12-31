# Deployment provisioning

The current test contract uses [signed public enrollments](FLEET.md) and
[direct delivery](ADMIN.md). The installed gateway and Incus roles initialize
a local Ed25519 identity through `provision-identity.service`. A reboot
checks the existing key pair. A reinstall creates a new installation.
Tailscale enrollment remains a [separate step](INSTALL.md#first-boot-and-enrollment).

## Initial enrollment

1. Review the Git inventory and pin the host public identity out of band.
2. Generate the deployment writer on that host. Verify its public pairing
   digest through the trusted administrative session.
3. Create the deployment repository, verify escrow and recover the Borg probe.
   Deliver the signed binding and verify the writer's receipt before authorizing
   it on the provider.
4. Sign the installation and deployment records. Publish reviewed state
   through the fleet protocol. Pin the initial publication independently.
5. Bind the live instance UUID, filesystem GUIDs and storage endpoint to the
   deployment. The native runner compares the signed registry and active
   enrollment before opening Borg or rotating the root.

## Autonomous host reconciliation

`infra-host fleet` reports decisions. `infra-host reconcile demo` recomputes the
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
