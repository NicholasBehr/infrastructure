"""One disposable remote shared by the contract and native publication tests."""
from concurrent.futures import ThreadPoolExecutor
import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def call(*args, data=None, reject=False):
    proc = subprocess.run(args, input=data, capture_output=True, timeout=45)
    if (proc.returncode != 0) != reject:
        raise AssertionError((args[:3], proc.returncode, proc.stderr[-400:]))
    return proc.stderr if reject else proc.stdout.strip()


def write(path, obj):
    Path(path).write_text(json.dumps(obj))


def bundle(destination):
    # The same immutable bundle is consumed by the CI verifier and native hosts.
    call("git","--git-dir=remote","bundle","create",str(Path(destination).absolute()),
         "refs/heads/main","--glob=refs/tags/state/*")
    assert Path(destination).stat().st_size <= 65536


def setup(admin, inventory, host, base, candidate, revision, next_revision, repo, writer, installation="a"*64, owner="vm"):
    for key in ("admin", "publisher", "other"):
        call("ssh-keygen", "-qt", "ed25519", "-N", "", "-f", key)
    call("git", "init", "--bare", "--object-format="+("sha256" if len(revision)==64 else "sha1"), "--initial-branch=main", "remote")
    Path("remote/infrastructure-test-remote").touch()
    def git(*args, **kw):
        return call("git", "--git-dir=remote", *args, **kw)
    tree = git("mktree", data=b"")
    tip = git("-c", "user.name=test", "-c", "user.email=test@example.org",
              "commit-tree", tree, "-m", "test")
    git("update-ref", "refs/heads/main", tip)
    runtime = json.loads(Path(inventory).read_bytes())[owner]["runtime"]
    write("runtime", runtime)
    def enroll(subject, gen="1", state="active", signer="admin", writer_id=writer, installation_id=installation, repo_id=repo):
        extra = [] if subject == owner else [repo_id, writer_id]
        return json.loads(call(admin, "fleet", "enroll", "runtime", subject,
                               installation_id, gen, state, signer, *extra))
    def release(path, version, rev):
        return dict(version=version, revision=rev, build=json.loads(Path(path).read_bytes()))
    role = runtime["system"]
    catalog = {role:dict(releases=[release(host,"1.0.0",revision)],withdrawn=[])}
    subjects = [owner]
    if base is not None:
        subjects.append("demo")
        service=runtime["guests"]["demo"]["service"]
        catalog[service]=dict(releases=[release(base,"1.0.0",revision)],withdrawn=[])
    contents = dict(hosts={owner:runtime}, enrollments={i:enroll(i) for i in subjects}, catalog=catalog)
    if candidate is not None:
        catalog[service if base else role]["releases"].append(release(candidate,"1.0.1",next_revision))
    merged={}
    def merge(records, reservation=None):
        changes={k:v for k,v in records.items() if merged.get(k)!=v}
        if not changes:
            return
        if reservation is None:
            reservation=call(admin,"fleet","reserve","remote","admin",*changes)
        write("batch",changes)
        stage=[admin,"fleet","stage","remote","admin.pub",reservation,"batch"]
        call(admin,"fleet","stage","remote","admin.pub","0"*64,"batch",reject=True)
        submitted=call(*stage)
        call(*stage,reject=True)
        # Only the synthetic forge performs the squash, with an expected base.
        parent=git("rev-parse","main")
        tree=git("rev-parse","provisioning^{tree}")
        assert git("diff","--name-only","main","provisioning")==b"enrollments/test.json"
        write("contents",contents)
        call(admin,"fleet","publish","remote","contents","publisher","admin.pub","publisher.pub",reject=True)
        commit=git("-c","user.name=test","-c","user.email=test@example.org","commit-tree",
                   tree,"-p",parent,"-m","validated synthetic merge")
        git("update-ref","refs/heads/main",commit,parent)
        git("update-ref","-d","refs/heads/provisioning",submitted)
        merged.update(copy.deepcopy(changes))
    def publish(doc=contents, reservation=None, **kw):
        if not kw.get("reject"):
            merge(doc["enrollments"],reservation)

        write("contents", doc)
        return call(admin,"fleet","publish","remote","contents","publisher","admin.pub","publisher.pub",**kw)
    return git, contents, enroll, publish


def cross_host(cli,inventory,host,receipt,revision,repos,writers,keys):
    plans=json.loads(Path(inventory).read_bytes())
    _,doc,_,publish=setup(cli,inventory,host,receipt,None,revision,None,
        repos["vm"],writers["vm"],keys["vm"])
    doc["hosts"]["peer"]=plans["peer"]["runtime"]
    write("peer-runtime",doc["hosts"]["peer"])
    for subject,extra in (("peer",[]),("second",[repos["peer"],writers["peer"]])):
        doc["enrollments"][subject]=json.loads(call(cli,"fleet","enroll",
            "peer-runtime",subject,keys["peer"],"1","active","admin",*extra))
    generation=publish()
    for field in ("backupConnections","providerConnections"):
        bad=copy.deepcopy(doc)
        bad["hosts"]["peer"][field]+=1
        assert b"capacity" in publish(bad,reject=True)
    return generation


