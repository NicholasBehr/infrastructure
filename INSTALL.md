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
   Its gateway is `exit` with a 6 GiB SCSI root disk. Its Incus host is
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

Both roles use GPT, FAT32 and systemd-boot. Gateway uses a 512 MiB ESP and
ext4 root. Incus uses the plan's ESP size (256–8192 MiB) on each fast disk,
two mirrored pairs for `fast` and three-disk RAIDZ1 for `bulk`. It creates
`fast/host/{root,nix,persist}` mounted at `/`, `/nix` and `/persist`,
and reserves `fast/incus` and `bulk/incus`. The first ESP is authoritative.
Three additional copies are made at installation only. Automatic ESP
synchronization during upgrades and degraded boot remain unqualified.

The Incus installer generates a nonzero four-byte ID before creating pools.
NixOS's static host ID files are disabled. The target keeps the ID in
`/etc/hostid` and systemd-boot appends it locally to the initrd. The initrd
requires the ID before importing fast. The ID is public machine state,
outside the shared store closure. Never clone an installed disk as a new host.

The installed root is persistent. Hostname, networking, service provisioning,
Incus pool registration, trusted boot, recovery and activation of production
deployments are separate work. Neither role enrolls credentials or sets a
root password. Use the test VM agent for verification.
