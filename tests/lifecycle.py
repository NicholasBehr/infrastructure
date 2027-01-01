"""Black-box lifecycle tests. No system Incus, ZFS, credentials or backup storage."""
import copy
import hashlib
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

# These commands are private to the fixture build. Real tools are never resolved.
def simulate():
    base = Path(os.environ["FIXTURE_ROOT"])
    os.chdir(base)
    tool = Path(sys.argv[0]).name
    args = sys.argv[1:]
    state = Path("state")
    row = json.loads(state.read_text())
    cfg, devices = row["expanded_config"], row["expanded_devices"]
    plan = json.loads(Path("etc/infrastructure/lifecycle/demo.json").read_text())
    deployment = plan["deployment"]
    fault = Path("fault").read_text()
    journal = Path("var/lib/infrastructure-lifecycle/demo/current.json")
    def replace_stream():
        for suffix in ("", ".sig"):
            Path("next"+suffix).replace("etc/infrastructure/lifecycle/reference.releases"+suffix)
    logs = Path("calls")
    with logs.open("a") as f:
        print(tool, *args, file=f)
    if tool == "mock-capture":
        assert args == ["demo"]
        backup = Path("var/lib/incus-backup/journals")
        post = cfg["volatile.base_image"] == plan["after"]["image"]
        if post:
            assert "eth0" not in devices and row["status"] == "Running"
        if not post and fault=="fleet-capture":
            Path("fleet/later-main").replace("fleet/remote/refs/heads/main")
            Path("fleet/later").replace("fleet/remote/refs/tags/state/00000000000000000002")
        if not post and fault=="withdraw-capture" and Path("next").exists():
            replace_stream()
        if not post and fault=="lost-grant":
            journal.with_name("grant.json").unlink()
        if not post and fault=="lost-checkpoint":
            journal.with_name("releases.json").unlink()
        if fault == ("post-failure" if post else "backup-failure"):
            sys.exit(1)
        with (backup/"demo.lock").open("a+") as lock:
            try:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            except BlockingIOError:
                pass
            else:
                raise AssertionError("capture missing instance lock")
        point = "backup-guests-" + ("2" if post else "1")
        snapshots = [{"pool":v["pool"],"volume":"demo-"+r,"snapshot":point}
                     for r,v in plan["volumes"].items() if v["backup"]]
        if fault == "incomplete":
            snapshots.pop()
        receipt = dict(schema_version=1,project="prod",instance="demo",instance_id=plan["uuid"],
                       instance_kind="container",phase="cleaned",original_status="Running",
                       recovery_point=point,snapshots=snapshots,binding=dict(
                           service_id=plan["service_id"], repository_id=plan["repository_id"],
                           revision=cfg["user.service.revision"],image=cfg["volatile.base_image"]))
        if fault == "wrong-image" and post:
            receipt["binding"]["image"]=plan["before"]["image"]
        directory = backup / ("prod-demo-" + point)
        directory.mkdir(exist_ok=True)
        scope = {k:v for k,v in plan.items() if k not in ("generation","issued","expires","before","after")}
        receipt.update(scope=scope,release=plan["after" if post else "before"],rotation=True,
                       isolated=post,transition=json.loads(journal.read_text())["binding"],
                       since=str(time.time_ns()),manifest_sha256="c"*64)
        if fault=="wrong-binding":
            receipt["transition"]="0"*64
        if fault=="stale":
            receipt["since"]="1"
        raw=json.dumps(receipt).encode()
        if fault!="no-receipt":
            (directory / "state.json").write_bytes(raw+(b" " if fault=="changed-receipt" else b""))
        (backup/"demo.latest").write_text(json.dumps(point))
        digest=hashlib.sha256(raw).hexdigest()
        if fault!="empty-receipt":
            print(digest)
        if fault=="multiple-receipts":
            print(digest)
        return
    if fault=="withdraw-locked" and Path("var/lib/incus-backup/journals/demo.pending").exists() and Path("next").exists():
        replace_stream()
    if tool == "zfs":
        dataset = args[-1]
        if args[-2]=="encryption":
            assert dataset=="system/host/staging"
            print("off" if fault=="unencrypted" else "aes-256-gcm")
            return
        role = dataset.split("prod_"+deployment+"-")[-1].split("@")[0]
        value = plan["volumes"][role]["guid"]
        if args[0]=="send":
            assert "@snapshot-backup-guests-" in dataset
            assert row["status"]=="Running" or fault=="stopped"
            if fault=="stream-failure":
                sys.exit(1)
            if fault=="fleet":
                print(deployment+" stream "+role)
            else:
                print("synthetic stream "+role)
        elif args[0]=="list" and "-r" in args:
            print(dataset)
        elif args[0] == "list":
            print(dataset + "@snapshot-shutdown-5")
            if fault == "newer-snapshot":
                print(dataset + "@unexpected")
        elif args[-2] == "type":
            print("filesystem")
        elif args[-2] == "mounted":
            print("no" if row["status"]=="Stopped" else "yes")
        else:
            assert args[-2] == "guid"
            if "@" in dataset:
                value += 10
                if fault == "replaced" and cfg["volatile.base_image"]==plan["after"]["image"]:
                    value += 1
            print(value)
        return
    assert tool == "incus" and "--force" not in args
    ix = args.index("--project")
    assert args[ix+1] == "prod" and any(x.startswith("local:") for x in args)
    del args[ix:ix+2]
    if args[0] == "list":
        print(json.dumps([row,row] if fault=="duplicate" else [row]))
    elif args[:2] == ["snapshot","list"]:
        print(json.dumps([{"name":"manual"}] if fault=="root-snapshot" else []))
    elif args[:2]==["image","export"]:
        assert args[2]=="local:"+cfg["volatile.base_image"]
        Path(args[3]).write_bytes(b"metadata")
        Path(args[3]+".root").write_text(cfg["user.infrastructure.version"])
    elif args[:2] == ["image","list"]:
        print(json.dumps([dict(fingerprint=plan[r]["image"],auto_update=False,type="container")
                          for r in ("before","after")]))
    elif args[:2] == ["storage","list"]:
        print(json.dumps([dict(name=p,status="Created",driver="zfs",config=dict(source="system/incus/"+p))
                          for p in ("fast","bulk")]))
    elif args[:3] == ["storage","volume","list"]:
        print(json.dumps([dict(name=deployment+"-"+role,type="custom",project="prod",content_type="filesystem",
                               used_by=["/1.0/instances/"+plan["instance"]+"?project=prod"]+([] if fault!="shared" else ["other"]),
                               config=dict(size=str(v["size_mib"])+"MiB"))
                          for role,v in plan["volumes"].items() if "local:"+v["pool"] == args[3]]))
    elif args[:3] == ["storage","volume","snapshot"]:
        if args[3] in ("create","delete") and args[6].startswith("backup-guests-"):
            snap=Path(args[5]+"-"+args[6])
            if args[3]=="create":
                assert row["status"]=="Stopped"
                snap.touch(exist_ok=False)
            else:
                snap.unlink()
        elif args[3]=="create":
            assert row["status"]=="Stopped" and "eth0" not in devices
            Path(args[5]+".snapshot").touch(exist_ok=False)
            if fault=="lost-proof":
                proof=Path("etc/infrastructure/lifecycle")/(plan["after"]["image"]+".build.sig")
                proof.unlink(missing_ok=True)
            if fault in ("withdraw-fenced","newer-fenced") and Path("next").exists():
                replace_stream()
        else:
            assert Path(args[5]+".snapshot").exists()
            print(json.dumps([dict(name=args[5]+"/shutdown-5",expires_at=None)]))
    elif args[:2] == ["config","set"]:
        if "boot.autostart=true" in args:
            assert row["status"]=="Running"
            if fault=="autostart-error":
                sys.exit(1)
        cfg.update(x.split("=",1) for x in args[3:])
    elif args[:2] == ["config","device"]:
        assert row["status"]=="Stopped"
        if args[2]=="remove":
            devices.pop("eth0")
        else:
            if deployment=="office":
                pending = json.loads(Path("var/lib/incus-backup/journals/office.pending").read_text())
                assert pending["phase"]=="releasing" and "network=br0" in args
            else:
                assert json.loads(journal.read_text())["phase"]=="Released"
            devices["eth0"]={"type":"nic","network":"br0","name":"eth0"}
    elif args[0]=="rebuild":
        assert "eth0" not in devices and row["status"]=="Stopped"
        assert args[1]=="local:"+plan["after"]["image"]
        assert json.loads(journal.read_text())["pre"].startswith("backup-guests-")
        cfg["volatile.base_image"]=plan["after"]["image"]
        if fault=="crash":
            state.write_text(json.dumps(row))
            sys.exit(1)
    elif args[0]=="exec":
        assert row["status"]=="Running" and "eth0" not in devices
        if fault=="unhealthy" and args[-1].endswith("guest-offline-check"):
            sys.exit(1)
    elif args[0]=="stop":
        if fault=="fleet-release" and json.loads(journal.read_text())["phase"]=="Releasing":
            Path("fleet/later-main").replace("fleet/remote/refs/heads/main")
            Path("fleet/later").replace("fleet/remote/refs/tags/state/00000000000000000002")
        if fault=="withdraw-release" and json.loads(journal.read_text())["phase"]=="Releasing":
            replace_stream()
        row["status"]="Stopped"
    elif args[0]=="start":
        if fault=="after-release" and "eth0" in devices:
            sys.exit(1)
        row["status"]="Running"
    else:
        raise AssertionError(args)
    if args[0] in ("start","stop","config","rebuild"):
        if deployment=="demo" and fault=="runner-finalize" and args[0]=="config" and "boot.autostart=true" in args:
            Path("var/lib/incus-backup/journals/demo.pending").unlink()
        row["devices"]=devices
        row["config"]=cfg
        state.write_text(json.dumps(row))
        if ((fault=="stop-release" and args[0]=="stop") or
                (fault=="attach-release" and args[:3]==["config","device","add"])):
            sys.exit(1)

