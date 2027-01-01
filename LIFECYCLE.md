# Offline reference deployment

The disposable VM runs the same Rust controller for initial placement,
scheduled backup and root rotation. The outer harness supplies synthetic
credentials, an isolated publication and a local Borg relay. It checks the
remote endpoint and project before creating a VM and checks ownership and
attached disks before cleanup. Follow [the lab boundaries](AGENTS.md).

## Rotate and recover the offline fixture

Run these separately from the repository root with an enrolled test remote.

```sh
nix run --no-update-lock-file --max-jobs 1 --cores 1 path:.#infra-test -- native rotation
nix run --no-update-lock-file --max-jobs 1 --cores 1 path:.#infra-test -- native recovery
```

Rotation rejects damaged artifacts, verifies first placement in isolation
and requires a recovery pair before attaching the test bridge. A missing
publication must leave the guest untouched. A failed pre-backup must retain
the original plan. A fresh process resumes it, captures and verifies the
old pair, rebuilds the fenced guest and verifies the new pair before release.

Recovery uses a second VM, an independent vault fixture and a replacement
writer. It checks the original fingerprint and persistent bytes, then
requires a new backup and release authorization. The source VM is gone
before the replacement starts. This exercise does not authorize discarding
writes after a recovery point.

Use `native occupied` for the additional resource and boot trial checks.
Use `native multi` for concurrent upgrades, a shared writer slot and a two-guest boot trial.
Use `native host-gateway` for successive host upgrades on a single VM.
The [controller](FLEET.md#reconciliation-and-execution) and
[backup protocol](BACKUPS.md) describe the verification boundaries.

## Interrupted operations and recovery

Only a verified pre-backup or post-backup journal can resume automatically.
An unresolved mutation, mismatched binding, changed installation, unknown
guest or missing evidence requires inspection. Preserve journals, roots,
volume snapshots and recovery pairs. Hold the deployment before investigation.
Never clear an incident by deleting its marker. A host preparation marker
blocks further trials and reconciliation until its profile and boot entries
have been inspected. A rejected boot can retry the same signed selection
after fallback on a different boot.
