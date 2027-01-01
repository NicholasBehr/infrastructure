"""Offline, disposable test of the admin SSH client and real systemd receiver."""
import json
import os
from pathlib import Path
import sys
import tempfile

from native import VM, run, ROOT
from takeover import build


def qualify(vm, admin):
    assert vm.inspect() == "Running"
    vm.guest("""systemctl is-active infra-provision.socket
    test "$(stat -c %U:%a /run/infra-provision.sock)" = admin:600
    test "$(id -Gn admin)" = users
    test ! -e /etc/infrastructure/backup-admin.pub
    if runuser -u admin -- cat /var/lib/host-provision/keys/reader >/dev/null 2>&1; then exit 1; fi
    """)
    vm.tools(admin)
    paths = run("nix-store", "-qR", admin).decode().splitlines()
    ssh = next(p for p in paths if Path(p, "bin/sshd").is_file())
    age = next(p for p in paths if Path(p, "bin/age-keygen").is_file())
    vm.push(ROOT / "tests/mock_vault.py", "/root/mock_vault.py")
    plan = {"schema": 1, "id": "vm", "project": "test", "system": "incus",
            "hostname": "localhost", "guests": {"reference-01": {"service": "reference", "protected": ["persist"]}}}
    Path("inventory").write_text(json.dumps({"vm": {"provisioning": plan}}))
    vm.push("inventory", "/root/inventory")
    prefix = f"cd /root; export PATH={admin}/bin:{ssh}/bin:{age}/bin:$PWD:$PATH; "
    # Simulate transport only inside this networkless VM. The service image
    # itself never enables OpenSSH. Use a non-password hash for key-only login.
    vm.guest(prefix + f"{sys.executable} -c 'import mock_vault; mock_vault.install()'; " + """
    umask 077
    mkdir -p .ssh /run/sshd
    getent passwd sshd >/dev/null || useradd -r -d /var/empty sshd
    usermod -p '*' admin
    for k in signer wrong host .ssh/id_ed25519; do
      ssh-keygen -q -t ed25519 -N '' -f "$k"
    done
    printf 'localhost ' >.ssh/known_hosts
    cat host.pub >>.ssh/known_hosts
    cp .ssh/id_ed25519.pub /run/test-authorized
    chmod 644 /run/test-authorized
    age-keygen -o recovery 2>/dev/null
    infra init state recovery signer --test-vault vvvvvvvvvvvvvvvvvvvvvvvvvv
    touch ack
    """ + f"""{ssh}/bin/sshd -f /dev/null -h /root/host -o ListenAddress=127.0.0.1 \\
        -o AuthorizedKeysFile=/run/test-authorized -o AllowUsers=admin \\
        -o PasswordAuthentication=no -o DisableForwarding=yes -o PermitRootLogin=no
    ssh -T -F /dev/null -oBatchMode=yes -oStrictHostKeyChecking=yes admin@localhost 'test "$(id -un)" = admin'
    """)
    print("loopback SSH and unprivileged account verified", flush=True)
    vm.guest(prefix + """
    cmd() { infra provision-ssh state inventory signer vm reference-01 "$1"; }
    pin=$(sha256sum /var/lib/host-provision/keys/reader.pub | cut -d' ' -f1)
    if cmd "$pin"; then exit 1; fi
    printf 'PAIR\\n' | script -qec 'provision trust <wrong.pub' /dev/null >/dev/null
    if cmd "$pin"; then exit 1; fi
    if printf 'PAIR\\n' | script -qec 'provision trust <signer.pub' /dev/null >/dev/null; then exit 1; fi
    cmp <(cut -d' ' -f1,2 wrong.pub) /etc/infrastructure/backup-admin.pub
    rm /etc/infrastructure/backup-admin.pub
    printf 'PAIR\\n' | script -qec 'provision trust <signer.pub' /dev/null >/dev/null
    if cmd "$(printf '%064d' 0)"; then exit 1; fi
    test ! -e /var/lib/host-provision/writers/reference-01
    test ! -e vault.json
    cmd "$pin" > receipt
    cmd "$pin" > retry
    cmp receipt retry
    dir=/var/lib/host-provision/writers/reference-01
    test "$(stat -c %U:%a $dir/writer)" = root:600
    test "$(stat -c %U:%a $dir/binding)" = root:600
    for file in writer binding; do
        if runuser -u admin -- cat "$dir/$file" >/dev/null 2>&1; then exit 1; fi
    done
    if runuser -u admin -- sudo -n true 2>/dev/null; then exit 1; fi
    grep -q 'serve-writer' state/authorized_keys
    """)
    print("untrusted signer, wrong pin, private writer, receipt and retry passed", flush=True)