if Path(sys.argv[0]).name in ("incus","mock-capture","zfs"):
    simulate()
    sys.exit(0)

binary=sys.argv[1]
script=Path(__file__).resolve()
now=int(time.time())
plan=dict(schema=1,project="prod",repository="NicholasBehr/infrastructure",host="metal",
          service="reference",instance="demo",deployment="demo",network="br0",
          uuid="12345678-1234-1234-1234-123456789012",service_id="e"*32,repository_id="f"*64,
          upgrade="patch",generation=5,issued=now-1,expires=now+300,cpu=1,memory_mib=512,root_mib=4096,
          before=dict(version="1.0.0",revision="a"*40,image="1"*64),
          after=dict(version="1.0.1",revision="b"*40,image="2"*64),
          volumes=dict(persist=dict(pool="fast",guid=1,backup=True,size_mib=128),
                       data=dict(pool="bulk",guid=2,backup=False,size_mib=256)))

def repository(base,request,commands):
    locator="deployments/demo/repository"
    repo=base/locator
    def local(*args, data=None):
        return subprocess.check_output(args, cwd=base, input=data, stderr=subprocess.DEVNULL)
    assignment=dict(service="reference",protected=["persist"])
    approval=dict(schema=1,project="test",id="metal",system="incus",hostname="host",guests=dict(demo=assignment))
    (base/"plans").write_text(json.dumps(dict(metal=dict(provisioning=approval))))
    for identity in ("disaster","machine"):
        local("age-keygen","-o",identity)
    local("ssh-keygen","-qt","ed25519","-N","","-f","signer")
    local("admin","init","ledger","disaster","signer")
    local("admin","pair","ledger","plans","metal",local("age-keygen","-y","machine").decode().strip(),"signer")
    local("admin","provision","ledger","plans","signer","demo")
    signed=json.loads((base/"ledger/hosts/metal.json").read_text())
    cipher=json.loads(signed["body"])["records"]["demo"]
    grant=json.loads(local("age","-d","-i","machine",data=cipher.encode()))["grant"]
    payload=json.loads(grant["writer"].removeprefix("test-"))
    assert payload["locator"]==locator
    password=payload["passphrase"]
    repo.parent.mkdir(parents=True)
    (base/"ledger"/locator).rename(repo)
    (base/"ledger/deployments/demo/recovery.age").rename(base/"escrow.age")
    (base/"ledger").rename(base/"unavailable")
    def borg(*args):
        return subprocess.check_output(["borg",*args],env=dict(os.environ,
            BORG_BASE_DIR=str(base/"client"),BORG_PASSPHRASE_FD="0"),input=password.encode(),cwd=base)
    request["repository_id"]=json.loads(borg("info","--json",locator))["repository"]["id"]
    assert grant["repository"]=="test-"+request["repository_id"]
    for key in ("before","after"):
        request[key]["image"]=hashlib.sha256(b"metadata"+request[key]["version"].encode()).hexdigest()
    scope = {k:request[k] for k in ("deployment","uuid","network","service_id","repository_id")}
    scope["guids"] = {role:v["guid"] for role,v in request["volumes"].items()}
    config=dict(endpoint=dict(host="fixture.invalid",user="fixture",port=22),deployments=[scope])
    (base/"etc/infrastructure/backups.json").write_text(json.dumps(config))
    writer=base/"run/infrastructure-backup/demo.json"
    writer.parent.mkdir(mode=0o700)
    writer.write_text(json.dumps(payload))
    writer.chmod(0o600)
    (commands/"backup-guests").symlink_to(Path(binary).with_name("backup-guests"))
    return borg

