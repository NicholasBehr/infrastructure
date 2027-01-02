# Offline host installation

This bootstrap installer is for **disposable x86_64 UEFI KVM/QEMU test VMs**
with Secure Boot disabled. ISO installation expects fresh disks. Console takeover
can replace an occupied disposable disk after explicit confirmation.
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

## Console takeover from Linux

A role has one installed closure. The ISO and the optional `incus-kexec`
or `gateway-kexec` bundle both carry it. The RAM installer takes over a
disposable x86_64 KVM/QEMU VM already booted via UEFI with Secure Boot off.
Use a trusted source OS with systemd, kexec-tools, GNU cpio, coreutils, util-linux, jq and iproute2.
Keep an independent graphical or serial console and a rescue boot available.
The handoff disconnects SSH. No provider API, remote login daemon, or
Tailscale credential is required to boot the installer.

Build on a trusted x86_64 Linux builder. From a clean checkout, copy the
bundle to a private writable directory on disk outside the checkout. The
RAM image is large. Avoid tmpfs and budget space for two copies plus the
build. For example, on the disposable source OS:

```sh
drv=$(nix path-info --derivation 'path:.#incus-kexec')
bundle=$(nix-store --realise --option max-jobs 1 --option cores 1 "$drv")
mkdir -m 700 /root/takeover
cp "$bundle"/* /root/takeover/
```

Place the selected host's public, single-disk test install projection at
`/root/takeover/plan.json`. Supply a whole disk by-id path and the uplink MAC
or set either field to `"auto"` in this source template. Automatic selection
requires exactly one fixed writable disk with a stable ID and, if requested,
one hardware uplink. Leave the MAC null for offline testing. IPv4 uses DHCP.
For IPv6 choose an explicit address and gateway, `"auto"` for router
advertisements, or `"discover"` to reuse a single stable global address and
default route. Discovery uses router advertisements when the current default
came from RA or there is no global address or default. It cannot infer an
unconfigured static allocation. Supply that explicitly. Review the resolved
settings before confirming. There is no provider metadata lookup.

Authenticate the bundle and source independently. Open the VM console and run
the following on the source system.

```sh
cd /root/takeover && ./takeover --boot-installer
```

The launcher checks its files, resolves the template and prints the public
plan. It appends a private staging copy of that plan to the RAM image and
pins its SHA-256 and the disk size in the kernel command line. These checks
detect changes in transit. They cannot authenticate an untrusted source OS.
If loading or shutdown fails, inspect `/sys/kernel/kexec_loaded` before
retrying. Never force a reboot with an unreviewed kernel staged.

In manual mode on tty1 the installer shows the disk layout and plan. If necessary, run
`host-install` without arguments from the RAM console to redisplay the prompt.
Type `ERASE` followed by a space and the displayed eight hex digits only
after verifying the target. Any other answer cancels before writes. Until
confirmation a normal firmware reboot can return to the old OS. The installer
rechecks the plan, disk and active uses before removing signatures and
partitioning. This is destructive and does not securely sanitize media.
A failure after confirmation requires inspection. Keep rescue access.

Set a new, unique local root password when prompted after the offline install.
Never put credentials in a plan. Reboot from disk and check
`systemctl status host-bootstrap`. The ISO commands above still refuse
occupied disks and never inherit the takeover permission.

### Operator-controlled Tailscale SSH

For shared-tailnet qualification, [test-tailnet.json](test-tailnet.json)
is an additive example for the operator's existing groups and tags.
Merge the one new tag owner into `tagOwners` and append each array's
entries to the corresponding array. Preserve every existing entry.
Review the entire policy for broader matching grants and require the
policy editor's network and SSH tests to pass. Tests assert behavior,
they do not enforce denials. Only infrastructure admins should be able
to initiate TCP 22 to the test tag. Give the test tag no source grants.
This isolates tailnet connectivity only. Separately restrict public
ingress and keep the out-of-band console available. Both test host
roles allow inbound UDP 41641 for direct Tailscale traffic. Allow the
same UDP port in any upstream firewall. Keep public TCP administration
ports closed. Check the actual path from a peer with `tailscale ping`.
The first packets can use DERP even when subsequent packets go direct.

Use `https://controlplane.tailscale.com` for hosted Tailscale. Never
authenticate an untagged personal device first or reuse a production
tag. Confirm that the login request is for the intended test deployment
with only `tag:infra-test-host`. Cancel unexpected requests. After the
trial remove the node from the admin console, including before reinstall.
Tagged device keys can outlive the test.

