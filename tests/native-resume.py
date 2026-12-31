"""Run inside a fresh, networkless Incus test VM with a protected reference pair."""
import fcntl
import hashlib
import json
import resource
from pathlib import Path
import subprocess
import sys


def command(*args, data=None, reject=False):
    result = subprocess.run(args, input=data, capture_output=True, timeout=120)
    if (result.returncode == 0) == reject:
        raise RuntimeError(f"unexpected result for {args[0]} {args[1]}: {result.stderr[:200]!r}")
    return result.stderr if reject else result.stdout.strip()


def zfs(*args, **options):
    return command("/run/current-system/sw/bin/zfs", *args, **options)


def receive(role, data, reject=False):
    return zfs("receive", "-u", "-o", "canmount=off", "-o", "mountpoint=none",
               "-o", "readonly=on", parent+"/"+role, data=data, reject=reject)


def recover(action, *options, reject=False):
    return command(admin, "recovery", "/run/witness.pub", "proof", action, "good", "vm",
                   *options, data=Path("escrow").read_bytes(), reject=reject)


def detached_copies():
    copies = {}
    for pool, role in (("fast","persist"), ("bulk","data")):
        volumes = json.loads(command("incus", "storage", "volume", "list", "local:"+pool,
                                     "--project", "test", "--format=json"))
        for item in volumes:
            if item["type"] != "custom" or not item["name"].startswith("recovery-"+role+"-"):
                continue
            assert not item["used_by"] and item["content_type"] == "filesystem"
            dataset = f"system/incus/{pool}/custom/test_{item['name']}"
            assert zfs("get", "-H", "-o", "value", "mounted", dataset) == b"no"
            copies[dataset] = zfs("get", "-Hp", "-o", "value", "guid", dataset)
    return copies


if __name__ == "__main__":
    admin, image = sys.argv[1:]
    if (not __debug__ or Path.cwd() != Path("/run/source-stage")
            or Path("/etc/infrastructure/identity").read_text().split()[:4]
            != ["test", "vm", "incus", "lab-virtual"]):
        raise ValueError("only the disposable test installation is supported")
    assert json.loads(command("incus", "list", "local:", "--project", "test", "--format=json")) == []
    proof = json.loads(Path("proof").read_bytes())
    digest = hashlib.sha256(proof["body"].encode()).hexdigest()
    parent = "system/host/recovery/"+digest
    assert zfs("list", "-Hr", "-o", "name", "system/host/recovery") == b"system/host/recovery"
    command(admin, "recovery", "/run/witness.pub", "proof", "verify", "good",
            data=Path("escrow").read_bytes())
    recover("resume-receive", reject=True)
    zfs("create", "-o", "canmount=off", "-o", "mountpoint=none",
        "-o", "infrastructure:state=receiving", parent)
    receive("data", Path("good/data.zfs").read_bytes())
    first = zfs("get", "-Hp", "-o", "value", "guid", parent+"/data")
    receive("persist", Path("good/persist.zfs").read_bytes()[:65536], reject=True)
    assert zfs("list", "-Hr", "-o", "name", parent).splitlines() == [
        parent.encode(), (parent+"/data").encode()]
    recover("receive", reject=True)
    recover("reconstruct-verified-reference", image, reject=True)
    with Path("/run/infrastructure-quarantine.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        recover("resume-receive", reject=True)
    # Unexpected children must block importing any missing stream. Preserve
    # the injected child for inspection outside the manifest subtree.
    zfs("create", "-o", "canmount=off", "-o", "mountpoint=none", parent+"/extra")
    assert b"unexpected quarantine member" in recover("resume-receive", reject=True)
    zfs("rename", parent+"/extra", "system/host/recovery/extra")
    assert len(zfs("list", "-Hr", "-o", "name", parent).splitlines()) == 2
    recover("resume-receive")
    assert first == zfs("get", "-Hp", "-o", "value", "guid", parent+"/data")
    assert zfs("get", "-H", "-o", "value", "infrastructure:state", parent) == b"verified"
    recover("resume-receive", reject=True)
    recover("resume-reference", image, reject=True)
    # The native drill uses a 2 MiB persist file and an 8 MiB data file.
    # Limit only this subprocess tree so cp fails during the second copy.
    def limit_copy():
        resource.setrlimit(resource.RLIMIT_FSIZE, (4 << 20, 4 << 20))

    failed = subprocess.run([admin, "recovery", "/run/witness.pub", "proof",
                             "reconstruct-verified-reference", "good", "vm", image],
                            input=Path("escrow").read_bytes(), capture_output=True,
                            preexec_fn=limit_copy, timeout=120)
    assert failed.returncode and b"cp -a failed" in failed.stderr, failed.stderr[:180]
    assert zfs("get", "-H", "-o", "value", "infrastructure:state", parent) == b"populating"
    assert json.loads(command("incus", "list", "local:", "--project", "test", "--format=json")) == []
    abandoned = detached_copies()
    assert len(abandoned) == 2
    for pool,role in (("fast","persist"),("bulk","data")):
        zfs("list", f"system/incus/{pool}/custom/test_demo-{role}", reject=True)
    recover("reconstruct-verified-reference", image, reject=True)
    recover("resume-reference", image)
    assert detached_copies() == abandoned
    recover("resume-reference", image, reject=True)
    assert zfs("get", "-H", "-o", "value", "infrastructure:state", parent) == b"reconstructed"
    recover("reconstruct-verified-reference", image, reject=True)
    print("partial receive, lock, membership, partial volume copy, resume, reconstruction and replay gates passed")
