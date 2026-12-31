"""Disposable native Borg drill. Run from a new private directory outside the checkout."""
import argparse
import configparser
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time


def call(*args, data=None, **kwargs):
    if args[0]=="incus" and args[1] in ("list","exec"):
        from native import run
        return run(*args,input=data,timeout=180,**kwargs)
    return subprocess.check_output(args, input=data, timeout=180, **kwargs)


def write(path, obj):
    Path(path).write_text(json.dumps(obj))


def guest(*args):
    return call("incus", "exec", vm, "--project", "test", "--", *args).decode().strip()


def push(src, dst):
    call("incus", "file", "push", src, vm+dst, "--project", "test", "--mode=0600")


def setup():
    for key in ("signer", "server", "witness"):
        call("ssh-keygen", "-qt", "ed25519", "-N", "", "-f", key)
    for key in (("disaster",) if args.paired else ("source", "target", "disaster")):
        call("age-keygen", "-o", key, stderr=subprocess.DEVNULL)
    if args.inventory:
        plan = inventory["provisioning"]
        assert plan["guests"] == {"demo": dict(service="reference", protected=roles)}
    else:
        assignment = dict(service="reference", protected=roles)
        plan = dict(schema=1, project="test", id="vm", system="incus",
                    hostname="lab-virtual", guests=dict(demo=assignment))
    write("plans", dict(vm=dict(provisioning=plan)))
    vault = ["--test-vault", "v"*26] if args.paired and args.release_drill else []
    call("admin", "init", root, "disaster", "signer", *vault)
    if args.paired:
        recipient = guest("/run/current-system/sw/bin/provision", "init").splitlines()[0]
        call("ssh-keygen", "-qt", "ed25519", "-N", "", "-f", "publisher")
    else:
        recipient = call("age-keygen", "-y", "source").decode().strip()
    call("admin", "pair", root, "plans", "vm", recipient, "signer")
    call("admin", "provision", root, "plans", "signer", "demo")
    uid, gid = os.getuid(), os.getgid()
    Path("passwd").write_text(f"fixture:x:{uid}:{gid}::{root}:/run/current-system/sw/bin/bash\n")
    Path("group").write_text(f"fixture:x:{gid}:\n")
    Path("sshd.conf").write_text(f"""HostKey {root.parent}/server
AuthorizedKeysFile {root}/authorized_keys
PasswordAuthentication no
KbdInteractiveAuthentication no
AuthenticationMethods publickey
AllowUsers fixture
UsePAM no
""")
    Path("known").write_text("[localhost]:2222 "+Path("server.pub").read_text())


