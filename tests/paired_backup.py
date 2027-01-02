"""Offline off-host Borg and fresh-host reconstruction for the paired reference guest."""
import hashlib
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile

from native import ROOT, VM, run

ID = "reference-01"
INSIDE = f"incus exec local:{ID} --project test -T -- /run/current-system/sw/bin/"
REPO = Path("provider/deployments") / ID / "repository"
BASE = "/var/lib/infrastructure-lifecycle"
JOURNALS = "/var/lib/incus-backup/journals"


def setup(vm, controller):
    vm.tools(controller)
    vm.guest("systemctl stop infra-reconcile.timer; systemctl start infra-reconcile.service")
    # The stand-in Mac created this tiny, encrypted, probe-only repository.
    # Transfer the seed before the first writer runs. Never merge two copies.
    seed = vm.guest(f"cd /root/state; tar cf - deployments/{ID}/repository", read_only=True)
    with tarfile.open(fileobj=io.BytesIO(seed)) as archive:
        archive.extractall("provider", filter="data")
    vault = json.loads(vm.guest("cat /root/vault.json", read_only=True))
    escrow = json.dumps(vault).encode()
    probe = vm.guest(f"cat {BASE}/{ID}/placement/probe", read_only=True)
    vm.guest(INSIDE + "dd if=/dev/urandom of=/persist/kept bs=1M count=2 status=none")
    checksum = vm.guest(INSIDE + "sha256sum /persist/kept", read_only=True)
    return escrow, probe, checksum


def permit(vm, escrow, key, account="fixture", prefix=""):
    guest = json.loads(vm.guest("incus list local: --project test --format json", read_only=True))
    row, = guest
    assert row["name"] == ID and row["project"] == "test"
    config = row["expanded_config"]
    body = json.dumps(dict(host=config["user.infrastructure.host"], deployment=ID, repository=next(f["value"] for f in json.loads(escrow)["fields"] if f["label"]=="repository"),
                           uuid=config["volatile.uuid"], image=config["volatile.base_image"],
                           server_key=" ".join(key.split()[:2]), account=account, prefix=prefix))
    if config["user.infrastructure.host"] == "peer":
        signature = sign(body, "infrastructure-test-reference-backup-v1")
    else:
        signature = vm.guest("ssh-keygen -Y sign -q -n infrastructure-test-reference-backup-v1 -f /root/signer",
                         input=body.encode()).decode()
    Path("permit").write_text(json.dumps(dict(body=body, signature=signature)))
    vm.push("permit", "/root/permit")