With the reviewed policy in place, run
`host-bootstrap login-ssh DEPLOYMENT_ID` at that console. Approve the
login privately in the intended account. New installer builds request a
compact QR code alongside the login URL on the attached console. Scan
it with a trusted device and check the destination before approving.
Keep both the code and the URL out of screenshots and logs. No auth
key is needed in cloud-init. The separate signer comparison still applies.
This opts in to
Tailscale SSH on the installed node. It does not enable public OpenSSH.
The client checks the control URL, hostname, running state, SSH preference
and node ID. It requires exactly the test tag before enabling SSH and
attempts to disconnect on verification failure. The local `admin` user
has no sudo grant. Only manual installations have a console password for root operations. Verify `host-bootstrap status` and a separate SSH login from
the authorized Mac as `admin` before closing the console. A running node alone does
not prove the tailnet permits login. Keep the existing piped `enroll`
path for noninteractive enrollment without SSH.

### Offline takeover rehearsal

Run `python3 -B tests/takeover.py` from the repository root with the
restricted lab-test enrollment. It uses the shared native fixture, two
sequential networkless 4 GiB VMs with synthetic occupied disks. The
first exercises unattended takeover, disk reboot, locked root and the
enrollment console without a login. The second exercises manual takeover. It checks RAM boot,
unchanged plan and disk contents, refusal of an occupied disk and a
noninteractive password prompt, then installs with a random console
password and boots from disk. It checks for an unprivileged admin account,
inactive public SSH and no existing enrollment. This does not exercise a
cloud provider, DHCP, live policy evaluation or Tailscale login.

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
The installer creates these boot datasets without ZFS encryption. Early
pool import has an empty dataset key list. This keeps ephemeral backup
staging keys out of the boot path. If a boot dataset ever needs native
encryption, declare its key source and include that dataset explicitly
before deploying such a layout. Disk swap encryption is independent.

The logical fast pool maps to `system/incus/fast`. Bulk maps to
`system/incus/bulk` on one disk or `bulk/incus/bulk` on dedicated disks.
The single-disk parent quota limits aggregate use. Both inventory budgets
must fit together. The mapping in `/etc/infrastructure/pools` is used for automatic
Incus registration on first boot.
Older dedicated test hosts using `bulk/incus` need a fresh test install.
Bootstrap will not rename, destroy or adopt an existing deployment.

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

The installed root is persistent. No root password is set. Use the test VM
agent for verification.

## First boot and enrollment

Regenerate the install projection before building a VM. It now includes
the inventory hostname, an optional `uplinkMac` and an optional
`controlServer`. Older plans fail validation. The installer records the
deployment and hostname outside the closure, and never accepts an auth key
in the plan. The installed role comes from the closure.

For a disposable network test, an inventory entry can include these options.

```nix
hostname = "lab-exit";
install.uplinkMac = "02:00:00:00:00:55";
install.controlServer = "https://control.lab.example";
```

The installer checks the MAC before partitioning. Only that adapter is
configured for IPv4 DHCP, with DHCP hostname replacement disabled. Both
settings default to null. Omit the MAC on isolated VMs. The shipped test
fixtures use a loopback Headscale endpoint on port 8080, the only permitted
HTTP endpoint. Run it inside the disposable VM before enrollment. No control
server or credential is bundled with the target. Use only operator-owned
synthetic test infrastructure.

### Optional dual stack

Keep `install.uplinkMac` and choose one IPv6 policy. Omit `install.ipv6` to
preserve IPv4-only uplink configuration. Set `install.ipv6 = "auto";` for
router advertisements and SLAAC on a trusted network. This mode ignores
advertised DNS servers and search domains. It cannot discover a routed
allocation on a network without advertisements.

For a static assignment, use the provider's assigned address and next hop.
The following example uses documentation space.

```nix
install.ipv6 = {
  address = "2001:db8:1234::1/64";
  gateway = "fe80::1";
};
```

Before takeover, inspect `ip -6 addr show scope global` and
`ip -6 route show default` on the source OS. Confirm the permanent address,
prefix and on-link gateway against the allocation. Avoid copying temporary
addresses or assuming that every provider uses the same gateway.