def bind():
    if stage == "source" and not root.exists():
        setup()
    if stage == "target" and not Path("rotated").exists():
        if not Path("source-stage/good/VERIFIED").is_file():
            raise ValueError("stage the original point first")
        call("admin", "revoke-writer", root, "signer", "demo")
        to = (guest("/run/current-system/sw/bin/provision", "init").splitlines()[0] if args.paired
              else call("age-keygen", "-y", "target").decode().strip())
        call("admin", "replace-host", root, "plans", "vm", to, "signer", "demo")
        Path("rotated").touch()
    if args.paired:
        config = configparser.ConfigParser(interpolation=None)
        config.read(root/"deployments/demo/repository/config")
        repository_id = config["repository"]["id"]
        assert re.fullmatch("[0-9a-f]{64}", repository_id)
    else:
        signed = json.loads((root/"hosts/vm.json").read_text())
        cipher = json.loads(signed["body"])["records"]["demo"]
        grant = json.loads(call("age", "-d", "-i", stage, data=cipher.encode()))["grant"]
        writer = json.loads(grant["writer"].removeprefix("test-"))
        if writer["assignment"] != dict(service="reference", protected=roles):
            raise ValueError("wrong test assignment")
        write(stage+".writer", writer)
        repository_id = writer["repository_id"]
    incus = "/run/current-system/sw/bin/incus"
    policy = "patch" if args.selection_drill else "manual"
    settings = ["user.service.revision="+args.revision, "user.infrastructure.version=1.0.0",
                "user.infrastructure.service=reference", "user.infrastructure.host=vm",
                "user.infrastructure.deployment=demo", "user.infrastructure.upgrade="+policy]
    if args.excluded_data:
        settings.append("user.service.data-backup=false")
    guest(incus, "config", "set", "local:demo", "--project", "test", *settings)
    uuid = guest(incus, "config", "get", "local:demo", "volatile.uuid", "--project", "test")
    guids = {r: int(guest("/run/current-system/sw/bin/zfs", "get", "-Hp", "-o", "value",
                         "guid", f"system/incus/{p}/custom/test_demo-{r}"))
             for r,p in (("persist","fast"), ("data","bulk"))}
    scope = dict(deployment="demo", uuid=uuid, network="br0" if args.release_drill or args.selection_drill else "none", service_id="a"*32,
                 repository_id=repository_id, guids=guids)
    endpoint = dict(user="fixture", host="localhost", port=2222)
    if args.paired:
        endpoint["paired"] = True
    write(stage+".bindings", dict(endpoint=endpoint, deployments=[scope]))
    if args.inventory:
        runtime = inventory["runtime"]
        assert runtime["guests"]["demo"]["upgrade"] == policy
        write("runtime", runtime)
    else:
        volumes = dict(persist=dict(pool="fast", sizeMiB=128),
                       data=dict(pool="bulk", sizeMiB=128, backup=not args.excluded_data))
        demo = dict(name="demo", host="vm", service="reference", upgrade=policy, cpu=1,
                    memoryMiB=512, rootMiB=4096, backup=dict(windows=["night"], retention=dict(last=2)),
                    volumes=volumes)
        write("runtime", dict(schema=1, project="test", id="vm", system="incus",
                              hostname="lab-virtual", backupConnections=1, guests=dict(demo=demo)))
    body = b"".join(hashlib.sha256(Path(name).read_bytes()).digest()
                    for name in ("runtime", stage+".bindings", "known"))
    Path(stage+".sig").write_bytes(call("ssh-keygen", "-Y", "sign", "-q", "-f", "signer",
                                      "-n", "infrastructure-test-backup-v1", "-", data=body))
    push("signer.pub", "/etc/infrastructure/backup-admin.pub")
    push(stage+".sig", "/etc/infrastructure/backups.sig")
    push("runtime", "/etc/infrastructure/runtime.json")
    push(stage+".bindings", "/etc/infrastructure/backups.json")
    push("known", "/etc/infrastructure/backup_known_hosts")
    if args.paired:
        plans = json.loads(Path("plans").read_bytes())
        plans["vm"]["runtime"] = json.loads(Path("runtime").read_bytes())
        write("plans", plans)
        if stage=="source":
            call("admin", "update-runtime", root, "plans", "vm", "2", "signer")
        # Installation-specific encrypted credentials cannot cross recipient changes.
        channel=Path("publication" if stage=="source" else "replacement-publication")
        (channel/"reader").mkdir(parents=True)
        writer=json.loads((root/"deployments/demo/receipt").read_bytes())["writer"]
        Path(stage+".fingerprint").write_text(writer)
        call("provision", "publish", channel, "vm", root/"hosts/vm.json",
             "publisher", "signer.pub", "publisher.pub")
        bundle = channel/"reader/bundle.json"
        push(bundle, "/run/bundle.json")
        push("publisher.pub", "/run/publisher.pub")
        guest("/run/current-system/sw/bin/provision", "pair",
              "/etc/infrastructure/backup-admin.pub", "/run/publisher.pub",
              hashlib.sha256(bundle.read_bytes()).hexdigest(), "/run/bundle.json")
    else:
        push(stage+".writer", "/run/infrastructure-backup/demo.json")
    push("credential", "/run/native-probe")
    print(stage, uuid, guids)


