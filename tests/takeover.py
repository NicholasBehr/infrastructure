"""Opt-in, offline takeover of a newly allocated lab-test VM. Run at repo root."""
from pathlib import Path

from native import VM, run


def build(target):
    drv = run("nix", "path-info", "--derivation", "path:.#" + target).decode().strip()
    return Path(run("nix-store", "--realise", "--option", "max-jobs", "1",
                    "--option", "cores", "1", drv, timeout=1800).decode().strip())


def qualify(vm, bundle, plan):
    vm.outer("start", vm.vm)
    vm.wait("command -v host-install")
    assert vm.inspect() == "Running"
    vm.guest('test -z "$(wipefs -n /dev/sda)"; sgdisk -n1:0:0 /dev/sda; udevadm settle; mkfs.ext4 -q /dev/sda1; '
             'mkdir -p /mnt; mount -t ext4 /dev/sda1 /mnt; mkdir /mnt/test')
    for f in bundle.iterdir():
        vm.push(f, "/mnt/test/" + f.name)
    vm.push(plan, "/mnt/test/plan.json")
    vm.guest("""cd /mnt/test
    set -- /nix/store/*-kexec-tools-*/bin /nix/store/*-cpio-*/bin
    test "$#" = 2
    export PATH="$1:$2:$PATH"
    chmod 700 resolve
    if ./resolve rejected; then exit 1; fi
    jq '.storage.disk="auto"' plan.json > next
    mv next plan.json
    ./resolve expected
    sh ./takeover --boot-installer""")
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
    bundle = build("incus-kexec")
    iso = build("incus-iso") / "iso/incus-installer.iso"
    plan = build("checks.x86_64-linux.install") / "single.json"
    with VM().create(iso) as vm:
        qualify(vm, bundle, plan)