def approve_inventory(base, etc, namespace="infrastructure-test-backup-v1"):
    body = b"".join(hashlib.sha256((etc/name).read_bytes()).digest()
                    for name in ("runtime.json", "backups.json", "backup_known_hosts"))
    (etc/"backup-admin.pub").write_bytes((base/"signer.pub").read_bytes())
    (etc/"backups.sig").write_bytes(subprocess.check_output(
        ["ssh-keygen","-Y","sign","-q","-f",base/"signer","-n",namespace,"-"],
        input=body))

def control(base, action, expected, deployment="demo"):
    result=subprocess.run([binary,action,deployment], env=dict(os.environ,FIXTURE_ROOT=str(base)),
                          capture_output=True,text=True,timeout=10)
    if expected is None:
        assert result.returncode != 0, action
    else:
        assert result.returncode == 0 and json.loads(result.stdout) is expected, result.stderr

def attest(pins, release, fault="", inspection=None):
    prefix="/nix/store/"+"0"*32+"-"
    record=dict(schema=1,kind="container",target="reference",system="x86_64-linux",
                repository="NicholasBehr/infrastructure",revision=release["revision"],
                tree="c"*40,check=prefix+"check-reference",artifact=prefix+"reference-image",
                closure=prefix+"nixos-system-reference-lxc",metadataSha256="1"*64,
                rootfsSha256="2"*64,incusFingerprint=release["image"])
    if inspection is not None:
        record=inspection.copy()
    record["version"]=release["version"]
    if fault=="build-missing":
        return
    record.update({"build-foreign":dict(target="other"),"build-revision":dict(revision="9"*40),
                   "build-version":dict(version="1.9.0"),"build-image":dict(incusFingerprint="0"*64),
                   "build-path":dict(artifact=prefix+"reference-image/../other")}.get(fault,{}))
    signer="publisher" if fault in ("build-publisher","build-overlap") else "builder"
    if fault=="build-overlap":
        (pins/"builder.pub").write_bytes((pins/"publisher.pub").read_bytes())
    body=json.dumps(record).encode()
    path=pins/(release["image"]+".build")
    path.write_bytes(body+b" " if fault=="build-tamper" else body)
    path.with_suffix(".build.sig").write_bytes(subprocess.check_output([
        "ssh-keygen","-Y","sign","-q","-f",pins/signer,
        "-n","infrastructure-test-build-v1","-"],input=body))

def selection(base, request):
    pins=base/"etc/infrastructure/lifecycle"
    stream=pins/"reference.releases"
    signature=pins/"reference.releases.sig"
    checkpoint=base/"var/lib/infrastructure-lifecycle/demo/releases.json"
    installed=request["before"]
    patch=request["after"]
    latest=dict(version="1.0.10",revision="c"*40,image="3"*64)
    minor=dict(version="1.1.0",revision="d"*40,image="4"*64)
    major=dict(version="2.0.0",revision="e"*40,image="5"*64)
    backport=dict(version="1.0.2",revision="f"*40,image="6"*64)
    index=dict(schema=1,service="reference",repository=request["repository"],generation=1,
               issued=now-1,expires=now+600,releases=[installed,patch,minor,latest,major,backport],
               withdrawn=[])
    def select(record, expected=False, signer="publisher", held=False):
        data=json.dumps(record).encode()
        stream.write_bytes(data)
        signature.write_bytes(subprocess.check_output(["ssh-keygen","-Y","sign","-q","-f",pins/signer,
                              "-n","infrastructure-test-releases-v1","-"],input=data))
        previous=checkpoint.read_bytes() if checkpoint.exists() else None
        result=subprocess.run([binary,"select","demo"],env=dict(os.environ,FIXTURE_ROOT=str(base)),
                              capture_output=True,text=True,timeout=30)
        if expected is False:
            assert result.returncode and not result.stdout
            assert (checkpoint.read_bytes() if checkpoint.exists() else None)==previous
            return
        assert result.returncode==0,result.stderr
        report=json.loads(result.stdout)
        assert report["installed"]==installed and report["selected"]==expected
        assert report["generation"]==record["generation"] and report["held"]==held
    for candidate in (latest,minor,backport):
        attest(pins,candidate)
    select(index,signer="admin")
    select(dict(index,repository="NicholasBehr/incus-lab"))
    select(dict(index,service="foreign"))
    select(dict(index,issued=now-200,expires=now-1))
    select(dict(index,issued=now+600,expires=now+900))
    select(dict(index,releases=[dict(installed,image="7"*64),patch]))
    select(dict(index,releases=index["releases"]+[dict(latest,image="7"*64)]))
    select(index,latest)
    runtime=pins.parent/"runtime.json"
    state=base/"state"
    inventory=json.loads(runtime.read_bytes())
    row=json.loads(state.read_bytes())
    for policy, choice in (("minor",minor),("manual",None),("patch",latest)):
        inventory["guests"]["demo"]["upgrade"]=policy
        runtime.write_text(json.dumps(inventory))
        approve_inventory(base,pins.parent)
        select(index)  # Signed policy disagrees with the installed label.
        for field in ("config","expanded_config"):
            row[field]["user.infrastructure.upgrade"]=policy
        state.write_text(json.dumps(row))
        select(index,choice)
    with checkpoint.open() as original:
        select(index,latest)
        assert os.path.samestat(os.fstat(original.fileno()),checkpoint.stat())
    withdrawn=dict(index,generation=3,withdrawn=[latest["image"]])
    control(base,"hold",True)
    select(withdrawn,None,held=True)
    control(base,"unhold",False)
    select(withdrawn,backport)
    select(index)
    select(dict(withdrawn,withdrawn=[]))
    select(dict(index,generation=4))
    select(dict(withdrawn,generation=4,releases=index["releases"][:-1]))
    select(dict(withdrawn,generation=4,releases=index["releases"][:-1]+[dict(backport,revision="9"*40)]))
    # The signed transition requests 1.0.1. Withdraw the remaining higher patch.
    select(dict(withdrawn,generation=4,withdrawn=[latest["image"],backport["image"]]),patch)
    assert not checkpoint.with_name("current.json").exists()
    assert "incus stop" not in (base/"calls").read_text()
    print("signed release selection, hold, replay and withdrawal passed",flush=True)