def witness():
    def inspect(file):
        return json.loads(guest("/run/current-system/sw/bin/cat",
                                "/var/lib/incus-backup/journals/"+file))
    point = inspect("demo.latest")
    if not re.fullmatch(r"backup-guests-[0-9]+-[0-9]+", point):
        raise ValueError("invalid point")
    receipt = inspect(f"test-demo-{point}/state.json")
    assert receipt["phase"] == "cleaned" and receipt["isolated"]
    deployment = root/"deployments/demo"
    if args.paired and args.release_drill:
        from native import vault_record
        secret = vault_record()
    else:
        secret = call("age", "-d", "-i", "disaster", deployment/"recovery.age")
    record = json.loads(secret)
    env = dict(os.environ, BORG_BASE_DIR=str(Path("client").absolute()), BORG_PASSPHRASE_FD="0")
    raw = call("borg", "extract", "--stdout", str(deployment/"repository")+"::"+point,
               "recovery.json", env=env, data=record["passphrase"].encode())
    manifest = json.loads(raw)
    assert hashlib.sha256(raw).hexdigest() == receipt["manifest_sha256"]
    assert manifest["release"]["image"] == args.image
    assert manifest["release"]["revision"] == args.revision
    assert manifest["scope"]["volumes"]["data"]["backup"] is not args.excluded_data
    assert sorted(manifest["sha256"]) == sorted(r+".zfs" for r in roles)
    signature = call("ssh-keygen", "-Y", "sign", "-n", "infrastructure-test-recovery-v1",
                     "-f", "witness", data=raw)
    out = Path(stage+"-stage")
    out.mkdir()
    write(out/"machine", identity)
    write(out/"proof", dict(body=raw.decode(), signature=signature.decode()))
    (out/"escrow").write_bytes(secret)
    cmd = ["admin", "recovery", "witness.pub", out/"proof"]
    call(*cmd, "stage", deployment/"repository", out/"good", data=secret)
    call(*cmd, "verify", out/"good", data=secret)
    assert (out/"good/data.zfs").exists() is not args.excluded_data
    print(point, receipt["manifest_sha256"], manifest["snapshots"])
    print("verified", [(p.name,p.stat().st_size) for p in (out/"good").glob("*.zfs")])


