"""Disposable test fixture shared by all native scenarios. Requires infra-test."""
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
    repeatable=(kw.pop("read_only",False) or args[:3]==("incus","file","push") or args[:2] in (("incus","list"),("incus","project"),("incus","remote"))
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
            if attempt==2 or not (preflight_failed or (repeatable and b"Unable to connect to:" in error.stderr)):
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
        self.outer("storage", "volume", "import", "lab-test:fast", iso, self.iso, "--type=iso")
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
            preflight()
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
        Path("plan").write_text(json.dumps(plan))
        self.push("plan", "/run/plan")
        self.guest("host-install /run/plan; host-install /run/plan --apply vm >/tmp/install.log 2>&1")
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
        assert self.guest("cat /etc/infrastructure/identity").split()[:3] == [b"test", b"vm", plan["system"].encode()]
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
        for file in ["metadata.tar.xz", "rootfs.tar.xz"]:
            self.push(Path(image["artifact"])/file, "/run/"+file)
        self.guest("incus image import /run/metadata.tar.xz /run/rootfs.tar.xz local: --project test")
        def nested(*args):
            run("incus", "exec", self.vm, *TEST, "-T", "--", "/run/current-system/sw/bin/incus", *args, *TEST)
        nested("init", "local:"+image["incusFingerprint"], "local:demo", "--no-profiles", "-s", "fast",
               "-d", f"root,size={spec['rootMiB']}MiB", "-c", f"limits.cpu={spec['cpu']}",
               "-c", f"limits.memory={spec['memoryMiB']}MiB", "-c", "boot.autostart=false")
        for role in ("persist", "data"):
            disk = spec["volumes"][role]
            nested("storage", "volume", "create", "local:"+disk["pool"], "demo-"+role,
                   f"size={disk['sizeMiB']}MiB", "security.shifted=true")
            nested("config", "device", "add", "local:demo", role, "disk", "pool="+disk["pool"],
                   "source=demo-"+role, "path=/"+role)
        nested("start", "local:demo")
        self.wait(INSIDE+"systemctl is-active reference.service")
        token = secrets.token_hex(32).encode()
        Path("credential").write_bytes(token)
        self.guest(INSIDE+"reference-check enroll data", input=token)
        for role, size in (("persist", 2), ("data", 8)):
            self.guest(INSIDE+f"dd if=/dev/urandom of=/{role}/kept bs=1M count={size} status=none")
        return self.guest(HASH)


INSIDE = "incus exec local:demo --project test -T -- /run/current-system/sw/bin/"
HASH = INSIDE+"sha256sum /persist/kept /data/kept"


def canary(iso, plan, check, next_check):
    images = [json.loads(Path(path).read_bytes()) for path in (check, next_check)]
    parts = ["metadata.tar.xz", "rootfs.tar.xz"]
    for image in images:
        assert image["target"] == "prowlarr" and image["kind"] == "container"
        assert len(bytes.fromhex(image["incusFingerprint"])) == 32
    legacy, candidate = images
    assert legacy["incusFingerprint"] != candidate["incusFingerprint"]
    inside = "incus exec local:prowlarr --project test -T -- /run/current-system/sw/bin/"
    stop = "incus stop local:prowlarr --project test --timeout 90"

    def import_image(directory):
        for name in parts:
            vm.push(directory/name, "/run/"+name)
        vm.guest("incus image import /run/metadata.tar.xz /run/rootfs.tar.xz local: --project test")

    def install(directory, recovering=False):
        vm.install(plan)
        import_image(directory)
        vm.guest(f"""
            incus init local:{legacy['incusFingerprint']} local:prowlarr --project test --no-profiles -s fast \
              -d root,size=4096MiB -c limits.cpu=1 -c limits.memory=1024MiB -c boot.autostart=false
            incus storage volume create local:fast prowlarr-persist size=256MiB security.shifted=true --project test
        """)
        if recovering:
            # Keep the restored volume outside the application's mount point
            # until extraction completes. Startup must fail without /persist.
            vm.guest("""
                incus config device add local:prowlarr restored disk pool=fast source=prowlarr-persist path=/restore --project test
                incus start local:prowlarr --project test
            """)
            vm.wait(inside+"systemctl is-active multi-user.target")
            vm.guest("if "+inside+"systemctl is-active prowlarr; then exit 1; fi")
            vm.guest(inside+"mountpoint -q /restore")
            vm.guest(inside+"tar --numeric-owner -C /restore -xf -", input=restored)
            vm.guest(stop)
            vm.guest("incus config device remove local:prowlarr restored --project test")
        vm.guest("incus config device add local:prowlarr persist disk pool=fast source=prowlarr-persist path=/persist --project test")
        return check_state()

    def check_state():
        vm.guest("incus start local:prowlarr --project test")
        vm.wait(inside+"curl -fsS http://127.0.0.1:9696/ping")
        assert json.loads(vm.guest(inside+"curl -fsS http://127.0.0.1:9696/ping"))["status"] == "OK"
        vm.guest(inside+"mountpoint -q /persist")
        assert vm.guest(inside+"ls /sys/class/net").split() == [b"lo"]
        assert vm.guest(inside+"sqlite3 -readonly /persist/prowlarr/prowlarr.db 'PRAGMA quick_check;'").strip() == b"ok"
        return vm.guest(inside+"sha256sum /persist/prowlarr/config.xml"), vm.guest(
            f"zfs get -Hp -o value guid system/incus/fast/custom/test_prowlarr-persist")
    # Keep generated credentials inside the disposable guest.
    api = inside+"""bash -lc 'set -eu
        key=$(sed -n "s:.*<ApiKey>\\(.*\\)</ApiKey>.*:\\1:p" /persist/prowlarr/config.xml)
        test -n "$key"
        curl -fsS -H "X-Api-Key: $key" -H "Content-Type: application/json" http://127.0.0.1:9696/api/v1/tag """

    def tags():
        return json.loads(vm.guest(api+"'"))

    def upgrade(state):
        import_image(Path(candidate["artifact"]))
        vm.guest(stop)
        vm.guest(f"incus rebuild local:{candidate['incusFingerprint']} local:prowlarr --project test")
        assert check_state() == state
        assert vm.guest(inside+"cat /etc/service-release") == b"infrastructure/prowlarr/1.0.0"
        assert vm.guest(inside+"systemctl show prowlarr -p ProtectSystem --value").strip() == b"strict"
        assert tags() == populated

    machine = VM()
    with machine.create(iso) as vm:
        before = install(Path(legacy["artifact"]))
        for n in range(3):
            payload = json.dumps({"label": f"rehearsal-{n}"}).encode()
            result = json.loads(vm.guest(api+"--data-binary @-'", input=payload))
            assert result["label"] == f"rehearsal-{n}"
        populated = tags()
        assert len(populated) == 3
        vm.guest(inside+"systemctl stop prowlarr")
        archive = vm.guest(inside+"tar --numeric-owner -C /persist -cf - prowlarr")
        repo = str(Path("canary.borg").absolute())
        env = dict(os.environ, BORG_BASE_DIR=str(Path("borg-home").absolute()),
                   BORG_PASSPHRASE=secrets.token_hex(32))
        def borg(*args, **kw):
            return run("borg", *args, env=env, timeout=600, **kw)
        borg("init", "--encryption=repokey-blake2", repo)
        for name in parts:
            shutil.copyfile(Path(legacy["artifact"])/name, name)
        borg("create", "--compression=none", repo+"::image", *parts)
        borg("create", repo+"::persist", "-", input=archive)
        borg("check", "--verify-data", repo)
        Path("recovered").mkdir()
        borg("extract", repo+"::image", cwd="recovered")
        digest = hashlib.sha256()
        for name in parts:
            with (Path("recovered")/name).open("rb") as part:
                while chunk := part.read(1024*1024):
                    digest.update(chunk)
        assert digest.hexdigest() == legacy["incusFingerprint"]
        restored = borg("extract", "--stdout", repo+"::persist", "stdin")
        assert restored == archive
        upgrade(before)
        print("verified populated offline service migration with verified pre-upgrade pair", flush=True)

    with VM(machine).create(iso) as vm:
        recovered = install(Path("recovered"), recovering=True)
        assert machine.uuid != vm.uuid and recovered[0] == before[0] and recovered[1] != before[1]
        assert tags() == populated
        upgrade(recovered)
        print("verified archived root and data on new host and repeated application upgrade", flush=True)


def deliver_build(push, check, version, revision, tree):
    """One disposable builder signs both releases. Only its public evidence leaves."""
    receipt=json.loads(Path(check).read_bytes())
    assert receipt["target"]=="reference" and receipt["kind"]=="container"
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
             f" vm {installation} admin.pub publisher.pub {generation} {oid}")
    result=json.loads(vm.guest(cmd))
    assert result["generation"]==int(generation)
    return result["guests"]["demo"]["plan"]


