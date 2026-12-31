"""One-shot trial of an inspected patch on an empty networkless test host."""
import contextlib
import hashlib
import json
import os
from pathlib import Path
import sys
import tarfile
import tempfile

from native import ROOT, VM, run
from publication import setup

STATE = "/var/lib/infrastructure-lifecycle"
FLEET = "/var/lib/host-provision/fleet"


def rehearse(vm, inventory, receipt, admin, runner, patch):
    before, after = [json.loads(Path(p).read_bytes())["closure"] for p in (receipt, patch)]
    assert before != after
    vm.tools(runner)
    vm.tools(after)
    key = vm.guest("cat /var/lib/host-provision/keys/reader.pub", read_only=True)
    installation = hashlib.sha256(key).hexdigest()
    revisions = [run("git", "-C", ROOT, "rev-parse", ref).decode().strip()
                 for ref in ("HEAD^", "HEAD")]
    _, _, _, publish = setup(admin+"/bin/infra", inventory, receipt, None, patch,
                              *revisions, None, None, installation)
    generation, oid = publish().decode().split()
    with tarfile.open("mirror.tar", "w") as archive:
        archive.add("remote", arcname="remote")
    vm.guest(f"mkdir -m 700 {FLEET}")
    for file in ["publisher.pub", "admin.pub", "mirror.tar"]:
        vm.push(file, "/run/"+file)
    stage = runner+"/bin/infra-host host-stage"
    vm.guest(f"tar -C {FLEET} -xf /run/mirror.tar; "
             f"{stage} pair vm {installation} /run/admin.pub /run/publisher.pub {generation} {oid}")
    vm.guest(f"mkdir {STATE}/guest; if {stage}; then exit 1; fi; rmdir {STATE}/guest; "
             f"test ! -e {STATE}/trial.json")
    vm.guest(f"{stage}; if {stage}; then exit 1; fi; mv {FLEET}/remote {FLEET}/offline")
    print("armed one-shot trial, intentionally withholding signed mirror", flush=True)
    vm.outer("restart", vm.vm, "--timeout", "120")
    vm.wait(f"test -e {STATE}/rejected.json && test $(readlink -f /run/booted-system) = {before} "
            "&& systemctl is-active provision-identity")
    assert vm.inspect() == "Running"
    print("verified automatic fallback after candidate health rejection", flush=True)
    vm.guest(f"mv {FLEET}/offline {FLEET}/remote; if {stage}; then exit 1; fi; "
             f"systemd-run --unit=retry-host-trial --on-active=3s {stage} retry")
    vm.wait(f"test -e {STATE}/confirmed.json && test $(readlink -f /run/booted-system) = {after} "
            "&& systemctl is-active host-trial")
    vm.outer("restart", vm.vm, "--timeout", "120")
    vm.wait(f"test $(readlink -f /run/booted-system) = {after} && "
            f"test $(readlink -f /nix/var/nix/profiles/system) = {after} && "
            "systemctl is-active provision-identity")
    assert vm.guest("cat /var/lib/host-provision/keys/reader.pub", read_only=True) == key
    print("verified signed host promotion, durable default and unchanged identity", flush=True)


if __name__ == "__main__":
    if not __debug__ or os.getuid() == 0:
        raise ValueError("unprivileged fixture with assertions required")
    os.umask(0o077)
    scenario, inventory, host, admin, runner, candidate = sys.argv[1:]
    plan = json.loads(Path(inventory).read_bytes())["vm"]["install"]
    assert plan["project"] == "test" and scenario == "host-"+plan["system"]
    iso, = (Path(json.loads(Path(host).read_bytes())["artifact"])/"iso").glob("*.iso")
    with tempfile.TemporaryDirectory() as scratch, contextlib.chdir(scratch), VM().create(iso) as vm:
        vm.install(plan)
        rehearse(vm, inventory, host, admin, runner, candidate)