def local_capture(vm, escrow, admin, wrapper, *, schedule=None):
    paths = run("nix-store", "-qR", admin).decode().splitlines()
    ssh = next(Path(p, "bin") for p in paths if Path(p, "bin/sshd").exists())
    borg = next(Path(p, "bin/borg") for p in paths if Path(p, "bin/borg").exists())
    if not Path("server").exists():
        run(ssh/"ssh-keygen", "-qt", "ed25519", "-N", "", "-f", "server")
    writer = json.loads(vm.guest(f"cat /var/lib/host-provision/writers/{ID}/peer",read_only=True))["writer"]
    assert writer.startswith("ssh-ed25519 ") and len(writer.split()) == 2
    home = REPO.parents[2].absolute()
    (home/"authorized_keys").write_text(
        f'restrict,command="{borg} serve --append-only --restrict-to-repository {REPO.absolute()}" {writer}\n')
    Path("passwd").write_text(f"fixture:x:{os.getuid()}:{os.getgid()}::{home}:/run/current-system/sw/bin/bash\n")
    Path("group").write_text(f"fixture:x:{os.getgid()}:\n")
    Path("sshd.conf").write_text(f"""HostKey {Path('server').absolute()}
AuthorizedKeysFile {home}/authorized_keys
PasswordAuthentication no
KbdInteractiveAuthentication no
AuthenticationMethods publickey
AllowUsers fixture
UsePAM no
""")
    vm.push(ROOT/"tests/native-borg.py", "/run/native-borg.py")
    def relay(runner):
        subprocess.run([sys.executable, ROOT/"tests/native-borg.py", vm.vm, sys.executable,
                        runner, wrapper], check=True, timeout=600,
                       env=dict(os.environ, PATH=str(ssh)+":"+os.environ["PATH"]))

    if schedule is None:
        permit(vm, escrow, Path("server.pub").read_text())
        vm.guest("""cat >/run/controller <<'EOF'
#!/run/current-system/sw/bin/bash
exec /run/current-system/sw/bin/runuser -u admin -- /run/current-system/sw/bin/infra remote-request capture </root/permit
EOF
        chmod 700 /run/controller""")
        relay("/run/controller")
        vm.guest("if /run/controller; then exit 1; fi")
        return

    # Dispatch the installed oneshot while the loopback provider is listening.
    # Never advance the VM clock or modify a receipt to simulate a missed slot.
    vm.guest("""cat > /run/infra-host <<'EOF'
#!/run/current-system/sw/bin/bash
exec /run/current-system/sw/bin/systemctl start infra-reconcile.service
EOF
    chmod 700 /run/infra-host""")
    namespace = "infrastructure-test-reference-schedule-v1"
    path = "/etc/infrastructure/reference-schedule.json"
    def install(body, ns=namespace):
        Path("schedule").write_bytes(signed(body, ns))
        vm.push("schedule", path)
    now = int(vm.guest("date +%s", read_only=True)) // 21600
    windows = ("night", "morning", "afternoon", "evening")
    body = dict(server_key=" ".join(Path("server.pub").read_text().split()[:2]),
                adoption=schedule, windows=[windows[(now-2) % 4]])
    for change, ns in [({}, "infrastructure-test-reference-backup-v1"),
                       (dict(adoption="0"*64), namespace),
                       (dict(account="u123456"), namespace),
                       (dict(windows=["bad"]), namespace)]:
        install(dict(body, **change), ns)
        vm.guest(f"""if {BASE}/controller reconcile; then exit 1; fi
        test ! -e {JOURNALS}/{ID}.pending
        test ! -e {JOURNALS}/{ID}.latest
        test ! -e {JOURNALS}/{ID}.window""")

    points = []
    for slot in (now-2, now-1):
        install(dict(body, windows=[windows[slot % 4]]))
        relay("/run/infra-host")
        window = json.loads(vm.guest(f"cat {JOURNALS}/{ID}.window", read_only=True))
        assert window["slot"] == slot
        point = json.loads(vm.guest(f"cat {JOURNALS}/{ID}.latest", read_only=True))
        assert window["point"] == point and point.startswith("backup-guests-")
        assert point.replace("-", "").isalnum() and point not in points
        # A duplicate pass must succeed with the relay completely disconnected.
        vm.guest("systemctl start infra-reconcile.service")
        assert json.loads(vm.guest(f"cat {JOURNALS}/{ID}.window", read_only=True)) == window
        points.append(point)
    print("scheduled replacement verified two distinct catch-up slots and duplicate suppression", flush=True)
    return points


def completed(vm, proof):
    escrow, probe, checksum = proof
    point = json.loads(vm.guest(f"cat {JOURNALS}/{ID}.latest", read_only=True))
    assert point.startswith("backup-guests-") and all(s.isdigit() for s in point.split("-")[2:])
    receipt = json.loads(vm.guest(f"cat {JOURNALS}/test-{ID}-{point}/state.json", read_only=True))
    assert receipt["phase"] == "cleaned" and receipt["isolated"]
    assert receipt["release"]["version"] == "1.0.1" and len(receipt["snapshots"]) == 1
    vm.guest(f"""if {BASE}/controller capture-reference; then exit 1; fi
    systemctl start infra-reconcile.service
    test ! -e {JOURNALS}/{ID}.pending""")
    vm.guest(INSIDE + "reference-check verify persist", input=probe)
    assert vm.guest(INSIDE + "sha256sum /persist/kept", read_only=True) == checksum
    vm.guest(INSIDE + "touch /persist/after-capture")
    print("verified image, persistent stream, manifest, resumed guest and duplicate refusal", flush=True)
    return receipt