def publish_source(vm,inventory,host,admin,runner,receipt,candidate,revision,next_revision):
    installation=hashlib.sha256(vm.guest("cat /var/lib/host-provision/keys/reader.pub",read_only=True)).hexdigest()
    repo=json.loads(Path("source.bindings").read_bytes())["deployments"][0]["repository_id"]
    writer=Path("source.fingerprint").read_text()
    Path("fleet").mkdir()
    with contextlib.chdir("fleet"):
        _,doc,enroll,publish=publication.setup(admin+"/bin/infra",inventory,host,receipt,
            candidate,revision,next_revision,repo,writer,installation)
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


def capture_guest(vm,runner,wrapper,controller=False,stage="staging"):
    vm.guest("umask 077; head -c 32 /dev/urandom >/run/staging-key; "
             "zfs create -o encryption=aes-256-gcm -o keyformat=raw -o keylocation=file:///run/staging-key "
             f"-o mountpoint=/var/lib/incus-backup/staging -o canmount=noauto -o quota=1G system/host/{stage}; "
             f"zfs mount system/host/{stage}; "
             "chmod 700 /var/lib/incus-backup/staging; mkdir -p /run/infrastructure-lifecycle/client")
    vm.push(ROOT/"tests/native-borg.py", "/run/native-borg.py")
    vm.push("credential", "/run/native-probe")
    capture = [sys.executable, ROOT/"tests/native-borg.py", vm.vm, sys.executable, runner+("/bin/infra-host" if controller else "/bin/backup-guests"), wrapper]
    subprocess.run(capture, check=True, timeout=300)
    return capture


