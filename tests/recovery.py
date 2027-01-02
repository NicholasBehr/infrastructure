"""Construct synthetic recovery pairs for the offline administrator tests."""
import hashlib
import json
import os
from pathlib import Path
import subprocess


def point(record, repo, number, corrupt=False, guids=None, *, instance="offline",
          uuid="12345678-1234-1234-1234-123456789012", revision="c"*64, excluded_data=False):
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
    release = dict(image=fp, revision=revision, version="1.0.0")
    scope = dict(deployment=record["deployment"], host=record["host"], instance=instance,
                 service=record["assignment"]["service"], repository_id=record["repository"],
                 uuid=uuid, service_id="d"*32,
                 volumes={r:dict(pool="fast" if r=="persist" else "bulk", backup=True) for r in roles})
    if excluded_data:
        assert roles == ["persist"]
        scope["volumes"]["data"] = dict(pool="bulk", backup=False)
    snapshots = [dict(snapshot=name, role=r, guid=(guids or {}).get(r, i+1),
                      pool=scope["volumes"][r]["pool"], volume=record["deployment"]+"-"+r)
                 for i, r in enumerate(roles)]
    manifest = dict(schema_version=1, project="test", instance_kind="container", phase="captured",
                    instance=scope["instance"], instance_id=scope["uuid"], recovery_point=name,
                    archive="streams-"+name, scope=scope, release=release, snapshots=snapshots,
                    binding=dict(repository_id=record["repository"], service_id=scope["service_id"],
                                 revision=release["revision"], image=fp), sha256=hashes)
    manifest["binding"]["writer_sha256"] = digest(record["writer_public"].encode())
    raw = json.dumps(manifest).encode()
    Path("recovery.json").write_bytes(raw)
    archive(name, "recovery.json")
    return name, digest(raw)