def recover(source, iso, plan, admin, proof, receipt, controller, wrapper):
    escrow, probe, checksum = proof
    point = receipt["recovery_point"]
    image = json.loads((ROOT/"packages/lifecycle/src/reference-patch.json").read_text())["release"]["image"]
    assert receipt["release"]["image"] == image
    cli = admin/"bin/infra"
    # Re-import the escrow export with the embedded Borg key stripped.
    run(cli, "recover-point", REPO, point, receipt["manifest_sha256"], "good", input=escrow)
    raw = Path("good/recovery.json").read_bytes()
    assert hashlib.sha256(raw).hexdigest() == receipt["manifest_sha256"]
    assert not Path("good/data.zfs").exists()
    run("ssh-keygen", "-qt", "ed25519", "-N", "", "-f", "witness")
    sig = run("ssh-keygen", "-Y", "sign", "-q", "-n", "infrastructure-test-recovery-v1",
              "-f", "witness", input=raw)
    Path("proof").write_text(json.dumps(dict(body=raw.decode(), signature=sig.decode())))
    with VM(source).create(iso) as target:
        target.install(dict(plan,id="peer",hostname="recovery-peer"))
        assert target.uuid != source.uuid
        target.tools(admin)
        target.push("witness.pub", "/root/witness.pub")
        adopt(target, admin, controller, wrapper, proof, receipt)


def sign(body, namespace):
    return run("ssh-keygen", "-Y", "sign", "-q", "-n", namespace, "-f", "witness",
               input=body.encode()).decode()


def signed(data, namespace):
    body = json.dumps(data, separators=(",", ":"))
    return json.dumps(dict(body=body, signature=sign(body, namespace))).encode()