def restore_guest(vm,admin,image):
    # Only the witnessed recovery pair enters this fresh installation.
    vm.push("witness.pub","/run/witness.pub")
    vm.guest("zfs create -o canmount=off -o mountpoint=none system/host/recovery; mkdir -m700 /run/recovery")
    with tarfile.open("pair.tar","w") as archive:
        archive.add("source-stage/good",arcname="good")
        archive.add("source-stage/proof",arcname="proof")
    vm.push("pair.tar","/run/pair.tar")
    vm.guest("cd /run/recovery; tar xf /run/pair.tar; "
             f"{admin}/bin/admin recovery /run/witness.pub proof reconstruct-reference good vm {image}",
             input=Path("source-stage/escrow").read_bytes())
    vm.guest("incus start local:demo --project test")
    vm.wait(INSIDE+"systemctl is-active reference.service")
    vm.guest(INSIDE+"reference-check verify data",input=Path("credential").read_bytes())
    vm.guest(INSIDE+"test ! -e /persist/after-capture")


def direct_contract(vm,revision,image,inventory,admin,*options):
    vm.tools(admin)
    def invoke(action,*extra):
        subprocess.run([sys.executable,"-B",ROOT/"tests/native-recovery.py",action,vm.stage,vm.vm,
                        revision,image["incusFingerprint"],"--admin",admin,
                        "--inventory",inventory,*options,*extra],check=True,timeout=240)
    return invoke


def vault_record():
    item=json.loads(run("op","item","get","c"*26,"--vault","v"*26,"--format=json"))
    return item["fields"][0]["value"].encode()


