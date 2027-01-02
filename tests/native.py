"""Disposable test fixture shared by all native scenarios. Requires infra-test."""
import shlex
import shutil
import contextlib
import hashlib
import tarfile
import publication
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
ENDPOINT = "https://incus-lab.dorper-shade.ts.net:443"
BASH = "/run/current-system/sw/bin/bash"
TEST = ["--project", "test"]


def run(*args, **kw):
    timeout=kw.pop("timeout",240)
    # Only repeat reads or identical uploads of immutable test inputs.
    # Never replay unknown outcomes of remote commands.
    read_only = kw.pop("read_only", False)
    repeatable=(read_only or args[:3]==("incus","file","push") or args[:2] in (("incus","list"),("incus","project"),("incus","remote"))
              or args[:4]==("incus","storage","volume","list")
              or (args[:2]==("incus","exec") and "--" in args
                  and args[args.index("--")+1]=="/run/current-system/sw/bin/cat"))
    # Each command below submits one operation. A failed initial discovery
    # GET precedes submission. Never replay a failure at an operation URL.
    discovery=f'Error: Get "{ENDPOINT}/1.0": Unable to connect to: '.encode()
    initial_request=(args[:2] in (("incus","exec"), ("incus","stop"), ("incus","start"), ("incus","delete"))
                     and "stdin" not in kw)
    if not (repeatable or initial_request) or "stderr" in kw:
        return subprocess.check_output(args,timeout=timeout,**kw)
    for attempt in range(3):
        try:
            return subprocess.check_output(args,timeout=timeout,stderr=subprocess.PIPE,**kw)
        except subprocess.CalledProcessError as error:
            preflight_failed=(initial_request and not error.output and
                              error.stderr.startswith(discovery) and len(error.stderr.splitlines())==1)
            lost_read = (read_only and args[:2] == ("incus", "exec")
                         and not error.output and error.stderr.strip() == b"Error: Operation not found")
            if attempt==2 or not (preflight_failed or lost_read or (repeatable and b"Unable to connect to:" in error.stderr)):
                sys.stderr.buffer.write(error.stderr)
                raise
            time.sleep(1+attempt)


def preflight():
    remote = json.loads(run("incus", "remote", "list", "--format=json"))["lab-test"]
    if remote["Addrs"] != [ENDPOINT] or remote["AuthType"] != "tls" or remote["Public"]:
        raise ValueError("unexpected lab-test enrollment")
    if b"name: test" not in run("incus", "project", "show", "lab-test:test").splitlines():
        raise ValueError("test project required")


