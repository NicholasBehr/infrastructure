"""Supply synthetic enrollment and signed artifacts to an empty native VM."""
import json
from pathlib import Path
import re
import secrets


def deploy(vm, plan, inventory, host, admin, runner, receipt, revision, tree, contract, publish_source):
    from native import HASH, INSIDE, deliver_build

    assert vm.stage == "source" and set(plan["runtime"]["guests"]) == {"demo"}
    assert re.fullmatch(r"/nix/store/[a-z0-9]{32}-check-reference", str(receipt))
    image = json.loads(Path(receipt).read_bytes())
    fingerprint = image["incusFingerprint"]
    assert re.fullmatch("[0-9a-f]{64}", fingerprint)
    Path("credential").write_bytes(secrets.token_hex(32).encode())
    contract("bind", "--first-install")
    published = publish_source(vm, inventory, host, admin, runner, receipt, None, revision, None)
    command = f"{runner}/bin/infra-host reconcile"
    preview = json.loads(vm.guest(command+" --dry-run"))["guests"]["demo"]
    assert preview["observed"] == "missing" and preview["plan"]["action"] == "prepare-install"
    assert preview["plan"]["selected"]["image"] == fingerprint

    # This disposable builder signs the inspected base. The host imports from
    # the mirror itself, and must reject partial or damaged delivery.
    keys = "/etc/infrastructure/lifecycle/"
    artifacts = "/var/lib/host-provision/artifacts/"+fingerprint+"/"
    vm.guest(f"umask 077; mkdir -p {keys} {artifacts} /run/infrastructure-lifecycle/client")
    deliver_build(vm.push,receipt,"1.0.0",revision,tree)
    vm.guest(f"echo damaged > {artifacts}metadata.tar.xz; "
             f"if {command}; then exit 1; fi; "
             'test -z "$(incus list local: --project test -c n --format csv)"; '
             'test ! -e /var/lib/infrastructure-lifecycle/demo/placement')
    for name in ("metadata.tar.xz", "rootfs.tar.xz"):
        vm.push(Path(image["artifact"])/name, artifacts+name)
    report = json.loads(vm.guest(command))["guests"]["demo"]
    assert report["outcome"] == "installed" and report["observed"] == "missing", report

    # Verify the controller captured actual identities and left the guest isolated.
    recorded = json.loads(vm.guest("cat /var/lib/infrastructure-lifecycle/demo/placement/identity.json"))
    row, = json.loads(vm.guest("incus list local: --project test --format json"))
    assert row["config"]["volatile.uuid"] == recorded["uuid"] and row["status"] == "Running"
    assert row["config"]["boot.autostart"] == "false" and "eth0" not in row["expanded_devices"]
    assert set(recorded["guids"]) == {"data", "persist"} and len(set(recorded["guids"].values())) == 2
    vm.guest(INSIDE+"reference-check verify data", input=Path("credential").read_bytes())
    for role, size in (("persist", 2), ("data", 8)):
        vm.guest(INSIDE+f"dd if=/dev/urandom of=/{role}/kept bs=1M count={size} status=none")
    print("verified damaged artifact rejection, autonomous placement and offline enrollment", flush=True)
    return vm.guest(HASH), published