def cancel(base, binding, success):
    result=subprocess.run([binary,"cancel-prebackup","demo",binding],
                          env=dict(os.environ,FIXTURE_ROOT=str(base)),capture_output=True,text=True,timeout=15)
    assert (result.returncode==0)==success,result.stderr

def sign_grant(pins, request, enabled=True):
    # Simulator input is never consulted by the lifecycle executable.
    (pins/"demo.json").write_text(json.dumps(request))
    scope={k:v for k,v in request.items() if k not in ("generation","issued","expires","before","after")}
    body=json.dumps(dict(scope=scope,revision=request["generation"],issued=request["issued"],
                         expires=request["expires"],enabled=enabled)).encode()
    (pins/"demo.grant").write_bytes(body)
    proof=subprocess.check_output(["ssh-keygen","-Y","sign","-q","-f",pins/"admin",
        "-n","infrastructure-test-deployment-v1","-"],input=body)
    (pins/"demo.grant.sig").write_bytes(proof)

def interrupted_prebackup(base, request, credential, apply, capture):
    pins=base/"etc/infrastructure/lifecycle"
    state_dir=base/"var/lib/infrastructure-lifecycle/demo"
    journals=base/"var/lib/incus-backup/journals"
    current=state_dir/"current.json"
    earlier=dict(request,generation=request["generation"]-1)
    sign_grant(pins,earlier)
    saved=credential.read_bytes()
    credential.unlink()
    apply(False)
    credential.write_bytes(saved)
    credential.chmod(0o600)
    original=current.read_bytes()
    binding=json.loads(original)["binding"]
    assert json.loads(original)["phase"]=="PreBackup"
    capture(False,"capture-due")
    cancel(base,"0"*64,False)
    with (journals/"demo.lock").open("a+") as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        cancel(base,binding,False)
    pending=journals/"demo.pending"
    with pending.open("x") as marker:
        marker.write('{"operation":"unresolved"}')
    cancel(base,binding,False)
    pending.unlink()
    state=base/"state"
    saved=state.read_bytes()
    row=json.loads(saved)
    for field in ("config","expanded_config"):
        row[field]["volatile.base_image"]="9"*64
    state.write_text(json.dumps(row))
    cancel(base,binding,False)
    state.write_bytes(saved)
    sign_grant(pins,dict(earlier,upgrade="minor"))
    cancel(base,binding,False)
    assert current.read_bytes()==original
    sign_grant(pins,earlier)
    control(base,"hold",True)
    apply(False)
    control(base,"hold",True)
    cancel(base,binding,True)
    assert json.loads(current.read_bytes())==dict(json.loads(original),phase="Cancelled")
    assert state.read_bytes()==saved and "incus stop" not in (base/"calls").read_text()
    control(base,"held",True)
    control(base,"unhold",False)
    sign_grant(pins,earlier)
    apply(False)
    assert json.loads(current.read_bytes())["phase"]=="Cancelled"
    sign_grant(pins,request)
    control(base,"hold",True)
    print("pre-backup cancellation and generation replay checks passed",flush=True)