def adopt(vm, admin, controller, wrapper, proof, receipt):
    escrow, probe, checksum = proof
    vm.tools(controller)
    cli = admin/"bin/infra"
    writers = "/var/lib/host-provision/writers"
    vm.guest(f"""cd /root
    umask 077
    cut -d' ' -f1,2 witness.pub >/etc/infrastructure/backup-admin.pub
    mkdir -p -m700 {writers}
    {cli} direct-init {writers} peer {ID} witness.pub
    test "$(stat -c %U:%a /run/infra-remote.sock)" = admin:600""")
    peer = json.loads(vm.guest(f"cat {writers}/{ID}/peer", read_only=True))
    fields = {f["label"]:f["value"] for f in json.loads(escrow)["fields"]}
    delivery = dict(peer=peer, repository=fields["repository"], locator=f"deployments/{ID}/repository",
                    passphrase=fields["passphrase"], assignment=dict(service="reference", protected=["persist"]))
    vm.guest(f"{cli} direct-accept {writers}/{ID}", input=signed(delivery, "infrastructure-test-direct-v1"))
    pin = vm.guest("sha256sum /var/lib/host-provision/keys/reader.pub", read_only=True).split()[0].decode()
    binding = dict(host="peer", installation=pin, repository=fields["repository"],
                   writer=hashlib.sha256(peer["writer"].encode()).hexdigest(),
                   manifest=receipt["manifest_sha256"], probe=hashlib.sha256(probe).hexdigest())

    def header(**changes):
        grant = json.loads(signed(dict(binding, **changes), "infrastructure-test-reconstruct-v1"))
        return json.dumps(dict(Restore=dict(grant=grant, proof=json.loads(Path("proof").read_bytes())))).encode()+b"\n"

    cmd = "runuser -u admin -- /run/current-system/sw/bin/infra remote-request restore"
    for bad in (header(installation="0"*64), header(writer="0"*64), header()+b"short"):
        vm.guest(f"if {cmd}; then exit 1; fi; test ! -e /var/lib/infrastructure-remote/recovered", input=bad)
    with open("transfer", "wb") as wire:
        wire.write(header())
        for name in ("image", "image.root", "persist.zfs"):
            path = Path("good", name)
            wire.write(path.stat().st_size.to_bytes(8, "big"))
            with path.open("rb") as file:
                shutil.copyfileobj(file, wire)
    vm.push("transfer", "/root/transfer")
    try:
        reply = vm.guest(f"{cmd} </root/transfer", timeout=480)
    except subprocess.CalledProcessError:
        print(vm.guest("journalctl -b -u 'infra-remote@*' --no-pager | tail -30", read_only=True).decode())
        raise
    assert reply.endswith(b"remote-ok\n")
    result = json.loads(reply.splitlines()[-2])
    row, = json.loads(vm.guest("incus list local: --project test --format json", read_only=True))
    guid = int(vm.guest(f"zfs get -Hp -o value guid system/incus/fast/custom/test_{ID}-persist", read_only=True))
    assert result == dict(uuid=row["expanded_config"]["volatile.uuid"], persist_guid=guid,
                          manifest=binding["manifest"], probe=binding["probe"])
    vm.guest(INSIDE + "reference-check verify persist", input=probe)
    vm.guest(INSIDE + "test ! -e /persist/after-capture")
    assert vm.guest(INSIDE + "sha256sum /persist/kept", read_only=True) == checksum
    print("remote recovery passed through admin socket, verified exact pre-loss data", flush=True)
    grant = dict(host="peer", installation=pin, deployment=ID, repository=fields["repository"],
                 uuid=row["expanded_config"]["volatile.uuid"], persist_guid=guid,
                 image=receipt["release"]["image"], manifest=receipt["manifest_sha256"],
                 probe=hashlib.sha256(probe).hexdigest(), writer=hashlib.sha256(peer["writer"].encode()).hexdigest())
    old = receipt["binding"]["writer_sha256"]
    assert old != grant["writer"] and grant["uuid"] != receipt["instance_id"]
    ns = "infrastructure-test-reference-adopt-v1"
    cmd = "runuser -u admin -- /run/current-system/sw/bin/infra remote-request adopt"
    for change in (dict(writer=old), dict(persist_guid=guid+1), dict(probe="0"*64)):
        vm.guest(f"""cd /root
        if {cmd}; then exit 1; fi
        test ! -e {BASE}/controller
        test ! -e {BASE}/{ID}/placement""", input=signed(dict(grant, **change), ns))
    adoption = signed(grant, ns)
    vm.guest(f"cd /root; {cmd}", input=adoption)
    vm.guest(f"cd /root; if {cmd}; then exit 1; fi", input=signed(grant, ns))
    vm.outer("restart", vm.vm, "--timeout", "120")
    vm.wait("systemctl is-active infra-reconcile.timer && " + INSIDE + "systemctl is-active reference.service")
    vm.guest("systemctl stop infra-reconcile.timer; systemctl start infra-reconcile.service")
    assert vm.guest(INSIDE + "sha256sum /persist/kept", read_only=True) == checksum
    print("replacement rejected stale writer, wrong GUID, probe and replay, reconciled after reboot", flush=True)
    digest = hashlib.sha256(json.loads(adoption)["body"].encode()).hexdigest()
    points = local_capture(vm, escrow, admin, wrapper, schedule=digest)
    first = json.loads(vm.guest(f"cat {JOURNALS}/test-{ID}-{points[0]}/state.json", read_only=True))
    new = completed(vm, proof)
    assert new["recovery_point"] == points[1]
    assert first["recovery_point"] == points[0]
    assert first["binding"]["writer_sha256"] == grant["writer"]
    assert new["recovery_point"] != receipt["recovery_point"]
    assert new["binding"]["writer_sha256"] == grant["writer"]
    assert new["scope"]["repository_id"] == fields["repository"]
    assert new["instance_id"] == grant["uuid"]
    for entry in (receipt, first, new):
        run(cli, "recover-point", REPO, entry["recovery_point"], entry["manifest_sha256"],
            entry["recovery_point"], input=escrow)
    print("independently recovered the source and both scheduled points after writer rotation", flush=True)
