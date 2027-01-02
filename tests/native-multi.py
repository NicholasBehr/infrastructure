"""Two independent deployments on one isolated Incus host and one Borg slot."""
import contextlib
import json
import os
from pathlib import Path
import runpy
import subprocess

from native import (ROOT, HASH, INSIDE, capture_guest, deliver_build, deliver_bundle,
                    direct_contract, publish_source, run)


def qualify_multi(vm,plan,inventory,host,admin,runner,receipt,wrapper,candidate,patch,next_patch):
    os.environ["PATH"]=admin+"/bin:"+os.environ["PATH"]
    specs=plan["runtime"]["guests"]
    names=sorted(specs)
    assert names==["demo","second"] and plan["runtime"]["backupConnections"]==1
    Path("multi").touch()
    def git(ref):
        return run("git","-C",ROOT,"rev-parse",ref).decode().strip()
    def read(path):
        return json.loads(vm.guest("cat "+path,read_only=True))
    def healthy():
        for name in names:
            inside=INSIDE.replace("local:demo","local:"+name)
            vm.wait(inside+"systemctl is-active reference.service")
            assert vm.guest(HASH.replace("local:demo","local:"+name),read_only=True)==hashes[name]
            credential="credential" if name=="demo" else "credential-second"
            assert vm.guest(inside+"cat /persist/reference-token",read_only=True)==Path(credential).read_bytes()

    image=json.loads(Path(receipt).read_bytes())
    vm.tools(runner)
    bind=direct_contract(vm,git("HEAD~3"),image,inventory,admin)
    hashes={name:vm.demo(image,specs[name]) for name in names}
    assert hashes["demo"]!=hashes["second"]
    bind("bind")
    assert Path("vault.json").exists() and Path("vault-second.json").exists()
    doc,_,publish,_=publish_source(vm,inventory,host,admin,runner,receipt,None,git("HEAD~3"),None)
    relay=capture_guest(vm,runner,wrapper)
    relay[-2]=runner+"/bin/infra-host"
    cmd=relay[-2]
    journals="/var/lib/incus-backup/journals/"
    def points():
        return {name:read(journals+name+".latest") for name in names}
    first=points()
    assert len(set(first.values()))==2
    print("verified distinct writers, repositories and isolated captures",flush=True)
    vm.guest("systemctl stop tailscaled; test $(ls /sys/class/net) = lo; "
             "incus network create local:br0 --project test ipv4.address=none ipv6.address=none")
    for name in names:
        vm.guest(f"""
            incus stop local:{name} --project test --timeout 90
            incus config device add local:{name} eth0 nic network=br0 name=eth0 --project test
            incus config set local:{name} boot.autostart=true --project test
            incus start local:{name} --project test
            mv {journals}{name}.window {journals}{name}.prior
        """)
    healthy()
    vm.guest(f"{cmd} hold demo; touch /run/check-writer-slot")
    subprocess.run(relay,check=True,timeout=480)
    current=points()
    for name in names:
        assert current[name]!=first[name]
        assert read(journals+name+".window")["point"]==current[name]
    print("verified concurrent scheduled work with one queued writer and a hold",flush=True)
    def offer(path,version,ref):
        build=json.loads(Path(path).read_bytes())
        folder="/var/lib/host-provision/artifacts/"+build["incusFingerprint"]+"/"
        vm.guest(f"mkdir -p /etc/infrastructure/lifecycle {folder}")
        revision=git(ref)
        deliver_build(vm.push,path,version,revision,git(ref+"^{tree}"))
        for file in ("metadata.tar.xz","rootfs.tar.xz"):
            vm.push(Path(build["artifact"])/file,folder+file)
        doc["catalog"]["reference"]["releases"].append(dict(version=version,revision=revision,build=build))
        with contextlib.chdir("fleet"):
            deliver_bundle(vm,publish,False)
        return build["incusFingerprint"]

    def plans():
        return {k:v["plan"]["action"] for k,v in json.loads(vm.guest(cmd+" reconcile --dry-run"))["guests"].items()}

    def committed(name,fingerprint):
        journal=read("/var/lib/infrastructure-lifecycle/"+name+"/current.json")
        assert journal["phase"]=="Committed" and journal["pre"]!=journal["post"]
        assert journal["plan"]["after"]["image"]==fingerprint
        current[name]=journal["post"]

    first_patch=offer(candidate,"1.0.1","HEAD~2")
    assert plans()==dict(demo="held",second="upgrade")
    subprocess.run(relay,check=True,timeout=480)
    committed("second",first_patch)
    assert points()==current
    healthy()
    print("verified independent rotation while demo remained held",flush=True)

    next_image=offer(next_patch,"1.0.2","HEAD")
    vm.guest(cmd+" unhold demo")
    assert plans()==dict(demo="upgrade",second="upgrade")
    vm.guest("touch /run/check-writer-slot")
    subprocess.run(relay,check=True,timeout=480)
    for name in names:
        committed(name,next_image)
    assert points()==current and plans()==dict(demo="current",second="current")
    healthy()
    print("verified overlapping upgrades from two versions to one inspected image",flush=True)
    after=json.loads(Path(patch).read_bytes())
    vm.tools(after["closure"])
    key=vm.guest("cat /var/lib/host-provision/keys/reader.pub",read_only=True)
    doc["catalog"]["incus"]["releases"].append(dict(version="1.0.1",revision=git("HEAD"),build=after))
    with contextlib.chdir("fleet"):
        deliver_bundle(vm,publish,False)
    vm.guest(f"""
        cd {journals}
        mv second.latest saved
        cp demo.latest second.latest
        if {cmd} host-stage; then exit 1; fi
        test ! -e /var/lib/infrastructure-lifecycle/trial.json
        mv saved second.latest
    """)
    healthy()
    trial=runpy.run_path(ROOT/"tests/native-host.py")["trial"]
    trial(vm,cmd+" host-stage",json.loads(Path(host).read_bytes())["closure"],after["closure"],key,names)
    healthy()
    assert points()==current and set(read("/var/lib/infrastructure-lifecycle/confirmed.json")["guests"])==set(names)
    result=json.loads(vm.guest(cmd+" reconcile"))["guests"]
    assert {k:v["outcome"] for k,v in result.items()}==dict(demo="unchanged",second="unchanged")
    print("verified both recovery bindings, drain, fallback, promotion and convergence",flush=True)