def recovery(iso,plan,inventory,host,admin,runner,receipt,wrapper):
    os.environ["PATH"]=f"{admin}/bin:"+os.environ["PATH"]
    image=json.loads(Path(receipt).read_bytes())
    revision=run("git","-C",ROOT,"rev-parse","HEAD").decode().strip()
    source=VM()
    for machine in (source,VM(source)):
        with machine.create(iso) as vm:
            vm.install(plan["install"])
            contract=direct_contract(vm,revision,image,inventory,admin,"--release-drill")
            vm.tools(runner)
            if vm is source:
                hashes=vm.demo(image,plan["runtime"]["guests"]["demo"])
            else:
                assert vm.uuid!=source.uuid
                # Re-stage after destruction from Borg with the independent vault record.
                folder=Path("source-stage")
                secret=vault_record()
                run("admin","recovery","witness.pub",folder/"proof","stage",
                    "provider/deployments/demo/repository",folder/"good",input=secret)
                (folder/"escrow").write_bytes(secret)
                restore_guest(vm,admin,image["incusFingerprint"])
                assert vm.guest(HASH,read_only=True)==hashes
                print("reconstructed the witnessed image and both volumes on a fresh host",flush=True)
            contract("bind")
            if vm is source:
                doc,enroll,publish,original=publish_source(vm,inventory,host,admin,runner,receipt,None,revision,None)
            else:
                installation=hashlib.sha256(vm.guest("cat /var/lib/host-provision/keys/reader.pub",read_only=True)).hexdigest()
                assert original!=installation
                writer=Path("target.fingerprint").read_text()
                with contextlib.chdir("fleet"):
                    for subject in ("vm","demo"):
                        doc["enrollments"][subject]=enroll(subject,"2",writer_id=writer,installation_id=installation)
                    deliver_fleet(vm,runner,publish,installation,pair=True)
            capture_guest(vm,runner,wrapper)
            contract("witness")
            if vm is source:
                vm.guest(INSIDE+"touch /persist/after-capture")
                # Prohibit the restore from reusing the pre-loss staged copy.
                import shutil
                shutil.rmtree("source-stage/good")
                Path("source-stage/escrow").unlink()
                loss=time.monotonic()
                continue
            vm.guest('systemctl stop tailscaled.service; test "$(ls /sys/class/net)" = lo; '
                     "incus network create local:br0 --project test ipv4.address=none ipv6.address=none")
            contract("approve-release","--runner",runner+"/bin/lifecycle")
            vm.wait(INSIDE+"systemctl is-active reference.service")
            assert vm.guest(HASH,read_only=True)==hashes
            assert vm.guest(INSIDE+"cat /persist/reference-token",read_only=True)==Path("credential").read_bytes()
            vm.guest(INSIDE+"test -e /sys/class/net/eth0")
            print("seconds from source teardown through release",round(time.monotonic()-loss,1),flush=True)
            print("verified replacement capture, writer rotation, fenced release and persistent identity",flush=True)


