"""Black-box lifecycle tests. No system Incus, ZFS, credentials or backup storage."""
import copy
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
    fault = Path("fault").read_text()
    journal = Path("var/lib/infrastructure-lifecycle/demo/current.json")
    logs = Path("calls")
    with logs.open("a") as f:
        print(tool, *args, file=f)
    if tool == "backup-guests":
        backup = Path("var/lib/incus-backup/journals")
        backup.mkdir(parents=True, exist_ok=True)
        post = cfg["volatile.base_image"] == plan["after"]["image"]
        if args[0] == "rotation-capture":
            assert args[1:] == ["demo"]
            if post:
                assert "eth0" not in devices and row["status"] == "Running"
            if fault == ("post-failure" if post else "backup-failure"):
                sys.exit(1)
            return
        assert args[:4] == ["with-lock","--wait","--require-backup","demo"]
        assert int(args[4]) > 0 and args[5] == "--"
        if fault == "no-receipt":
            sys.exit(1)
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
        (directory / "state.json").write_text(json.dumps(receipt))
        with (backup / ".lock").open("a+") as lock:
            if fault != "no-lock":
                fcntl.flock(lock, fcntl.LOCK_EX)
            child = subprocess.run(args[6:], pass_fds=(lock.fileno(),),
                                   env=dict(os.environ, INCUS_BACKUP_RECOVERY_POINT=point))
            if post and fault=="runner-finalize" and child.returncode==0:
                sys.exit(1)
            sys.exit(child.returncode)
    if tool == "zfs":
        dataset = args[-1]
        role = dataset.split("prod_demo-")[-1].split("@")[0]
        value = plan["volumes"][role]["guid"]
        if args[0] == "list":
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
        print(json.dumps([row]))
    elif args[:2] == ["snapshot","list"]:
        print(json.dumps([{"name":"manual"}] if fault=="root-snapshot" else []))
    elif args[:2] == ["image","list"]:
        print(json.dumps([dict(fingerprint=plan[r]["image"],auto_update=False,type="container")
                          for r in ("before","after")]))
    elif args[:2] == ["storage","list"]:
        print(json.dumps([dict(name=p,status="Created",driver="zfs",config=dict(source="system/incus/"+p))
                          for p in ("fast","bulk")]))
    elif args[:3] == ["storage","volume","list"]:
        print(json.dumps([dict(name="demo-"+role,type="custom",project="prod",content_type="filesystem",
                               used_by=["/1.0/instances/demo?project=prod"]+([] if fault!="shared" else ["other"]),
                               config=dict(size=str(v["size_mib"])+"MiB"))
                          for role,v in plan["volumes"].items() if "local:"+v["pool"] == args[3]]))
    elif args[:3] == ["storage","volume","snapshot"]:
        if args[3]=="create":
            assert row["status"]=="Stopped" and "eth0" not in devices
            Path(args[5]+".snapshot").touch(exist_ok=False)
        else:
            assert Path(args[5]+".snapshot").exists()
            print(json.dumps([dict(name=args[5]+"/shutdown-5",expires_at=None)]))
    elif args[:2] == ["config","set"]:
        cfg.update(x.split("=",1) for x in args[3:])
    elif args[:2] == ["config","device"]:
        assert row["status"]=="Stopped"
        if args[2]=="remove":
            devices.pop("eth0")
        else:
            assert json.loads(journal.read_text())["phase"]=="Released"
            devices["eth0"]={"type":"nic","network":"br0","name":"eth0"}
    elif args[0]=="rebuild":
        assert "eth0" not in devices and row["status"]=="Stopped"
        assert args[1]=="local:"+plan["after"]["image"]
        assert json.loads(journal.read_text())["pre"]=="backup-guests-1"
        cfg["volatile.base_image"]=plan["after"]["image"]
        if fault=="crash":
            state.write_text(json.dumps(row))
            sys.exit(1)
    elif args[0]=="exec":
        assert row["status"]=="Running" and "eth0" not in devices
        if fault=="unhealthy" and args[-1].endswith("guest-offline-check"):
            sys.exit(1)
    elif args[0]=="stop":
        row["status"]="Stopped"
    elif args[0]=="start":
        if fault=="after-release" and "eth0" in devices:
            sys.exit(1)
        row["status"]="Running"
    else:
        raise AssertionError(args)
    if args[0] in ("start","stop","config","rebuild"):
        row["devices"]=devices
        row["config"]=cfg
        state.write_text(json.dumps(row))

if Path(sys.argv[0]).name in ("incus","backup-guests","zfs"):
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

