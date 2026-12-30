"""Test-only SSH transport for an offline VM. No listener outside the VM."""
import os
from pathlib import Path
import select
import shutil
import socket
import subprocess
import sys
import time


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


def bridge(reader, writer, sock):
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
            if data:
                sock.sendall(data)
            else:
                inputs.remove(reader)
                sock.shutdown(socket.SHUT_WR)
    return sent, received


def guest(runner):
    assert Path("/etc/infrastructure/identity").read_text().split()[:3] == ["test", "vm", "incus"]
    with socket.socket() as listener:
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        listener.bind(("127.0.0.1", 2222))
        listener.listen(1)
        with subprocess.Popen([runner, "capture-due"], stdin=subprocess.DEVNULL,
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


def controller(vm, python, runner, wrapper):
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
            with client, server:
                with subprocess.Popen([shutil.which("sshd"), "-i", "-e", "-f", base/"sshd.conf"],
                                      env=env, stdin=server, stdout=server) as ssh:
                    server.close()
                    counts = bridge(remote.stdout, remote.stdin, client)
                    ssh.wait(timeout=30)
                    totals = [a+b for a,b in zip(totals, counts)]
        remote.stdin.close()
        print("SSH bytes sent to VM, received from VM", *totals, "seconds", round(time.monotonic()-start, 3))
        return remote.wait(timeout=30)


if __name__ == "__main__":
    sys.exit(guest(sys.argv[2]) if sys.argv[1] == "guest" else controller(*sys.argv[1:]))