def verify_backup(base,commands,request,borg,apply):
    runner=commands/"backup-guests"
    def capture(ok,*args):
        result=subprocess.run([runner,*(args or ["capture","demo"])],capture_output=True,text=True,
                              env=dict(os.environ,FIXTURE_ROOT=str(base)))
        assert (result.returncode==0)==ok,result.stderr
    mount=base/"proc/self/mountinfo"
    mount.parent.mkdir(parents=True)
    staging=base/"var/lib/incus-backup/staging"
    staging.mkdir(parents=True,mode=0o700)
    registry=base/"etc/infrastructure/backups.json"
    original=registry.read_text()
    runtime=registry.with_name("runtime.json")
    guest=dict(name="demo",host="metal",service="reference",upgrade="patch",cpu=1,memoryMiB=512,rootMiB=4096,
        volumes=dict(persist=dict(pool="fast",sizeMiB=128),data=dict(pool="bulk",sizeMiB=256,backup=False)),
        backup=dict(windows=["night"],retention=dict(last=1)))
    inventory=dict(schema=1,project="prod",id="metal",system="incus",hostname="host",backupConnections=1,guests=dict(demo=guest))
    runtime.write_text(json.dumps(inventory))
    (runtime.parent/"backup_known_hosts").write_text("# local fixture only\n")
    approve_inventory(base, runtime.parent)
    mount.write_text("")
    capture(False)
    mount.write_text("10 1 0:10 / /var/lib/incus-backup/staging rw - zfs system/host/staging rw\n")
    (base/"fault").write_text("unencrypted")
    capture(False)
    (base/"fault").write_text("real-borg")
    (staging/"demo").mkdir(mode=0o700)
    leftover=staging/"demo/interrupted"
    leftover.write_text("inspect")
    capture(False)
    assert leftover.read_text()=="inspect"
    leftover.unlink()
    (runtime.parent/"backups.sig").unlink()
    capture(False)
    approve_inventory(base, runtime.parent, "infrastructure-test-recovery-v1")
    capture(False)
    # Authenticate malformed inputs too, so signature checks cannot mask
    # regressions in the inventory and writer validators.
    registry.write_text(original.replace(request["repository_id"],"0"*64))
    approve_inventory(base, runtime.parent)
    capture(False)
    assert "incus stop" not in (base/"calls").read_text()
    config=json.loads(original)
    config["deployments"][0]["cpu"]=32
    registry.write_text(json.dumps(config))
    approve_inventory(base, runtime.parent)
    capture(False)
    config=json.loads(original)
    del config["deployments"][0]["guids"]["data"]
    registry.write_text(json.dumps(config))
    approve_inventory(base, runtime.parent)
    capture(False)
    config["deployments"]=[]
    registry.write_text(json.dumps(config))
    approve_inventory(base, runtime.parent)
    capture(False,"capture-all")
    registry.write_text(original)
    approve_inventory(base, runtime.parent)
    with (base/"var/lib/incus-backup/journals/demo.lock").open("a+") as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        capture(False)
    with (base/"var/lib/incus-backup/journals/.writer-0").open("a+") as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        capture(False)
    credential=base/"run/infrastructure-backup/demo.json"
    original_writer=json.loads(credential.read_text())
    for key,value in (("project","prod"),("host","other"),("deployment","foreign"),("repository_id","0"*64)):
        credential.write_text(json.dumps({**original_writer,key:value}))
        capture(False)
    assert "incus stop" not in (base/"calls").read_text()
    credential.write_text(json.dumps(original_writer))
    selection(base,request)
    sign_grant(base/"etc/infrastructure/lifecycle",dict(request,generation=request["generation"]-1))
    control(base,"hold",True)
    control(base,"hold",True)
    control(base,"held",True)
    control(base,"held",False,"sibling")
    state_dir=base/"var/lib/infrastructure-lifecycle/demo"
    assert not (state_dir.parent/"sibling").exists()
    fd=os.open(state_dir,os.O_RDONLY)
    try:
        fcntl.flock(fd,fcntl.LOCK_EX)
        control(base,"unhold",None)
    finally:
        os.close(fd)
    previous=(base/"calls").read_bytes()
    apply(False)
    assert not (state_dir/"current.json").exists() and (base/"calls").read_bytes()==previous
    control(base,"unhold",False)
    interrupted_prebackup(base,request,credential,apply,capture)
    capture(True,"capture-due")
    capture(True,"capture-due")
    control(base,"held",True)
    control(base,"unhold",False)
    control(base,"unhold",False)
    (state_dir/"hold").symlink_to("missing")
    control(base,"held",None)
    control(base,"unhold",None)
    apply(False)
    assert json.loads((state_dir/"current.json").read_bytes())["phase"]=="Cancelled"
    (state_dir/"hold").unlink()
    apply(True)
    j=json.loads((base/"var/lib/infrastructure-lifecycle/demo/current.json").read_text())
    assert j["phase"]=="Committed" and j["pre"]!=j["post"]
    journals=base/"var/lib/incus-backup/journals"
    assert not (journals/"demo.pending").exists()
    # The rotation points are newer than the completed scheduled window.
    # Even last=1 must keep the journal that capture-due still depends on.
    def retention_plan():
        return json.loads(subprocess.check_output([runner,"retention-plan","demo"],
                          env=dict(os.environ,FIXTURE_ROOT=str(base))))
    scheduled=json.loads((journals/"demo.window").read_bytes())["point"]
    retained=retention_plan()
    assert set(retained["keep"])=={scheduled,j["pre"],j["post"]} and not retained["review"]
    assert set(retained["images"])=={request["before"]["image"],request["after"]["image"]}
    journal=journals/("prod-demo-"+scheduled)/"state.json"
    saved=journal.read_bytes()
    journal.write_bytes(saved+b" ")
    denied=subprocess.run([runner,"retention-plan","demo"],capture_output=True,
                          env=dict(os.environ,FIXTURE_ROOT=str(base)))
    assert denied.returncode and not denied.stdout and b"capture receipt changed" in denied.stderr
    journal.write_bytes(saved)
    assert retention_plan()==retained
    print("active window retained across rotation and damaged receipt rejected",flush=True)
    # Exercise the real runner's locked handoff. The guest is now online,
    # so even a matching post-upgrade capture cannot authorize another release.
    def receipt_bytes(phase):
        return (journals/("prod-demo-"+j[phase])/"state.json").read_bytes()
    pre,post=(receipt_bytes(phase) for phase in ("pre","post"))
    assert all(json.loads(raw)["transition"]==j["binding"] for raw in (pre,post))
    # No public command or inherited lock can dispatch a lifecycle worker.
    for cmd in ([runner,"with-lock","--wait","--require-backup","demo","1",
                 hashlib.sha256(post).hexdigest(),"--",binary,"_release","demo",j["binding"]],
                [runner,"rotation-capture","demo"], [binary,"_rotate","demo",j["binding"]],
                [binary,"_release","demo",j["binding"]]):
        out=subprocess.run(cmd,env=dict(os.environ,FIXTURE_ROOT=str(base)),capture_output=True,timeout=15)
        assert out.returncode and not (journals/"demo.pending").exists()
    print("typed rotation and retired worker commands passed",flush=True)
    repo="deployments/demo/repository"
    archives=json.loads(borg("list","--json",repo))["archives"]
    assert len(archives)==9 and any(a["name"]=="probe" for a in archives)
    for phase,key in (("pre","before"),("post","after")):
        point=j[phase]
        record=json.loads((journals/("prod-demo-"+point)/"state.json").read_text())
        assert record["phase"]=="cleaned" and record["release"]==request[key]
        manifest=json.loads(borg("extract","--stdout",repo+"::"+point,"recovery.json"))
        assert manifest["binding"]==record["binding"]
        assert record["manifest_sha256"]==hashlib.sha256(borg("extract","--stdout",repo+"::"+point,"recovery.json")).hexdigest()
        assert list(manifest["sha256"])==["persist.zfs"]
        stream=borg("extract","--stdout",repo+"::"+manifest["archive"],"persist.zfs")
        assert stream==b"synthetic stream persist\n"
        assert hashlib.sha256(stream).hexdigest()==manifest["sha256"]["persist.zfs"]
    state=base/"state"
    row=json.loads(state.read_text())
    row["status"]="Stopped"
    for field in ("config","expanded_config"):
        row[field].pop("user.service.data-backup")
    config=json.loads(original)
    for field in ("config","expanded_config"):
        row[field]["user.infrastructure.upgrade"]="manual"
    guest["upgrade"]="manual"
    guest["volumes"]["data"]["backup"]=True
    runtime.write_text(json.dumps(inventory))
    registry.write_text(json.dumps(config))
    approve_inventory(base, runtime.parent)
    state.write_text(json.dumps(row))
    (base/"fault").write_text("stopped")
    capture(False)
    assert json.loads((journals/"demo.latest").read_text())==j["post"]
    # Inject an expanded writer only to exercise two-volume capture and prove
    # the original escrow still refuses an incompatible protected set.
    original_writer["assignment"]["protected"].append("data")
    credential.write_text(json.dumps(original_writer))
    capture(True)
    assert json.loads(state.read_text())["status"]=="Stopped"
    point=json.loads((journals/"demo.latest").read_text())
    manifest=json.loads(borg("extract","--stdout",repo+"::"+point,"recovery.json"))
    assert sorted(manifest["sha256"])==["data.zfs","persist.zfs"]
    assert borg("extract","--stdout",repo+"::"+manifest["archive"],"data.zfs")==b"synthetic stream data\n"
    retention=retention_plan()
    assert retention["advisory"] and retention["review"]==[scheduled] and len(retention["images"])==2
    assert {j["pre"],j["post"],point}==set(retention["keep"])
    row["status"]="Running"
    state.write_text(json.dumps(row))
    (base/"fault").write_text("stream-failure")
    capture(False)
    assert json.loads((journals/"demo.pending").read_text())["phase"]=="captured"
    assert not list((staging/"demo").iterdir())
    assert json.loads(state.read_text())["status"]=="Running"
    previous=(base/"calls").read_text()
    capture(False)
    assert previous==(base/"calls").read_text()
    capture(False,"resolve","demo","wrong")
    operation=json.loads((journals/"demo.pending").read_text())["recovery_point"]
    capture(True,"resolve","demo",operation)
    assert (journals/("demo-"+operation+".resolved")).exists()
    # The recovery process has no live host state, client cache, writer or admin ledger.
    with tempfile.TemporaryDirectory() as tmp:
        dest=Path(tmp)
        for phase in ("pre","post","expanded"):
            selected=point if phase=="expanded" else j[phase]
            receipt=json.loads((journals/("prod-demo-"+selected)/"state.json").read_text())
            (dest/phase).write_text(receipt["manifest_sha256"])
        for item in (repo,"disaster","escrow.age"):
            (base/item).rename(dest/Path(item).name)
        escrow=subprocess.check_output(["age","-d","-i","disaster","escrow.age"],cwd=dest)
        for phase,key in (("pre","before"),("post","after")):
            result=dest/("staged-"+phase)
            trusted=(dest/phase).read_text()
            subprocess.run(["admin","recover-point","repository",j[phase],trusted,result],
                           input=escrow,cwd=dest,check=True)
            assert (result/"VERIFIED").read_text()==trusted
            assert (result/"persist.zfs").read_bytes()==b"synthetic stream persist\n"
            assert not (result/"data.zfs").exists()
            assert (result/"image.root").read_text()==request[key]["version"]
        # A later change of protected membership needs matching escrow.
        outcome=subprocess.run(["admin","recover-point","repository",point,(dest/"expanded").read_text(),"wrong"],
                               input=escrow,cwd=dest,capture_output=True)
        assert outcome.returncode and not (dest/"wrong").exists()
    print("real Borg backup, rotation, escrow recovery and incident blocking passed",flush=True)

