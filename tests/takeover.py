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
    vm.guest('test -z "$(wipefs -n /dev/sda)"; mkfs.ext4 -q /dev/sda; '
             'mkdir -p /mnt; mount /dev/sda /mnt; mkdir /mnt/test')
    for f in bundle.iterdir():
        vm.push(f, "/mnt/test/" + f.name)
    vm.push(plan, "/mnt/test/plan.json")
    vm.guest("cd /mnt/test; set -- /nix/store/*-kexec-tools-*/bin /nix/store/*-cpio-*/bin; "
             'test "$#" = 2; export PATH="$1:$2:$PATH"; sh ./takeover --boot-installer')
    vm.wait("test -f /run/plan.json")
    assert vm.inspect() == "Running"
    vm.guest('test -d /sys/firmware/efi; test -e /etc/infrastructure/system/init; '
             'if host-install /run/plan.json 2>/run/refusal; then exit 1; fi; '
             'grep -q "unused, writable whole disk" /run/refusal; '
             'mkdir -p /mnt; mount -o ro /dev/sda /mnt; cd /mnt/test; '
             'cmp plan.json /run/plan.json; sha256sum -c SHA256SUMS; cd /; umount /mnt')
    print("RAM boot, plan transfer and occupied-disk refusal passed", flush=True)
    # Only the synthetic filesystem created above on this isolated VM.
    assert vm.inspect() == "Running"
    vm.guest('wipefs -a /dev/sda; host-install /run/plan.json; '
             'if host-install /run/plan.json --apply-console vm 2>/run/refusal; then exit 1; fi; '
             'grep -q "interactive terminal" /run/refusal; test ! -e /run/host-install.started')
    # Drive passwd through a PTY without exposing its input in argv or test logs.
    vm.guest("""pw=$(head -c 32 /dev/urandom | base64)
    { until grep -qi 'new password:' /run/console; do sleep 1; done
      printf '%s\\n' "$pw"
      until grep -qi 'retype.*password:' /run/console; do sleep 1; done
      printf '%s\\n' "$pw"
    } | LC_ALL=C script -qefc 'host-install /run/plan.json --apply-console vm' /dev/null >/run/console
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
