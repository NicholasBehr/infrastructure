"""Run inside the disposable isolated source VM after a witnessed scheduled capture."""
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import time


def boot_id():
    return subprocess.check_output(["incus", "exec", "local:demo", "--project", "test",
                                    "--", "/run/current-system/sw/bin/cat",
                                    "/proc/sys/kernel/random/boot_id"], timeout=15)


def check(runner):
    if not __debug__ or Path("/etc/infrastructure/identity").read_text().split()[:3] != ["test", "vm", "incus"]:
        raise ValueError("requires assertions and an installed Incus test VM")
    root = Path("/var/lib/incus-backup/journals")
    window = json.loads((root/"demo.window").read_bytes())
    point = json.loads((root/"demo.latest").read_bytes())
    assert point == window["point"] and point.startswith("backup-guests-") and "/" not in point
    journal = root/f"test-demo-{point}/state.json"
    raw = journal.read_bytes()
    digest = hashlib.sha256(raw).hexdigest()
    assert digest == window["sha256"]
    stamp = int(json.loads(raw)["since"])
    cmd = [runner, "verify-capture", "demo", str(stamp), digest]
    before = boot_id()
    assert subprocess.check_output(cmd, timeout=30).decode().strip() == point
    for args, error in [
        (cmd[:-1]+["0"*64], b"capture receipt changed"),
        (cmd[:-2]+[str(stamp+1), digest], b"stale or mismatched recovery point"),
        ([runner, "rotation-capture", "demo"], b"native test runner requires"),
    ]:
        result = subprocess.run(args, capture_output=True, timeout=30)
        assert result.returncode and error in result.stderr and not result.stdout, result.stderr

    # Observe a blocked flock in the kernel before changing the journal.
    with (root/"demo.lock").open("r+b") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        inode = os.fstat(lock.fileno()).st_ino
        child = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            deadline = time.monotonic()+10
            while True:
                blocked = f"-> FLOCK ADVISORY WRITE {child.pid} "
                if any(blocked in " ".join(line.split()) and f":{inode} " in line
                       for line in Path("/proc/locks").read_text().splitlines()):
                    break
                if child.poll() is not None or time.monotonic() >= deadline:
                    raise RuntimeError("verifier did not wait for the instance lock")
                time.sleep(0.02)
            assert journal.read_bytes() == raw
            try:
                journal.write_bytes(raw+b" ")
                fcntl.flock(lock, fcntl.LOCK_UN)
                out, err = child.communicate(timeout=30)
                assert child.returncode and not out and b"capture receipt changed" in err, err
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait()
                fcntl.flock(lock, fcntl.LOCK_EX)
                journal.write_bytes(raw)
        finally:
            if child.poll() is None:
                child.kill()
            child.wait()
    assert subprocess.check_output(cmd, timeout=30).decode().strip() == point
    assert boot_id() == before and not (root/"demo.pending").exists()
    assert not list(Path("/run/infrastructure-backup").iterdir())
    print("locked freshness, changed receipt, stale timestamp and native rotation denial passed")


if __name__ == "__main__":
    check(sys.argv[1])