def paired_fleet(base, request, fault):
    import runpy
    setup=runpy.run_path(os.environ["PUBLICATION_TEST"])["setup"]
    here=Path.cwd()
    dest=base/"fleet"
    dest.mkdir()
    os.chdir(dest)
    try:
        guest=dict(name="demo",host="metal",service="reference",upgrade="patch",cpu=1,memoryMiB=512,rootMiB=4096,
                   backup=dict(windows=["night"],retention=dict(last=2)),
                   volumes=dict(persist=dict(pool="fast",sizeMiB=128),data=dict(pool="bulk",sizeMiB=256,backup=False)))
        runtime=dict(schema=1,project="test",id="metal",system="incus",hostname="host",upgrade="manual",
                     backupConnections=1,guests=dict(demo=guest),budget=dict(cpu=2,memoryMiB=2048,diskMiB=dict(fast=4352,bulk=256)))
        Path("inventory").write_text(json.dumps(dict(metal=dict(runtime=runtime))))
        for file, target, digit in [("iso","incus","3"),("base","reference","1"),("candidate","reference","2")]:
            path="/nix/store/"+digit*32+"-test"
            build=dict(schema=1,target=target,system="x86_64-linux",closure=path,artifact=path)
            if file=="iso":
                build.update(kind="host",isoSha256=digit*64)
            else:
                build.update(kind="container",metadataSha256=digit*64,rootfsSha256=digit*64,incusFingerprint=digit*64)
            Path(file).write_text(json.dumps(build))
        git,doc,enroll,publish=setup("infra","inventory","iso","base","candidate","a"*40,"b"*40,"f"*64,"7"*64,owner="metal")
        first=publish().decode().split()
        Path("demo.writer").write_text("7"*64)
        Path("rows").write_text("[]")
        subprocess.run([binary,"fleet","rows","remote",".","metal","a"*64,"admin.pub","publisher.pub",*first],
                       env=dict(os.environ,FIXTURE_ROOT=str(base)),check=True,stdout=subprocess.DEVNULL)
        if fault=="fleet-ok":
            env=dict(os.environ,FIXTURE_ROOT=str(base))
            def controller(*args):
                return subprocess.run([binary,*args],env=env,capture_output=True,timeout=15)
            preview=controller("reconcile","--dry-run")
            assert json.loads(preview.stdout)["guests"]["demo"]["plan"]["action"]=="prepare-install"
            assert not (base/"var/lib/infrastructure-lifecycle").exists()
            pending=controller("reconcile")
            assert json.loads(pending.stdout)["guests"]["demo"]["outcome"]=="deferred"
            assert controller("reconcile","demo").returncode
            Path("remote").rename("offline")
            unavailable=controller("reconcile")
            assert unavailable.returncode and not unavailable.stdout
            Path("offline").rename("remote")
            assert not (base/"var/lib/infrastructure-lifecycle/demo").exists()
        else:
            # Keep the old view coherent until the precise fault boundary.
            # Hiding the tag alone would already expose a merged revocation.
            prior=git("rev-parse","main")
            doc["enrollments"]["demo"]=enroll("demo","2","revoked")
            publish()
            if fault!="fleet-denied":
                Path("later-main").write_bytes(git("rev-parse","main")+b"\n")
                git("update-ref","refs/heads/main",prior)
                Path("remote/refs/tags/state/00000000000000000002").rename("later")
        for key in ("admin","publisher","other"):
            Path(key).unlink()
    finally:
        os.chdir(here)