def select_release():
    assert Path("source-stage/good/VERIFIED").is_file()
    assert json.loads(Path("source-stage/machine").read_bytes()) == identity
    assert re.fullmatch(r"/nix/store/[a-z0-9]{32}-lifecycle-[0-9.]+/bin/lifecycle", args.runner)
    assert re.fullmatch(r"/nix/store/[a-z0-9]{32}-check-reference", args.check)
    receipt = json.loads(Path(args.check).read_bytes())
    assert receipt["target"] == "reference" and receipt["kind"] == "container"
    artifact = Path(receipt["artifact"])
    combined = hashlib.sha256()
    for part in ("metadata", "rootfs"):
        digest = hashlib.sha256()
        with (artifact/(part+".tar.xz")).open("rb") as stream:
            while chunk := stream.read(1024*1024):
                digest.update(chunk)
                combined.update(chunk)
        assert digest.hexdigest() == receipt[part+"Sha256"]
    assert combined.hexdigest() == receipt["incusFingerprint"] != args.image
    repo = "NicholasBehr/infrastructure"
    receipt.update(check=args.check, repository=repo, revision=args.candidate_revision,
                   tree=args.tree, version="1.0.1")
    before = dict(version="1.0.0", revision=args.revision, image=args.image)
    after = dict(version="1.0.1", revision=args.candidate_revision, image=combined.hexdigest())
    now = int(time.time())
    index = dict(schema=1, repository=repo, service="reference", generation=1,
                 issued=now-1, expires=now+1200, releases=[before, after], withdrawn=[])
    sw = "/run/current-system/sw/bin/"
    etc = "/etc/infrastructure/lifecycle/"
    guest(sw+"mkdir", "-p", etc)
    for role in ("admin", "builder", "publisher"):
        key = "selection-"+role
        if not Path(key).exists():
            call("ssh-keygen", "-qt", "ed25519", "-N", "", "-f", key)
        push(key+".pub", etc+role+".pub")

    def publish(name, body, role, namespace):
        write(name, body)
        Path(name+".sig").write_bytes(call("ssh-keygen", "-Y", "sign", "-q", "-f",
            "selection-"+role, "-n", namespace, "-", data=Path(name).read_bytes()))
        push(name, etc+name)
        push(name+".sig", etc+name+".sig")

    def select(error=None):
        result = subprocess.run(["incus", "exec", vm, "--project", "test", "--",
                                 args.runner, "select", "demo"], capture_output=True, timeout=45)
        if error:
            assert result.returncode and error in result.stderr and not result.stdout, result.stderr
            return
        assert result.returncode == 0, result.stderr
        return json.loads(result.stdout)

    def live():
        return json.loads(guest(sw+"incus", "list", "local:", "--project", "test",
                               "--format", "json"))[0]

    row = live()
    assert row["name"] == "demo" and row["status"] == "Running"
    assert set(row["expanded_devices"]) == {"persist", "data", "root", "eth0"}
    assert row["expanded_devices"]["eth0"]["network"] == "br0"
    build = after["image"]+".build"
    stream = "reference.releases"
    publish(stream, index, "publisher", "infrastructure-prod-releases-v1")
    select(b"invalid authorization signature")
    publish(stream, index, "publisher", "infrastructure-test-releases-v1")
    publish(build, receipt, "builder", "infrastructure-prod-build-v1")
    select(b"invalid authorization signature")
    publish(build, receipt, "builder", "infrastructure-test-build-v1")
    expected = dict(deployment="demo", service="reference", generation=1, installed=before,
                    policy="patch", held=False, selected=after)
    assert select() == expected and select() == expected
    if args.rotation:
        # A separate grant must agree with the fleet publication and backup scope.
        binding=json.loads(Path("source.bindings").read_bytes())["deployments"][0]
        runtime=inventory["runtime"]
        g=runtime["guests"]["demo"]
        volumes={role:dict(pool=spec["pool"],size_mib=spec["sizeMiB"],
                           guid=binding["guids"][role],backup=spec.get("backup",True))
                 for role,spec in g["volumes"].items()}
        scope=dict(schema=1,project="test",repository=repo,host="vm",instance=g["name"],
                   service=g["service"],upgrade=g["upgrade"],cpu=g["cpu"],memory_mib=g["memoryMiB"],
                   root_mib=g["rootMiB"],volumes=volumes,**{k:v for k,v in binding.items() if k!="guids"})
        publish("demo.grant",dict(scope=scope,revision=1,issued=now-1,expires=now+1200,enabled=True),
                "admin","infrastructure-test-deployment-v1")
        for file in ("metadata.tar.xz","rootfs.tar.xz"):
            push(artifact/file,"/run/"+file)
        guest(sw+"incus","image","import","/run/metadata.tar.xz","/run/rootfs.tar.xz","local:","--project","test")
        return
    publish(stream, dict(index, generation=2, withdrawn=[after["image"]]),
            "publisher", "infrastructure-test-releases-v1")
    assert select() == dict(expected, generation=2, selected=None)
    publish(stream, index, "publisher", "infrastructure-test-releases-v1")
    select(b"release history conflict")
    current = live()
    for field in ("name", "status", "config", "expanded_devices", "last_used_at"):
        assert current[field] == row[field], field
    print("native patch selection, namespace isolation, withdrawal and replay rejection passed")


def withdraw():
    assert Path("source-stage/good/VERIFIED").is_file()
    assert json.loads(Path("source-stage/machine").read_bytes()) == identity
    assert not Path("source.writer").exists()
    provision = "/run/current-system/sw/bin/provision"
    recipient = guest(provision, "init").splitlines()[0]
    bundle = Path("publication/reader/bundle.json")
    push(bundle, "/run/previous.json")
    write("plan", json.loads(Path("plans").read_bytes())["vm"])
    Path("withdrawn").write_bytes(call("provision", "approve", "plan", recipient, "4",
                                       "signer", root/"hosts/vm.json", data=b'{"demo":null}'))
    call("provision", "publish", "publication", "vm", "withdrawn", "publisher")
    push(bundle, "/run/withdrawal.json")
    guest(provision, "receive", "/run/withdrawal.json")
    for replay in (False, True):
        if replay:
            result = subprocess.run(["incus", "exec", vm, "--project", "test", "--",
                                     provision, "receive", "/run/previous.json"],
                                    capture_output=True, timeout=60)
            assert result.returncode and b"rollback or conflicting generation" in result.stderr
        report = json.loads(guest(provision, "reconcile"))
        assert (report["generation"], report["revision"]) == (2, 4)
        assert report["guests"]["demo"] == dict(decision="review", granted=False, observed="running")
    print("withdrawal and replay rejection verified with demo running")


