# Offline host installation

This bootstrap installer is for **disposable x86_64 UEFI KVM/QEMU test VMs**
with Secure Boot disabled, no network and only fresh test disks attached.
The virtualization check cannot prove who owns a machine. Never attach real
data. Signature checks cannot detect every form of raw data.

## Inputs and execution

1. Build the role ISO. The ISO contains one complete target system and
   a separate live environment. No repository or network access is needed
   at install time.

   ```sh
   drv=$(nix path-info --derivation path:.#incus-iso)
   nix-store --realise --option max-jobs 1 --option cores 1 "$drv"
   ```

2. Compile the inventory and serialize **only** the chosen host's
   `install` projection to JSON. The [test fixture](tests/install.nix)
   produces examples with `nix build path:.#checks.x86_64-linux.install`.
   Its gateway is `exit` with a 9 GiB SCSI root disk. Its single-disk Incus
   plan also uses 9 GiB. Its dedicated Incus host is
   `vm` with 6 GiB SCSI disks named root and d1 through d3, plus 1 GiB
   disks d4 through d6. Use the corresponding role ISO. Budget and service
   placement are outside the installer.
3. Boot the ISO on a trusted console. It logs in as root and never installs
   automatically. Supply the plan as a local file, for example by pushing
   it to `/run/plan.json` through the test VM agent. Inspect the resolved
   devices and system path with `host-install /run/plan.json`.
4. On the disposable Incus host VM run the following command. For the
   gateway replace `vm` with `exit`.

   ```sh
   host-install /run/plan.json --apply vm
   ```

5. Wait for the explicit success message. Power off, detach the ISO, boot
   from disk and compare `readlink -f /run/current-system` with the printed
   target. Check `cat /etc/infrastructure/deployment`, `systemctl --failed`
   and, on Incus, `hostid`, `zpool status` and the mounts below.

## Safety and storage

The [installer](packages/host-install/main.rs) requires a schema 1 test plan,
matching role and deployment ID. It checks all disks before writes, rejects
duplicate device numbers, partitions, known signatures, read-only devices
and insufficient capacity, then checks each device again before partitioning.
Only one apply attempt is allowed per live boot. The file is a trusted local
input, without signatures or provisioning credentials.

Installation is **not transactional**. A failure can leave formatted disks,
mounts or imported pools. Preserve the log, inspect the disposable VM and
start again with fresh test disks. There is no overwrite, automatic recovery,
pool adoption or forced import mode.

## Storage choices

The inventory now uses `install.storage` for both roles. Regenerate old test
plans. The old `gatewayDisk` and `zfs` fields and existing installations with
a pool named `fast` are incompatible with these test images.

```nix
# Single-disk Incus host with a 32 GiB shared guest allocation
install.storage = {
  layout = "single";
  disk = "/dev/vda";
  sharedMiB = 32768;
  swapSize = "2G";
  espSize = "1G";
};
```

Gateway accepts only `single`, omits `sharedMiB` and uses ext4 for root.
For dedicated Incus storage use `layout = "dedicated"`, four ordered
`fast` and three `bulk` by-id paths. Omit `disk` and `sharedMiB`. The
[fixtures](tests/deployment-contract/fixtures.nix) show the inventory format.

| Layout | EFI copies | Disk swap | Guest storage |
| --- | --- | --- | --- |
| Gateway | 1 | One encrypted partition | None |
| Incus single | 1 | One encrypted partition | Two datasets under one quota |
| Incus dedicated | 4 | Two encrypted RAID1 pairs | Two mirrors and a separate RAIDZ1 pool |

All system disks use GPT with EFI, swap and root or ZFS partitions in
that order. Bulk disks have only a ZFS partition. Sizes use M or G
(binary units). ESP size defaults to 1 GiB (256–8192 MiB). Swap defaults
to 16 GiB **total** (256 MiB–1 TiB, even MiB for mirrored layouts).
Preflight reserves 4096 MiB and partition overhead per system disk. Single
Incus additionally reserves the shared allocation plus 1/16 headroom.
This is a minimum check, not a guarantee that future generations fit.

Incus mounts `system/host/{root,nix,persist}` at `/`, `/nix`, `/persist`.
The logical fast pool maps to `system/incus/fast`. Bulk maps to
`system/incus/bulk` on one disk or `bulk/incus` on dedicated disks.
The single-disk parent quota limits aggregate use. Both inventory budgets
must fit together. The mapping in `/etc/infrastructure/pools` is for later
Incus registration. The installed daemon does not register these pools yet.

## Boot and swap

The installer records one pair of EFI and swap partition UUIDs per system
disk in `/etc/infrastructure/storage`. The primary ESP mounts at `/boot`.
Systemd-boot retains up to two generations. Every successful bootloader
update runs `host-storage sync` and checks replica contents by checksum,
excluding the machine-generated loader seed. Use `host-storage verify`
for a read-only check. Replicas are dedicated to this host and sync deletes
stale files. Updates are not atomic across disks. An error can leave partial
copies. A missing primary permits degraded boot from a surviving ESP,
but restore redundancy before updating. ZFS makes 60 discovery attempts for missing
members before attempting a degraded import.

Zram uses zstd, half of RAM up to 8 GiB, priority 100. The host-swap unit
activates disk swap at priority 10 with fresh random dm-crypt keys each
start. The two temporary RAID1 arrays pair system disks 0+1 and 2+3.
Members have no persistent MD metadata. If one is absent at boot, that
pair uses the surviving partition directly with fresh encryption and no
redundancy. Inspect `swapon --show`, `cat /proc/mdstat` and the host-swap
journal. Hibernation is unsupported.

The Incus installer generates a nonzero four-byte ID before creating pools.
NixOS's static host ID files are disabled. The target keeps the ID in
`/etc/hostid` and systemd-boot appends it locally to the initrd before
importing the system pool. Never clone an installed disk as a new host.

The installed root is persistent. Hostname, networking, service provisioning,
Incus pool registration, trusted boot, recovery and activation of production
deployments are separate work. Neither role enrolls credentials or sets a
root password. Use the test VM agent for verification.

## Disposable acceptance test

For a removable primary in the dedicated VM, leave the Incus root disk
blank and replace the fixture's first fast disk ID with the by-id path
for a separate 6 GiB disk called d0. Give d0 through d3 descending boot
priorities below the ISO. Confirm the four ESP partition IDs against
`bootctl status` and `/etc/infrastructure/storage`.

In the test run, a stale file on ESP1 made verification fail. Running
`/run/current-system/bin/switch-to-configuration boot` repaired the copy.
Marking d0's swap partition faulty left both swap devices active. After
powering off and detaching d0, firmware selected ESP1. The degraded system
pool imported in 186 seconds, the persistence marker survived and Incus
started. EFI verification correctly failed without the primary. This test
did not exercise swapping under memory pressure, replacing a failed disk
or switching between different NixOS generations.
