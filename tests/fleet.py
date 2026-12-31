"""Two isolated runner roots, one restricted SSH provider and independent escrow."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import copy
import hashlib
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time


def exercise(runner, script, plan, approve_inventory):
    shell, wrapper, env = sys.argv[3:]
    assert os.getuid() != 0
    with tempfile.TemporaryDirectory() as work:
        base = Path(work)
        storage = base / "provider"

        def call(*args, data=None):
            return subprocess.check_output(args, cwd=base, input=data,
                                           stderr=subprocess.DEVNULL, timeout=60)

        def write(path, value):
            path.write_text(json.dumps(value))

        def load(path):
            return json.loads(path.read_text())

        for key in ("signer", "server", "witness"):
            call("ssh-keygen", "-qt", "ed25519", "-N", "", "-f", key)
        for identity in ("disaster", "east", "west"):
            call("age-keygen", "-o", identity)
        deployments = {"east": "office", "west": "home"}
        assignment = dict(service="reference", protected=["persist"])
        plans = {host: dict(provisioning=dict(schema=1, project="test", id=host,
                    system="incus", hostname=host, guests={name:assignment}))
                 for host, name in deployments.items()}
        write(base/"plans", plans)
        call("admin", "init", storage, "disaster", "signer")
        uid, gid = os.getuid(), os.getgid()
        (base/"passwd").write_text(f"fixture:x:{uid}:{gid}::{storage}:{shell}\n")
        (base/"group").write_text(f"fixture:x:{gid}:\n")
        (base/"sshd.conf").write_text(f"""HostKey {base}/server
AuthorizedKeysFile {storage}/authorized_keys
PasswordAuthentication no
KbdInteractiveAuthentication no
AuthenticationMethods publickey
AllowUsers fixture
UsePAM no
""")
        credentials = {}
        for index, (host, name) in enumerate(deployments.items(), 1):
            recipient = call("age-keygen", "-y", host).decode().strip()
            call("admin", "pair", storage, "plans", host, recipient, "signer")
            call("admin", "provision", storage, "plans", "signer", name)
            signed = load(storage/f"hosts/{host}.json")
            cipher = json.loads(signed["body"])["records"][name]
            grant = json.loads(call("age", "-d", "-i", host, data=cipher.encode()))["grant"]
            writer = json.loads(grant["writer"].removeprefix("test-"))
            assert writer["host"] == host and writer["deployment"] == name
            credentials[host] = writer
            root = base/f"host-{host}"
            (root/"proc/self").mkdir(parents=True)
            (root/"proc/self/mountinfo").write_text("10 1 0:10 / /var/lib/incus-backup/staging rw - zfs system/host/staging rw\n")
            (root/"var/lib/incus-backup/staging").mkdir(parents=True,mode=0o700)
            tools = root/"run/current-system/sw/bin"
            tools.mkdir(parents=True)
            for tool in ("incus", "zfs"):
                (tools/tool).symlink_to(script)
            etc = root/"etc/infrastructure"
            (etc/"lifecycle").mkdir(parents=True)
            (etc/"identity").write_text(f"prod {host} incus {host} -")
            (etc/"backup_known_hosts").write_text("fixture.invalid "+(base/"server.pub").read_text())
            proxy = root/"ssh-pipe"
            proxy.write_text(f"""#!{shell}
