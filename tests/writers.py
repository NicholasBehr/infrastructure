"""Real SSH sessions over pipes, with a synthetic uid mapping and no listener."""
from concurrent.futures import ThreadPoolExecutor
import fcntl
import json
import time
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys


def exercise(root, grants, run):
    base = Path.cwd()
    policy = (root / "authorized_keys").absolute()
    sshd = shutil.which("sshd")
    shell, wrapper = sys.argv[2:]
    uid, gid = os.getuid(), os.getgid()
    assert uid != 0
    Path("passwd").write_text(f"fixture:x:{uid}:{gid}::{base}:{shell}\n")
    Path("group").write_text(f"fixture:x:{gid}:\n")
    run("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", "server")
    Path("known").write_text("fixture.invalid " + Path("server.pub").read_text())
    Path("sshd.conf").write_text(f"""HostKey {base}/server
AuthorizedKeysFile {policy}
PasswordAuthentication no
KbdInteractiveAuthentication no
AuthenticationMethods publickey
AllowUsers fixture
UsePAM no
""")
    Path("ssh.conf").write_text(f"""Host fixture.invalid
    User fixture
    BatchMode yes
    IdentitiesOnly yes
    IdentityAgent none
    GlobalKnownHostsFile /dev/null
    UserKnownHostsFile {base}/known
    StrictHostKeyChecking yes
    ProxyCommand env LD_PRELOAD={wrapper} NSS_WRAPPER_PASSWD={base}/passwd NSS_WRAPPER_GROUP={base}/group {sshd} -i -e -f {base}/sshd.conf
""")
    writers = {}
    for name, grant in grants.items():
        w = json.loads(grant["writer"].removeprefix("test-"))
        key = base / (name + ".key")
        key.write_text(w["private_key"])
        key.chmod(0o600)
        writers[name] = (w, key)

    def ssh(key):
        return [shutil.which("ssh"), "-F", str(base / "ssh.conf"),
                "-i", str(writers[key][1])]

    def assert_revoked(key):
        # Borg can report EOF before forwarding the SSH authentication error.
        # Ask the same SSH client directly and require a public-key denial.
        p = subprocess.run([*ssh(key), "-T", "fixture.invalid", "borg", "serve"],
                           stdin=subprocess.DEVNULL, capture_output=True, text=True,
                           timeout=30, env=dict(os.environ, LC_ALL="C"))
        assert p.returncode == 255 and "Permission denied (publickey)" in p.stderr, (
            p.returncode, p.stderr[:900])

    def remote(key, target, action, archive="", error=None):
        w, _ = writers[target]
        repo = (root / w["locator"]).absolute()
        url = f"ssh://fixture.invalid{repo}{archive}"
        rsh = shlex.join(ssh(key))
        env = dict(os.environ, BORG_RSH=rsh, BORG_PASSPHRASE_FD="0",
                   BORG_BASE_DIR=str(base / ("client-" + key)))
        args = ["borg", action]
        if action == "list":
            args.append("--json")
        args.append(url)
        if action == "create":
            args.append("sample")
        p = subprocess.run(args, env=env, input=w["passphrase"], text=True,
                           capture_output=True, timeout=30)
        if error:
            assert p.returncode and error in p.stderr, p.stderr[:900]
        else:
            assert p.returncode == 0, p.stderr[:900]
        return p.stdout

    # Supply the target's correct passphrase even on negative checks.
    Path("sample").write_text("synthetic writer test")
    logs = {name: root / w["locator"] / "transactions" for name, (w, _) in writers.items()}
    initial = {name: log.stat().st_size for name, log in logs.items()}
    with ThreadPoolExecutor(max_workers=2) as pool:
        uploads = [pool.submit(remote, name, name, "create", "::sample") for name in writers]
        for upload in uploads:
            upload.result()
    for name in writers:
        assert logs[name].stat().st_size > initial[name]
        result = json.loads(remote(name, name, "list"))
        assert "test-" + result["repository"]["id"] == grants[name]["repository"]
        assert {a["name"] for a in result["archives"]} == {"probe", "sample"}
    remote("archive", "events", "list", error="not allowed")
    remote("events", "archive", "list", error="not allowed")
    before = policy.read_bytes()
    assert before.count(b'restrict,command="') == 2
    assert before.count(b" serve-writer ") == 2
    # Unknown lines and missing keys must never be silently rewritten.
    for damaged in (before + b"# unexpected entry\n", before.splitlines(keepends=True)[0]):
        policy.write_bytes(damaged)
        run("admin", "provision", root, "plans", "signer", "archive", fail=True)
        assert policy.read_bytes() == damaged
    policy.write_bytes(before)
    run("admin", "revoke-writer", root, "publisher", "archive", fail=True)
    assert policy.read_bytes() == before
    # Emergency revocation is independent of the publisher and the storage mount.
    repo = root / writers["archive"][0]["locator"]
    repo.rename("detached")
    host = root / "hosts/vm.json"
    host.rename("unavailable")
    run("admin", "revoke-writer", root, "signer", "archive")
    Path("unavailable").rename(host)
    Path("detached").rename(repo)
    run("admin", "revoke-writer", root, "signer", "archive")
    assert_revoked("archive")
    remote("events", "events", "list")
    run("admin", "provision", root, "plans", "signer", "archive", fail=True)
    assert "revoked" in run("admin", "list", root, "plans")
    assert_revoked("archive")

    run("age-keygen", "-o", "drain-target")
    to = run("age-keygen", "-y", "drain-target")
    replace = ["admin", "replace-host", root, "plans", "vm", to, "signer", "archive", "events"]
    run(*replace, fail=True)  # events still active
    # Hold a real Borg command open on an authenticated multiplexed SSH
    # connection. Observing the inherited flock avoids a startup sleep.
    directory = root / "deployments/events"
    fd = os.open(directory, os.O_RDONLY)
    control = [*ssh("events"), "-S", "writer.sock"]
    with subprocess.Popen([*control, "-M", "-T", "fixture.invalid", "borg", "serve"],
                          stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE) as active:
        try:
            deadline = time.monotonic() + 15
            while True:
                assert active.poll() is None, active.stderr.read()[:500]
                try:
                    fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
                except BlockingIOError:
                    break
                fcntl.flock(fd, fcntl.LOCK_UN)
                assert time.monotonic() < deadline, "Borg never acquired its writer lock"
                time.sleep(0.05)
            result = subprocess.run(["admin", "revoke-writer", root, "signer", "events"],
                                    capture_output=True, timeout=15)
            assert result.returncode and b"sessions not drained" in result.stderr, result.stderr
            assert_revoked("events")
            # This channel skips SSH authentication but must recheck policy.
            denied = subprocess.run([*control, "-T", "fixture.invalid", "borg", "serve"],
                                    stdin=subprocess.DEVNULL, capture_output=True, timeout=15)
            assert denied.returncode and b"writer revoked" in denied.stderr, denied.stderr[:500]
            result = subprocess.run(replace, capture_output=True, timeout=30)
            assert result.returncode and b"sessions not drained" in result.stderr, result.stderr
            assert not (root/"replacement").exists() and active.poll() is None
        finally:
            os.close(fd)
            active.communicate(timeout=15)
    run("admin", "revoke-writer", root, "signer", "events")
    # Simulate a delayed forced command from the old connection after rotation.
    return [line.split('"')[1].split() for line in before.decode().splitlines()
            if line.startswith('restrict,command=')]
