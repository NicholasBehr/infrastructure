"""Stage a synthetic point from the offline VM drill in a private scratch directory."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import recovery


def call(*args, data=None):
    return subprocess.check_output(args, input=data, stderr=subprocess.DEVNULL, timeout=180)


def write(name, obj):
    Path(name).write_text(json.dumps(obj))


def stage(revision, excluded):
    os.umask(0o077)
    if Path.cwd().stat().st_mode & 0o077:
        raise ValueError("use a private scratch directory")
    roles = ["persist"] if excluded else ["persist", "data"]
    if excluded and Path("data.zfs").exists():
        raise ValueError("excluded stream present")
    guids = {r: int(Path(r+".guid").read_text()) for r in roles}
    for key in ("signer", "witness"):
        call("ssh-keygen", "-qt", "ed25519", "-N", "", "-f", key)
    for key in ("disaster", "host"):
        call("age-keygen", "-o", key)
    assignment = dict(service="reference", protected=roles)
    plan = dict(schema=1, project="test", id="vm", system="incus",
                hostname="lab-virtual", guests=dict(demo=assignment))
    write("plans", dict(vm=dict(provisioning=plan)))
    call("admin", "init", "state", "disaster", "signer")
    recipient = call("age-keygen", "-y", "host").decode().strip()
    call("admin", "pair", "state", "plans", "vm", recipient, "signer")
    call("admin", "provision", "state", "plans", "signer", "demo")
    root = Path("state/deployments/demo")
    secret = call("age", "-d", "-i", "disaster", root/"recovery.age")
    repo = (root/"repository").absolute()
    point, digest = recovery.point(json.loads(secret), repo, 1, guids=guids, instance="demo",
                                   uuid=Path("uuid").read_text().strip(), revision=revision,
                                   excluded_data=excluded)
    raw = Path("recovery.json").read_bytes()
    assert hashlib.sha256(raw).hexdigest() == digest
    signature = call("ssh-keygen", "-Y", "sign", "-n", "infrastructure-test-recovery-v1",
                     "-f", "witness", data=raw)
    Path("bundle").mkdir()
    write("bundle/proof", dict(signature=signature.decode(), body=raw.decode()))
    Path("bundle/escrow").write_bytes(secret)
    repo.rename("offline")
    Path("state").rename("lost")
    cmd = ["admin", "recovery", "witness.pub", "bundle/proof"]
    call(*cmd, "stage", "offline", "bundle/good", data=secret)
    result = json.loads(call(*cmd, "verify", "bundle/good", data=secret))
    assert result["point"] == point and result["data_protected"] is not excluded
    assert Path("bundle/good/data.zfs").exists() is not excluded
    print(point, digest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("revision")
    parser.add_argument("--excluded-data", action="store_true")
    args = parser.parse_args()
    stage(args.revision, args.excluded_data)