class VM:
    def __init__(self, previous=None):
        self.prefix = previous.prefix if previous else "trial-" + secrets.token_hex(6)
        self.stage = "target" if previous else "source"
        self.name = self.prefix+"-"+self.stage
        self.vm = "lab-test:"+self.name
        self.iso = self.prefix+"-iso"
        self.uuid = None

    def outer(self, *args, **kw):
        return run("incus", *args, *TEST, **kw)

    def machines(self):
        return json.loads(self.outer("list", "lab-test:", self.prefix, "--format=json"))

    def volumes(self):
        return [v for v in json.loads(self.outer("storage", "volume", "list", "lab-test:fast",
                                                "--format=json")) if v["name"].startswith(self.prefix)]

    def inspect(self):
        preflight()
        machine, = self.machines()
        devices = machine["expanded_devices"]
        assert (machine["name"] == self.name and machine["project"] == "test"
                and machine["type"] == "virtual-machine" and not machine["snapshots"]
                and machine["config"]["user.infrastructure.operation"] == self.name
                and devices["root"]["pool"] == "fast" and devices["root"]["path"] == "/")
        if "cdrom" in devices:
            assert devices["cdrom"]["pool"] == "fast" and devices["cdrom"]["source"] == self.iso
        assert set(devices) <= {"root", "cdrom"}
        uuid = machine["config"]["volatile.uuid"]
        assert uuid and (self.uuid is None or uuid == self.uuid)
        self.uuid = uuid
        return machine["status"]

    @contextlib.contextmanager
    def create(self, iso):
        preflight()
        assert not self.machines() and not self.volumes()
        print("creating", self.vm, self.iso, flush=True)
        try:
            self.outer("storage", "volume", "import", "lab-test:fast", iso, self.iso, "--type=iso")
        except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
            # A lost acknowledgement may leave a finished import. Never
            # replay it or boot an image whose import was not confirmed.
            preflight()
            operations=json.loads(self.outer("operation","list","lab-test:","--format=json"))
            if self.volumes() and not any(self.iso in str(op["resources"]) for op in operations):
                self.cleanup_iso()
            raise
        try:
            self.outer("init", self.vm, "--empty", "--vm", "--no-profiles", "-s", "fast",
                       "-c", "limits.cpu=2", "-c", "limits.memory=4GiB", "-c", "security.secureboot=false",
                       "-c", "user.infrastructure.operation="+self.name, "-d", "root,size=16GiB")
            assert self.inspect() == "Stopped"
            self.outer("config", "device", "add", self.vm, "cdrom", "disk", "pool=fast",
                       "source="+self.iso, "boot.priority=10")
            yield self
        finally:
            preflight()
            if self.machines():
                if self.inspect() == "Running":
                    self.outer("stop", self.vm, "--timeout", "120")
                assert self.inspect() == "Stopped"
                self.outer("delete", self.vm)
            self.cleanup_iso()

    def cleanup_iso(self):
        preflight()
        assert not self.machines()
        volume, = self.volumes()
        assert (volume["project"] == "test" and volume["type"] == "custom"
                and volume["content_type"] == "iso" and volume["name"] == self.iso
                and not volume["used_by"])
        self.outer("storage", "volume", "delete", "lab-test:fast", self.iso)
        assert not self.machines() and not self.volumes()
        print("verified cleanup", self.prefix, flush=True)

    def guest(self, script, **kw):
        return run("incus", "exec", self.vm, *TEST, "-T", "--", BASH, "-lc",
                   "set -euo pipefail; "+script, **kw)

    def wait(self, script):
        for _ in range(90):
            try:
                self.guest(script, stderr=subprocess.DEVNULL, timeout=12)
                return
            except subprocess.CalledProcessError:
                time.sleep(2)
        raise TimeoutError(script)

    def push(self, source, dest):
        self.outer("file", "push", source, self.vm+dest, "--mode=0600")

    def install(self, plan):
        self.outer("start", self.vm)
        self.wait("command -v host-install")
        assert self.inspect() == "Running"
        self.owner=plan["id"]
        assert self.owner in ("vm","peer")
        Path("plan").write_text(json.dumps(plan))
        self.push("plan", "/run/plan")
        self.guest(f"host-install /run/plan; host-install /run/plan --apply {self.owner} >/tmp/install.log 2>&1")
        assert self.inspect() == "Running"
        self.outer("stop", self.vm, "--timeout", "120")
        assert self.inspect() == "Stopped"
        self.outer("config", "device", "remove", self.vm, "cdrom")
        self.outer("start", self.vm)
        self.wait("systemctl is-active provision-identity && systemctl is-active host-bootstrap")
        assert self.inspect() == "Running"
        self.guest("test ! -e /var/lib/host-provision/keys/age; "
                   "test ! -e /etc/systemd/system/provision-pull.timer; "
                   "test ! -e /etc/systemd/system/provision-reconcile.timer; "
                   "if provision pull 2>/dev/null; then exit 1; fi")
        assert self.guest("cat /etc/infrastructure/identity").split()[:3] == [b"test", self.owner.encode(), plan["system"].encode()]
        if plan["system"]=="gateway":
            return
        pools = self.guest("incus storage list local: --project test -c n --format csv")
        assert set(pools.split()) == {b"fast", b"bulk"}
        print("installed and registered both pools", flush=True)

    def tools(self, runner):
        present = set(self.guest("ls -d /nix/store/*", read_only=True).decode().splitlines())
        missing = set(run("nix-store", "-qR", runner, sys.executable).decode().splitlines()) - present
        if missing:
            with subprocess.Popen(["nix-store", "--export", *sorted(missing)], stdout=subprocess.PIPE) as export:
                try:
                    self.guest("nix-store --import", stdin=export.stdout)
                except subprocess.CalledProcessError:
                    # A lost exec acknowledgement is ambiguous. Do not replay it.
                    # Require the original VM and the exact registered closure.
                    assert self.inspect()=="Running"
                    closure=self.guest(f"nix-store -qR {runner} {sys.executable}",read_only=True)
                    assert missing <= set(closure.decode().splitlines())
                assert export.wait(timeout=60) == 0

    def demo(self, image, spec):
        name=spec["name"]
        assert name in ("demo","second")
        inside=INSIDE.replace("local:demo","local:"+name)
        # One remote shell per uninterrupted setup phase. A lost acknowledgement
        # aborts the fixture without replaying any of its mutations.
        commands = []
        def nested(*args):
            commands.append(shlex.join(["incus", *args, *TEST]))
        def flush():
            self.guest("\n".join(commands))
            commands.clear()
        if name=="demo" or self.owner=="peer":
            for file in ["metadata.tar.xz", "rootfs.tar.xz"]:
                self.push(Path(image["artifact"])/file, "/run/"+file)
            nested("image", "import", "/run/metadata.tar.xz", "/run/rootfs.tar.xz", "local:")
        nested("init", "local:"+image["incusFingerprint"], "local:"+name, "--no-profiles", "-s", "fast",
               "-d", f"root,size={spec['rootMiB']}MiB", "-c", f"limits.cpu={spec['cpu']}",
               "-c", f"limits.memory={spec['memoryMiB']}MiB", "-c", "boot.autostart=false")
        if spec["service"]=="prowlarr":
            nested("start","local:"+name)
            flush()
            self.wait(inside+"systemctl is-active multi-user.target")
            self.guest("if "+inside+"systemctl is-active prowlarr; then exit 1; fi")
            nested("stop","local:"+name,"--timeout","90")
        for role in ("persist", "data"):
            disk = spec["volumes"][role]
            nested("storage", "volume", "create", "local:"+disk["pool"], name+"-"+role,
                   f"size={disk['sizeMiB']}MiB", "security.shifted=true")
            nested("config", "device", "add", "local:"+name, role, "disk", "pool="+disk["pool"],
                   "source="+name+"-"+role, "path=/"+role)
        nested("start", "local:"+name)
        flush()
        self.wait(inside+f"systemctl is-active {spec['service']}.service")
        if spec["service"]=="reference":
            token = secrets.token_hex(32).encode()
            Path("credential" if name=="demo" else "credential-second").write_bytes(token)
            self.guest(inside+"reference-check enroll data", input=token)
        for role, size in (("persist", 2), ("data", 8)):
            self.guest(inside+f"dd if=/dev/urandom of=/{role}/kept bs=1M count={size} status=none")
        return self.guest(HASH.replace("local:demo","local:"+name))


INSIDE = "incus exec local:demo --project test -T -- /run/current-system/sw/bin/"
HASH = INSIDE+"sha256sum /persist/kept /data/kept"