The installer validates the setting before disk changes. The local
`/etc/infrastructure/ipv6` file contains either `auto` or the CIDR and
gateway separated by a space. At boot `host-network` renders a networkd
drop-in under `/run` for the MAC-matched uplink. The IPv4 DHCP configuration
stays intact. Older generations without the renderer ignore the setting.
A closure upgrade alone does not update this host-local input. Verify
`ip -6 address show scope global`, `ip -6 route show default` and an external
IPv6 connection before confirming a trial boot.

### Local preparation

At each boot, `host-bootstrap.service` checks the test deployment, role and
running hostname. Incus hosts wait for their local daemon and check both ZFS
GUIDs and their expected dataset mappings. They register missing pools and
create the local `test` project. Matching pools are left intact. A conflicting
driver or source, changed GUID, or missing registration with existing child
datasets stops the operation. There is no destructive repair. After inspecting
a failure, run `systemctl restart host-bootstrap` and check
`journalctl -u host-bootstrap`. Registration is sequential, so a partial run
can leave a valid first pool. Guest services are not started by this step.

Enrollment is an explicit one-time action after local bootstrap. On the
installed test host, pipe a fresh one-use auth key directly from a trusted
credential provider into `host-bootstrap enroll DEPLOYMENT_ID` as root. Do not
put it in an argument, environment variable, Nix expression or inventory file.
For example, on the disposable gateway with an isolated Headscale controller
and synthetic user 1, the command is

```sh
headscale preauthkeys create --user 1 --expiration 5m | host-bootstrap enroll exit
host-bootstrap status
```

The CLI checks the selected host ID, passes stdin to Tailscale, verifies
the control URL and running hostname and records the node ID under
`/var/lib/host-bootstrap`. A repeat call verifies the existing node. Tailscaled
retains its local identity across reboot. A lost identity with a recorded
node ID requires review. On reinstall, revoke the previous node and enroll
afresh. Host readiness and enrollment are independent. A successful local
bootstrap does not imply network access or authorization to deploy.

This step does not advertise exit routes, expose the Incus API, sign
provisioning records, enroll Secure Boot keys or restore existing pools.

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

### Bootstrap acceptance

For the offline enrollment test, use the [loopback fixture](tests/fixtures/headscale.yaml)
inside each disposable test VM. Stage Headscale from the pinned nixpkgs outside
the host image. Create the private directory `/var/lib/hb-test` and run
`headscale -c /etc/headscale/config.yaml serve` with the fixture at that path.
Create a synthetic user with `headscale users create fixture`. Use its numeric
ID in the key pipeline above. An isolated dummy link with a synthetic IPv4
address lets Tailscale detect connectivity without a WAN route. The controller
and node must be on the same test VM for this fixture.

In local acceptance both roles enrolled, and the single-disk host reconnected
after reboot with no new key. The two Incus layouts each accepted a 32 MiB
custom volume on both pools. Restarting bootstrap retained the volumes.
Changing the recorded dataset GUID or Tailscale node ID caused verification to
fail. The separate DHCP test used a private veth pair and a synthetic server
in a separate network namespace. CI checks inventory and pool response
validation. It does not start VMs or contact a controller.

### Isolated host boot trials

The [host trial inventory](inventory/host-trial.nix) declares a separate,
empty test installation for each role. Run these scenarios sequentially
with the restricted test enrollment on a trusted checkout.

```sh
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native host-gateway
nix run --max-jobs 1 --cores 1 path:.#infra-test -- native host-incus
```

The [fixture](tests/native-host.py) imports a candidate closure into the
test VM's Nix store and pairs a signed fleet containing both inspected
builds. The native-only host worker accepts a patch for the paired role,
checks for undeclared guests and unresolved operations, then verifies the
existing boot profile. It builds both boot entries with the old system
still selected and arms the candidate once via systemd-boot.

The first trial withholds the signed mirror. The candidate must reject
promotion and reboot into the original generation. After restoring the
mirror, the fixture explicitly retries the same transition. The host
reboots itself and rechecks the signed selection, installation identity,
bootstrap, swap and EFI storage before selecting the candidate as the
persistent default. A subsequent reboot checks the selected closure and
installation key. Inspect `journalctl -u host-trial` and the trial records
in `/var/lib/infrastructure-lifecycle` before attempting a retry.

