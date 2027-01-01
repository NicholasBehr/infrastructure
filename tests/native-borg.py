"""Test-only SSH transport for an offline VM. No listener outside the VM."""
import concurrent.futures
import contextlib
import json
import os
from pathlib import Path
import select
import shutil
import socket
import subprocess
import sys
import time
import threading


def send(pipe, data):
    frame = memoryview(len(data).to_bytes(4, "big") + data)
    while frame:
        frame = frame[os.write(pipe.fileno(), frame):]


def receive(pipe):
    def exact(size):
        buf = bytearray()
        while len(buf) < size:
            chunk = os.read(pipe.fileno(), size-len(buf))
            if not chunk:
                raise EOFError("test transport closed")
            buf.extend(chunk)
        return bytes(buf)
    length = int.from_bytes(exact(4), "big")
    if length > 65536:
        raise ValueError("invalid frame")
    return exact(length)


def bridge(reader, writer, sock, progress=None):
    # Use unbuffered frame reads with select. An empty frame closes one
    # direction. Drain both directions before accepting another connection.
    sent = received = 0
    inputs = [reader, sock]
    while inputs:
        ready, _, _ = select.select(inputs, [], [], 180)
        if not ready:
            raise TimeoutError("idle Borg session")
        if sock in ready:
            data = sock.recv(65536)
            send(writer, data)
            sent += len(data)
            if not data:
                inputs.remove(sock)
        if reader in ready:
            data = receive(reader)
            received += len(data)
            if progress and received >= 1024*1024:
                progress()
                progress=None
            if data:
                sock.sendall(data)
            else:
                inputs.remove(reader)
                sock.shutdown(socket.SHUT_WR)
    return sent, received


def observe(token, ready, done, rotation):
    """Bound the observed readiness gap, including the probe execution time."""
    cmd = ["/run/current-system/sw/bin/incus", "exec", "local:demo", "--project", "test",
           "-T", "--", "/run/current-system/sw/bin/reference-check", "verify", "data"]
    if rotation:
        # The offline probe deliberately rejects any NIC. Measure availability
        # on the isolated test bridge separately from offline migration checks.
        first=Path("/var/lib/infrastructure-lifecycle/demo/placement/ready.json").is_file()
        network="" if first else "test -e /sys/class/net/eth0 && "
        cmd[-3:] = ["/run/current-system/sw/bin/bash", "-lc",
                    network+"systemctl is-active --quiet reference.service "
                    "&& test \"$(cat)\" = \"$(cat /persist/reference-token)\" && test -f /data/reference-ready && echo reference-ready"]
    marker=Path("/run/check-writer-slot")
    slot=Path("/var/lib/incus-backup/journals/.writer-0")
    samples = []
    peak = 0
    start_done = None
    spool = Path("/var/lib/incus-backup/staging/demo")
    deadline = time.monotonic() + 600
    while time.monotonic() < deadline:
        start = time.monotonic()
        if marker.exists():
            inode=slot.stat().st_ino
            locks=[line for line in Path("/proc/locks").read_text().splitlines()
                   if f":{inode} " in line and "FLOCK" in line]
            if any("->" in line for line in locks):
                assert sum("->" not in line for line in locks)==1
                marker.unlink()
        probe = subprocess.run(cmd, input=token, capture_output=True, timeout=15)
        ok = probe.returncode == 0 and probe.stdout.strip() == b"reference-ready"
        samples.append((start, time.monotonic(), ok))
        if len(samples) == 1 and not ok:
            raise RuntimeError("reference must be ready before capture")
        ready.set()
        try:
            peak = max(peak, sum(p.stat().st_size for p in spool.rglob("*") if p.is_file()))
        except FileNotFoundError:
            pass  # The runner removed staging during the sample.
        if done.is_set() and start_done is None:
            start_done=time.monotonic()
        if start_done is not None and (ok or time.monotonic()-start_done>20):
            break
        time.sleep(0.10)
    if not samples[-1][2] or not done.is_set():
        raise RuntimeError("reference failed to regain readiness")
    assert not marker.exists(), "writer contention was not observed"
    failures = [i for i, sample in enumerate(samples) if not sample[2]]
    # Actual service transitions occur between probes. Report the enclosing
    # interval instead of inferring exact transition timestamps.
    gap = None
    if failures:
        gap = samples[failures[-1]+1][1] - samples[failures[0]-1][0]
    print(json.dumps(dict(probes=len(samples), failures=len(failures),
                          gap_seconds=gap, sampled_spool_bytes=peak)), file=sys.stderr)


