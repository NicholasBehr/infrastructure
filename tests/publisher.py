"""Exercise the publisher CLI on compiled inventory with disposable keys only."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def run(*args, data=None, reject=False):
    p = subprocess.run(args, input=data, capture_output=True, timeout=30)
    assert (p.returncode != 0) == reject, (args[0], args[1], p.returncode)
    return p.stdout


def publish(host, approval, *pins, reject=False):
    run("provision", "publish", host, host, approval, "publisher", *pins, reject=reject)


plans = json.loads(Path(sys.argv[1]).read_bytes())
os.umask(0o077)
with tempfile.TemporaryDirectory() as tmp:
    os.chdir(tmp)
    for key in ("admin", "publisher"):
        run("ssh-keygen", "-qt", "ed25519", "-N", "", "-f", key)
    for host, entry in plans.items():
        (Path(host)/"reader").mkdir(parents=True)
        run("age-keygen", "-o", "identity")
        to = run("age-keygen", "-y", "identity").decode().strip()
        Path("identity").unlink()
        grants = {name: dict(repository="test-repo-"+name, escrow="test-item-"+name,
                             writer="test-private-"+name) for name in entry["provisioning"]["guests"]}
        Path("plan").write_text(json.dumps(entry))
        args = ["provision", "approve", "plan", to, "1", "admin"]
        Path(host+".approval").write_bytes(run(*args, data=json.dumps(grants).encode()))
        entry["runtime"]["secret"] = "unexpected"
        Path("plan").write_text(json.dumps(entry))
        run(*args, data=json.dumps(grants).encode(), reject=True)
        del entry["runtime"]["secret"]
    Path("admin").unlink()
    for host, entry in plans.items():
        approval = host+".approval"
        publish(host, approval, "admin.pub", "publisher.pub")
        publish(host, approval)
        file = Path(host)/"reader/bundle.json"
        raw = file.read_bytes()
        bundle = json.loads(raw)
        assert json.loads(bundle["index"]["body"])["generation"] == 2
        body = json.loads(bundle["approval"]["body"])
        assert body["runtime"] == entry["runtime"] and body["plan"] == entry["provisioning"]
        assert "install" not in body and b"test-private-" not in raw
        # Alter allocations without changing the administrator's signature.
        altered = bundle["approval"]
        body["runtime"]["backupConnections"] += 1
        altered["body"] = json.dumps(body)
        Path("forged").write_text(json.dumps(altered))
        publish(host, "forged", reject=True)
        publish(host, next(other+".approval" for other in plans if other != host), reject=True)
        assert file.read_bytes() == raw