def exercise(admin, runner, inventory, cross_inventory):
    def receipt(file, target, char):
        path = "/nix/store/" + char*32 + "-test"
        item = dict(schema=1, target=target, kind="host" if target=="incus" else "container",
                    system="x86_64-linux", closure=path, artifact=path)
        if target=="incus":
            item.update(isoSha256=char*64)
        else:
            item.update(metadataSha256=char*64,rootfsSha256=char*64,incusFingerprint=char*64)
        write(file,item)
    receipt("host","incus","1")
    receipt("base","reference","2")
    receipt("candidate","reference","3")
    git, doc, enroll, publish = setup(admin,inventory,"host","base","candidate",
                                        "4"*64,"5"*64,"6"*64,"7"*64)
    def race(_):
        return subprocess.run([admin,"fleet","reserve","remote","admin","vm","demo"],
                              capture_output=True,timeout=25).returncode
    with ThreadPoolExecutor(2) as pool:
        results = list(pool.map(race, range(2)))
    assert sorted(results)==[0,1],results
    pending = json.loads(call(admin,"fleet","pending","remote","admin.pub"))
    assert pending["subjects"]==["vm","demo"]
    call(admin,"fleet","pending","remote","other.pub",reject=True)
    print("exclusive batch reservation and signed resumption inspection passed",flush=True)
    first=publish(reservation=git("rev-parse","provisioning")).decode().split()
    assert first[0]=="1"
    Path("checkpoint").mkdir()
    os.environ["FIXTURE_ROOT"]=os.getcwd()
    write("rows",[])
    def pull(*args, reject=False):
        result=call(runner,"fleet","rows","remote","checkpoint",*args,reject=reject)
        if reject:
            return result
        return json.loads(result)["guests"]["demo"]["plan"]
    pair=["vm","a"*64,"admin.pub","publisher.pub",*first]
    pull(reject=True)
    pull(*pair[:-1],"0"*64,reject=True)
    pull(*pair[:3],"other.pub",*first,reject=True)
    pull(*pair[:2],"publisher.pub","publisher.pub",*first,reject=True)
    pull("vm","b"*64,*pair[2:],reject=True)
    assert not Path("checkpoint/fleet.json").exists()
    assert pull(*pair)["action"]=="prepare-install"
    pull(*pair,reject=True)
    # A legitimate publisher can sign a tag containing an unmerged, valid
    # administrative record. Consumers must check the commit independently.
    checkpoint=Path("checkpoint/fleet.json").read_bytes()
    main=git("rev-parse","main")
    tag="state/00000000000000000002"
    previous=git("cat-file","tag","state/00000000000000000001")
    state=json.loads(previous.split(b"\n\n",1)[1].rsplit(b"-----BEGIN SSH SIGNATURE-----",1)[0])
    state.update(generation=2,previous=first[1])
    state["contents"]["enrollments"]["demo"]=enroll("demo","2","revoked")
    identity=("-c","user.name=test","-c","user.email=test@example.org")
    git(*identity,"-c","gpg.format=ssh","tag","-u",str(Path("publisher").absolute()),
        "-F","-",tag,main,data=json.dumps(state).encode())
    assert b"tag enrollments differ" in pull(reject=True)
    git("update-ref","-d","refs/tags/"+tag)
    # A main commit with unchanged grants is safe. An unpublished change or
    # a history rewrite blocks observation without advancing the checkpoint.
    tree=git("rev-parse","main^{tree}")
    def advance(tree,*parent):
        tip=git(*identity,"commit-tree",tree,*parent,"-m","observation test")
        git("update-ref","refs/heads/main",tip)
    advance(tree,"-p",main)
    assert pull()["action"]=="prepare-install"
    advance(tree)
    pull(reject=True)
    advance(git("mktree",data=b""),"-p",main)
    assert b"unpublished enrollment change" in pull(reject=True)
    assert Path("checkpoint/fleet.json").read_bytes()==checkpoint
    git("update-ref","refs/heads/main",main)
    print("verified signed tag, merged enrollment and main ancestry gates",flush=True)
    config={"user.infrastructure.host":"vm","user.infrastructure.deployment":"demo",
            "user.infrastructure.service":"reference","limits.cpu":"1","limits.memory":"512MiB",
            "user.infrastructure.version":"1.0.0","user.service.revision":"4"*64,
            "volatile.base_image":"2"*64,"user.test.repository":"6"*64}
    devices=dict(root=dict(type="disk",path="/",pool="fast",size="4096MiB"))
    for name,pool in (("data","bulk"),("persist","fast")):
        devices[name]=dict(type="disk",path="/"+name,pool=pool,source="demo-"+name)
    row=dict(name="demo",type="container",project="test",status="Running",
             expanded_config=config,expanded_devices=devices)
    write("rows",[row])
    assert pull()["selected"]["image"]=="3"*64
    hold=Path("var/lib/infrastructure-lifecycle/demo/hold")
    hold.mkdir(parents=True)
    assert pull()["action"]=="held"
    hold.rmdir()
    config["user.test.repository"]="9"*64
    write("rows",[row])
    assert pull()["action"]=="review"
    config["user.test.repository"]="6"*64
    write("rows",[row])
    for field,value in (("backupConnections",2),("backupConnections",0),("providerConnections",0)):
        bad=copy.deepcopy(doc)
        bad["hosts"]["vm"][field]=value
        publish(bad,reject=True)
    for field,value in (("memoryMiB",9999),("upgrade","minor"),("host","other"),("secret","no")):
        bad=copy.deepcopy(doc)
        bad["hosts"]["vm"]["guests"]["demo"][field]=value
        publish(bad,reject=True)
    bad=copy.deepcopy(doc)
    bad["enrollments"]["demo"]=enroll("demo",signer="other")
    publish(bad,reject=True)
    bad=copy.deepcopy(doc)
    bad["catalog"]["reference"]["releases"].pop()
    publish(bad,reject=True)
    doc["hosts"]["vm"]["guests"]["demo"]["memoryMiB"]=768
    second=publish().decode().split()
    assert pull()["action"]=="review-resources"
    doc["hosts"]["vm"]["guests"]["demo"]["memoryMiB"]=512
    doc["catalog"]["reference"]["withdrawn"]=["3"*64]
    publish()
    assert pull()["action"]=="current"
    # Withdrawing the candidate must also flag machines already running it.
    running=copy.deepcopy(row)
    running["expanded_config"].update({"user.infrastructure.version":"1.0.1",
        "user.service.revision":"5"*64,"volatile.base_image":"3"*64})
    write("rows",[running])
    assert pull()["action"]=="review"
    write("rows",[row])
    doc["catalog"]["reference"]["withdrawn"]=[]
    publish(reject=True)
    doc["catalog"]["reference"]["withdrawn"]=["3"*64]
    doc["enrollments"]["demo"]=enroll("demo","2","revoked")
    last=publish().decode().split()
    assert pull()["action"]=="blocked"
    doc["enrollments"]["demo"]=enroll("demo")
    publish(reject=True)
    ref=f"refs/tags/state/{int(last[0]):020}"
    git("update-ref",ref,second[1])
    pull(reject=True)
    git("update-ref","-d",ref)
    pull(reject=True)
    git("update-ref",ref,last[1])
    assert pull()["action"]=="blocked"
    print("signed tags, replay, capacity, drift, hold, withdrawal and revocation passed",flush=True)

    # A revoked guest must not suppress its independently enrolled sibling.
    runtime=doc["hosts"]["vm"]
    runtime["budget"]["diskMiB"]["fast"]*=2
    runtime["guests"]["second"]=dict(runtime["guests"]["demo"],name="second")
    write("runtime",runtime)
    doc["enrollments"]["demo"]=enroll("demo","2","revoked")
    doc["enrollments"]["second"]=enroll("second",repo_id="8"*64,writer_id="9"*64)
    publish()
    Path("fleet").mkdir()
    Path("checkpoint/fleet.json").rename("fleet/fleet.json")
    Path("fleet/remote").symlink_to(Path("remote").resolve())
    write("fleet/rows",[row])
    result=subprocess.run([runner,"reconcile"],capture_output=True,timeout=30)
    assert result.returncode!=0
    guests=json.loads(result.stdout)["guests"]
    assert guests["demo"]["outcome"]=="blocked" and guests["second"]["outcome"]=="deferred",guests
    print("independent outcomes for two deployments sharing one provider slot",flush=True)
    Path("cross").mkdir()
    os.chdir("cross")
    cross_host(admin,cross_inventory,"../host","../base","4"*64,
               dict(vm="6"*64,peer="8"*64),dict(vm="7"*64,peer="9"*64),dict(vm="a"*64,peer="b"*64))
    print("two hosts sharing one signed provider budget passed",flush=True)


if __name__=="__main__":
    if not __debug__:
        raise RuntimeError("assertions required")
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as root:
        os.chdir(root)
        exercise(*sys.argv[1:])
