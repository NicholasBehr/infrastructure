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


def upgrade(vm, controller, candidate, record, facts):
    manifest = ROOT / "packages/lifecycle/src/reference-patch.json"
    image = json.loads(candidate.read_bytes())
    patch = json.loads(manifest.read_bytes())
    assert image["incusFingerprint"] == patch["release"]["image"]
    assert image["metadataSha256"] == patch["metadata"]
    assert image["rootfsSha256"] == patch["rootfs"]
    base = "/var/lib/infrastructure-lifecycle"
    path = base + "/reference/patch"
    journal = base + "/reference-01/current.json"
    vm.guest(f"systemctl stop infra-reconcile.timer; systemctl start infra-reconcile.service; mkdir {path}")
    vm.push(controller / "bin/lifecycle", "/root/upgrade")
    vm.push(manifest, "/root/patch")
    vm.push(Path(image["artifact"]) / "metadata.tar.xz", path + "/metadata.tar.xz")
    vm.guest(f"""cd /root
    chmod 700 upgrade
    if ./upgrade enable-patch < sig; then exit 1; fi
    test ! -e {base}/reference/patch.sig
    test {base}/controller -ef {base}/reference/controller
    {{ printf '["%s",' "$(sha256sum sig | cut -d' ' -f1)"; cat patch; printf ']'; }} |
      ssh-keygen -Y sign -f signer -n infrastructure-test-reference-patch-v1 > patch.sig
    ./upgrade enable-patch < patch.sig
    cmp upgrade {base}/controller
    if systemctl start infra-reconcile.service; then exit 1; fi
    test ! -e {journal}
    test "$(incus config get local:reference-01 user.infrastructure.version --project test)" = 1.0.0
    incus exec local:reference-01 --project test -T -- /run/current-system/sw/bin/systemctl is-active reference.service
    systemctl reset-failed infra-reconcile.service
    """)
    print("rejected first-install signature and incomplete patch without downtime", flush=True)
    vm.push(Path(image["artifact"]) / "rootfs.tar.xz", path + "/rootfs.tar.xz")
    vm.guest(f"""zfs set quota=3G system/incus
    if systemctl start infra-reconcile.service; then exit 1; fi
    journalctl -u infra-reconcile -n 10 --no-pager | grep 'insufficient fast capacity'
    test ! -e {journal}
    incus exec local:reference-01 --project test -T -- /run/current-system/sw/bin/systemctl is-active reference.service
    zfs set quota=8G system/incus
    systemctl reset-failed infra-reconcile.service
    systemctl start infra-reconcile.timer""")
    print("refused insufficient root capacity before shutdown", flush=True)
    vm.wait(f"grep -q Committed {journal} || systemctl is-failed infra-reconcile.service")
    vm.guest(f"""grep -q Committed {journal} || {{ journalctl -u infra-reconcile -u incus -n 32 >&2; zfs list -r system/incus >&2; exit 1; }}
    test "$(incus config get local:reference-01 user.infrastructure.version --project test)" = 1.0.1
    incus exec local:reference-01 --project test -T -- /run/current-system/sw/bin/cat /etc/reference-generation | grep -x candidate
    """)
    assert vm.guest("cat " + record, read_only=True) == facts
    committed = vm.guest("cat " + journal, read_only=True)
    assert json.loads(committed)["snapshots"]["persist"] > 0
    vm.guest(f"""systemctl stop infra-reconcile.timer
    # Reproduce a slow prerequisite without relying on boot timing.
    systemctl stop provision-identity.service
    mkdir -p /run/systemd/system/provision-identity.service.d
    printf '%s\\n' '[Service]' 'ExecStartPre=/run/current-system/sw/bin/sleep 3' > /run/systemd/system/provision-identity.service.d/delay.conf
    systemctl daemon-reload
    systemctl start infra-reconcile.service
    systemctl is-active provision-identity.service
    systemctl show infra-reconcile.service -p After --value | grep -wF provision-identity.service
    if /root/upgrade enable-patch </root/patch.sig; then exit 1; fi
    cp {journal} /root/committed
    sed -i s/Committed/Rebuilding/ {journal}
    if {base}/controller reconcile; then exit 1; fi
    grep -q Rebuilding {journal}
    mv /root/committed {journal}
    systemctl start infra-reconcile.timer""")
    assert vm.guest("cat " + journal, read_only=True) == committed
    print("timer upgraded isolated root, retained snapshot and identity, refused replay and interrupted journal", flush=True)


def placement(vm, controller, receipt, candidate, capture=None):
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
    Path("intent").write_bytes(intent.encode())
    vm.push("intent", "/root/intent")
    vm.guest("chmod 700 /root/controller")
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
    upgrade(vm, controller, candidate, record, facts)
    vm.outer("restart", vm.vm, "--timeout", "120")
    vm.wait("systemctl is-active infra-reconcile.timer && incus exec local:reference-01 --project test -T -- /run/current-system/sw/bin/systemctl is-active reference.service")
    vm.guest("""systemctl start infra-reconcile.service
    journalctl -b -u infra-reconcile --no-pager > /run/reconcile-boot.log
    grep -q 'offline healthy' /run/reconcile-boot.log
    if grep -q 'host preparation incomplete' /run/reconcile-boot.log; then exit 1; fi""")
    assert vm.guest("cat " + record, read_only=True) == facts
    if capture:
        capture(vm)
    vm.guest(f"""systemctl stop infra-reconcile.timer
    incus stop local:reference-01 --project test
    mv {record} /root/previous
    if {base}/controller reconcile; then exit 1; fi
    test ! -e {record}""")
    print("reboot preserved identity and persistence, refused incomplete placement", flush=True)


def rehearse(provider=None):
    iso = build("incus-iso") / "iso/incus-installer.iso"
    plan = json.loads((build("checks.x86_64-linux.install") / "single.json").read_bytes())
    plan["storage"]["sharedMiB"] = 8192
    admin = build("admin")
    controller = build("reference-controller")
    receipt = build("checks.x86_64-linux.artifact-reference")
    candidate = build("lab-candidate-check")
    import paired_backup as backup
    if provider is None:
        paths = run("nix-store", "-qR", build("infra-test")).decode().splitlines()
        wrapper = next(Path(p, "lib/libnss_wrapper.so") for p in paths if Path(p, "lib/libnss_wrapper.so").exists())
        def provider(vm, escrow):
            backup.local_capture(vm, escrow, admin, wrapper)
    def capture(vm):
        nonlocal proof, receipt_state
        proof = backup.setup(vm, controller)
        provider(vm, proof[0])
        receipt_state = backup.completed(vm, proof)
    proof = receipt_state = None
    with tempfile.TemporaryDirectory() as tmp:
        os.chdir(tmp)
        with VM().create(iso) as vm:
            vm.install(plan)
            qualify(vm, admin)
            placement(vm, controller, receipt, candidate, capture)
        backup.recover(vm, iso, plan, admin, proof, receipt_state)


if __name__ == "__main__":
    rehearse()