def canary_state(vm, populate=False):
    vm.wait(INSIDE+"curl -fsS http://127.0.0.1:9696/ping")
    assert json.loads(vm.guest(INSIDE+"curl -fsS http://127.0.0.1:9696/ping"))["status"]=="OK"
    vm.guest(INSIDE+"mountpoint -q /persist")
    assert vm.guest(INSIDE+"sqlite3 -readonly /persist/prowlarr/prowlarr.db 'PRAGMA quick_check;'").strip()==b"ok"
    # Keep generated credentials inside the disposable guest.
    api = INSIDE+"""bash -lc 'set -eu
        key=$(sed -n "s:.*<ApiKey>\\(.*\\)</ApiKey>.*:\\1:p" /persist/prowlarr/config.xml)
        test -n "$key"
        curl -fsS -H "X-Api-Key: $key" -H "Content-Type: application/json" http://127.0.0.1:9696/api/v1/tag """

    def tags():
        return json.loads(vm.guest(api+"'"))

    if populate:
        for n in range(3):
            payload = json.dumps({"label": f"rehearsal-{n}"}).encode()
            result = json.loads(vm.guest(api+"--data-binary @-'", input=payload))
            assert result["label"] == f"rehearsal-{n}"
    result=tags()
    assert len(result)==3
    return result,vm.guest(INSIDE+"sha256sum /persist/prowlarr/config.xml")


def upgrade_canary(vm,capture,candidate,doc,publish,expected):
    build=json.loads(Path(candidate).read_bytes())
    assert build["target"]=="prowlarr"
    revision=run("git","-C",ROOT,"rev-parse","HEAD").decode().strip()
    tree=run("git","-C",ROOT,"rev-parse","HEAD^{tree}").decode().strip()
    doc["catalog"]["prowlarr"]["releases"].append(dict(version="1.0.1",revision=revision,build=build))
    with contextlib.chdir("fleet"):
        deliver_bundle(vm,publish,False)
    folder="/var/lib/host-provision/artifacts/"+build["incusFingerprint"]+"/"
    vm.guest(f"mkdir -p /etc/infrastructure/lifecycle {folder}")
    deliver_build(vm.push,candidate,"1.0.1",revision,tree)
    for file in ("metadata.tar.xz","rootfs.tar.xz"):
        vm.push(Path(build["artifact"])/file,folder+file)
    guid="zfs get -Hp -o value guid system/incus/fast/custom/test_demo-persist"
    before=vm.guest(guid,read_only=True)
    # Reuse the relay and client directory installed for the replacement backup.
    command=capture.copy()
    command[-2]=str(Path(command[-2]).with_name("infra-host"))
    subprocess.run(command,check=True,timeout=480)
    journal=json.loads(vm.guest("cat /var/lib/infrastructure-lifecycle/demo/current.json",read_only=True))
    assert journal["phase"]=="Committed" and journal["pre"]!=journal["post"]
    assert journal["plan"]["after"]["image"]==build["incusFingerprint"]
    assert vm.guest(guid,read_only=True)==before and canary_state(vm)==expected
    assert vm.guest(INSIDE+"cat /etc/service-release")==b"infrastructure/prowlarr/1.0.0"
    assert vm.guest(INSIDE+"systemctl show prowlarr -p ProtectSystem --value").strip()==b"strict"
    print("verified populated Prowlarr migration with the shared Rust lifecycle",flush=True)


def deliver_build(push, check, version, revision, tree):
    """One disposable builder signs both releases. Only its public evidence leaves."""
    receipt=json.loads(Path(check).read_bytes())
    assert receipt["target"] in ("reference","prowlarr") and receipt["kind"]=="container"
    combined=hashlib.sha256()
    for part in ("metadata","rootfs"):
        digest=hashlib.sha256()
        with (Path(receipt["artifact"])/(part+".tar.xz")).open("rb") as stream:
            while chunk:=stream.read(1024*1024):
                digest.update(chunk)
                combined.update(chunk)
        assert digest.hexdigest()==receipt[part+"Sha256"]
    assert combined.hexdigest()==receipt["incusFingerprint"]
    if not Path("builder").exists():
        run("ssh-keygen","-qt","ed25519","-N","","-f","builder")
    receipt.update(check=str(check),repository="NicholasBehr/infrastructure",
                   revision=revision,tree=tree,version=version)
    name=combined.hexdigest()+".build"
    body=json.dumps(receipt).encode()
    Path(name).write_bytes(body)
    Path(name+".sig").write_bytes(run("ssh-keygen","-Y","sign","-q","-f","builder",
        "-n","infrastructure-test-build-v1","-",input=body))
    for file in ("builder.pub",name,name+".sig"):
        push(file,"/etc/infrastructure/lifecycle/"+file)


def deliver_bundle(vm,publish,pair):
    generation,oid=publish().decode().split()
    directory="/var/lib/host-provision/fleet"
    if pair:
        vm.guest(f"mkdir -m 700 {directory}")
        for key in ("admin.pub","publisher.pub"):
            vm.push(key,directory+"/"+key)
    publication.bundle("fleet.bundle")
    vm.push("fleet.bundle",directory+"/incoming")
    vm.guest(f"cd {directory}; mv -T incoming remote")
    return generation,oid


def deliver_fleet(vm,runner,publish,installation,pair=False):
    generation,oid=deliver_bundle(vm,publish,pair)
    directory="/var/lib/host-provision/fleet"
    cmd=f"{runner}/bin/infra-host reconcile --dry-run"
    if pair:
        cmd=(f"cd {directory}; {runner}/bin/infra-host fleet {directory}/remote {directory}"
             f" {vm.owner} {installation} admin.pub publisher.pub {generation} {oid}")
    result=json.loads(vm.guest(cmd))
    assert result["generation"]==int(generation)
    return result["guests"]["second" if vm.owner=="peer" else "demo"]["plan"]


def publish_source(vm,inventory,host,admin,runner,receipt,candidate,revision,next_revision):
    installation=hashlib.sha256(vm.guest("cat /var/lib/host-provision/keys/reader.pub",read_only=True)).hexdigest()
    bindings=json.loads(Path("source.bindings").read_bytes())["deployments"]
    repo=bindings[0]["repository_id"]
    if len(bindings)==2:
        other=Path("source-second.fingerprint").read_text()
        assert bindings[1]["deployment"]=="second" and bindings[1]["repository_id"]!=repo
    writer=Path("source.fingerprint").read_text()
    Path("fleet").mkdir()
    with contextlib.chdir("fleet"):
        _,doc,enroll,publish=publication.setup(admin+"/bin/infra",inventory,host,receipt,
            candidate,revision,next_revision,repo,writer,installation)
        if len(bindings)==2:
            assert other!=writer
            doc["enrollments"]["second"]=enroll("second",writer_id=other,repo_id=bindings[1]["repository_id"])
        deliver_fleet(vm,runner,publish,installation,pair=True)
    return doc,enroll,publish,installation


