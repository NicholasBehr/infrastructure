# Disposable qualification harness

Run from a trusted x86_64 Linux checkout with a parent commit. Use the
operator-enrolled `lab-test:` remote in project `test` for native work.
Run as an unprivileged user. Native scenarios can create and remove VMs
and ISO volumes. Pull request validation should use only `local` on a
runner without lab access.

## Focused checks

```sh
nix run --max-jobs 1 --cores 1 path:.#infra-test -- local admin
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native takeover
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native paired
```

Use `native` while developing. Each invocation runs exactly the named
scenario. The old no-argument takeover and socket test scripts forward to
these commands. Both use the inspected Incus installer, single-disk test
plan and [shared fixture](tests/native.py). The driver resolves each
required build once per invocation, holds temporary Nix GC roots until
the run exits and releases the evaluator before realization.

## Sequential acceptance

Run only relevant gates where previous evidence remains valid. A clean
commit is required for reusable results. With no gate names, acceptance
runs the full matrix below, sequentially. A selected subset runs in the
given order. Select only `local` to avoid VM operations.

```sh
nix run --max-jobs 1 --cores 1 path:.#infra-test -- acceptance local takeover paired
nix run --max-jobs 1 --cores 1 path:.#infra-test -- acceptance
```

| Gate | Evidence |
| --- | --- |
| `local` | Catalog, contract checks, inspected artifacts, offline staging and verification of both installer roles, and isolated cache rehearsal |
| `takeover` | [Installer](INSTALL.md#offline-takeover-rehearsal), refusal paths, manual and unattended disk replacement, locked root and enrollment console |
| `paired` | [SSH provisioning](ADMIN.md#direct-provisioning), patch, off-host capture, source loss, signed reconstruction, adoption and renewed capture |
| `selection` | Signed release selection and withdrawal |
| `occupied` | Rotation, interrupted admission, scheduled backups and occupied boot fallback |
| `multi` | Independent guest updates, contention on a single writer slot and occupied-host boot |
| `recovery`, `multi-recovery` | Fresh replacement with one or two deployments |
| `cross-host` | Concurrent writers, independent failure and recovery |
| `host-incus`, `host-gateway` | Host boot trials, fallback and promotion |
| `canary` | Populated application reconstruction and upgrade |

The smaller `install`, `backup` and `rotation` scenarios remain available
individually. Longer trials already include those stages. See
[scenario details](BACKUPS.md#repeatable-native-harness). Fixtures use
synthetic provider identities and local backup storage.

## Resuming a run

Acceptance uses an exclusive lock in `$XDG_STATE_HOME/infra-test`, defaulting
to `~/.local/state/infra-test`. Each successful gate records its commit,
start time, result and elapsed milliseconds, including build time. The
driver skips completed gates on this revision. It refuses a checkout
change across a gate. These files are local run records, never release
evidence. Keep the terminal output for individual timing measurements
and generated VM names. No raw command output enters the records.

A failed or interrupted gate leaves `pending.json` and blocks further
acceptance runs even on a new commit. Check for surviving processes,
operations and resources using the restricted test remote. Confirm owner,
project, UUID and attached devices before cleaning up only the identified
fixture. Stop on unexpected resources or enrollment changes. After resolving
the interruption, explicitly retry the pending gate, then rerun your selected
sequence. For example, if the pending gate was `paired`:

```sh
nix run --max-jobs 1 --cores 1 path:.#infra-test -- acceptance --retry paired
nix run --max-jobs 1 --cores 1 path:.#infra-test -- acceptance local takeover paired
```

The retry launches a fresh rehearsal. Never use a separate state directory
or a focused native run to bypass an unresolved operation.