def qualify(vm, plan, inventory, host, admin, runner, receipt, wrapper, candidate=None, host_patch=None, rotation=False):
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
    vm.guest(INSIDE+"reference-check verify data", input=Path("credential").read_bytes())
    assert vm.guest(HASH,read_only=True) == hashes
    print("verified restart and persistent data", flush=True)
    if not rotation:
        publication_state=publish_source(vm,inventory,host,admin,runner,receipt,candidate,git("HEAD^"),git("HEAD"))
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
        vm.guest(INSIDE+"test -e /sys/class/net/eth0")
        vm.guest("test -e /var/lib/infrastructure-lifecycle/demo/placement/activated.json")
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
                cd /var/lib/lab-forge/{fingerprint}
                mv metadata.tar.xz saved
                echo incomplete >metadata.tar.xz
                if {runner}/bin/infra-host reconcile; then exit 1; fi
                test ! -e /var/lib/infrastructure-lifecycle/demo/current.json
                if incus image info local:{fingerprint} --project test; then exit 1; fi
                mv saved metadata.tar.xz
            """)
            # The test provider is absent until the relay starts. Only the signed
            # admission can complete. A fresh process must resume that same plan.
            command=f"{runner}/bin/infra-host reconcile"
            # Start with no valid publication. Restore the forge while the
            # same watcher is running, then interrupt it after admission.
            reports=vm.guest(f"""
                cd /var/lib/lab-forge
                mv fleet.bundle unavailable
                work=$(mktemp -d)
                {runner}/bin/infra-host watch >"$work/out" 2>"$work/log" &
                watcher=$!
                trap 'kill "$watcher" || true' EXIT
                for i in {{1..25}}; do
                    grep -q 'reconciliation:' "$work/log" && break
                    sleep 1
                done
                grep -q 'reconciliation:' "$work/log"
                test ! -s "$work/out"
                test ! -e /var/lib/infrastructure-lifecycle/demo/current.json
                mv unavailable fleet.bundle
                for i in {{1..150}}; do
                    test -s "$work/out" && break
                    sleep 1
                done
                cat "$work/log" >&2
                cat "$work/out"
            """, timeout=200)
            interrupted=json.loads(reports)["guests"]["demo"]
            assert interrupted["outcome"]=="failed",interrupted
            pinned=json.loads(vm.guest("cat /var/lib/infrastructure-lifecycle/demo/current.json"))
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
                record=json.loads(vm.guest(f"cat /var/lib/incus-backup/journals/test-demo-{point}/state.json"))
                assert record["phase"]=="cleaned" and record["transition"]==state["binding"]
            vm.wait(INSIDE+"systemctl is-active reference.service")
            assert vm.guest(INSIDE+"cat /etc/reference-generation")==b"candidate"
            assert vm.guest(INSIDE+"cat /persist/reference-token",read_only=True)==Path("credential").read_bytes()
            assert vm.guest(HASH,read_only=True)==hashes
            assert b"received from VM 0 0 " in run(*capture)
            # A single foreground controller must re-observe even at the same generation.
            reports=vm.guest(f"""
                host={runner}/bin/infra-host
                work=$(mktemp -d)
                "$host" watch >"$work/reports" &
                pid=$!
                trap 'kill "$pid" || true' EXIT
                for i in {{1..45}}; do
                    test -s "$work/reports" && break
                    sleep 1
                done
                test -s "$work/reports"
                if "$host" reconcile; then exit 1; fi
                "$host" hold demo >/dev/null
                for i in {{1..45}}; do
                    test "$(wc -l < "$work/reports")" -ge 2 && break
                    sleep 1
                done
                "$host" unhold demo >/dev/null
                cat "$work/reports"
            """,timeout=110)
            assert [json.loads(line)["guests"]["demo"]["plan"]["action"]
                    for line in reports.splitlines()][:2]==["current","held"],reports
            print("verified autonomous re-observation, singleton lock and hold",flush=True)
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
                with contextlib.chdir("fleet"):
                    assert deliver_bundle(vm,publish,False)[0]=="3"
                vm.guest("systemctl stop lab-forge; mv /var/lib/host-provision/fleet/pull /run/forge-disabled; "
                         "zfs unmount system/host/staging")
                trial(vm,runner+"/bin/infra-host host-stage",json.loads(Path(host).read_bytes())["closure"],after["closure"],key,True)
                vm.wait(INSIDE+"systemctl is-active reference.service")
                assert vm.guest(HASH,read_only=True)==hashes
                assert vm.guest(INSIDE+"cat /persist/reference-token",read_only=True)==Path("credential").read_bytes()
                report=json.loads(vm.guest(runner+"/bin/infra-host reconcile"))
                assert report["guests"]["demo"]["outcome"]=="unchanged",report
                # The old encrypted spool must be inaccessible after reboot.
                vm.guest("test $(zfs get -Hp -o value keystatus system/host/staging) = unavailable; "
                         "test ! -e /run/staging-key; "
                         "cd /var/lib/incus-backup/journals; mv demo.window demo.window.before-host")
                capture_guest(vm,runner,wrapper,controller=True,stage="after-boot")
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
        if scenario == "canary":
            canary(iso, plan["install"], *tools)
        elif scenario=="recovery":
            recovery(iso,plan,inventory,host,*tools)
        else:
            with VM().create(iso) as vm:
                vm.install(plan["install"])
                if scenario != "install":
                    qualify(vm, plan, inventory, host, *tools, rotation=scenario in ("rotation","occupied"))