def placement(vm, controller, receipt):
    image = json.loads(receipt.read_bytes())
    manifest = ROOT / "packages/lifecycle/src/reference.json"
    plan = json.loads(manifest.read_bytes())
    assert image["incusFingerprint"] == plan["release"]["image"]
    vm.push(controller / "bin/lifecycle", "/root/controller")
    vm.push(manifest, "/root/plan")
    for name in ("metadata.tar.xz", "rootfs.tar.xz"):
        vm.push(Path(image["artifact"]) / name, "/root/" + name)
    receipt = json.loads(vm.guest("cat /root/receipt", read_only=True))
    pin = vm.guest("sha256sum /var/lib/host-provision/keys/reader.pub", read_only=True).split()[0].decode()
    intent = json.dumps(["vm", pin, receipt["repository"], receipt["writer"]], separators=(",", ":"))[:-1] + "," + manifest.read_text() + "]"
    vm.guest("cd /root; chmod 700 controller; cat > intent", input=intent.encode())
    vm.guest("""cd /root
    ssh-keygen -Y sign -f wrong -n infrastructure-test-first-install-v1 < intent > bad
    if ./controller install < bad; then exit 1; fi
    test ! -e /var/lib/infrastructure-lifecycle/controller
    ssh-keygen -Y sign -f signer -n infrastructure-test-first-install-v1 < intent > sig
    cp metadata.tar.xz original
    echo damaged >metadata.tar.xz
    ./controller install < sig
    """)
    base = "/var/lib/infrastructure-lifecycle"
    record = base + "/reference-01/placement/identity.json"
    vm.wait("systemctl is-failed infra-reconcile.service")
    vm.guest(f"""test ! -e {record}
    test -z "$(incus list local: --project test -c n --format csv)"
    cp /root/original {base}/reference/metadata.tar.xz
    systemctl reset-failed infra-reconcile.service
    systemctl start infra-reconcile.service || {{ journalctl -u infra-reconcile -n 20 >&2; exit 1; }}""")
    facts = vm.guest("cat " + record, read_only=True)
    vm.guest("systemctl start infra-reconcile.service")
    assert vm.guest("cat " + record, read_only=True) == facts
    print("rejected wrong signature and damaged image, placed and verified isolated reference", flush=True)
    assert vm.inspect() == "Running"
    vm.outer("restart", vm.vm, "--timeout", "120")
    vm.wait("systemctl is-active infra-reconcile.timer && incus exec local:reference-01 --project test -T -- /run/current-system/sw/bin/systemctl is-active reference.service")
    vm.guest("systemctl start infra-reconcile.service")
    assert vm.guest("cat " + record, read_only=True) == facts
    vm.guest(f"""systemctl stop infra-reconcile.timer
    incus stop local:reference-01 --project test
    mv {record} /root/previous
    if {base}/controller reconcile; then exit 1; fi
    test ! -e {record}""")
    print("reboot preserved identity and persistence, refused incomplete placement", flush=True)


if __name__ == "__main__":
    iso = build("incus-iso") / "iso/incus-installer.iso"
    plan = json.loads((build("checks.x86_64-linux.install") / "single.json").read_bytes())
    admin = build("admin")
    controller = build("reference-controller")
    receipt = build("checks.x86_64-linux.artifact-reference")
    with tempfile.TemporaryDirectory() as tmp:
        os.chdir(tmp)
        with VM().create(iso) as vm:
            vm.install(plan)
            qualify(vm, admin)
            placement(vm, controller, receipt)