For an occupied Incus VM run `nix run path:.#infra-test -- native occupied`.
This extends the rotation scenario with one enrolled reference guest.
The fixture switches from the disposable loopback server to a signed
local publication for boot. The worker locks the controller, deployment
and instance in order. It requires any existing upgrade journal to be committed, matching protected
volumes and the latest verified recovery point, an active enrollment, a current release and a
healthy guest. An upgrade hold blocks draining. The worker records the
binding and stops the guest gracefully with autostart retained. A pending
trial blocks competing captures and reconciliation. Promotion requires
the same binding and a healthy guest after Incus autostart.

The gateway rehearsal follows the retry with two more signed patches.
Each promotion selects the profile generation that actually booted. A
preparation marker precedes profile changes and blocks guest operations
after an interruption. The test covers userspace health failure. A boot hang before systemd runs still needs an external reset.
The previous entry remains available from the boot menu. For two enrolled reference guests run
`nix run path:.#infra-test -- native multi`. The controller locks deployments
in name order and validates the entire set before draining any guest. It
checks each recovery binding again before promotion. A missing guest, an
extra guest, a substituted point or a hold blocks the trial.
Remote cache transport, Secure Boot and physical firmware require
separate qualification.

## Pinned launcher

Use the [release staging and verification procedure](DISTRIBUTION.md#pinned-takeover)
first. The launcher runs on x86_64 Linux without Nix. A working system
curl and trusted CA store are required for online retrieval. Run as root
from the same private directory with the same pin and reviewed test plan.

```sh
./infra-install boot "$pin" @plan.json
```

This requests kexec and disconnects the shell. On a disposable Debian VM
only, append `--prepare-debian` to allow apt to install missing tools.
Append `--offline /absolute/mirror` for local parts. Omit the apt option
for a completely offline machine. For a disposable trial, replacing
`@plan.json` with a lowercase host ID requests discovery of the single
disk, uplink and IPv6 configuration. The defaults reserve 1 GiB for EFI,
4 GiB for swap and 48 GiB shared guest space on Incus. Supply a plan for
other sizes or explicit addressing. The launcher accepts only single-disk
test plans matching the pinned role. Keep console access throughout.
Review the resolved plan and confirm erasure locally before installation.
Retain the existing separate pairing and Tailscale approval steps.

## Unattended disposable VM

**This option authorizes erasure at launch.** Use only on a newly created
disposable test VM with a trusted source OS, one fixed disk, working UEFI
and kexec, Secure Boot disabled and independent rescue access. Rebuilding
an occupied installation requires separate authorization. Never attach
data disks or reuse destructive user data on an existing machine.

Use an independently reviewed launcher and matching bundle built with
unattended support. The earlier public release at `563c1e9` supports manual
takeover only. For cloud-init on Debian with curl and CA certificates,
copy [this cloud-config](examples/incus-test.cloud-init.yaml) and fill in
the expected short hostname. Check both embedded digests against the
independent release record before use.
Supply it only when creating the VM. The hostname must already match
when cloud-init runs the command. The template refuses to reuse its
staging directory. It contains no authentication material. Keep all
private keys, password hashes and Tailscale tokens out of user data.

For an interactive launch from a verified private working directory,
the equivalent command after verifying the launcher is

```sh
./infra-install boot "$pin" "$host" --unattended --prepare-debian
```

The launcher resolves the disk by ID and discovers the uplink and IPv6
settings. The installer checks the explicit erase flag against the plan
digest, verifies disk size and use, rechecks the target, installs the
system and reboots. The flag belongs only to this RAM boot. It grants
no recurring authority. An error after the first write requires inspection
from the live console or rescue system. Never repeat the launch blindly.

### First boot

The installed root account is locked. There is no generated, shared or
inherited root password. The admin account has no sudo access. Use the
provider's rescue environment for privileged repair. For a fresh test
host where a local root shell is required, use manual takeover instead.

Installation ends at the restricted tty1 enrollment prompt. Press Enter
to start the [Tailscale approval](#operator-controlled-tailscale-ssh).
After checking the node and its isolated tag, use the Mac to test access
and send only the administrator's public key.

```sh
ssh "admin@$host" 'hostname; id'
ssh-keygen -lf admin.pub
ssh "admin@$host" 'umask 077; cat > signer.pub' < admin.pub
```

At the console press Enter to display the fingerprint. Only if it matches
the Mac, type `PAIR`. Retain the installation pin privately. The console
does not run commands supplied by the SSH user. If the node identity
is lost or the signer is wrong, inspect it via rescue before re-enrollment.