def approve_release():
    """Observe source destruction from the outer test project before signing."""
    if (stage != "target" or not args.release_drill or args.excluded_data
            or not Path("rotated").is_file()):
        raise ValueError("requires a replacement with a rotated writer")
    source = json.loads(Path("source-stage/machine").read_bytes())
    assert source["name"] == name.removesuffix("target")+"source"
    # Check the whole restricted project so a rename cannot hide the source.
    rows = json.loads(call("incus", "list", "lab-test:", "--project", "test", "--format=json"))
    assert all(row["name"] != source["name"] and
               row["config"]["volatile.uuid"] != source["uuid"] for row in rows)
    disks = json.loads(call("incus","storage","volume","list","lab-test:fast",
                            "--project","test","--format=json"))
    assert all(disk["name"] != source["name"] for disk in disks)
    assert json.loads(Path("target-stage/machine").read_bytes()) == identity
    for side in ("source", "target"):
        folder = Path(side+"-stage")
        call("admin","recovery","witness.pub",folder/"proof","verify",folder/"good",
             data=(folder/"escrow").read_bytes())
    original = json.loads(Path("source-stage/proof").read_bytes())
    prior = json.loads(original["body"])
    current = json.loads(Path("target-stage/proof").read_bytes())["body"].encode()
    for side, manifest in (("source", prior), ("target", json.loads(current))):
        binding, = json.loads(Path(side+".bindings").read_bytes())["deployments"]
        assert binding["network"] == "br0" and binding["uuid"] == manifest["scope"]["uuid"]
        assert binding["repository_id"] == manifest["scope"]["repository_id"]
    point = json.loads(current)["recovery_point"]
    assert re.fullmatch(r"backup-guests-[0-9]+-[0-9]+", point)
    path = f"/var/lib/incus-backup/journals/test-demo-{point}/state.json"
    receipt = call("incus","exec",vm,"--project","test","-T","--","/run/current-system/sw/bin/cat",path)
    state = json.loads(receipt)
    assert state["manifest_sha256"] == hashlib.sha256(current).hexdigest()
    assert state["scope"]["network"] == "br0" and state["isolated"] and state["phase"] == "cleaned"
    assert state["scope"]["uuid"] == json.loads(current)["scope"]["uuid"]
    # Verify provider state directly, independent of the guest's receipt.
    policy = (root/"authorized_keys").read_text()
    keys={hashlib.sha256(" ".join(line.split()[-3:-1]).encode()).hexdigest()
          for line in policy.splitlines() if line.startswith("restrict,")}
    for side in ("source","target"):
        if args.paired:
            fingerprint=Path(side+".fingerprint").read_text()
        else:
            writer = json.loads(Path(side+".writer").read_bytes())
            with tempfile.TemporaryDirectory(dir=".") as home:
                key = Path(home)/"key"
                key.write_text(writer["private_key"])
                public = call("ssh-keygen","-y","-f",key).decode().split()[:2]
            fingerprint=hashlib.sha256(" ".join(public).encode()).hexdigest()
        assert (fingerprint in keys) == (side=="target")
    issued = int(time.time())
    body = json.dumps(dict(prior_uuid=prior["scope"]["uuid"], prior_owner="destroyed",
        writer_revoked=True, prior_manifest_sha256=hashlib.sha256(original["body"].encode()).hexdigest(),
        receipt_sha256=hashlib.sha256(receipt).hexdigest(), issued=issued, expires=issued+300)).encode()
    files = {"demo.origin":original["body"].encode(), "demo.origin.sig":original["signature"].encode(),
             "demo.release":body, "fence-witness.pub":Path("witness.pub").read_bytes()}
    for role,key in (("admin","signer"),("witness","witness")):
        files[f"demo.release.{role}.sig"] = call("ssh-keygen","-Y","sign","-q","-f",key,
            "-n",f"infrastructure-test-{role}-recovery-release-v1","-",data=body)
    for file,content in files.items():
        Path(file).write_bytes(content)
        push(file,"/etc/infrastructure/"+file)
    print("verified previous VM and disk absent, writer replaced and both recovery points intact")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["bind", "witness", "withdraw", "approve-release", "select"])
    parser.add_argument("stage", choices=["source", "target"])
    parser.add_argument("vm")
    parser.add_argument("revision")
    parser.add_argument("image")
    parser.add_argument("--excluded-data", action="store_true")
    parser.add_argument("--release-drill", action="store_true")
    parser.add_argument("--selection-drill", action="store_true")
    parser.add_argument("--paired", action="store_true")
    parser.add_argument("--inventory", type=Path)
    parser.add_argument("--rotation",action="store_true")
    parser.add_argument("--runner")
    parser.add_argument("--check")
    parser.add_argument("--tree")
    parser.add_argument("--candidate-revision")
    args = parser.parse_args()
    if args.inventory:
        inventory = json.loads(args.inventory.read_bytes())["vm"]
    if args.action == "select":
        if not (args.selection_drill and args.runner and args.check
                and re.fullmatch("[0-9a-f]{40}|[0-9a-f]{64}", args.candidate_revision or "")
                and args.candidate_revision != args.revision
                and re.fullmatch(f"[0-9a-f]{{{len(args.candidate_revision)}}}", args.tree or "")):
            parser.error("select requires --selection-drill, --runner, --check, a distinct "
                         "--candidate-revision and its --tree")
    if args.paired and args.stage=="target" and not args.release_drill:
        parser.error("paired replacement requires a recovery drill")
    if args.paired and args.release_drill:
        if not (args.inventory and args.selection_drill and Path("op").is_file() and Path("ack").is_file()):
            parser.error("paired recovery requires inventory and the synthetic vault")
        os.environ["PATH"]=str(Path.cwd())+":"+os.environ["PATH"]
    if args.selection_drill and (not args.paired or args.excluded_data):
        parser.error("selection requires a paired source with protected data")
    if args.action == "withdraw" and not args.paired:
        parser.error("withdraw requires --paired")
    stage, vm = args.stage, args.vm
    root = Path("provider").absolute()
    if os.getuid() == 0 or Path.cwd().stat().st_mode & 0o077 or not __debug__:
        raise ValueError("expected private unprivileged test directory and assertions")
    os.umask(0o077)
    if not re.fullmatch(r"lab-test:[a-z][a-z0-9-]*-"+stage, vm):
        raise ValueError("invalid test VM")
    name = vm.split(":")[1]
    machines = json.loads(call("incus", "list", "lab-test:", name.removesuffix(stage),
                               "--project", "test", "--format", "json"))
    if len(machines) != 1:
        raise ValueError("expected only the current drill VM")
    machine = machines[0]
    if (machine["name"] != name or machine["project"] != "test"
            or machine["type"] != "virtual-machine" or machine["status"] != "Running"
            or machine["config"].get("user.infrastructure.operation") != name
            or set(machine["expanded_devices"]) != {"root"}):
        raise ValueError("unexpected test resource or attached device")
    if not guest("/run/current-system/sw/bin/cat", "/etc/infrastructure/identity").startswith("test vm incus lab-virtual "):
        raise ValueError("unexpected installation")
    if args.release_drill and machine["expanded_devices"]["root"]["pool"] != "fast":
        raise ValueError("release drill expects the disposable fast pool")
    identity = dict(name=name, uuid=machine["config"]["volatile.uuid"])
    roles = ["persist"] if args.excluded_data else ["persist", "data"]
    if args.action == "bind":
        bind()
    elif args.action == "select":
        select_release()
    elif args.action == "withdraw":
        withdraw()
    elif args.action == "approve-release":
        approve_release()
    else:
        witness()