exec {env} LD_PRELOAD={wrapper} NSS_WRAPPER_PASSWD={base}/passwd NSS_WRAPPER_GROUP={base}/group {shutil.which('sshd')} -i -e -f {base}/sshd.conf
""")
            proxy.chmod(0o700)
            cred = root/f"run/infrastructure-backup/{name}.json"
            cred.parent.mkdir(mode=0o700)
            write(cred, writer)
            cred.chmod(0o600)
            request = copy.deepcopy(plan)
            request.update(host=host, deployment=name, instance=name, service_id=str(index)*32,
                           uuid=f"12345678-1234-1234-1234-{index:012}", repository_id=writer["repository_id"])
            request["before"]["image"] = hashlib.sha256(b"metadata1.0.0").hexdigest()
            request["volumes"]["persist"]["guid"] = 10 + index
            request["volumes"]["data"]["guid"] = 20 + index
            write(etc/"lifecycle/demo.json", request)
            scope = {k:request[k] for k in ("deployment","uuid","network","service_id","repository_id")}
            scope["guids"] = {role:v["guid"] for role,v in request["volumes"].items()}
            write(etc/"backups.json", dict(endpoint=dict(host="fixture.invalid",user="fixture",port=22),
                                           deployments=[scope]))
            guest = dict(name=name,host=host,service="reference",upgrade="patch",cpu=1,
                         memoryMiB=512,rootMiB=4096,backup=dict(windows=["night"],retention=dict(last=2)),
                         volumes=dict(persist=dict(pool="fast",sizeMiB=128),
                                      data=dict(pool="bulk",sizeMiB=256,backup=False)))
            write(etc/"runtime.json", dict(schema=1,project="prod",id=host,system="incus",
                                            hostname=host,backupConnections=1,guests={name:guest}))
            approve_inventory(base, etc)
            config = {"volatile.uuid":request["uuid"],"volatile.base_image":request["before"]["image"],
                      "user.service.revision":request["before"]["revision"],"user.infrastructure.version":"1.0.0",
                      "user.infrastructure.host":host,"user.infrastructure.deployment":name,
                      "user.infrastructure.service":"reference","user.infrastructure.upgrade":"patch",
                      "user.service.data-backup":"false","limits.cpu":"1","limits.memory":"512MiB","boot.autostart":"true"}
            disks = {"root":dict(type="disk",path="/",pool="fast",size="4096MiB"),
                     "eth0":dict(type="nic",network="br0",name="eth0")}
            for role, volume in request["volumes"].items():
                disks[role] = dict(type="disk",path="/"+role,pool=volume["pool"],source=name+"-"+role)
            write(root/"state", dict(name=name,project="prod",type="container",ephemeral=False,profiles=[],
                                     status="Running",snapshots=None,config=config,expanded_config=config,
                                     devices=disks,expanded_devices=disks))
            (root/"fault").write_text("fleet")

        # West has a real encrypted installation checkpoint and no writer file.
        west_root = base/"host-west"
        west_etc = west_root/"etc/infrastructure"
        state_dir = west_root/"var/lib/host-provision"
        state_dir.mkdir(mode=0o700)
        (state_dir/"keys").mkdir(mode=0o700)
        shutil.copyfile(base/"west", state_dir/"keys/age")
        (state_dir/"identity").write_text("test west incus west -")
        (west_root/"run/current-system/sw/bin/provision").symlink_to(shutil.which("provision"))
        mounts = west_root/"proc/self/mountinfo"
        mounted = mounts.read_text() + "11 1 0:11 / /run rw - tmpfs tmpfs rw\n"
        mounts.write_text(mounted)
        volatile = west_root/"run/infrastructure-backup"
        (volatile/"home.json").unlink()
        volatile.rmdir()
        runtime = load(west_etc/"runtime.json")
        plans["west"]["runtime"] = dict(runtime,project="test")
        write(base/"plans",plans)
        call("admin","update-runtime",storage,"plans","west","2","signer")
        approval = storage/"hosts/west.json"
        cp = dict(admin=(base/"signer.pub").read_text(), publisher=(base/"witness.pub").read_text(),
                  bundle=json.loads(call("provision","renew",approval,"signer.pub","1","witness")))
        write(state_dir/"checkpoint",cp)
        runtime_digest = hashlib.sha256(json.dumps(plans["west"]["runtime"],sort_keys=True,
                                                   separators=(",",":")).encode()).hexdigest()
        direct = subprocess.run(["provision","backup-writer",state_dir,state_dir/"identity",
                                 "home",runtime_digest], input=b"", capture_output=True, timeout=15)
        assert direct.returncode and not direct.stdout
        binding = load(west_etc/"backups.json")
        binding["endpoint"]["paired"] = True
        write(west_etc/"backups.json",binding)
        approve_inventory(base, west_etc)

        assert credentials["east"]["repository_id"] != credentials["west"]["repository_id"]

        def capture(host, success, action="capture-all", error="Borg info failed"):
            root = base/f"host-{host}"
            calls = root/"calls"
            previous = calls.read_text() if calls.exists() else ""
            result = subprocess.run([runner, action], env=dict(os.environ, FIXTURE_ROOT=str(root)),
                                    timeout=120, capture_output=True, text=True)
            for value in (credentials[host]["passphrase"], "BEGIN OPENSSH PRIVATE KEY"):
                assert value not in result.stdout and value not in result.stderr
            assert (result.returncode == 0)==success, (host,result.stderr[:300])
            if not success:
                assert error in result.stderr, result.stderr[:300]
                assert "incus stop" not in calls.read_text()[len(previous):]
                return
            name = deployments[host]
            journals = root/"var/lib/incus-backup/journals"
            point = load(journals/f"{name}.latest")
            receipt = load(journals/f"prod-{name}-{point}/state.json")
            assert receipt["phase"]=="cleaned" and receipt["scope"]["host"]==host
            return point, receipt["manifest_sha256"]

        # Pause SSH before authentication, with both anonymous files open.
        proxy = west_root/"ssh-pipe"
        transport = proxy.read_text()
        ready = west_root/"transport-ready"
        proxy.write_text(f"#!{shell}\n: > {ready}\nkill -STOP $$\nexit 1\n")
        with subprocess.Popen([runner, "capture", "home"], start_new_session=True,
                              env=dict(os.environ, FIXTURE_ROOT=str(west_root)),
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as process:
            try:
                deadline = time.monotonic() + 30
                while not ready.exists():
                    assert process.poll() is None and time.monotonic() < deadline
                    time.sleep(0.05)
                assert not list(volatile.iterdir())
                files = [fd for fd in Path(f"/proc/{process.pid}/fd").iterdir()
                         if os.readlink(fd).startswith(str(volatile)+"/")]
                assert len(files) == 2 and all(fd.stat().st_nlink == 0 for fd in files)
            finally:
                if process.poll() is None:
                    os.killpg(process.pid, signal.SIGKILL)
                output = b"".join(process.communicate(timeout=10))
                proxy.write_text(transport)
            assert process.returncode == -signal.SIGKILL
        assert not any(fd.exists() for fd in files) and not list(volatile.iterdir())
        assert b"BEGIN OPENSSH PRIVATE KEY" not in output
        assert credentials["west"]["passphrase"].encode() not in output
        assert "incus stop" not in (west_root/"calls").read_text()
        assert not (west_root/"var/lib/incus-backup/journals/home.latest").exists()
        capture("west", False, error="unexpected or interrupted backup staging")
        # Simulate operator inspection. Only an empty staging directory may go.
        spool, = (west_root/"var/lib/incus-backup/staging/home").iterdir()
        spool.rmdir()
        print("killed paired capture left no named credentials and blocked retry", flush=True)

        with ThreadPoolExecutor(max_workers=2) as pool:
            first = {host:pool.submit(capture,host,True) for host in deployments}
            original = {host:job.result() for host,job in first.items()}
            # Retain independently signed manifest bytes before revocation.
            for host,name in deployments.items():
                repo = storage/"deployments"/name/"repository"
                point, digest = original[host]
                raw = subprocess.check_output(["borg","extract","--stdout",f"{repo}::{point}","recovery.json"],
                    env=dict(os.environ,BORG_BASE_DIR=str(base/"witness-cache"),BORG_PASSPHRASE_FD="0"),
                    input=credentials[host]["passphrase"].encode(),timeout=60)
                assert hashlib.sha256(raw).hexdigest()==digest
                signature = call("ssh-keygen","-Y","sign","-n","infrastructure-test-recovery-v1",
                                 "-f","witness",data=raw)
                write(base/f"{name}.proof",dict(body=raw.decode(),signature=signature.decode()))
            # Simulate loss of all volatile writer state across a restart.
            volatile.rmdir()
            # Give the wrong writer the correct repository ID and passphrase.
            key = base/"host-east/run/infrastructure-backup/office.json"
            write(key, dict(credentials["east"],private_key=credentials["west"]["private_key"]))
            capture("east",False)
            write(key, credentials["east"])
            call("admin","revoke-writer",storage,"signer","office")
            denied = pool.submit(capture,"east",False)
            sibling = pool.submit(capture,"west",True)
            denied.result()
            assert sibling.result()[0] != original["west"][0]

        assert not list(volatile.iterdir())
        # Even a perfectly valid loose writer must never bypass a paired policy.
        write(volatile/"home.json", credentials["west"])
        (volatile/"home.json").chmod(0o600)
        mounts.write_text(mounted.replace("tmpfs tmpfs", "zfs system/host"))
        capture("west",False,error="unsafe writer mount")
        mounts.write_text(mounted)
        refusal = "paired writer unavailable"
        expired = copy.deepcopy(cp)
        index = expired["bundle"]["index"]
        body = json.loads(index["body"])
        body.update(issued=int(time.time())-120,expires=int(time.time())-60)
        index["body"] = json.dumps(body)
        index["signature"] = call("ssh-keygen","-Y","sign","-n","infrastructure-test-index-v1",
                                  "-f","witness","-",data=index["body"].encode()).decode()
        write(state_dir/"checkpoint",expired)
        capture("west",False,error=refusal)
        write(state_dir/"checkpoint",cp)
        write(west_etc/"runtime.json",dict(runtime,backupConnections=2))
        approve_inventory(base,west_etc)
        capture("west",False,error=refusal)
        write(west_etc/"runtime.json",runtime)
        approve_inventory(base,west_etc)
        write(state_dir/"checkpoint",{})
        capture("west",False,error=refusal)
        write(base/"west-plan",plans["west"])
        to = call("age-keygen","-y","west").decode().strip()
        (base/"withdrawn").write_bytes(call("provision","approve","west-plan",to,"4","signer",approval,
                                           data=b'{"home":null}'))
        cp["bundle"] = json.loads(call("provision","renew","withdrawn","signer.pub","2","witness"))
        write(state_dir/"checkpoint",cp)
        capture("west",False,error=refusal)
        print("paired backup, volatile restart, drift and withdrawal passed",flush=True)

        call("age-keygen","-o","replacement")
        recipient = call("age-keygen","-y","replacement").decode().strip()
        west = (storage/"hosts/west.json").read_bytes()
        call("admin","replace-host",storage,"plans","east",recipient,"signer","office")
        assert west==(storage/"hosts/west.json").read_bytes()
        capture("east",False)  # The retired SSH key is still installed on this runner.
        signed = load(storage/"hosts/east.json")
        cipher = json.loads(signed["body"])["records"]["office"]
        grant = json.loads(call("age","-d","-i","replacement",data=cipher.encode()))["grant"]
        replacement = json.loads(grant["writer"].removeprefix("test-"))
        assert replacement["private_key"]!=credentials["east"]["private_key"]
        assert replacement["repository_id"]==credentials["east"]["repository_id"]
        write(key,replacement)
        # The replacement starts without the old Borg cache or backup journals.
        (base/"host-east/var/lib/incus-backup/clients").rename(base/"old-clients")
        (base/"host-east/var/lib/incus-backup/journals").rename(base/"old-journals")
        # Reinstalled host. Change the live identities before replacing the
        # signed registry, with the application fenced throughout.
        root = base/"host-east"
        etc = root/"etc/infrastructure"
        state = load(root/"state")
        live = load(etc/"lifecycle/demo.json")
        prior_uuid = live["uuid"]
        live["uuid"] = "abcd1234-1234-1234-1234-123456789abc"
        for role in ("persist", "data"):
            live["volumes"][role]["guid"] += 100
        write(etc/"lifecycle/demo.json", live)
        for field in ("config", "expanded_config"):
            state[field].update({"volatile.uuid":live["uuid"], "boot.autostart":"false"})
        for field in ("devices", "expanded_devices"):
            del state[field]["eth0"]
        write(root/"state", state)
        capture("east", False, error="configuration drift")
        bindings = load(etc/"backups.json")
        binding = bindings["deployments"][0]
        binding.update(uuid=live["uuid"])
        bad_signature = "invalid authorization signature"
        for role in ("persist", "data"):
            write(etc/"backups.json", bindings)
            capture("east", False, error=bad_signature)
            approve_inventory(base, etc)
            capture("east", False, error="wrong filesystem")
            binding["guids"][role] = live["volumes"][role]["guid"]
        write(etc/"backups.json", bindings)
        capture("east", False, error=bad_signature)
        approve_inventory(base, etc)
        for name in ("runtime.json", "backup_known_hosts", "backup-admin.pub"):
            path = etc/name
            original_bytes = path.read_bytes()
            path.write_bytes((base/"witness.pub").read_bytes() if name.endswith(".pub")
                             else original_bytes+b" ")
            capture("east", False, error=bad_signature)
            path.write_bytes(original_bytes)
        assert not (root/"var/lib/incus-backup/journals/office.pending").exists()
        latest = capture("east",True,"capture-due")
        assert load(root/"state") == state
        verified = load(root/f"var/lib/incus-backup/journals/prod-office-{latest[0]}/state.json")
        assert verified["isolated"] and verified["scope"]["uuid"] == live["uuid"]
        assert verified["scope"]["volumes"] == live["volumes"]
        calls = base/"host-east/calls"
        before = calls.read_text()
        assert capture("east",True,"capture-due")==latest
        assert "incus stop" not in calls.read_text()[len(before):]
        assert latest[0]!=original["east"][0]
        journals = root/"var/lib/incus-backup/journals"
        window = journals/"office.window"
        done = load(window)
        journal = journals/f"prod-office-{latest[0]}/state.json"
        raw = journal.read_bytes()
        assert done["point"] == latest[0] and done["sha256"] == hashlib.sha256(raw).hexdigest()
        assert done["slot"] == verified["scheduled_slot"]
        journal.write_bytes(raw+b" ")
        capture("east", False, "capture-due", "capture receipt changed")
        journal.write_bytes(raw)
        for patch, error in [
            (dict(point="../other"), "unsafe recovery point"),
            (dict(slot=2**60), "future backup window"),
            (dict(point=None), "missing scheduled point"),
            (dict(sha256="0"*64), "capture receipt changed"),
        ]:
            write(window, dict(done, **patch))
            capture("east", False, "capture-due", error)
        for patch in [dict(rotation=True), dict(scheduled_slot=done["slot"]-1)]:
            write(journal, dict(verified, **patch))
            write(window, dict(done, sha256=hashlib.sha256(journal.read_bytes()).hexdigest()))
            capture("east", False, "capture-due", "wrong scheduled receipt")
        journal.write_bytes(raw)
        write(window, done)
        assert capture("east", True, "capture-due") == latest
        assert not (journals/"office.pending").exists()

        for host,name in deployments.items():
            deployment = storage/"deployments"/name
            secret = call("age","-d","-i","disaster",deployment/"recovery.age")
            recovery = ["admin","recovery","witness.pub",name+".proof"]
            plan = json.loads(call(*recovery,"plan",data=secret))
            assert plan["data_protected"] is False
            assert plan["point"]==original[host][0] and plan["deployment"]==name
            call(*recovery,"stage",deployment/"repository","restore-"+name,data=secret)
            call(*recovery,"verify","restore-"+name,data=secret)
            assert not (base/f"restore-{name}/data.zfs").exists()
            assert (base/f"restore-{name}/persist.zfs").read_text()==name+" stream persist\n"
        call("admin","recover-point",storage/"deployments/office/repository",*latest,"restore-new",
             data=call("age","-d","-i","disaster",storage/"deployments/office/recovery.age"))
        assert (base/"restore-new/persist.zfs").read_text()=="office stream persist\n"
        exercise_release(base, root, runner, latest, prior_uuid, call, load, write)
        print("concurrent hosts, SSH isolation, replacement and historical recovery passed",flush=True)


def exercise_release(base, root, runner, latest, prior_uuid, call, load, write):
    """Use only the in-memory network model in the fixture Incus driver."""
    etc = root/"etc/infrastructure"
    journal = Path("var/lib/incus-backup/journals")
    point = journal/f"prod-office-{latest[0]}"
    receipt = (root/point/"state.json").read_bytes()
    (etc/"fence-witness.pub").write_bytes((base/"witness.pub").read_bytes())
    source = load(base/"office.proof")
    original = source["body"].encode()
    (etc/"office.origin").write_bytes(original)
    (etc/"office.origin.sig").write_text(source["signature"])
    issued = int(time.time())
    permit = dict(prior_manifest_sha256=hashlib.sha256(original).hexdigest(),
                  prior_uuid=prior_uuid, prior_owner="destroyed", writer_revoked=True,
                  receipt_sha256=hashlib.sha256(receipt).hexdigest(), issued=issued, expires=issued+300)

    def sign(**changes):
        body = json.dumps({**permit, **changes}).encode()
        (etc/"office.release").write_bytes(body)
        for role,key in (("admin","signer"),("witness","witness")):
            sig = call("ssh-keygen","-Y","sign","-q","-f",key,"-n",
                       f"infrastructure-test-{role}-recovery-release-v1","-",data=body)
            (etc/f"office.release.{role}.sig").write_bytes(sig)

    def run(directory, error=None, *args):
        result = subprocess.run([runner,*(args or ("release-recovery","office"))],
                                env=dict(os.environ,FIXTURE_ROOT=str(directory)),
                                capture_output=True,text=True,timeout=45)
        assert (result.returncode==0)==(error is None), result.stderr
        if error:
            assert error in result.stderr, result.stderr

    before = (root/"calls").read_text()
    for change,error in [
        (dict(prior_owner="unreachable"),"not fenced"),
        (dict(writer_revoked=False),"not fenced"),
        (dict(prior_uuid=load(root/"state")["config"]["volatile.uuid"]),"unrelated recovery origin"),
        (dict(receipt_sha256="1"*64),"wrong or stale"),
        (dict(issued=issued-400,expires=issued-100),"invalid recovery release lease"),
    ]:
        sign(**change)
        run(root,error)
    sign()
    witness = etc/"office.release.witness.sig"
    witness.write_bytes((etc/"office.release.admin.sig").read_bytes())
    run(root,"invalid authorization signature")
    sign()
    for fault,error in (("duplicate","configuration drift"),("unhealthy","exec failed")):
        (root/"fault").write_text(fault)
        run(root,error)
    (root/"fault").write_text("fleet")
    assert "incus stop" not in (root/"calls").read_text()[len(before):]
    assert not (root/journal/"office.pending").exists()
    for fault,attached in (("stop-release",False),("attach-release",True),
                           ("after-release",True),("autostart-error",True)):
        trial = base/fault
        shutil.copytree(root,trial,symlinks=True)
        (trial/"fault").write_text(fault)
        run(trial,"failed")
        row = load(trial/"state")
        assert row["status"]==("Running" if fault=="autostart-error" else "Stopped")
        assert ("eth0" in row["devices"])==attached
        assert row["config"]["boot.autostart"]=="false"
        pending = load(trial/journal/"office.pending")
        assert pending["phase"]==("releasing" if attached else "stopping")
        run(trial,"unresolved")
        run(trial,"unresolved","capture","office")
        if attached:
            run(trial,None,"resolve","office",pending["operation"])
            # Even if an operator manually restores the fence, a spent
            # authorization cannot connect the guest a second time.
            write(trial/"state",load(root/"state"))
            run(trial,"already attempted")
    run(root)
    row = load(root/"state")
    assert row["status"]=="Running" and row["config"]["boot.autostart"]=="true"
    assert row["devices"]["eth0"]["network"]=="br0"
    assert load(root/point/"release.json")["phase"]=="online"
    assert not (root/journal/"office.pending").exists()
    run(root,"expected isolated guest")
    print("fenced recovery release, duplicate identity and interruption gates passed",flush=True)