def signed_fleet(vm,runner,candidate,rotation,publication_state):
    doc,enroll,publish,installation=publication_state
    with contextlib.chdir("fleet"):
        def deliver():
            return deliver_fleet(vm,runner,publish,installation)
        check=f"{runner}/bin/infra-host reconcile --dry-run"
        plan=json.loads(vm.guest(check))["guests"]["demo"]["plan"]
        assert plan["action"]=="upgrade" and plan["selected"]["image"]==json.loads(
            Path(candidate).read_bytes())["incusFingerprint"], plan
        if rotation:
            return
        doc["catalog"]["reference"]["withdrawn"]=[plan["selected"]["image"]]
        assert deliver()["action"]=="current"
        doc["enrollments"]["demo"]=enroll("demo","2",writer_id="0"*64)
        assert deliver()["action"]=="review"
        doc["enrollments"]["demo"]=enroll("demo","3","revoked")
        assert deliver()["action"]=="blocked"
        vm.guest('test -z "$(ls -A /run/infrastructure-backup)"')
        print("native fleet selection, withdrawal, writer mismatch and revocation passed", flush=True)


def prepare_capture(vm,runner,wrapper,controller=False):
    vm.guest("mkdir -p /run/infrastructure-lifecycle/client")
    vm.push(ROOT/"tests/native-borg.py", "/run/native-borg.py")
    if vm.owner=="vm" and Path("credential").exists():
        vm.push("credential", "/run/native-probe")
    return [sys.executable, ROOT/"tests/native-borg.py", vm.vm, sys.executable, runner+("/bin/infra-host" if controller else "/bin/backup-guests"), wrapper]


def capture_guest(vm,runner,wrapper,controller=False):
    capture=prepare_capture(vm,runner,wrapper,controller)
    subprocess.run(capture, check=True, timeout=300)
    return capture


def suffix(name):
    assert name in ("demo","second")
    return "" if name=="demo" else "-second"


def evidence(stage,name):
    return Path(stage+"-stage"+suffix(name))


def restore_guest(vm,admin,image,name):
    folder=evidence("source",name)
    secret=vault_record(name)
    run("admin","recovery","witness.pub",folder/"proof","stage",
        f"provider/deployments/{name}/repository",folder/"good",input=secret)
    (folder/"escrow").write_bytes(secret)
    with tarfile.open("pair.tar","w") as archive:
        archive.add(folder/"good",arcname="good")
        archive.add(folder/"proof",arcname="proof")
    vm.push("pair.tar","/run/pair.tar")
    vm.guest(f"""
        mkdir -m700 /run/recovery/{name}
        cd /run/recovery/{name}
        tar xf /run/pair.tar
        rm /run/pair.tar
        {admin}/bin/admin recovery /run/witness.pub proof reconstruct-reference good {vm.owner} {image}
        rm -r good proof
    """,input=secret)


def direct_contract(vm,revision,image,inventory,admin,*options):
    vm.tools(admin)
    def invoke(action,*extra):
        subprocess.run([sys.executable,"-B",ROOT/"tests/native-recovery.py",action,vm.stage,vm.vm,
                        revision,image["incusFingerprint"],"--admin",admin,
                        "--inventory",inventory,"--owner",vm.owner,*options,*extra],check=True,timeout=240)
    return invoke


def vault_record(name="demo"):
    item=json.loads(run("op","item","get",("c" if name=="demo" else "d")*26,"--vault","v"*26,"--format=json"))
    return json.dumps(item).encode()


def check_payload(vm,name,hashes,service,online):
    inside=INSIDE.replace("local:demo","local:"+name)
    vm.wait(inside+f"systemctl is-active {service}.service")
    assert vm.guest(HASH.replace("local:demo","local:"+name),read_only=True)==hashes[name]
    vm.guest(inside+"test ! -e /persist/after-capture",read_only=True)
    vm.guest(inside+"test "+("" if online else "! ")+"-e /sys/class/net/eth0",read_only=True)
    if service=="reference":
        if online:
            assert vm.guest(inside+"cat /persist/reference-token",read_only=True)==Path("credential"+suffix(name)).read_bytes()
            assert vm.guest(inside+"cat /data/reference-ready",read_only=True)==b"reference-v1"
        else:
            vm.guest(inside+"reference-check verify data",input=Path("credential"+suffix(name)).read_bytes())