def trial(fault, inspection=None):
    with tempfile.TemporaryDirectory() as tmp:
        base=Path(tmp)
        commands=base/"run/current-system/sw/bin"
        commands.mkdir(parents=True)
        if fault!="real-borg":
            (base/"mock-capture").touch()
        for name in ("mock-capture","incus","zfs"):
            (commands/name).symlink_to(script)
        pins=base/"etc/infrastructure/lifecycle"
        pins.mkdir(parents=True)
        (pins.parent/"identity").write_text("prod metal incus host -")
        # The five-minute grant belongs to this trial, not the entire CI suite.
        now=int(time.time())
        request=copy.deepcopy(plan)
        request.update(issued=now-1,expires=now+300)
        if inspection is not None:
            request["after"].update(image=inspection["incusFingerprint"],revision=inspection["revision"])
        if fault=="downgrade":
            request["after"]["version"]="0.9.1"
        if fault in ("major","minor-denied","minor-allowed"):
            request["after"]["version"]="2.0.0" if fault=="major" else "1.1.0"
            if fault!="minor-denied":
                request["upgrade"]="minor"
        if fault=="manual":
            request["upgrade"]="manual"
        if fault=="legacy":
            request["repository"]="NicholasBehr/incus-lab"
        if fault=="expired":
            request.update(issued=now-500,expires=now-100)
        if fault=="test-scope":
            request["project"]="test"
        if fault=="real-borg":
            borg=repository(base,request,commands)
        for role in ("admin","publisher","builder"):
            subprocess.run(["ssh-keygen","-qt","ed25519","-N","","-f",pins/role],check=True)
        sign_grant(pins,request)
        attest(pins,request["after"],fault,inspection)
        (pins.parent/"backup-admin.pub").write_bytes((pins/"admin.pub").read_bytes())
        def publish(path, record):
            data=json.dumps(record).encode()
            path.write_bytes(data)
            Path(str(path)+".sig").write_bytes(subprocess.check_output([
                "ssh-keygen","-Y","sign","-q","-f",pins/"publisher",
                "-n","infrastructure-test-releases-v1","-"],input=data))
        index=dict(schema=1,service="reference",repository=request["repository"],generation=1,
                   issued=now-1,expires=now+600,releases=[request["before"],request["after"]],withdrawn=[])
        newer=dict(version="1.0.2",revision="8"*40,image="9"*64)
        if fault=="superseded":
            index["releases"].append(newer)
        if fault!="unsigned-stream":
            publish(pins/"reference.releases", index)
        if fault.startswith("withdraw-"):
            publish(base/"next",dict(index,generation=2,withdrawn=[request["after"]["image"]]))
        if fault=="newer-fenced":
            publish(base/"next",dict(index,generation=2,releases=index["releases"]+[newer]))
        if fault=="tamper":
            (pins/"demo.grant").write_bytes((pins/"demo.grant").read_bytes()+b" ")
        cfg={"volatile.uuid":plan["uuid"],"volatile.base_image":request["before"]["image"],
             "user.service.revision":plan["before"]["revision"],"user.infrastructure.version":"1.0.0",
             "user.infrastructure.host":"metal","user.infrastructure.deployment":"demo",
             "user.infrastructure.service":"reference","user.infrastructure.upgrade":request["upgrade"],
             "user.service.data-backup":"false","limits.cpu":"1","limits.memory":"512MiB","boot.autostart":"true"}
        disks={"root":dict(type="disk",path="/",pool="fast",size="4096MiB"),
               "eth0":dict(type="nic",network="br0",name="eth0")}
        for role,v in plan["volumes"].items():
            disks[role]=dict(type="disk",pool=v["pool"],source="demo-"+role,path="/"+role)
        row=dict(name="demo",project="prod",type="container",ephemeral=fault=="ephemeral",profiles=[],
                 status="Running",snapshots=None,config=cfg,expanded_config=cfg,devices=disks,expanded_devices=disks)
        (base/"state").write_text(json.dumps(row))
        (base/"fault").write_text(fault)
        automatic=fault.startswith("fleet-")
        if automatic:
            paired_fleet(base,request,fault)
        def apply(success):
            command=[binary,"apply","demo"]
            if automatic:
                live=json.loads((base/"state").read_text())
                live["project"]="test"
                live["expanded_config"]["user.test.repository"]="f"*64
                (base/"fleet/rows").write_text(json.dumps([live]))
                command=[binary,"reconcile"]
            out=subprocess.run(command,env=dict(os.environ,FIXTURE_ROOT=tmp),capture_output=True,text=True)
            if (out.returncode==0)!=success:
                raise AssertionError((fault,out.stdout,out.stderr))
            if automatic:
                entry=json.loads(out.stdout)["guests"]["demo"]
                if fault=="fleet-ok":
                    expected=("upgrade","committed") if live["expanded_config"]["user.infrastructure.version"]=="1.0.0" else ("current","unchanged")
                    assert (entry["plan"]["action"],entry["outcome"])==expected,entry
                else:
                    assert entry["outcome"]==("blocked" if fault=="fleet-denied" else "failed"),entry
        if fault=="revoked-grant":
            sign_grant(pins,dict(request,generation=6),enabled=False)
            apply(False)
            sign_grant(pins,request)
            apply(False)
            assert not (base/"calls").exists()
            print("withdrawn grant replay refused",flush=True)
            return
        if fault=="real-borg":
            return verify_backup(base,commands,request,borg,apply)
        if fault=="ok":
            # A host has no signing keys. Exercise the entire operation without them.
            for key in ("admin","publisher","builder"):
                (pins/key).unlink()
        apply(fault in ("ok","minor-allowed","newer-fenced","fleet-ok"))
        status=lambda:json.loads((base/"state").read_text())
        journal=lambda:json.loads((base/"var/lib/infrastructure-lifecycle/demo/current.json").read_text())
        if fault=="fleet-denied":
            assert status()==row and not (base/"var/lib/infrastructure-lifecycle/demo/current.json").exists()
        elif fault=="fleet-capture":
            assert status()==row and journal()["phase"]=="PreBackup"
            assert "incus stop" not in (base/"calls").read_text()
        elif fault=="fleet-release":
            assert status()["status"]=="Stopped" and "eth0" not in status()["devices"] and journal()["phase"]=="Releasing"
        elif fault.startswith("build-") or fault in ("unsigned-stream","superseded"):
            assert "incus stop" not in ((base/"calls").read_text() if (base/"calls").exists() else "")
            assert not (base/"var/lib/infrastructure-lifecycle/demo/current.json").exists()
        elif fault in ("withdraw-capture","withdraw-locked","lost-checkpoint","lost-grant","empty-receipt","multiple-receipts"):
            assert status()==row and journal()["phase"]=="PreBackup"
            assert "incus stop" not in (base/"calls").read_text()
            assert (base/"var/lib/incus-backup/journals/demo.pending").exists()==(fault=="withdraw-locked")
            apply(False)
            assert status()==row
        elif fault in ("withdraw-fenced","withdraw-release","lost-proof"):
            assert status()["status"]=="Stopped" and "eth0" not in status()["devices"]
            cancel(base,journal()["binding"],False)
            assert journal()["phase"]==("Releasing" if fault=="withdraw-release" else "Capturing")
            assert ("incus rebuild" in (base/"calls").read_text())==(fault=="withdraw-release")
        elif fault in ("tamper","expired","test-scope","downgrade","legacy","manual","major","minor-denied"):
            assert "incus stop" not in ((base/"calls").read_text() if (base/"calls").exists() else "")
        elif fault in ("root-snapshot","backup-failure","shared","incomplete","ephemeral","no-receipt","wrong-binding","changed-receipt","stale"):
            assert status()==row
            if fault=="backup-failure":
                control(base,"hold",True)
                previous=(base/"calls").read_bytes()
                apply(False)
                assert journal()["phase"]=="PreBackup" and (base/"calls").read_bytes()==previous
        elif fault=="post-failure":
            control(base,"hold",True)
            assert journal()["phase"]=="PostBackup" and "eth0" not in status()["devices"]
            (base/"fault").write_text("ok")
            # The same standing grant covers the retry without a signer.
            apply(True)
            assert journal()["phase"]=="Committed"
            assert (base/"calls").read_text().count("incus rebuild")==1
            control(base,"held",True)
        elif fault in ("ok","minor-allowed","newer-fenced","fleet-ok"):
            assert status()["status"]=="Running" and "eth0" in status()["devices"]
            assert journal()["phase"]=="Committed" and journal()["snapshots"]=={"persist":11,"data":12}
            calls=(base/"calls").read_text()
            # A newer candidate now needs its own build evidence before a second upgrade.
            apply(fault!="newer-fenced")
            assert "incus stop" not in (base/"calls").read_text()[len(calls):]
        else:
            if fault=="after-release":
                assert status()["status"]=="Stopped" and status()["config"]["boot.autostart"]=="false"
            if fault in ("after-release","runner-finalize"):
                assert journal()["phase"]=="Released"
            else:
                assert "eth0" not in status()["devices"]
            if fault in ("unhealthy","crash","newer-snapshot","replaced"):
                assert status()["status"]=="Stopped"
            previous=status()
            apply(False)
            assert previous==status()
        print(fault, "passed", flush=True)