def trial(fault):
    with tempfile.TemporaryDirectory() as tmp:
        base=Path(tmp)
        commands=base/"run/current-system/sw/bin"
        commands.mkdir(parents=True)
        for name in ("backup-guests","incus","zfs"):
            (commands/name).symlink_to(script)
        pins=base/"etc/infrastructure/lifecycle"
        pins.mkdir(parents=True)
        (pins.parent/"identity").write_text("prod metal incus host -")
        request=copy.deepcopy(plan)
        if fault=="downgrade":
            request["after"]["version"]="0.9.1"
        if fault=="expired":
            request.update(issued=now-500,expires=now-100)
        if fault=="test-scope":
            request["project"]="test"
        body=json.dumps(request).encode()
        (pins/"demo.json").write_bytes(body)
        for role in ("admin","publisher"):
            key=str(pins/role)
            subprocess.run(["ssh-keygen","-qt","ed25519","-N","","-f",key],check=True)
            proof=subprocess.check_output(["ssh-keygen","-Y","sign","-q","-f",key,
                "-n",f"infrastructure-prod-{role}-upgrade-v1","-"],input=body)
            (pins/f"demo.{role}.sig").write_bytes(proof)
        if fault=="tamper":
            (pins/"demo.json").write_bytes(body+b" ")
        cfg={"volatile.uuid":plan["uuid"],"volatile.base_image":plan["before"]["image"],
             "user.service.revision":plan["before"]["revision"],"user.infrastructure.version":"1.0.0",
             "user.infrastructure.host":"metal","user.infrastructure.deployment":"demo",
             "user.infrastructure.service":"reference","user.infrastructure.upgrade":"patch",
             "user.service.data-backup":"false","limits.cpu":"1","limits.memory":"512MiB","boot.autostart":"true"}
        disks={"root":dict(type="disk",path="/",pool="fast",size="4096MiB"),
               "eth0":dict(type="nic",network="br0",name="eth0")}
        for role,v in plan["volumes"].items():
            disks[role]=dict(type="disk",pool=v["pool"],source="demo-"+role,path="/"+role)
        row=dict(name="demo",project="prod",type="container",ephemeral=fault=="ephemeral",profiles=[],
                 status="Running",snapshots=None,config=cfg,expanded_config=cfg,devices=disks,expanded_devices=disks)
        (base/"state").write_text(json.dumps(row))
        (base/"fault").write_text(fault)
        def apply(success):
            out=subprocess.run([binary,"apply","demo"],env=dict(os.environ,FIXTURE_ROOT=tmp),capture_output=True,text=True)
            if (out.returncode==0)!=success:
                raise AssertionError((fault,out.stdout,out.stderr))
        apply(fault=="ok")
        status=lambda:json.loads((base/"state").read_text())
        journal=lambda:json.loads((base/"var/lib/infrastructure-lifecycle/demo/current.json").read_text())
        if fault in ("tamper","expired","test-scope","downgrade"):
            assert not (base/"calls").exists()
        elif fault in ("root-snapshot","backup-failure","shared","incomplete","ephemeral","no-receipt","no-lock"):
            assert status()==row
        elif fault=="post-failure":
            assert journal()["phase"]=="PostBackup" and "eth0" not in status()["devices"]
            (base/"fault").write_text("ok")
            request["expires"]+=100
            renewed=json.dumps(request).encode()
            (pins/"demo.json").write_bytes(renewed)
            for role in ("admin","publisher"):
                proof=subprocess.check_output(["ssh-keygen","-Y","sign","-q","-f",str(pins/role),
                    "-n",f"infrastructure-prod-{role}-upgrade-v1","-"],input=renewed)
                (pins/f"demo.{role}.sig").write_bytes(proof)
            apply(True)
            assert journal()["phase"]=="Committed"
            assert (base/"calls").read_text().count("incus rebuild")==1
        elif fault=="ok":
            assert status()["status"]=="Running" and "eth0" in status()["devices"]
            assert journal()["phase"]=="Committed" and journal()["snapshots"]=={"persist":11,"data":12}
            calls=(base/"calls").read_text()
            apply(True)
            assert (base/"calls").read_text()==calls
        else:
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

for case in ("ok","root-snapshot","tamper","expired","test-scope","downgrade","ephemeral","shared","backup-failure",
             "no-lock","no-receipt","incomplete","crash","unhealthy","newer-snapshot","replaced",
             "wrong-image","post-failure","after-release","runner-finalize"):
    trial(case)
