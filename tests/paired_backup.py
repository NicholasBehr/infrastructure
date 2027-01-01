"""Offline off-host Borg and fresh-host reconstruction for the paired reference guest."""
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile

from native import ROOT, VM, run

ID = "reference-01"
INSIDE = f"incus exec local:{ID} --project test -T -- /run/current-system/sw/bin/"
REPO = Path("provider/deployments") / ID / "repository"
BASE = "/var/lib/infrastructure-lifecycle"
JOURNALS = "/var/lib/incus-backup/journals"
PERMIT = "/etc/infrastructure/reference-backup.json"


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
    body = json.dumps(dict(host="vm", deployment=ID, repository=next(f["value"] for f in json.loads(escrow)["fields"] if f["label"]=="repository"),
                           uuid=config["volatile.uuid"], image=config["volatile.base_image"],
                           server_key=" ".join(key.split()[:2]), account=account, prefix=prefix))
    signature = vm.guest("ssh-keygen -Y sign -q -n infrastructure-test-reference-backup-v1 -f /root/signer",
                         input=body.encode()).decode()
    Path("permit").write_text(json.dumps(dict(body=body, signature=signature)))
    vm.push("permit", PERMIT)


def local_capture(vm, escrow, admin, wrapper):
    paths = run("nix-store", "-qR", admin).decode().splitlines()
    ssh = next(Path(p, "bin") for p in paths if Path(p, "bin/sshd").exists())
    borg = next(Path(p, "bin/borg") for p in paths if Path(p, "bin/borg").exists())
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
    permit(vm, escrow, Path("server.pub").read_text())
    vm.push(ROOT/"tests/native-borg.py", "/run/native-borg.py")
    subprocess.run([sys.executable, ROOT/"tests/native-borg.py", vm.vm, sys.executable,
                    BASE+"/controller", wrapper], check=True, timeout=600,
                   env=dict(os.environ, PATH=str(ssh)+":"+os.environ["PATH"]))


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


def recover(source, iso, plan, admin, proof, receipt):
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
    with tarfile.open("pair.tar", "w") as pair:
        pair.add("good")
        pair.add("proof")
    with VM(source).create(iso) as target:
        target.install(dict(plan,id="peer",hostname="recovery-peer"))
        assert target.uuid != source.uuid
        target.tools(admin)
        target.push("pair.tar", "/root/pair.tar")
        target.push("witness.pub", "/root/witness.pub")
        target.guest("""cd /root
        tar xf pair.tar
        zfs create -o canmount=off -o mountpoint=none system/host/recovery""")
        repository = receipt["scope"]["repository_id"]
        pin = receipt["manifest_sha256"]
        command=f"{cli} restore-reference witness.pub proof {pin} {repository} reconstruct-reference good peer {image}"
        for option in ("", "--from-host wrong"):
            target.guest(f"cd /root; if {command} {option}; then exit 1; fi")
        target.guest(f"""cd /root
        test "$(zfs list -Hr -o name system/host/recovery)" = system/host/recovery
        {command} --from-host vm
        incus start local:{ID} --project test""")
        target.wait(INSIDE + "systemctl is-active reference.service")
        target.guest(INSIDE + "reference-check verify persist", input=probe)
        target.guest(INSIDE + "test ! -e /persist/after-capture")
        assert target.guest(INSIDE + "sha256sum /persist/kept", read_only=True) == checksum
        print("fresh host recovered the pinned root, 4 GiB persist-only layout and exact pre-loss data", flush=True)
