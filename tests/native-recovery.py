"""Disposable native Borg drill. Run from a new private directory outside the checkout."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import time

from native import evidence, suffix, vault_record


def call(*args, data=None, **kwargs):
    if args[0]=="incus" and args[1] in ("list","exec","file","storage"):
        from native import run
        return run(*args,input=data,timeout=180,**kwargs)
    return subprocess.check_output(args, input=data, timeout=180, **kwargs)


def write(path, obj):
    Path(path).write_text(json.dumps(obj))


def guest(*args,read_only=False):
    return call("incus", "exec", vm, "--project", "test", "--", *args,read_only=read_only).decode().strip()


def push(src, dst):
    call("incus", "file", "push", src, vm+dst, "--project", "test", "--mode=0600")


def setup():
    for key in ("signer", "server", "witness"):
        call("ssh-keygen", "-qt", "ed25519", "-N", "", "-f", key)
    call("age-keygen", "-o", "disaster", stderr=subprocess.DEVNULL)
    plan = inventory["provisioning"]
    assert service in ("reference","prowlarr") and plan["guests"] == {name: dict(service=service, protected=roles) for name in subjects}
    write("plans", {key:dict(provisioning=item["provisioning"]) for key,item in plans.items()})
    call("admin","init",root,"disaster","signer","--test-vault","v"*26)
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
    directory="/var/lib/host-provision/writers"
    push("signer.pub","/etc/infrastructure/backup-admin.pub")
    guest("/run/current-system/sw/bin/mkdir","-p","-m700",directory)
    admin=args.admin+"/bin/admin"
    scopes=[bind_one(directory,admin,name) for name in subjects]
    endpoint = dict(user="fixture", host="localhost", port=2222)
    bindings=stage+("-peer" if owner=="peer" else "")+".bindings"
    write(bindings, dict(endpoint=endpoint, deployments=scopes))
    body = b"".join(hashlib.sha256(Path(name).read_bytes()).digest()
                    for name in (bindings, "known"))
    Path(stage+".sig").write_bytes(call("ssh-keygen", "-Y", "sign", "-q", "-f", "signer",
                                      "-n", "infrastructure-test-binding-v2", "-", data=body))
    push(stage+".sig", "/etc/infrastructure/backups.sig")
    push(bindings, "/etc/infrastructure/backups.json")
    push("known", "/etc/infrastructure/backup_known_hosts")
    if service=="reference" and "demo" in subjects:
        push("credential", "/run/native-probe")
    print(stage,"bound",subjects)
    if "second" in subjects:
        push("credential-second","/run/native-probe-second")


def bind_one(directory,admin,name):
    tag=suffix(name)
    pin=guest(admin,"direct-init",directory,owner,name,"/etc/infrastructure/backup-admin.pub")
    assert re.fullmatch("[0-9a-f]{64}",pin)
    peer=Path(stage)/name
    peer.mkdir(parents=True)
    (peer/"peer").write_bytes(call("incus","exec",vm,"--project","test","-T","--",
                                   "/run/current-system/sw/bin/cat",directory+"/"+name+"/peer"))
    cmd=["admin","direct-session",root,"plans","signer",owner,name,stage,pin]
    if stage=="target":
        assert (evidence("source",name)/"good/VERIFIED").is_file()
        call("admin","revoke-writer",root,"signer",name)
        cmd+=["--replace-revoked",Path("source"+tag+".fingerprint").read_text()]
    # The controller relays the signed message only over the private Incus channel.
    with subprocess.Popen(cmd,stdin=subprocess.PIPE,stdout=subprocess.PIPE) as sender:
        try:
            message=sender.stdout.readline()
            assert message
            ack=call("incus","exec",vm,"--project","test","-T","--",admin,
                     "direct-accept",directory+"/"+name,data=message)
            sender.stdin.write(ack)
            sender.stdin.close()
            receipt=json.loads(sender.stdout.readline())
            assert sender.wait(timeout=60)==0
        finally:
            if sender.poll() is None:
                sender.kill()
    assert not (root/"deployments"/name/"writer.age").exists()
    assert not any((root/"hosts").iterdir())
    Path(stage+tag+".fingerprint").write_text(receipt["writer"])
    if stage=="target":
        assert receipt["writer"]!=Path("source"+tag+".fingerprint").read_text()
        Path("rotated"+tag).touch()
    repository_id=receipt["repository"]
    incus = "/run/current-system/sw/bin/incus"
    policy = inventory["runtime"]["guests"][name]["upgrade"]
    assert policy=="patch"
    settings = ["user.service.revision="+args.revision, "user.infrastructure.version=1.0.0",
                "user.infrastructure.service="+service, "user.infrastructure.host="+owner,
                "user.infrastructure.deployment="+name, "user.infrastructure.upgrade="+policy]
    if args.first_install:
        assert stage == "source" and guest(incus, "list", "local:", "--project", "test", "-c", "n", "--format", "csv") == ""
        uuid, guids = "", {}
    else:
        guest(incus, "config", "set", "local:"+name, "--project", "test", *settings)
        uuid = guest(incus, "config", "get", "local:"+name, "volatile.uuid", "--project", "test",read_only=True)
        guids = {r: int(guest("/run/current-system/sw/bin/zfs", "get", "-Hp", "-o", "value",
                             "guid", f"system/incus/{p}/custom/test_{name}-{r}",read_only=True))
                 for r,p in (("persist","fast"), ("data","bulk"))}
    scope = dict(deployment=name, uuid=uuid, network="br0", service_id=("a" if name=="demo" else "b")*32,
                 repository_id=repository_id, guids=guids)
    if args.first_install:
        key=call("incus","exec",vm,"--project","test","-T","--","/run/current-system/sw/bin/cat",
                 "/var/lib/host-provision/keys/reader.pub")
        scope["first_install"]=hashlib.sha256(key).hexdigest()
    return scope


def witness(name):
    def inspect(file):
        return json.loads(guest("/run/current-system/sw/bin/cat",
                                "/var/lib/incus-backup/journals/"+file))
    point = inspect(name+".latest")
    if not re.fullmatch(r"backup-guests-[0-9]+-[0-9]+", point):
        raise ValueError("invalid point")
    receipt = inspect(f"test-{name}-{point}/state.json")
    assert receipt["phase"] == "cleaned" and receipt["isolated"]
    deployment = root/"deployments"/name
    secret = vault_record(name)
    record = json.loads(secret)
    env = dict(os.environ, BORG_BASE_DIR=str(Path("client").absolute()), BORG_PASSPHRASE_FD="0")
    raw = call("borg", "extract", "--stdout", str(deployment/"repository")+"::"+point,
               "recovery.json", env=env, data=record["passphrase"].encode())
    manifest = json.loads(raw)
    assert hashlib.sha256(raw).hexdigest() == receipt["manifest_sha256"]
    assert manifest["release"]["image"] == args.image
    assert manifest["release"]["revision"] == args.revision
    assert manifest["scope"]["volumes"]["data"]["backup"] is True
    assert sorted(manifest["sha256"]) == sorted(r+".zfs" for r in roles)
    signature = call("ssh-keygen", "-Y", "sign", "-n", "infrastructure-test-recovery-v1",
                     "-f", "witness", data=raw)
    out = evidence(stage,name)
    out.mkdir()
    write(out/"machine", identity)
    write(out/"proof", dict(body=raw.decode(), signature=signature.decode()))
    (out/"escrow").write_bytes(secret)
    cmd = ["admin", "recovery", "witness.pub", out/"proof"]
    call(*cmd, "stage", deployment/"repository", out/"good", data=secret)
    call(*cmd, "verify", out/"good", data=secret)
    assert (out/"good/data.zfs").exists() is True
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
    assert receipt["incusFingerprint"]!=args.image
    guest("/run/current-system/sw/bin/mkdir","-p","/etc/infrastructure/lifecycle")
    from native import deliver_build
    def publish(source,dest):
        if args.rotation:
            if source == "builder.pub":
                return  # The builder was pinned during initial placement.
            dest = "/var/lib/lab-forge/"+source
        push(source,dest)
    deliver_build(publish,args.check,"1.0.1",args.candidate_revision,args.tree)
    if args.rotation:
        inbox="/var/lib/lab-forge/"+receipt["incusFingerprint"]
        guest("/run/current-system/sw/bin/mkdir","-p",inbox)
        for file in ("metadata.tar.xz","rootfs.tar.xz"):
            push(artifact/file,inbox+"/"+file)


def approve_release():
    """Observe source destruction from the outer test project before signing."""
    if (stage != "target" or not args.release_drill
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
    assert re.fullmatch(r"/nix/store/[a-z0-9]{32}-lifecycle-[0-9.]+/bin/lifecycle", args.runner)
    controller=str(Path(args.runner).with_name("infra-host"))
    # Pin the same independent witness used for the original restore before
    # delivering the permit. A reconstructed root alone is never releasable.
    guest("/run/current-system/sw/bin/cp","/run/witness.pub","/etc/infrastructure/fence-witness.pub")
    denied=guest("/run/current-system/sw/bin/bash","-euc",
                 'if "$1" reconcile; then exit 1; fi', "test", controller)
    def fenced():
        for subject in subjects:
            guest("/run/current-system/sw/bin/incus","exec","local:"+subject,"--project","test","-T","--",
                  "/run/current-system/sw/bin/test","!","-e","/sys/class/net/eth0",read_only=True)
    def refused(output):
        plans=json.loads(output)["guests"]
        assert all(plans[k]["plan"]["action"]=="review" for k in subjects)
        fenced()
    refused(denied)
    permits={subject:permit(subject,source) for subject in subjects}
    def deliver(order):
        for subject,owner in zip(subjects,order,strict=True):
            for file in permits[owner][0]:
                push(file,"/etc/infrastructure/"+subject+file.removeprefix(owner))
    if len(subjects)>1:
        deliver(reversed(subjects))
        refused(guest("/run/current-system/sw/bin/bash","-euc",
                      'if "$1" reconcile; then exit 1; fi', "test", controller))
        print("cross-deployment release permits rejected",flush=True)
    deliver(subjects)
    print("verified previous VM and disk absent, writers replaced and recovery points intact",flush=True)
    # Loss of the mirror must block even a valid dual-signed release.
    guest("/run/current-system/sw/bin/bash","-euc", """
        export PATH=/run/current-system/sw/bin
        cd /var/lib/host-provision/fleet
        mv remote /run/unavailable
        trap 'mv /run/unavailable remote' EXIT
        if "$1" reconcile; then exit 1; fi
    """, "test", controller)
    fenced()
    def plans(*opts):
        return json.loads(guest(controller,"reconcile",*opts))["guests"]
    preview=plans("--dry-run")
    for subject,(_,origin,_,_) in permits.items():
        assert preview[subject]["plan"]==dict(action="release-recovery",origin=origin)
    results=plans()
    final=plans("--dry-run")
    for subject,(_,_,path,point) in permits.items():
        result=results[subject]
        assert result["plan"]==preview[subject]["plan"] and result["outcome"]=="released",result
        assert final[subject]["plan"]["action"]=="current"
        record=json.loads(guest("/run/current-system/sw/bin/cat",path.replace("/state.json","/release.json")))
        assert record["phase"]=="online" and record["point"]==point
    print("verified host-driven recovery release, missing authorization and missing mirror gates")


def permit(subject,source):
    assert Path("rotated"+suffix(subject)).is_file()
    for side, machine_id in (("source",source),("target",identity)):
        assert json.loads((evidence(side,subject)/"machine").read_bytes())==machine_id
    for side in ("source", "target"):
        folder = evidence(side,subject)
        call("admin","recovery","witness.pub",folder/"proof","verify",folder/"good",
             data=(folder/"escrow").read_bytes())
    original = json.loads((evidence("source",subject)/"proof").read_bytes())
    prior = json.loads(original["body"])
    current = json.loads((evidence("target",subject)/"proof").read_bytes())["body"].encode()
    for side, manifest in (("source", prior), ("target", json.loads(current))):
        bindings=json.loads(Path(side+".bindings").read_bytes())["deployments"]
        binding, = [item for item in bindings if item["deployment"]==subject]
        assert manifest["scope"]["deployment"]==subject
        assert binding["network"] == "br0" and binding["uuid"] == manifest["scope"]["uuid"]
        assert binding["repository_id"] == manifest["scope"]["repository_id"]
    point = json.loads(current)["recovery_point"]
    assert re.fullmatch(r"backup-guests-[0-9]+-[0-9]+", point)
    path = f"/var/lib/incus-backup/journals/test-{subject}-{point}/state.json"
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
        fingerprint=Path(side+suffix(subject)+".fingerprint").read_text()
        assert (fingerprint in keys) == (side=="target")
    issued = int(time.time())
    body = json.dumps(dict(prior_uuid=prior["scope"]["uuid"], prior_owner="destroyed",
        writer_revoked=True, prior_manifest_sha256=hashlib.sha256(original["body"].encode()).hexdigest(),
        receipt_sha256=hashlib.sha256(receipt).hexdigest(), issued=issued, expires=issued+300)).encode()
    files = {subject+".origin":original["body"].encode(), subject+".origin.sig":original["signature"].encode(),
             subject+".release":body}
    for role,key in (("admin","signer"),("witness","witness")):
        files[f"{subject}.release.{role}.sig"] = call("ssh-keygen","-Y","sign","-q","-f",key,
            "-n",f"infrastructure-test-{role}-recovery-release-v1","-",data=body)
    for file,content in files.items():
        Path(file).write_bytes(content)
    return files,hashlib.sha256(original["body"].encode()).hexdigest(),path,point


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["bind", "witness", "approve-release", "select"])
    parser.add_argument("stage", choices=["source", "target"])
    parser.add_argument("vm")
    parser.add_argument("revision")
    parser.add_argument("image")
    parser.add_argument("--admin",required=True)
    parser.add_argument("--release-drill", action="store_true")
    parser.add_argument("--first-install", action="store_true")
    parser.add_argument("--owner",default="vm",choices=["vm","peer"])
    parser.add_argument("--inventory", type=Path)
    parser.add_argument("--rotation",action="store_true")
    parser.add_argument("--runner")
    parser.add_argument("--check")
    parser.add_argument("--tree")
    parser.add_argument("--candidate-revision")
    args = parser.parse_args()
    if args.inventory:
        owner=args.owner
        plans=json.loads(args.inventory.read_bytes())
        inventory=plans[owner]
        subjects=sorted(inventory["runtime"]["guests"])
        service=inventory["runtime"]["guests"][subjects[0]]["service"]
        if owner=="peer":
            assert subjects==["second"] and service=="reference" and args.stage=="source"
            assert args.action in ("bind","witness") and not args.first_install
        else:
            assert subjects==["demo"] or (subjects==["demo","second"] and (args.release_drill or (args.stage=="source" and args.action=="bind")) and not args.first_install and service=="reference")
    if args.action == "select":
        if not (args.runner and args.check
                and re.fullmatch("[0-9a-f]{40}|[0-9a-f]{64}", args.candidate_revision or "")
                and args.candidate_revision != args.revision
                and re.fullmatch(f"[0-9a-f]{{{len(args.candidate_revision)}}}", args.tree or "")):
            parser.error("select requires --runner, --check, a distinct "
                         "--candidate-revision and its --tree")
    if not (args.inventory and Path("op").is_file() and Path("ack").is_file()
            and re.fullmatch(r"/nix/store/[a-z0-9]{32}-admin-[0-9.]+",args.admin)):
        parser.error("expected the private test harness")
    if args.stage=="target" and not args.release_drill:
        parser.error("replacement requires recovery")
    os.environ["PATH"]=str(Path.cwd())+":"+os.environ["PATH"]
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
    if not guest("/run/current-system/sw/bin/cat", "/etc/infrastructure/identity").startswith(f"test {owner} incus {inventory['runtime']['hostname']} "):
        raise ValueError("unexpected installation")
    if args.release_drill and machine["expanded_devices"]["root"]["pool"] != "fast":
        raise ValueError("release drill expects the disposable fast pool")
    identity = dict(name=name, uuid=machine["config"]["volatile.uuid"])
    roles = ["persist", "data"]
    if args.action == "bind":
        bind()
    elif args.action == "select":
        select_release()
    elif args.action == "approve-release":
        approve_release()
    else:
        for subject in subjects:
            witness(subject)
