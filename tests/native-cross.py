"""Two disposable hosts, one signed fleet and a restricted local SSH provider."""
from concurrent.futures import ThreadPoolExecutor
import contextlib
import hashlib
import json
import os
from pathlib import Path
import runpy
import shutil
import threading

import publication
from native import (ROOT, INSIDE, VM, check_payload, deliver_fleet, direct_contract,
                    evidence, prepare_capture, restore_guest, run, suffix)


serve=runpy.run_path(ROOT/"tests/native-borg.py")["controller"]


def capture_pair(relays,limit,denied=None):
    # The first round must overlap during actual Borg uploads. For the
    # refusal round synchronize at admission, before SSH authenticates.
    barrier=threading.Barrier(2,timeout=60)
    slots=threading.BoundedSemaphore(limit)
    def capture(owner):
        observed=False
        def overlap():
            nonlocal observed
            if not observed:
                barrier.wait()
                observed=True
        @contextlib.contextmanager
        def session():
            assert slots.acquire(blocking=False), "provider capacity exceeded"
            try:
                if denied:
                    overlap()
                yield overlap
            finally:
                slots.release()
        result=serve(*relays[owner][2:],slot=session,deny=owner==denied)
        assert observed and (result!=0)==(owner==denied), (owner,result)
    with ThreadPoolExecutor(max_workers=2) as pool:
        list(pool.map(capture,relays))


def qualify(iso,inventory,host,admin,runner,receipt,wrapper):
    os.environ["PATH"]=admin+"/bin:"+os.environ["PATH"]
    Path("multi").touch()
    plans=json.loads(Path(inventory).read_bytes())
    image=json.loads(Path(receipt).read_bytes())
    revision=run("git","-C",ROOT,"rev-parse","HEAD").decode().strip()
    owners={"vm":"demo","peer":"second"}
    assert set(plans)==set(owners)
    limit=plans["vm"]["runtime"]["providerConnections"]
    assert limit==2 and all(p["runtime"]["backupConnections"]==1 for p in plans.values())
    machines,contracts,relays,keys,hashes={},{},{},{},{}
    def point(owner):
        file="/var/lib/incus-backup/journals/"+owners[owner]+".latest"
        return json.loads(machines[owner].guest("cat "+file,read_only=True))

    with contextlib.ExitStack() as stack:
        for owner,name in owners.items():
            vm=machines[owner]=stack.enter_context(VM().create(iso))
            vm.install(plans[owner]["install"])
            vm.tools(runner)
            contracts[owner]=direct_contract(vm,revision,image,inventory,admin)
            hashes[name]=vm.demo(image,plans[owner]["runtime"]["guests"][name])
            contracts[owner]("bind")
            keys[owner]=hashlib.sha256(vm.guest("cat /var/lib/host-provision/keys/reader.pub",read_only=True)).hexdigest()
            relays[owner]=prepare_capture(vm,runner,wrapper)
        assert keys["vm"]!=keys["peer"] and hashes["demo"]!=hashes["second"]
        writers={k:Path("source"+suffix(n)+".fingerprint").read_text() for k,n in owners.items()}
        repos={k:json.loads(Path(file).read_bytes())["deployments"][0]["repository_id"]
               for k,file in (("vm","source.bindings"),("peer","source-peer.bindings"))}
        Path("fleet").mkdir()
        with contextlib.chdir("fleet"):
            generation=publication.cross_host(admin+"/bin/infra",inventory,host,receipt,revision,repos,writers,keys)
            for owner,vm in machines.items():
                deliver_fleet(vm,runner,lambda:generation,keys[owner],pair=True)
        print("paired distinct installations to one publication and rejected overcommit",flush=True)
        capture_pair(relays,limit)
        first={owner:point(owner) for owner in owners}
        print("verified two concurrent SSH writers on one provider",flush=True)
        # Simulate the next due window without changing either host clock.
        for owner,name in owners.items():
            machines[owner].guest(f"cd /var/lib/incus-backup/journals; mv {name}.window {name}.previous")
        capture_pair(relays,limit,denied="peer")
        assert point("vm")!=first["vm"] and point("peer")==first["peer"]
        machines["peer"].guest("cd /var/lib/incus-backup/journals; test ! -e second.window; test ! -e second.pending")
        print("denied peer preserved its point while vm advanced",flush=True)
        assert serve(*relays["peer"][2:])==0
        assert point("peer")!=first["peer"]
        for owner,name in owners.items():
            contracts[owner]("witness")
            machines[owner].guest(INSIDE.replace("local:demo","local:"+name)+"touch /persist/after-capture")
            folder=evidence("source",name)
            shutil.rmtree(folder/"good")
            (folder/"escrow").unlink()
    for owner,name in owners.items():
        with VM(machines[owner]).create(iso) as vm:
            vm.install(plans[owner]["install"])
            assert vm.uuid!=machines[owner].uuid
            vm.tools(admin)
            vm.push("witness.pub","/run/witness.pub")
            vm.guest("zfs create -o canmount=off -o mountpoint=none system/host/recovery; mkdir -m700 /run/recovery")
            restore_guest(vm,admin,image["incusFingerprint"],name)
            vm.guest(f"incus start local:{name} --project test")
            check_payload(vm,name,hashes,"reference",False)
            print("verified independent offline recovery",owner,name,flush=True)
