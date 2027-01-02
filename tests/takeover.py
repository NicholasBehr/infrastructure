"""Opt-in, offline takeover of a newly allocated lab-test VM. Run at repo root."""
import json
import os
from pathlib import Path
import sys

from native import VM


def arguments(scenario):
    # Old script entry points delegate artifact resolution to the same Rust driver.
    if not __debug__ or os.getuid() == 0:
        raise ValueError("unprivileged fixture with assertions required")
    os.umask(0o077)
    if len(sys.argv) == 1:
        os.execlp("nix", "nix", "run", "--no-update-lock-file", "--max-jobs", "1",
                  "--cores", "1", "path:.#infra-test", "--", "native", scenario)
    host, install, *tools = map(Path, sys.argv[1:])
    iso, = (Path(json.loads(host.read_bytes())["artifact"]) / "iso").glob("*.iso")
    plan = json.loads((install / "single.json").read_bytes())
    assert plan["project"] == "test" and plan["id"] == "vm" and plan["system"] == "incus"
    return iso, install / "single.json", *tools


def qualify(vm, bundle, plan, launcher, unattended=False):
    if unattended:
        # Blank disk falls through to the ISO. The next firmware boot must
        # choose the installed disk without changing the VM or unplugging media.
        vm.outer("config", "device", "set", vm.vm, "root", "boot.priority=20")
    vm.outer("start", vm.vm)
    vm.wait("command -v host-install")
    assert vm.inspect() == "Running"
    vm.guest('test -z "$(wipefs -n /dev/sda)"; sgdisk -n1:0:0 /dev/sda; udevadm settle; mkfs.ext4 -q /dev/sda1; '
             'mkdir -p /mnt; mount -t ext4 /dev/sda1 /mnt; mkdir /mnt/test')
    for f in bundle.iterdir():
        vm.push(f, "/mnt/test/" + f.name)
    vm.push(plan, "/mnt/test/plan.json")
    vm.push(launcher, "/mnt/test/infra-install")
    boot = """
    if ./infra-install boot "$pin" @plan.json --unattended --offline mirror; then exit 1; fi
    test "$(cat /sys/kernel/kexec_loaded)" = 0
    jq '.controlServer="https://controlplane.tailscale.com"' plan.json > auto.json
    ./infra-install boot "$pin" @auto.json --unattended --offline mirror
    """ if unattended else """
    ./infra-install boot "$pin" @plan.json --offline mirror
    """
    vm.guest("""cd /mnt/test
    set -- /nix/store/*-kexec-tools-*/bin /nix/store/*-cpio-*/bin
    test "$#" = 2
    export PATH="$1:$2:$PATH"
    chmod 700 resolve
    if ./resolve rejected; then exit 1; fi
    jq '.storage.disk="auto"' plan.json > next
    mv next plan.json
    ./resolve expected
    chmod 700 infra-install
    mkdir mirror
    pin=$(./infra-install stage-installer . mirror)
    dir=mirror/kexec-$pin
    test ! -e "$dir/plan.json.000"
    test -s "$dir/initrd.001"
    mv "$dir/initrd.001" missing
    if ./infra-install verify-installer "$pin" @plan.json --offline mirror; then exit 1; fi
    test ! -e "kexec-cache-$pin/initrd"
    mv missing "$dir/initrd.001"
    ./infra-install verify-installer "$pin" @plan.json --offline mirror
    mv mirror offline
    """ + boot, timeout=240)
    if unattended:
        try:
            vm.wait("test -f /etc/infrastructure/unattended && systemctl is-active host-enrollment.service")
        except Exception:
            print(vm.guest("journalctl -b -u host-unattended -u host-enrollment -u host-bootstrap -n 16 --no-pager; cat /proc/cmdline", read_only=True), flush=True)
            raise
        assert vm.inspect() == "Running"
        vm.guest("""test "$(hostname)" = lab-virtual
        test "$(passwd -S root | cut -d ' ' -f2)" = L
        test "$(id -Gn admin)" = users
        test ! -e /var/lib/host-bootstrap/node
        test ! -e /etc/infrastructure/backup-admin.pub
        test "$(stat -c %U:%a /run/infra-remote.sock)" = admin:600
        if echo bad | runuser -u admin -- /run/current-system/sw/bin/infra remote-request install; then exit 1; fi
        test ! -e /var/lib/infrastructure-lifecycle/controller
        test ! -e /run/plan.json
        if systemctl is-active getty@tty1.service sshd.service; then exit 1; fi
        for unit in host-bootstrap provision-identity infra-provision.socket infra-remote.socket host-enrollment; do systemctl is-active "$unit"; done
        pid=$(systemctl show -p MainPID --value host-enrollment.service)
        test "$(readlink /proc/$pid/fd/0)" = /dev/tty1
        test "$(systemctl show -p NRestarts --value host-enrollment.service)" = 0
        test -z "$(systemctl --failed --no-legend)"
        """, read_only=True)
        print("unattended erase, disk reboot, locked root and tty1 enrollment passed", flush=True)
        return
    vm.wait("test -f /run/plan.json")
    assert vm.inspect() == "Running"
    vm.guest("""trap 'cat /run/refusal /run/cancel >&2 2>/dev/null || true' ERR
    test -d /sys/firmware/efi; test -e /etc/infrastructure/system/init
    if host-install /run/plan.json 2>/run/refusal; then exit 1; fi
    grep -q "unused, writable whole disk" /run/refusal
    mkdir -p /mnt; mount -t ext4 -o ro /dev/sda1 /mnt
    cmp /mnt/test/expected /run/plan.json
    (cd /mnt/test; sha256sum -c SHA256SUMS)
    if host-install 2>/run/refusal; then exit 1; fi
    grep -q 'mounted or missing' /run/refusal
    umount /mnt
    cp /run/plan.json /run/original
    echo >>/run/plan.json
    if host-install 2>/run/refusal; then exit 1; fi
    grep -q 'changed takeover plan' /run/refusal
    cp /run/original /run/plan.json
    if host-install 2>/run/refusal; then exit 1; fi
    grep -q 'interactive terminal' /run/refusal
    if printf 'NO\\n' | script -qefc host-install /dev/null >/run/cancel; then exit 1; fi
    grep -q 'cancelled before disk changes' /run/cancel
    test ! -e /run/host-install.started
    mount -t ext4 -o ro /dev/sda1 /mnt
    cmp /mnt/test/expected /run/plan.json
    umount /mnt""")
    print("verified RAM handoff, mounted disk, plan tamper, unattended and cancellation refusals", flush=True)
    assert vm.inspect() == "Running"
    vm.guest("""pw=$(head -c 32 /dev/urandom | base64)
    code=$(sha256sum /run/plan.json | cut -c1-8)
    wait_for_prompt() {
      for i in {1..210}; do
        if grep -q '^Error:' /run/console; then grep '^Error:' /run/console >&2; return 1; fi
        if grep -qi "$1" /run/console; then return 0; fi
        sleep 1
      done
      return 1
    }
    { printf 'ERASE %s\\n' "$code"
      wait_for_prompt 'new password:'
      printf '%s\\n' "$pw"
      wait_for_prompt 'retype.*password:'
      printf '%s\\n' "$pw"
    } | LC_ALL=C script -qefc host-install /dev/null >/run/console
    grep -q 'Installed vm' /run/console""", timeout=300)
    assert vm.inspect() == "Running"
    vm.outer("stop", vm.vm, "--timeout", "120")
    assert vm.inspect() == "Stopped"
    vm.outer("config", "device", "remove", vm.vm, "cdrom")
    vm.outer("start", vm.vm)
    vm.wait("systemctl is-active host-bootstrap")
    vm.guest('test "$(id -u admin)" -ne 0; test "$(id -Gn admin)" = users; '
             'test "$(passwd -S root | cut -d " " -f2)" = P; '
             'if systemctl is-active sshd; then exit 1; fi; '
             'test ! -e /var/lib/host-bootstrap/node')
    print("console password, disk boot and local bootstrap passed", flush=True)


if __name__ == "__main__":
    iso, plan, bundle, launcher = arguments("takeover")
    for unattended in (True, False):
        with VM().create(iso) as vm:
            qualify(vm, bundle, plan, launcher / "bin/infra-install", unattended)