def inspect_image(receipt, check):
    if not __debug__:
        raise RuntimeError("inspection requires assertions")
    original=json.loads(check.read_bytes())
    assert receipt["check"]==str(check) and original["target"]=="reference"
    assert original["kind"]=="container"
    assert all(receipt[k]==v for k,v in original.items()), "inspection changed after build"
    artifact=Path(original["artifact"])
    fingerprint=hashlib.sha256()
    for role in ("metadata","rootfs"):
        part=hashlib.sha256()
        with (artifact/(role+".tar.xz")).open("rb") as member:
            while block:=member.read(1024*1024):
                part.update(block)
                fingerprint.update(block)
        assert part.hexdigest()==receipt[role+"Sha256"], "image component mismatch"
    assert fingerprint.hexdigest()==receipt["incusFingerprint"], "Incus fingerprint mismatch"

if len(sys.argv)==5 and sys.argv[2]=="--inspection":
    receipt=json.loads(Path(sys.argv[3]).read_bytes())
    inspect_image(receipt,Path(sys.argv[4]))
    trial("ok",receipt)
    print("verified reference inspection",receipt["incusFingerprint"])
    sys.exit(0)

if len(sys.argv)>2:
    import runpy
    runpy.run_path(sys.argv[2])["exercise"](Path(binary).with_name("backup-guests"),script,plan,approve_inventory)
    sys.exit(0)

for case in ("fleet-ok","fleet-denied","fleet-capture","fleet-release","empty-receipt","multiple-receipts","build-missing","build-publisher","build-overlap","build-foreign","build-revision",
             "build-version","build-image","build-path","build-tamper","lost-proof","unsigned-stream","superseded","withdraw-capture","withdraw-locked","lost-checkpoint","lost-grant",
             "withdraw-fenced","withdraw-release","newer-fenced","real-borg","ok","manual","legacy","major","minor-denied","minor-allowed","root-snapshot","tamper","expired","test-scope","downgrade","ephemeral","shared","backup-failure",
             "revoked-grant","wrong-binding","changed-receipt","stale","no-receipt","incomplete","crash","unhealthy","newer-snapshot","replaced",
             "wrong-image","post-failure","after-release","runner-finalize"):
    trial(case)
