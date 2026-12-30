# Qualification ledger

This document separates demonstrated behavior from rollout requirements. All
machine tests below used the restricted Incus test project, isolated machines
and synthetic data. No hosted backup storage or production secrets were used.

## Baseline and build selection

The development baseline at `bce09b9` contained 12 commits beyond main.
The local catalog evaluated and the versions, inventory, targets, install,
bootstrap, admin, lifecycle, artifact-gateway, artifact-incus and
artifact-reference checks passed sequentially. Hosted results belong to
[the draft PR](https://github.com/NicholasBehr/infrastructure/pull/1).

A temporary copy of the baseline changed only fixture retention from seven to
eight daily points. The three artifact check derivations stayed identical.
Adding a probe to the shared host module changed both host derivations and
kept the reference derivation identical. The comparison measured build
selection, not cache transfer or wall-clock savings.

## Disposable storage recovery drill

1. Boot the Incus ISO twice on separate UEFI VMs with 2 CPUs, 3072 MiB RAM,
   a blank 12 GiB disk and no NIC. Install the single-disk test plan. Detach
   the medium and verify the installed closure on both boots. The source
   reported healthy ZFS storage, fast and bulk Incus datasets, active zram
   and disk swap. Both machines reported no failed systemd units.
2. Populate two dedicated test ZFS datasets with a random 1 MiB payload and
   markers. Snapshot each and change one live marker. Export full ZFS sends.
   These datasets were synthetic, outside the Incus-managed volume tree.
3. Provision the reference deployment, move the disposable encrypted repository
   and escrow out of the administrative ledger and use the test archive builder
   to store both real streams and both parts of the real reference image.
   Stage the point with `admin recover-point` using a trusted manifest digest.
   Reimport the escrowed Borg key independently of the embedded repository key.
4. Delete the disposable source VM. Receive the staged streams into new
   datasets on the second installation. Mount read-only with devices, exec
   and setuid disabled. Both snapshot GUIDs and the payload hash matched.
   The recovered marker contained the older snapshot value.
5. Import the staged image into the restricted outer test project. Its full
   fingerprint was `b7cfc0fd236446675d81cd41bb665f3078cd0c499397d36c809c0634b2a3cc9f`.
   Copy the recovered files into two fresh Incus volumes on an isolated
   container. Enroll a new synthetic reference credential and restart. Offline
   readiness succeeded and all three payload files compared byte-for-byte.
6. Remove the task-owned VMs, container, ISO, volumes and image. A final
   inventory check found no corresponding resources.

## Limits and remaining gates

The drill joined separate storage and guest tests manually. It did not run
the production runner against native Incus custom volumes, recreate a guest
inside the replacement host, preserve a real guest identity or perform network
release. The test manifest was constructed by the fixture. A production
escrow record and independent off-host trust record are still required.
The lifecycle check exercises the real Borg runner against simulated Incus and
ZFS commands. The admin check separately exercises restricted SSH writers,
offline key recovery and refusal of untrusted or corrupt recovery points.

No phase is promoted to production by these results. The next recovery gate
requires an integrated source capture, independent trusted point selection,
isolated import, ownership fencing, verified guest identity and a subsequent
backup. Further gates include hosted provider acceptance, physical hardware,
release signing, real service qualification and explicit cutover approval.