def recovery(iso,plan,inventory,host,admin,runner,receipt,wrapper,candidate=None):
    os.environ["PATH"]=f"{admin}/bin:"+os.environ["PATH"]
    image=json.loads(Path(receipt).read_bytes())
    service=plan["runtime"]["guests"]["demo"]["service"]
    assert service==image["target"]==("prowlarr" if candidate else "reference")
    revision=run("git","-C",ROOT,"rev-parse","HEAD^" if candidate else "HEAD").decode().strip()
    specs=plan["runtime"]["guests"]
    names=sorted(specs)
    if len(names)>1:
        assert names==["demo","second"] and service=="reference"
        Path("multi").touch()
    def verify(vm,name,online):
        check_payload(vm,name,hashes,service,online)
        if candidate:
            assert canary_state(vm)==expected
    source=VM()
    for machine in (source,VM(source)):
        with machine.create(iso) as vm:
            vm.install(plan["install"])
            contract=direct_contract(vm,revision,image,inventory,admin,"--release-drill")
            vm.tools(runner)
            if vm is source:
                hashes={name:vm.demo(image,specs[name]) for name in names}
                assert len(set(hashes.values()))==len(names)
                if candidate:
                    expected=canary_state(vm,populate=True)
            else:
                assert vm.uuid!=source.uuid
                vm.push("witness.pub","/run/witness.pub")
                vm.guest("zfs create -o canmount=off -o mountpoint=none system/host/recovery; mkdir -m700 /run/recovery")
                if len(names)>1:
                    for name,other in zip(names,reversed(names),strict=True):
                        mismatch=subprocess.run(["admin","recovery","witness.pub",evidence("source",name)/"proof","plan"],
                            input=vault_record(other),capture_output=True,timeout=30)
                        assert mismatch.returncode and b"mismatched recovery identity" in mismatch.stderr
                    print("cross-deployment escrow records rejected",flush=True)
                for name in names:
                    restore_guest(vm,admin,image["incusFingerprint"],name)
                for name in names:
                    vm.guest(f"incus start local:{name} --project test")
                    verify(vm,name,False)
                print("verified reconstructed images, credentials and data offline",names,flush=True)
            contract("bind")
            if vm is source:
                doc,enroll,publish,original=publish_source(vm,inventory,host,admin,runner,receipt,None,revision,None)
            else:
                installation=hashlib.sha256(vm.guest("cat /var/lib/host-provision/keys/reader.pub",read_only=True)).hexdigest()
                assert original!=installation
                writers={name:Path("target"+suffix(name)+".fingerprint").read_text() for name in names}
                assert len(set(writers.values()))==len(names)
                bindings=json.loads(Path("target.bindings").read_bytes())["deployments"]
                with contextlib.chdir("fleet"):
                    doc["enrollments"]["vm"]=enroll("vm","2",installation_id=installation)
                    for item in bindings:
                        name=item["deployment"]
                        doc["enrollments"][name]=enroll(name,"2",writer_id=writers[name],
                            repo_id=item["repository_id"],installation_id=installation)
                    deliver_fleet(vm,runner,publish,installation,pair=True)
            capture=capture_guest(vm,runner,wrapper)
            contract("witness")
            if vm is source:
                import shutil
                for name in names:
                    vm.guest(INSIDE.replace("local:demo","local:"+name)+"touch /persist/after-capture")
                    folder=evidence("source",name)
                    shutil.rmtree(folder/"good")
                    (folder/"escrow").unlink()
                loss=time.monotonic()
                continue
            vm.guest('systemctl stop tailscaled.service; test "$(ls /sys/class/net)" = lo; '
                     "incus network create local:br0 --project test ipv4.address=none ipv6.address=none")
            contract("approve-release","--runner",runner+"/bin/lifecycle")
            for name in names:
                verify(vm,name,True)
            if candidate:
                upgrade_canary(vm,capture,candidate,doc,publish,expected)
            print("seconds from source teardown through final checks",round(time.monotonic()-loss,1),flush=True)
            print("verified replacement capture, writer rotation, fenced release and persistent identity",flush=True)


def bootstrap_boundary(vm,package):
    # Run as root with a valid paired lab fleet already present. A denial
    # caused only by the developer account's UID would give false assurance.
    vm.tools(package)
    vm.guest(f"""
        test "$(id -u)" = 0
        test -s /var/lib/host-provision/fleet/fleet.json
        test ! -e /var/lib/infrastructure-lifecycle/controller
        test ! -e /var/lib/infrastructure-lifecycle/trial-runner
        test ! -e /var/lib/infrastructure-lifecycle/demo/current.json
        cd /var/lib/host-provision/fleet
        reject() {{
            if {package}/bin/infra-host "$@" 2>/run/activation-check; then exit 1; fi
            grep -qF 'expected a supported host action and deployment' /run/activation-check
        }}
        reject fleet remote .
        reject reconcile
        reject reconcile --dry-run
        reject apply demo
        reject select demo
        reject host-stage
        reject host-confirm
        test ! -e /var/lib/infrastructure-lifecycle/demo/current.json
        test ! -e /var/lib/infrastructure-lifecycle/trial.json
    """)
    print("default lifecycle rejected test fleet and activation commands as root",flush=True)


