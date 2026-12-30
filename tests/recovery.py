"""Construct synthetic recovery pairs for the offline administrator tests."""
import hashlib
import json
import os
from pathlib import Path
import subprocess


def point(record, repo, number, corrupt=False, guids=None):
    def archive(name, *files):
        subprocess.run(["borg", "create", "--files-cache=disabled", f"{repo}::{name}", *files],
                       env=dict(os.environ, BORG_BASE_DIR=str(Path("borg-client").absolute()),
                                BORG_PASSPHRASE_FD="0"), input=record["passphrase"].encode(), check=True)

    def digest(data):
        return hashlib.sha256(data).hexdigest()

    fp = digest(Path("image").read_bytes() + Path("image.root").read_bytes())
    if number == 1:
        archive("image-" + fp, "image", "image.root")
    name = f"backup-guests-{number}-1"
    roles = record["assignment"]["protected"]
    files = [role + ".zfs" for role in roles]
    archive("streams-" + name, *files)
    hashes = {file: digest(Path(file).read_bytes()) for file in files}
    if corrupt:
        hashes["persist.zfs"] = "0" * 64
    release = dict(image=fp, revision="c" * 64, version="1.0.0")
    scope = dict(deployment=record["deployment"], host=record["host"], instance="offline",
                 service=record["assignment"]["service"], repository_id=record["repository"],
                 uuid="12345678-1234-1234-1234-123456789012", service_id="d"*32,
                 volumes={r:dict(pool="fast" if r=="persist" else "bulk", backup=True) for r in roles})
    snapshots = [dict(snapshot=name, role=r, guid=(guids or {}).get(r, i+1),
                      pool=scope["volumes"][r]["pool"], volume=record["deployment"]+"-"+r)
                 for i, r in enumerate(roles)]
    manifest = dict(schema_version=1, project="test", instance_kind="container", phase="captured",
                    instance=scope["instance"], instance_id=scope["uuid"], recovery_point=name,
                    archive="streams-"+name, scope=scope, release=release, snapshots=snapshots,
                    binding=dict(repository_id=record["repository"], service_id=scope["service_id"],
                                 revision=release["revision"], image=fp), sha256=hashes)
    raw = json.dumps(manifest).encode()
    Path("recovery.json").write_bytes(raw)
    archive(name, "recovery.json")
    return name, digest(raw)


def exercise_recovery(run, record):
    for file in ("image", "image.root", "persist.zfs", "data.zfs"):
        Path(file).write_bytes(os.urandom(4096))
    valid = point(record, "offline", 1)
    broken = point(record, "offline", 2, corrupt=True)
    cmd = ["admin", "recover-point", "offline"]
    secret = json.dumps(record)
    run(*cmd, valid[0], "0"*64, "untrusted", data=secret, fail=True)
    assert not Path("untrusted").exists()
    run(*cmd, *broken, "broken", data=secret, fail=True)
    assert not Path("broken/VERIFIED").exists()
    run(*cmd, *valid, "recovered", data=secret)
    assert Path("recovered/VERIFIED").read_text() == valid[1]
    for file in ("image", "image.root", "persist.zfs", "data.zfs"):
        assert Path(file).read_bytes() == (Path("recovered") / file).read_bytes()
    run(*cmd, *valid, "recovered", data=secret, fail=True)