def exercise_recovery(run, record):
    for file in ("image", "image.root", "persist.zfs", "data.zfs"):
        Path(file).write_bytes(os.urandom(4096))
    valid = point(record, "offline", 1)
    run("ssh-keygen", "-qt", "ed25519", "-N", "", "-f", "witness")
    raw = Path("recovery.json").read_text()

    def attest(body, namespace="infrastructure-test-recovery-v1"):
        signature = run("ssh-keygen", "-Y", "sign", "-n", namespace, "-f", "witness", data=body)
        Path("proof").write_text(json.dumps(dict(body=body, signature=signature+"\n")))

    broken = point(record, "offline", 2, corrupt=True)
    cmd = ["admin", "recover-point", "offline"]
    secret = json.dumps(record)
    run(*cmd, valid[0], "0"*64, "untrusted", data=secret, fail=True)
    assert not Path("untrusted").exists()
    run(*cmd, *broken, "broken", data=secret, fail=True)
    assert not Path("broken/VERIFIED").exists()
    proof = ["admin", "recovery", "witness.pub", "proof"]
    attest(raw, "infrastructure-test-approval-v1")
    run(*proof, "plan", data=secret, fail=True)
    for field, value in (("version", "01.0.0"), ("revision", "invalid")):
        invalid = json.loads(raw)
        invalid["release"][field] = value
        attest(json.dumps(invalid))
        run(*proof, "plan", data=secret, fail=True)
    # Even a valid signature cannot turn an omitted stream into a
    # protected volume, or authorize a role outside the storage contract.
    for role, protected in (("data", True), ("extra", False)):
        invalid = json.loads(raw)
        volumes = invalid["scope"]["volumes"]
        volumes[role] = dict(pool="bulk", backup=protected)
        if role == "data" and role in record["assignment"]["protected"]:
            volumes[role]["backup"] = False
        attest(json.dumps(invalid))
        result = subprocess.run([*proof, "plan"], input=secret, text=True, capture_output=True)
        assert result.returncode and "declared protection differs from escrow" in result.stderr
    attest(raw)
    run("admin", "recovery", "signer.pub", "proof", "plan", data=secret, fail=True)
    run(*proof, "plan", data=json.dumps(dict(record, repository="0"*64)), fail=True)
    run(*proof, "plan", data=json.dumps(dict(record, writer_public=Path("witness.pub").read_text())), fail=True)
    signed = json.loads(Path("proof").read_text())
    Path("proof").write_text(json.dumps(dict(signed, body=raw+" ")))
    run(*proof, "stage", "offline", "untrusted", data=secret, fail=True)
    assert not Path("untrusted").exists()
    Path("proof").write_text(json.dumps(signed))
    plan = json.loads(run(*proof, "plan", data=secret))
    assert plan["manifest_sha256"] == valid[1] and not plan["network_release"]
    assert plan["point"] == valid[0] and record["passphrase"] not in json.dumps(plan)
    run(*proof, "receive", "missing", "vm", data=secret, fail=True)
    run(*proof, "stage", "offline", "recovered", data=secret)
    run(*proof, "verify", "recovered", data=secret)
    # A signed recovery point alone cannot turn another deployment into
    # an isolated lab fixture. Reject it before consulting the host.
    for pin in ("0"*64, plan["release"]["image"]):
        rejected = subprocess.run([*proof, "reconstruct-reference", "recovered", "vm", pin],
                                  input=secret, text=True, capture_output=True)
        assert rejected.returncode and "unexpected lab recovery plan" in rejected.stderr
    for file in ("image", "image.root", "persist.zfs", "recovery.json", "VERIFIED"):
        path = Path("recovered") / file
        saved = path.read_bytes()
        path.write_bytes(saved+b"x")
        # The sandbox has no host identity or ZFS. Prove the failure came
        # from staged content verification before any host operation.
        rejected = subprocess.run([*proof, "receive", "recovered", "vm"],
                                  input=secret, text=True, capture_output=True)
        error = {"image": "image fingerprint mismatch", "image.root": "image fingerprint mismatch",
                 "persist.zfs": "corrupt volume stream"}.get(file, "staged receipt mismatch")
        assert rejected.returncode and error in rejected.stderr
        for action in (["resume-receive","recovered","vm"],
                       ["reconstruct-verified-reference","recovered","vm",plan["release"]["image"]],
                       ["resume-reconstruction","recovered","vm",plan["release"]["image"]],
                       ["resume-publication","recovered","vm",plan["release"]["image"]],
                       ["resume-reference","recovered","vm",plan["release"]["image"]]):
            rejected = subprocess.run([*proof,*action],input=secret,text=True,capture_output=True)
            assert rejected.returncode and error in rejected.stderr
        run(*proof, "verify", "recovered", data=secret, fail=True)
        path.write_bytes(saved)
    for missing in ("image", "image.root", "persist.zfs", "data.zfs"):
        path = Path("recovered") / missing
        saved = path.rename("withheld")
        rejected = subprocess.run([*proof, "resume-receive", "recovered", "vm"],
                                  input=secret, text=True, capture_output=True)
        assert rejected.returncode and "incomplete staging directory" in rejected.stderr
        saved.rename(path)
    extra = Path("recovered/unexpected")
    extra.symlink_to("persist.zfs")
    run(*proof, "verify", "recovered", data=secret, fail=True)
    extra.unlink()
    run(*proof, "verify", "recovered", data=secret)
    assert Path("recovered/VERIFIED").read_text() == valid[1]
    for file in ("image", "image.root", "persist.zfs", "data.zfs"):
        assert Path(file).read_bytes() == (Path("recovered") / file).read_bytes()
    run(*cmd, *valid, "recovered", data=secret, fail=True)

    # The replacement has no vault access and receives no Borg credentials.
    m = json.loads(raw)
    m["scope"].update(deployment="reference-01", service="reference")
    del m["scope"]["volumes"]["data"], m["sha256"]["data.zfs"]
    m["snapshots"] = [s for s in m["snapshots"] if s["role"] == "persist"]
    m["snapshots"][0]["volume"] = "reference-01-persist"
    m["binding"]["writer_sha256"] = "f"*64
    body = json.dumps(m)
    attest(body)
    pin = hashlib.sha256(body.encode()).hexdigest()
    target = Path("reference-stage")
    target.mkdir()
    for file in ("image", "image.root", "persist.zfs"):
        (target/file).write_bytes(Path(file).read_bytes())
    (target/"recovery.json").write_text(body)
    (target/"VERIFIED").write_text(pin)
    restore = ["infra", "restore-reference", "witness.pub", "proof"]
    args = [pin, record["repository"], "verify", target]
    assert json.loads(run(*restore, *args))["manifest_sha256"] == pin
    run(*restore, "0"*64, *args[1:], fail=True)
    run(*restore, pin, "0"*64, "verify", target, fail=True)
    run(*restore, *args[:2], "stage", "offline", "new-stage", fail=True)
    run(*restore, *args[:2], "reconstruct-reference", target, "peer", plan["release"]["image"], fail=True)
    (target/"persist.zfs").write_bytes(b"changed")
    run(*restore, *args, fail=True)