def qualify(vm, plan, inventory, host, admin, runner, receipt, wrapper, candidate=None, host_patch=None, rotation=False, bootstrap=None):
    os.environ["PATH"] = f"{admin}/bin:"+os.environ["PATH"]
    image = json.loads(Path(receipt).read_bytes())
    vm.tools(runner)
    def git(ref):
        return run("git", "-C", ROOT, "rev-parse", ref).decode().strip()
    contract=direct_contract(vm,git("HEAD^"),image,inventory,admin)
    if rotation:
        import runpy
        deploy=runpy.run_path(ROOT/"tests/native-placement.py")["deploy"]
        hashes,publication_state=deploy(vm,plan,inventory,host,admin,runner,receipt,git("HEAD^"),git("HEAD^^{tree}"),contract,publish_source)
    else:
        hashes=vm.demo(image,plan["runtime"]["guests"]["demo"])
        contract("bind")
    assert json.loads(run("admin","list","provider","plans"))[0]["writer"]=="authorized"
    for legacy in ("pair","extend","provision","update-runtime","replace-host"):
        rejected=subprocess.run(["admin",legacy,"provider","plans"],capture_output=True,timeout=10)
        assert rejected.returncode and b"unsupported administrative operation" in rejected.stderr
    print("verified direct writer delivery and rejection of legacy operations", flush=True)
    check = "sha256sum /var/lib/host-provision/writers/demo/peer; incus config get local:demo volatile.uuid --project test"
    before = vm.guest(check,read_only=True)
    boot = vm.guest("cat /proc/sys/kernel/random/boot_id",read_only=True)
    vm.guest("incus stop local:demo --project test --timeout 90")
    assert vm.inspect() == "Running"
    vm.outer("restart", vm.vm, "--timeout", "120")
    vm.wait("systemctl is-active provision-identity && systemctl is-active host-bootstrap")
    assert boot != vm.guest("cat /proc/sys/kernel/random/boot_id",read_only=True) and before == vm.guest(check,read_only=True)
    try:
        vm.guest("test ! -e /run/infrastructure-backup/demo.json; incus start local:demo --project test")
    except subprocess.CalledProcessError:
        # The outer agent can lose the final response after a successful start.
        # Inspect the original VM and the exact postcondition without retrying the mutation.
        assert vm.inspect()=="Running" and vm.guest(check,read_only=True)==before
        vm.guest('test ! -e /run/infrastructure-backup/demo.json; test "$(incus list local: demo --project test -c s --format csv)" = RUNNING')
    vm.wait(INSIDE+"systemctl is-active reference.service")
    vm.guest(INSIDE+"reference-check verify data", input=Path("credential").read_bytes(),read_only=True)
    assert vm.guest(HASH,read_only=True) == hashes
    print("verified restart and persistent data", flush=True)
    if not rotation:
        publication_state=publish_source(vm,inventory,host,admin,runner,receipt,candidate,git("HEAD^"),git("HEAD"))
    if bootstrap:
        bootstrap_boundary(vm,bootstrap)
    def attach():
        vm.guest('systemctl stop tailscaled.service; incus stop local:demo --project test --timeout 90; '
                 'test "$(ls /sys/class/net)" = lo; incus network create local:br0 --project test ipv4.address=none ipv6.address=none; '
                 'test -z "$(ls /sys/class/net/br0/brif)"; incus config device add local:demo eth0 nic network=br0 name=eth0 --project test; '
                 'incus config set local:demo boot.autostart=true --project test; incus start local:demo --project test')
        vm.wait(INSIDE+"systemctl is-active reference.service")
    if rotation:
        vm.guest('systemctl stop tailscaled.service; test "$(ls /sys/class/net)" = lo; '
                 'incus network create local:br0 --project test ipv4.address=none ipv6.address=none')
        preview=json.loads(vm.guest(f"{runner}/bin/infra-host reconcile --dry-run"))
        assert preview["guests"]["demo"]["plan"]["action"]=="activate",preview
    capture = capture_guest(vm, runner, wrapper,controller=rotation)
    if rotation:
        vm.guest(INSIDE+"test -e /sys/class/net/eth0",read_only=True)
        vm.guest("test -e /var/lib/infrastructure-lifecycle/demo/placement/activated.json",read_only=True)
        print("verified first backup before host-driven network release",flush=True)
    contract("witness")
    assert b"received from VM 0 0 " in run(*capture)
    print("verified backup and duplicate suppression", flush=True)
    if not rotation:
        vm.guest(f"{sys.executable} - {runner}/bin/backup-guests", input=(ROOT/"tests/native-freshness.py").read_bytes())
    if candidate:
        if rotation:
            doc,_,publish,installation=publication_state
            doc["catalog"]["reference"]["releases"].append(dict(version="1.0.1",revision=git("HEAD"),build=json.loads(Path(candidate).read_bytes())))
            # Only populate the simulated forge. The host must retrieve and
            # verify every new bundle and artifact without a second pairing.
            with contextlib.chdir("fleet"):
                assert publish().split()[0] == b"2"
                publication.bundle("fleet.bundle")
                vm.guest(f"""
                    mkdir -m700 /var/lib/lab-forge
                    systemd-run --unit=lab-forge {sys.executable} -m http.server \
                      --bind 127.0.0.1 --directory /var/lib/lab-forge 8080
                    cd /var/lib/host-provision/fleet
                    touch pull
                    cp remote /var/lib/lab-forge/old
                    echo damaged >/var/lib/lab-forge/fleet.bundle
                    if {runner}/bin/infra-host reconcile --dry-run; then exit 1; fi
                """)
                vm.push("fleet.bundle","/var/lib/lab-forge/new")
                vm.guest("cd /var/lib/lab-forge; mv new fleet.bundle")
                command=f"{runner}/bin/infra-host reconcile --dry-run"
                vm.wait(command)
                assert json.loads(vm.guest(command))["generation"] == 2
                vm.guest(f"""
                    cd /var/lib/lab-forge
                    mv fleet.bundle current
                    mv old fleet.bundle
                    if {command}; then exit 1; fi
                    mv current fleet.bundle
                """)
                print("verified pull from isolated forge, broken bundle refusal and replay rejection",flush=True)
        else:
            attach()
        contract("select", "--runner", runner+"/bin/lifecycle", "--check", candidate,
                 "--candidate-revision", git("HEAD"), "--tree", git("HEAD^{tree}"), *(["--rotation"] if rotation else []))
        signed_fleet(vm,runner,candidate,rotation,publication_state)
        if rotation:
            assert vm.inspect()=="Running"
            command=f"{runner}/bin/infra-host"
            assert vm.guest(command+" hold demo").strip()==b"true"
            assert json.loads(vm.guest(command+" reconcile --dry-run"))["guests"]["demo"]["plan"]["action"]=="held"
            # Losing the scheduling receipt must trigger a new backup, never
            # an assumption that the previous window was safely completed.
            window="/var/lib/incus-backup/journals/demo.window"
            prior=json.loads(vm.guest(f"cat {window}"))
            vm.guest(f"mv {window} {window}.previous")
            subprocess.run(capture,check=True,timeout=300)
            replacement=json.loads(vm.guest(f"cat {window}"))
            assert replacement["point"]!=prior["point"] and replacement["scope"]==prior["scope"]
            current=json.loads(vm.guest("cat /var/lib/incus-backup/journals/test-demo-"+replacement["point"]+"/state.json"))
            assert current["phase"]=="cleaned" and not current["isolated"] and not current["rotation"]
            assert current["release"]["image"]==image["incusFingerprint"]
            vm.guest("test ! -e /var/lib/infrastructure-lifecycle/demo/current.json")
            assert b"received from VM 0 0 " in run(*capture)
            print("verified held upgrade, online scheduled capture and repeat suppression",flush=True)
            assert vm.guest(command+" unhold demo").strip()==b"false"
            assert json.loads(vm.guest(command+" reconcile --dry-run"))["guests"]["demo"]["plan"]["action"]=="upgrade"
            # Neither a grant nor an old release stream can substitute for build evidence.
            vm.guest("cd /etc/infrastructure/lifecycle; test ! -e demo.grant; "
                     "test ! -e reference.releases; mv builder.pub missing; "
                     f"if {runner}/bin/infra-host reconcile; then exit 1; fi; "
                     "test ! -e /var/lib/infrastructure-lifecycle/demo/current.json; "
                     "mv missing builder.pub")
            # An interrupted mirror upload must never create a journal or import an image.
            fingerprint=json.loads(Path(candidate).read_bytes())["incusFingerprint"]
            vm.guest(f"""
                cd /var/lib/lab-forge/image-{fingerprint}
                mv metadata.tar.xz.000 saved
                echo incomplete >metadata.tar.xz.000
                if {runner}/bin/infra-host reconcile; then exit 1; fi
                test ! -e /var/lib/infrastructure-lifecycle/demo/current.json
                if incus image info local:{fingerprint} --project test; then exit 1; fi
                mv saved metadata.tar.xz.000
                mv rootfs.tar.xz.000 rootfs.tar.xz.001
                if {runner}/bin/infra-host reconcile; then exit 1; fi
                test ! -e /var/lib/infrastructure-lifecycle/demo/current.json
                if incus image info local:{fingerprint} --project test; then exit 1; fi
                mv rootfs.tar.xz.001 rootfs.tar.xz.000
            """)
            # The test provider is absent until the relay starts. Only the signed
            # admission can complete. A fresh process must resume that same plan.
            command=f"{runner}/bin/infra-host reconcile"
            # One process per tick. Speed up only the disposable timer.
            reports=vm.guest(f"""
                trap 'echo "timer failure at line $LINENO" >&2; systemctl status infra-reconcile.timer infra-reconcile.service --no-pager >&2 || true; journalctl -b -u infra-reconcile.service -n 12 --no-pager >&2' ERR
                cd /var/lib/lab-forge
                mv fleet.bundle unavailable
                mkdir -p /run/systemd/system/infra-reconcile.{{service,timer}}.d
                printf '%s\n' '[Service]' 'StandardError=journal' 'StandardOutput=append:/run/reports' >/run/systemd/system/infra-reconcile.service.d/test.conf
                printf '%s\n' '[Timer]' 'OnBootSec=' 'OnActiveSec=1s' 'OnUnitInactiveSec=8s' >/run/systemd/system/infra-reconcile.timer.d/test.conf
                ln -s {runner}/bin/infra-host /var/lib/infrastructure-lifecycle/controller
                systemctl daemon-reload
                systemctl start infra-reconcile.timer
                for i in {{1..35}}; do
                    systemctl is-failed --quiet infra-reconcile.service && break
                    sleep 1
                done
                systemctl is-failed --quiet infra-reconcile.service
                test ! -s /run/reports
                test ! -e /var/lib/infrastructure-lifecycle/demo/current.json
                mv unavailable fleet.bundle
                for i in {{1..150}}; do
                    test -s /run/reports && break
                    sleep 1
                done
                systemctl stop infra-reconcile.timer
                test -s /run/reports
                cat /run/reports
            """, timeout=200)
            interrupted=json.loads(reports)["guests"]["demo"]
            assert interrupted["outcome"]=="failed",interrupted
            pinned=json.loads(vm.guest("cat /var/lib/infrastructure-lifecycle/demo/current.json",read_only=True))
            assert pinned["phase"]=="PreBackup" and not pinned["pre"]
            resumed=json.loads(vm.guest(command+" --dry-run"))["guests"]["demo"]
            assert resumed["plan"]==dict(action="resume",binding=pinned["binding"]),resumed
            assert vm.guest(HASH,read_only=True)==hashes
            print("verified interrupted admission and pinned restart without guest mutation",flush=True)
            try:
                subprocess.run(capture, check=True, timeout=480)
            except subprocess.CalledProcessError:
                print(vm.guest("incus storage volume snapshot list local:fast demo-persist --project test --format json"),flush=True)
                print(vm.guest("incus list local: demo --project test -c ns --format csv"),flush=True)
                raise
            state=json.loads(vm.guest("cat /var/lib/infrastructure-lifecycle/demo/current.json",read_only=True))
            assert state["binding"]==pinned["binding"] and state["plan"]==pinned["plan"]
            assert state["phase"]=="Committed" and state["pre"]!=state["post"]
            assert not {"grant_revision","catalog_generation"}.intersection(state["plan"])
            assert state["plan"]["fleet_generation"]==2 and set(state["snapshots"])=={"data","persist"}
            assert state["plan"]["after"]["image"]==json.loads(Path(candidate).read_bytes())["incusFingerprint"]
            for field in ("pre","post"):
                point=state[field]
                assert point.startswith("backup-guests-") and point.replace("-","").isalnum()
                record=json.loads(vm.guest(f"cat /var/lib/incus-backup/journals/test-demo-{point}/state.json",read_only=True))
                assert record["phase"]=="cleaned" and record["transition"]==state["binding"]
            vm.wait(INSIDE+"systemctl is-active reference.service")
            assert vm.guest(INSIDE+"cat /etc/reference-generation",read_only=True)==b"candidate"
            assert vm.guest(INSIDE+"cat /persist/reference-token",read_only=True)==Path("credential").read_bytes()
            assert vm.guest(HASH,read_only=True)==hashes
            assert b"received from VM 0 0 " in run(*capture)
            reports=vm.guest(f"""
                host={runner}/bin/infra-host
                : >/run/reports
                systemctl start infra-reconcile.timer
                for i in {{1..45}}; do
                    test -s /run/reports && break
                    sleep 1
                done
                test -s /run/reports
                "$host" hold demo >/dev/null
                for i in {{1..45}}; do
                    test "$(wc -l < /run/reports)" -ge 2 && break
                    sleep 1
                done
                systemctl stop infra-reconcile.timer
                "$host" unhold demo >/dev/null
                test -s /run/reports
                cat /run/reports
            """,timeout=110)
            assert [json.loads(line)["guests"]["demo"]["plan"]["action"]
                    for line in reports.splitlines()][:2]==["current","held"],reports
            print("verified autonomous timer re-observation and hold",flush=True)
            print("verified signed rotation, pre/post backups, persistent data and no-op retry",flush=True)
            if host_patch:
                # The loopback forge lives on the machine about to reboot.
                # Exercise the independent offline boot gate on a signed snapshot.
                import runpy
                trial = runpy.run_path(ROOT/"tests/native-host.py")["trial"]
                after=json.loads(Path(host_patch).read_bytes())
                vm.tools(after["closure"])
                key=vm.guest("cat /var/lib/host-provision/keys/reader.pub",read_only=True)
                doc["catalog"]["incus"]["releases"].append(dict(version="1.0.1",revision=git("HEAD"),build=after))
                doc["hosts"]["vm"]["guests"]["demo"]["memoryMiB"]=768
                with contextlib.chdir("fleet"):
                    assert deliver_bundle(vm,publish,False)[0]=="3"
                old_stage=vm.guest("findmnt -n -o SOURCE /var/lib/incus-backup/staging",read_only=True).decode().strip()
                assert old_stage.startswith("system/host/staging-")
                vm.guest("systemctl stop lab-forge; mv /var/lib/host-provision/fleet/pull /run/forge-disabled; "
                         "mv /var/lib/infrastructure-lifecycle/controller /var/lib/infrastructure-lifecycle/disabled")
                report=json.loads(vm.guest(command))
                assert report["guests"]["demo"]["outcome"]=="resized",report
                assert vm.guest(check,read_only=True)==before
                assert vm.guest("incus config get local:demo limits.memory --project test").strip()==b"768MiB"
                assert vm.guest(HASH,read_only=True)==hashes
                subprocess.run(capture,check=True,timeout=300)
                print("verified Git-only resource growth and refreshed recovery point",flush=True)
                trial(vm,runner+"/bin/infra-host host-stage",json.loads(Path(host).read_bytes())["closure"],after["closure"],key,True)
                vm.wait(INSIDE+"systemctl is-active reference.service")
                assert vm.guest(HASH,read_only=True)==hashes
                assert vm.guest(INSIDE+"cat /persist/reference-token",read_only=True)==Path("credential").read_bytes()
                vm.guest("cd /var/lib/infrastructure-lifecycle; mv disabled controller")
                vm.outer("restart",vm.vm,"--timeout","120")
                vm.wait("systemctl is-active infra-reconcile.timer && journalctl -b -u infra-reconcile.service -o cat | grep -q unchanged")
                vm.guest("systemctl stop infra-reconcile.timer")
                report=json.loads(vm.guest(runner+"/bin/infra-host reconcile"))
                assert report["guests"]["demo"]["outcome"]=="unchanged",report
                # The old encrypted spool must be inaccessible after reboot.
                vm.guest(f"test $(zfs get -Hp -o value keystatus {old_stage}) = unavailable; "
                         "test ! -e /run/staging-key; "
                         "cd /var/lib/incus-backup/journals; mv demo.window demo.window.before-host")
                capture_guest(vm,runner,wrapper,controller=True)
                vm.guest("test -s /var/lib/incus-backup/journals/demo.window")
                print("verified occupied host drain, recovery pair, autonomous guest restart and reconciliation",flush=True)
            return
    run("admin","revoke-writer","provider","signer","demo")
    if candidate:
        denied = subprocess.run(["incus", "exec", vm.vm, *TEST, "--", runner+"/bin/lifecycle",
                                 "reconcile"], capture_output=True, timeout=45)
        assert denied.returncode and json.loads(denied.stdout)["guests"]["demo"]["plan"]["action"]=="blocked"
        print("revoked enrollment blocked selection", flush=True)
    assert vm.guest(HASH,read_only=True) == hashes


