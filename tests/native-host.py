"""One-shot trial of an inspected patch on an empty networkless test host."""
import contextlib
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile

from native import ROOT, VM, run, deliver_bundle
from publication import setup

STATE = "/var/lib/infrastructure-lifecycle"
FLEET = "/var/lib/host-provision/fleet"


def rehearse(vm, inventory, receipt, admin, runner, patch, *successors):
    before, after = [json.loads(Path(p).read_bytes())["closure"] for p in (receipt, patch)]
    assert before != after
    vm.tools(runner)
    vm.tools(after)
    key = vm.guest("cat /var/lib/host-provision/keys/reader.pub", read_only=True)
    installation = hashlib.sha256(key).hexdigest()
    revisions = [run("git", "-C", ROOT, "rev-parse", ref).decode().strip()
                 for ref in ("HEAD^", "HEAD")]
    _, doc, _, publish = setup(admin+"/bin/infra", inventory, receipt, None, patch,
                              *revisions, None, None, installation)
    generation,oid=deliver_bundle(vm,publish,True)
    stage = runner+"/bin/infra-host host-stage"
    vm.guest(f"cd {FLEET}; {stage} pair vm {installation} admin.pub publisher.pub {generation} {oid}")
    vm.guest(f"mkdir {STATE}/guest; if {stage}; then exit 1; fi; rmdir {STATE}/guest; "
             f"test ! -e {STATE}/trial.json")
    if json.loads(Path(receipt).read_bytes())["target"] == "incus":
        # A real stopped instance still owns storage even without a running process.
        vm.guest(f"""
            incus init local:occupied --empty --project test --no-profiles -s fast
            if {stage} 2>/run/occupied-error; then exit 1; fi
            grep -F 'guests must be drained' /run/occupied-error
            test ! -e {STATE}/trial.json
            incus info local:occupied --project test
            incus delete local:occupied --project test
        """)
        print("verified refusal while a stopped guest occupied the test host", flush=True)
    vm.guest(f"touch {STATE}/preparing.json; if {stage}; then exit 1; fi; "
             f"test $(readlink -f /nix/var/nix/profiles/system) = {before}; "
             f"test ! -e {STATE}/trial.json; rm {STATE}/preparing.json")
    trial(vm,stage,before,after,key)
    for number, path in enumerate(successors, 2):
        receipt=json.loads(Path(path).read_bytes())
        assert receipt["target"]=="gateway"
        before, after = after, receipt["closure"]
        vm.tools(after)
        revision=run("git","-C",ROOT,"rev-parse",f"HEAD~{number}").decode().strip()
        doc["catalog"]["gateway"]["releases"].append(dict(
            version=f"1.0.{number}", revision=revision, build=receipt))
        assert deliver_bundle(vm,publish,False)[0]==str(number)
        vm.guest(f"systemd-run --unit=next-host-trial --on-active=3s {stage} reboot")
        vm.wait(f"test $(readlink -f /run/booted-system) = {after} && "
                f"test $(readlink -f /nix/var/nix/profiles/system) = {after} && "
                f"test $(cat /etc/trial-generation) = {number} && systemctl is-active host-trial")
        confirmed=json.loads(vm.guest(f"cat {STATE}/confirmed.json",read_only=True))
        assert (confirmed["generation"],confirmed["before"],confirmed["after"])==(number,before,after)
        assert vm.guest("cat /var/lib/host-provision/keys/reader.pub",read_only=True)==key
        print("verified recurring host promotion",number,flush=True)


def trial(vm,stage,before,after,key,occupied=False):
    names = ["demo"] if occupied is True else occupied
    if occupied:
        command = stage.removesuffix(" host-stage")
        vm.guest(f"""
            {command} hold {names[-1]}
            if {stage}; then exit 1; fi
            test ! -e {STATE}/trial.json
            {command} unhold {names[-1]}
        """)
    vm.guest(f"{stage}; if {stage}; then exit 1; fi; mv {FLEET}/remote {FLEET}/offline")
    if occupied:
        assert vm.guest("incus list local: --project test -c s --format csv").lower().split()==[b"stopped"]*len(names)
    print("armed one-shot trial, intentionally withholding signed mirror", flush=True)
    vm.outer("restart", vm.vm, "--timeout", "120")
    vm.wait(f"test -e {STATE}/rejected.json && test $(readlink -f /run/booted-system) = {before} "
            "&& systemctl is-active provision-identity")
    assert vm.inspect() == "Running"
    if occupied:
        for name in names:
            vm.wait(f"incus exec local:{name} --project test -T -- /run/current-system/sw/bin/systemctl is-active reference.service")
    print("verified automatic fallback after candidate health rejection", flush=True)
    vm.guest(f"mv {FLEET}/offline {FLEET}/remote; if {stage}; then exit 1; fi; "
             f"systemd-run --unit=retry-host-trial --on-active=3s {stage} retry")
    vm.wait(f"test -e {STATE}/confirmed.json && test $(readlink -f /run/booted-system) = {after} "
            "&& systemctl is-active host-trial")
    if occupied:
        for name in names:
            vm.wait(f"incus exec local:{name} --project test -T -- /run/current-system/sw/bin/systemctl is-active reference.service")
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
    scenario, inventory, host, admin, runner, candidate, *successors = sys.argv[1:]
    plan = json.loads(Path(inventory).read_bytes())["vm"]["install"]
    assert plan["project"] == "test" and scenario == "host-"+plan["system"]
    iso, = (Path(json.loads(Path(host).read_bytes())["artifact"])/"iso").glob("*.iso")
    with tempfile.TemporaryDirectory() as scratch, contextlib.chdir(scratch), VM().create(iso) as vm:
        vm.install(plan)
        rehearse(vm, inventory, host, admin, runner, candidate, *successors)
