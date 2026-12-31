"""Power-cut drill for a networkless disposable reference recovery host."""
import hashlib
import json
from pathlib import Path
import signal
import subprocess
import sys
import time


def zfs(*args):
    return subprocess.check_output(["/run/current-system/sw/bin/zfs", *args],
                                   timeout=15).decode().strip()


def get(dataset, key):
    return zfs("get", "-Hp", "-o", "value", key, dataset)


def halfway():
    assert get(parent, "infrastructure:state") == "publishing"
    pair = json.loads(get(parent, "infrastructure:publication"))
    assert len(pair) == 2
    for index, pool in enumerate(("fast", "bulk")):
        name = pair[index]["temporary"] if index else "demo-persist"
        dataset = f"system/incus/{pool}/custom/test_{name}"
        assert int(get(dataset, "guid")) == pair[index]["guid"]
        assert get(dataset, "mounted") == "no"
    return pair


def interrupt(operation="reconstruct-reference", match=(b"storage", b"volume", b"rename", b"local:fast"), hold=True):
    # Pause our administrator while a selected Incus child finishes.
    # The outer test controller cuts VM power after seeing the marker.
    with Path("escrow").open("rb") as secret, subprocess.Popen(
            [*prefix, operation, "good", "vm", image], stdin=secret) as proc:
        children = Path(f"/proc/{proc.pid}/task/{proc.pid}/children")
        deadline = time.monotonic()+120
        try:
            while proc.poll() is None and time.monotonic() < deadline:
                for child in children.read_text().split():
                    try:
                        cmd = Path(f"/proc/{child}/cmdline").read_bytes().split(b"\0")
                    except FileNotFoundError:
                        continue
                    if tuple(cmd[1:1+len(match)]) == match:
                        proc.send_signal(signal.SIGSTOP)
                        while time.monotonic() < deadline:
                            if Path(f"/proc/{child}/stat").read_text().split()[2] == "Z":
                                if not hold:
                                    return
                                if operation=="reconstruct-reference":
                                    halfway()
                                else:
                                    guest(1)
                                Path("/run/recovery-held").touch(exist_ok=False)
                                time.sleep(180)
                                raise TimeoutError("controller did not power off the VM")
                            time.sleep(0.01)
                time.sleep(0.002)
            raise RuntimeError("missed requested interruption")
        finally:
            if proc.poll() is None:
                proc.kill()


def resume():
    pair = halfway()
    original = get(parent, "infrastructure:publication")
    # Exercise identity drift on the second volume. Both names must survive.
    changed = json.loads(original)
    changed[1]["guid"] += 1
    args = [*prefix, "resume-publication", "good", "vm", image]
    secret = Path("escrow").read_bytes()
    try:
        zfs("set", "infrastructure:publication="+json.dumps(changed), parent)
        result = subprocess.run(args, input=secret, capture_output=True, timeout=60)
        assert result.returncode and b"changed recovery volume" in result.stderr, result.stderr[:200]
    finally:
        zfs("set", "infrastructure:publication="+original, parent)
    assert halfway() == pair
    subprocess.run(args, input=secret, check=True, timeout=120, stdout=subprocess.DEVNULL)
    assert get(parent, "infrastructure:state") == "reconstructed"
    for index, (pool, role) in enumerate((("fast","persist"), ("bulk","data"))):
        assert int(get(f"system/incus/{pool}/custom/test_demo-{role}", "guid")) == pair[index]["guid"]
    assert subprocess.run(args, input=secret, capture_output=True, timeout=60).returncode
    print("publication drift, identity preservation and replay checks passed")


def instances():
    return json.loads(subprocess.check_output(["incus","list","local:","--project","test","--format=json"]))


def guest(count):
    row, = instances()
    cfg = row["expanded_config"]
    assert row["status"] == "Stopped" and cfg["boot.autostart"] == "false"
    assert cfg["volatile.base_image"] == image and cfg["user.infrastructure.recovery"] == digest
    assert set(row["expanded_devices"]) == set(["root","persist","data"][:count+1])
    if count:
        assert cfg["volatile.uuid"] == get(parent, "infrastructure:guest")
    return cfg["volatile.uuid"]


def reconstruct():
    interrupt("reconstruct-reference", (b"image", b"import"), False)
    assert get(parent,"infrastructure:state") == "reconstructing" and not instances()
    images = json.loads(subprocess.check_output(["incus","image","list","local:","--project","test","--format=json"]))
    assert any(i["fingerprint"] == image for i in images)
    print("import complete, no guest",flush=True)
    interrupt("resume-reconstruction", (b"init",), False)
    print("initialization complete, no attachments",flush=True)
    attach_first()


def attach_first():
    uuid = guest(0)
    attempt = get(parent, "infrastructure:attempt")
    assert len(attempt)==64
    try:
        zfs("set","infrastructure:attempt=" + ("0"*64 if attempt!="0"*64 else "1"*64),parent)
        result = subprocess.run([*prefix,"resume-reconstruction","good","vm",image],
                                input=Path("escrow").read_bytes(), capture_output=True,timeout=60)
        assert result.returncode and b"unexpected or previously started" in result.stderr, result.stderr[:200]
    finally:
        zfs("set","infrastructure:attempt="+attempt,parent)
    assert guest(0)==uuid
    interrupt("resume-reconstruction", (b"config",b"device",b"add",b"local:demo",b"persist"))


def finish():
    uuid = guest(1)
    args = [*prefix, "resume-reconstruction", "good", "vm", image]
    secret = Path("escrow").read_bytes()
    try:
        zfs("set","infrastructure:guest=unexpected",parent)
        result = subprocess.run(args, input=secret, capture_output=True, timeout=60)
        assert result.returncode and b"UUID drift" in result.stderr, result.stderr[:200]
    finally:
        zfs("set","infrastructure:guest="+uuid,parent)
    assert guest(1)==uuid
    interrupt("resume-reconstruction", (b"config",b"device",b"add",b"local:demo",b"data"), False)
    assert guest(2)==uuid
    subprocess.run(args,input=secret,check=True,timeout=90,stdout=subprocess.DEVNULL)
    assert guest(2)==uuid and get(parent,"infrastructure:state")=="reconstructed"
    assert subprocess.run(args,input=secret,capture_output=True,timeout=60).returncode
    print("reconstruction UUID drift, final attachment and replay checks passed")


if __name__ == "__main__":
    action, admin, image = sys.argv[1:]
    if (not __debug__ or Path.cwd() != Path("/run/source-stage")
            or Path("/etc/infrastructure/identity").read_text().split()[:4]
            != ["test","vm","incus","lab-virtual"]):
        raise ValueError("requires isolated test installation")
    if action!="finish":
        assert not instances()
    digest = hashlib.sha256(json.loads(Path("proof").read_bytes())["body"].encode()).hexdigest()
    parent = "system/host/recovery/"+digest
    prefix = [admin,"recovery","/run/witness.pub","proof"]
    {"interrupt":interrupt,"resume":resume,"reconstruct":reconstruct,"finish":finish}[action]()