if __name__ == "__main__":
    if not __debug__ or os.getuid() == 0:
        raise ValueError("unprivileged fixture with assertions required")
    os.umask(0o077)
    scenario, inventory, host, *tools = sys.argv[1:]
    plan = json.loads(Path(inventory).read_bytes())["vm"]
    assert plan["install"]["project"] == "test" and plan["install"]["id"] == "vm"
    iso, = (Path(json.loads(Path(host).read_bytes())["artifact"])/"iso").glob("*.iso")
    with tempfile.TemporaryDirectory() as scratch, contextlib.chdir(scratch):
        import mock_vault
        mock_vault.install()
        Path("ack").touch()
        if scenario=="cross-host":
            import runpy
            runpy.run_path(ROOT/"tests/native-cross.py")["qualify"](iso,inventory,host,*tools)
        elif scenario in ("canary","recovery","multi-recovery"):
            recovery(iso,plan,inventory,host,*tools)
        else:
            with VM().create(iso) as vm:
                vm.install(plan["install"])
                if scenario=="multi":
                    import runpy
                    runpy.run_path(ROOT/"tests/native-multi.py")["qualify_multi"](vm,plan,inventory,host,*tools)
                elif scenario=="selection":
                    qualify(vm,plan,inventory,host,*tools[:-1],bootstrap=tools[-1])
                elif scenario != "install":
                    qualify(vm, plan, inventory, host, *tools, rotation=scenario in ("rotation","occupied"))