def guest(runner):
    if Path("/etc/infrastructure/identity").read_text().split()[:3] not in (["test", "vm", "incus"],["test", "peer", "incus"]):
        raise ValueError("requires the installed Incus test VM")
    probe = Path("/run/native-probe")
    if not probe.exists():
        return run_capture(runner)
    token = probe.read_bytes()
    if len(token) != 64 or probe.stat().st_mode & 0o077:
        raise ValueError("expected private synthetic credential")
    ready, done = threading.Event(), threading.Event()
    with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
        monitor = pool.submit(observe, token, ready, done, Path(runner).name=="infra-host")
        try:
            if not ready.wait(16):
                monitor.result()
                raise TimeoutError("initial probe unavailable")
            result = run_capture(runner)
        finally:
            done.set()
        monitor.result()
        return result


def run_capture(runner):
    with socket.socket() as listener:
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        listener.bind(("127.0.0.1", 2222))
        listener.listen(1)
        action = {"infra-host": ["reconcile"], "controller": ["capture-reference"]}.get(
            Path(runner).name, ["capture-due"])
        with subprocess.Popen([runner, *action], stdin=subprocess.DEVNULL,
                              stdout=sys.stderr) as child:
            while child.poll() is None:
                if not select.select([listener], [], [], 0.2)[0]:
                    continue
                conn, _ = listener.accept()
                with conn:
                    send(sys.stdout.buffer, b"open")
                    bridge(sys.stdin.buffer, sys.stdout.buffer, conn)
            send(sys.stdout.buffer, b"done")
            return child.returncode


def controller(vm, python, runner, wrapper, *, slot=contextlib.nullcontext, deny=False):
    if not vm.startswith("lab-test:") or os.getuid() == 0:
        raise ValueError("requires restricted test remote and unprivileged provider")
    base = Path.cwd()
    if base.stat().st_mode & 0o077 or not (base/"provider/authorized_keys").is_file():
        raise ValueError("expected private synthetic provider")
    env = dict(os.environ, LD_PRELOAD=wrapper, NSS_WRAPPER_PASSWD=str(base/"passwd"),
               NSS_WRAPPER_GROUP=str(base/"group"))
    cmd = ["incus", "exec", vm, "--project", "test", "-T", "--", python, "-u",
           "/run/native-borg.py", "guest", runner]
    totals = [0, 0]
    start = time.monotonic()
    with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as remote:
        while True:
            request = receive(remote.stdout)
            if request == b"done":
                break
            if request != b"open":
                raise ValueError("invalid session")
            client, server = socket.socketpair()
            with client, server, slot() as progress:
                options=["-o","AuthorizedKeysFile=/dev/null"] if deny else []
                with subprocess.Popen([shutil.which("sshd"), "-i", "-e", *options, "-f", base/"sshd.conf"],
                                      env=env, stdin=server, stdout=server) as ssh:
                    server.close()
                    counts = bridge(remote.stdout, remote.stdin, client, progress)
                    ssh.wait(timeout=30)
                    totals = [a+b for a,b in zip(totals, counts)]
        remote.stdin.close()
        print("SSH bytes sent to VM, received from VM", *totals, "seconds", round(time.monotonic()-start, 3))
        return remote.wait(timeout=30)


if __name__ == "__main__":
    sys.exit(guest(sys.argv[2]) if sys.argv[1] == "guest" else controller(*sys.argv[1:]))
