"""Exercise only the cloud-config process wiring against disposable local stubs."""
import hashlib
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile

import yaml

config = yaml.safe_load(Path(sys.argv[1]).read_text())
script, = config["runcmd"]
launcher_pin, = re.findall(r"^binary=([a-f0-9]{64})$", script, re.M)
bundle_pin, = re.findall(r"^pin=([a-f0-9]{64})$", script, re.M)
assert launcher_pin != bundle_pin
stub = b'#!/bin/sh\nprintf "%s\\n" "$@" > invoked\n'
binary = hashlib.sha256(stub).hexdigest()
pin = "b" * 64


def check(host, digest, bundle, success=False):
    with tempfile.TemporaryDirectory() as work:
        target = Path(work) / "takeover"
        code = (script.replace("/root/infra-takeover", str(target))
                .replace("host=REPLACE_TEST_HOSTNAME", "host=" + host)
                .replace(launcher_pin, digest)
                .replace(bundle_pin, bundle))
        # Shell functions shadow network and hostname lookups in the sandbox.
        assert "/root/" not in code
        source = Path(work) / "fixture"
        source.write_bytes(stub)
        preamble = 'hostname() { echo vm; }\ncurl() { cp "$SRC" infra-install; }\n'
        run = subprocess.run(["bash", "-c", preamble + code], cwd=work,
                             env=dict(os.environ, SRC=str(source)))
        assert (run.returncode == 0) == success
        marker = target / "invoked"
        if success:
            assert marker.read_text().splitlines() == [
                "boot", pin, "vm", "--unattended", "--prepare-debian"]
        else:
            assert not marker.exists()


check("other", binary, pin)
check("vm", binary, "invalid")
check("vm", "0" * 64, pin)
check("vm", binary, pin, True)
