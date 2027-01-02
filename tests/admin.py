"""Exercise the administrative contract with local Borg and a synthetic op CLI."""
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from writers import exercise
from recovery import exercise_recovery

def run(*args, data="", fail=False):
    p = subprocess.run(args, text=True, input=data, capture_output=True)
    if (p.returncode != 0) != fail:
        raise AssertionError((args[0], args[1], p.returncode, p.stderr[:120]))
    return p.stdout.strip()

@contextlib.contextmanager
def agent():
    with tempfile.TemporaryDirectory() as folder:
        socket = Path(folder).absolute() / "agent"
        proc = subprocess.Popen(["ssh-agent", "-D", "-a", socket], stdout=subprocess.DEVNULL)
        old = os.environ.get("SSH_AUTH_SOCK")
        try:
            os.environ["SSH_AUTH_SOCK"] = str(socket)
            for _ in range(100):
                if socket.exists():
                    break
                time.sleep(.02)
            assert socket.exists()
            yield
        finally:
            proc.terminate()
            proc.wait(timeout=10)
            if old is None:
                os.environ.pop("SSH_AUTH_SOCK", None)
            else:
                os.environ["SSH_AUTH_SOCK"] = old

def approval():
    return json.loads(json.loads(host.read_text())["body"])

def pair(name, identity, fail=False):
    run("admin", "pair", root, "plans", name, run("age-keygen", "-y", identity),
        "signer", fail=fail)

def provision(*ids, **opts):
    return run("admin", "provision", root, "plans", "signer", *ids, **opts)

def grant(name, key):
    return json.loads(run("age", "-d", "-i", key, data=approval()["records"][name]))["grant"]

plans = json.loads(Path(sys.argv[1]).read_text())
with tempfile.TemporaryDirectory() as tmp:
    os.chdir(tmp)
    Path("instances").write_text("[]")
    for plan in plans.values():
        runtime = plan["runtime"]
        Path("runtime").write_text(json.dumps(runtime))
        observed = json.loads(run("provision", "inspect", "runtime", "instances"))
        assert observed == {name: "missing" for name in runtime["guests"]}
    Path("plans").write_text(json.dumps(plans))
    for identity in ("recovery", "vm", "physical", "exit"):
        run("age-keygen", "-o", identity)
    for key in ("signer", "publisher"):
        run("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", key)
    root = Path("state")
    run("admin", "init", root, "recovery", "signer")
    host = root / "hosts/vm.json"
    provision("archive", fail=True)
    pair("vm", "recovery", fail=True)
    pair("vm", "vm")
    pair("exit", "vm", fail=True)
    pair("exit", "exit")
    pair("physical", "physical")
    assert approval()["records"] == {"events": None, "archive": None}
    provision(data="archive\n")
    archive = root / "deployments/archive"
    escrow = archive / "recovery.age"
    repo = archive / "repository"
    assert not (archive / "writer.age").exists()
    original = host.read_bytes()
    record = json.loads(run("age", "-d", "-i", "recovery", escrow))
    g = grant("archive", "vm")
    assert g["repository"] == "test-" + record["repository"]
    assert record["passphrase"] in g["writer"] and record["passphrase"].encode() not in original
    assert "PRIVATE KEY" not in str(record) and "BORG_KEY" not in str(g)
    run("age", "-d", "-i", "vm", escrow, fail=True)
    run("age", "-d", "-i", "physical", data=approval()["records"]["archive"], fail=True)
    provision("archive")
    assert host.read_bytes() == original
    (archive / "receipt").unlink()
    provision("archive")
    assert host.read_bytes() == original
    assert approval()["runtime"] == plans["vm"]["runtime"]
    previous = approval()["records"]["archive"]
    plans["vm"]["provisioning"]["guests"]["extra"] = plans["vm"]["provisioning"]["guests"]["archive"]
    Path("plans").write_text(json.dumps(plans))
    run("admin", "extend", root, "plans", "vm", "2", "signer", fail=True)
    run("admin", "provision", root, "plans", "signer", "events", fail=True)
    guests = plans["vm"]["runtime"]["guests"]
    guests["extra"] = dict(guests["archive"],name="docs-extra",memoryMiB=2048)
    Path("plans").write_text(json.dumps(plans))
    provision("events")
    assert approval()["records"]["extra"] is None
    assert approval()["records"]["archive"] == previous
    assert approval()["revision"] == 3
    run("provision", "renew", host, "signer.pub", "1", "publisher")
    prior = approval()
    guests["events"]["rootMiB"] += 512
    Path("plans").write_text(json.dumps(plans))
    run("admin","extend",root,"plans","vm","3","signer",fail=True)
    run("admin","update-runtime",root,"plans","vm","3","publisher",fail=True)
    run("admin","update-runtime",root,"plans","vm","3","signer")
    assert approval() == dict(prior,revision=4,runtime=plans["vm"]["runtime"])
    run("admin","update-runtime",root,"plans","vm","4","signer",fail=True)
    prior = approval()
    run("admin", "extend", root, "plans", "vm", "4", "publisher", fail=True)
    run("admin", "extend", root, "plans", "vm", "4", "signer")
    extended = approval()
    assert extended == dict(prior, revision=5, until=extended["until"])
    assert 29*86400 < extended["until"] - time.time() <= 30*86400
    run("admin", "extend", root, "plans", "vm", "4", "signer", fail=True)
    run("provision", "renew", host, "signer.pub", "2", "publisher")
    retired_commands = exercise(root, {"archive": g, "events": grant("events", "vm")}, run)
    run("admin", "extend", root, "plans", "vm", "5", "signer", fail=True)
    assert approval() == extended
    # Host reinstallation must replace both writer keys, never silently
    # grant the withdrawn deployment or revive a previously retired recipient.
    run("age-keygen", "-o", "replacement")
    to = run("age-keygen", "-y", "replacement")
    old = run("age-keygen", "-y", "vm")
    args = ["admin", "replace-host", root, "plans", "vm", to, "signer"]
    ids = ["archive", "events"]
    run("admin", "revoke-writer", root, "signer", "events")
    run(*args, "archive", fail=True)
    run(*args, *ids, "extra", fail=True)
    run(*args[:-1], "publisher", *ids, fail=True)
    for identity in ("physical", "vm", "recovery"):
        run(*args[:-2], run("age-keygen", "-y", identity), "signer", *ids, fail=True)
    before = host.read_bytes()
    disabled = (root/"authorized_keys").read_bytes()
    escrow_before = escrow.read_bytes()
    # Interrupt the first atomic publication after the signed journal is durable.
    obstacle = root/("retired-"+hashlib.sha256(old.encode()).hexdigest())
    obstacle.mkdir()
    run(*args, *ids, fail=True)
    job = (root/"replacement").read_bytes()
    assert b"PRIVATE KEY" not in job and record["passphrase"].encode() not in job
    assert host.read_bytes() == before and disabled == (root/"authorized_keys").read_bytes()
    run(*args, "events", fail=True)
    provision("documents", fail=True)
    obstacle.rmdir()
    run(*args, *ids)
    assert not (root/"replacement").exists()
    assert host.read_text()==json.loads(json.loads(job)["body"])["next"]
    assert approval()["revision"] == 6 and approval()["records"]["extra"] is None
    assert len(retired_commands) == 2
    for command in retired_commands:
        result = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, timeout=15)
        assert result.returncode and b"writer key changed" in result.stderr, result.stderr
    assert escrow.read_bytes()==escrow_before
    for deployment in ids:
        run("age", "-d", "-i", "vm", data=approval()["records"][deployment], fail=True)
        assert grant(deployment,"replacement")["writer"].startswith("test-")
        provision(deployment)
    assert grant("archive","replacement")["repository"]==g["repository"]
    assert grant("archive","replacement")["writer"]!=g["writer"]
    # Simulate a crash after publication and an emergency revoke before replay.
    (root/"replacement").write_bytes(job)
    run("admin","revoke-writer",root,"signer","archive")
    revoked = (root/"authorized_keys").read_bytes()
    run(*args,*ids)
    assert (root/"authorized_keys").read_bytes()==revoked
    provision("archive",fail=True)
    run("admin","revoke-writer",root,"signer","events")
    run(*args[:-2],old,"signer",*ids,fail=True)
    provision("documents")
    host = root / "hosts/physical.json"
    assert grant("documents", "physical")["repository"] != g["repository"]
    run("admin", "recover", "recovery", escrow, root / "deployments/events/repository", fail=True)
    repo.rename("offline")
    escrow.rename("offline.age")
    root.rename("lost")
    run("admin", "recover", "recovery", "offline.age", "offline")
    exercise_recovery(run, record)

    # Simulate a lost response after a successful create, then bad readback.
    from mock_vault import install
    install()
    Path("ack").touch()
    qualify = ("infra", "qualify-escrow", "--create-test-item")
    assert run(*qualify) == "PASS: escrow, retry and independent Borg recovery"
    original = Path("vault.json").read_bytes()
    run(*qualify, fail=True)
    assert Path("vault.json").read_bytes() == original
    Path("vault.json").unlink()
    run("infra", "init", "import-state", "signer", "--test-vault", "v"*26)
    source = Path("legacy")
    source.mkdir()
    Path("offline").rename(source/"repository")
    Path("offline.age").rename(source/"recovery.age")
    migrate = ("infra", "import-escrow", "import-state", "recovery", source, "archive", record["repository"])
    run(*migrate[:-1], "0"*64, fail=True)
    run(*migrate[:-2], "events", record["repository"], fail=True)
    assert not Path("vault.json").exists()
    Path("ack").unlink()
    run(*migrate, fail=True)
    imported = Path("vault.json").read_text()
    assert "verified escrow for archive" in run(*migrate)
    assert run(*migrate).startswith("verified escrow")
    assert Path("vault.json").read_text() == imported
    assert record["writer_public"] not in imported
    assert run("infra","recover-json",source/"repository",data=imported) == "recovered probe for archive"
    # The existing signed archive, not a newly initialized repository,
    # authorizes the one destination chosen after external revocation.
    body = Path("recovered/recovery.json").read_text()
    restore = ["infra","recover-signed","import-state",source/"repository",json.loads(body)["recovery_point"],
               hashlib.sha256(body.encode()).hexdigest(),"restored"]
    with agent():
        run("ssh-add","signer")
        witnessed = run(*restore, data=imported)
    assert json.loads(witnessed)["body"] == body
    Path("old-point").write_text(witnessed)
    plan = dict(plans["vm"]["provisioning"], id="peer", hostname="peer",
                guests={"archive":record["assignment"]})
    Path("handoff-plans").write_text(json.dumps({"peer":{"provisioning":plan}}))
    old = hashlib.sha256(record["writer_public"].encode()).hexdigest()
    def destination(folder):
        Path(folder).mkdir(mode=0o700)
        pin = run("infra","direct-init",folder,"peer","archive","signer.pub")
        return ["infra","direct","import-state","handoff-plans","signer","peer","archive",
                folder,pin,"--replace-revoked",old,"--from-import","old-point",source/"repository"]
    handoff = destination("successor")
    run(*handoff[:10], "0"*64, *handoff[11:], fail=True)
    assert not Path("successor/archive/binding").exists()
    with agent():
        run("ssh-add","signer")
        result = run(*["@1password" if x=="signer" else x for x in handoff])
    assert result == run(*handoff)
    receipt = json.loads(result)
    assert receipt["repository"] == record["repository"] and receipt["writer"] != old
    assert receipt["provider_grant"] == "external"
    assert hashlib.sha256(receipt["public_key"].encode()).hexdigest() == receipt["writer"]
    Path("replacement.json").write_text(result)
    prefix = "lab-" + "d"*32
    policy = ["infra","writer-policy","import-state","replacement.json"]
    baseline = Path("signer.pub").read_text()
    Path("original").write_text(baseline)
    rendered = run(*policy, "grant", prefix, "original", "original") + "\n"
    assert rendered.startswith(baseline) and rendered.endswith(receipt["public_key"]+"\n")
    assert f"borg-1.4 serve --append-only --restrict-to-repository /home/{prefix}/deployments/archive/repository" in rendered
    Path("installed").write_text(rendered)
    assert run(*policy,"grant",prefix,"original","installed")+"\n" == rendered
    assert run(*policy,"revoke",prefix,"original","installed")+"\n" == baseline
    Path("drift").write_text(rendered+"# unexpected\n")
    run(*policy,"revoke",prefix,"original","drift",fail=True)
    run(*policy,"grant","../bad","original","original",fail=True)
    run(*policy,"grant",prefix,"installed","installed",fail=True)
    adopt = ["infra","authorize-adoption","import-state","replacement.json","old-point",
             "bac11111-aaaa-aaaa-aaaa-bbbbbbbbbbbb","18446744073709551614","b"*64]
    with agent():
        run("ssh-add","signer")
        signed = json.loads(run(*adopt))
        body = json.loads(signed["body"])
        assert body["installation"] == handoff[8]
        assert body["writer"] == receipt["writer"] and body["persist_guid"] == int(adopt[-2])
        assert body["manifest"] == hashlib.sha256(Path("recovered/recovery.json").read_bytes()).hexdigest()
        stream = ["infra","stream-recovery","import-state","replacement.json","old-point","recovered",adopt[-1]]
        raw = subprocess.check_output(stream)
        header, payload = raw.split(b"\n", 1)
        request = json.loads(header)["Restore"]
        assert request["proof"] == json.loads(witnessed)
        target = json.loads(request["grant"]["body"])
        assert target["installation"] == receipt["installation"] and target["writer"] == receipt["writer"]
        assert target["manifest"] == body["manifest"] and target["probe"] == adopt[-1]
        for part in ("image","image.root","persist.zfs"):
            data = (Path("recovered")/part).read_bytes()
            assert payload.startswith(len(data).to_bytes(8,"big")+data)
            payload = payload[8+len(data):]
        assert not payload and record["passphrase"].encode() not in raw
        run(*stream[:-1],"invalid",fail=True)
        run(*adopt[:-2],"0",adopt[-1],fail=True)
        Path("replacement.json").write_text(json.dumps(dict(receipt,host="changed")))
        run(*adopt,fail=True)
        run(*policy,"grant",prefix,"original","original",fail=True)
    assert record["passphrase"] not in result
    assert not Path("import-state/deployments/archive").exists()
    assert Path("vault.json").read_text() == imported
    other = destination("conflicting")
    run(*other, fail=True)
    assert not Path("conflicting/archive/binding").exists()
    # Reproduce the original imported handoff with no local delivery receipt.
    directory = Path("import-state/import-archive")
    active = directory/"handoff"
    original = json.loads(active.read_text())
    legacy = {k:original[k] for k in ("peer","manifest","retired")}
    active.write_text(json.dumps(legacy,separators=(",",":")))
    (directory/"acknowledged").unlink()
    def supersede(host, key):
        return ["--supersede-revoked",host,key]
    run(*other,*supersede("wrong",receipt["public_key"]),fail=True)
    run(*other,*supersede("peer",record["writer_public"]),fail=True)
    assert json.loads(active.read_text()) == legacy
    assert not Path("conflicting/archive/binding").exists()
    switch = other + supersede("peer",receipt["public_key"])
    with agent():
        run("ssh-add","signer")
        result2 = run(*["@1password" if x=="signer" else x for x in switch])
    assert result2 == run(*switch)
    second = json.loads(result2)
    assert second["repository"] == receipt["repository"] and second["item"] == receipt["item"]
    assert json.loads(active.read_text())["history"] == [dict(legacy,writer=receipt["writer"])]
    run(*handoff,*supersede("peer",second["public_key"]),fail=True)
    Path("replacement.json").write_text(result)
    run(*policy,"grant",prefix,"original","original",fail=True)
    Path("replacement.json").write_text(result2)
    run(*policy,"grant",prefix,"original","original")
    with agent():
        run("ssh-add","signer")
        run(*adopt)
    third = destination("third")
    run(*third,*supersede("peer",receipt["public_key"]),fail=True)
    current_receipt = run(*third,*supersede("peer",second["public_key"]))
    assert len(json.loads(active.read_text())["history"]) == 2
    run(*switch,fail=True)
    run(*policy,"grant",prefix,"original","original",fail=True)
    assert Path("vault.json").read_text() == imported
    print("legacy reservation, repeated handoff, retired writer and stale receipt rejection passed")
    # Lose the original admin directory after three consecutive reservations.
    # Only the signed checkpoint, independently recorded pin, signed point,
    # encrypted repository and existing vault travel to the replacement client.
    Path("replacement.json").write_text(current_receipt)
    checkpoint = Path("handoff.checkpoint")
    with agent():
        run("ssh-add","signer")
        export = ["infra","export-handoff","import-state","replacement.json",checkpoint]
        latest = run(*export)
        assert latest == hashlib.sha256(checkpoint.read_bytes()).hexdigest()
        assert record["passphrase"] not in checkpoint.read_text()
        assert record["probe"] not in checkpoint.read_text()
        run(*export,fail=True)
        Path("import-state").rename("out-of-service")
        fresh = "fresh-admin"
        existing = ["infra","init",fresh,"@1password","--existing-test-vault","v"*26]
        run(*existing,fail=True)
        assert Path("vault.json").read_text() == imported and not Path(fresh).exists()
        # The single-item mock can expose either signer or Borg item at a time.
        Path("vault.json").write_text(json.dumps({"id":"s"*26, "vault":{"id":"v"*26},
            "title":"infrastructure-admin-signer-v1","public key":Path("signer.pub").read_text()}))
        assert run(*existing) == " ".join(Path("signer.pub").read_text().split()[:2])
        Path("vault.json").write_text(imported)
        restore = ["infra","recover-handoff",fresh,checkpoint,latest,
                   "old-point",source/"repository","fresh-payload"]
        run(*restore[:4],"0"*64,*restore[5:],fail=True)
        edited=json.loads(checkpoint.read_bytes())
        edited["body"] += " "
        Path("tampered").write_text(json.dumps(edited))
        run(*restore[:3],"tampered",hashlib.sha256(Path("tampered").read_bytes()).hexdigest(),
            *restore[5:],fail=True)
        run(*restore[:5],checkpoint,*restore[6:],fail=True)
        run(*restore[:6],"missing-repository",restore[7],fail=True)
        Path("duplicate").touch()
        run(*restore,fail=True)
        Path("duplicate").unlink()
        assert not (Path(fresh)/"import-archive").exists()
        assert not Path("fresh-payload").exists()
        restored=json.loads(run(*restore))
        assert restored["previous_public_key"] == json.loads(current_receipt)["public_key"]
        assert restored["capture_writer"] == old
        assert Path("fresh-payload/recovery.json").read_text() == json.loads(witnessed)["body"]
        run(*restore[:-1],"retry-dest",fail=True)
        run("infra","writer-policy",fresh,"replacement.json","grant",prefix,"original","original",fail=True)
        def rebind(cmd):
            return [*cmd[:2],fresh,cmd[3],"@1password",*cmd[5:]]
        retire = supersede("peer",restored["previous_public_key"])
        run(*rebind(third),fail=True)
        run(*rebind(handoff),*retire,fail=True)
        fourth = rebind(destination("after-loss"))
        run(*fourth,fail=True)
        fourth_result=run(*fourth,*retire)
        assert run(*fourth,*retire) == fourth_result
        assert json.loads(fourth_result)["repository"] == record["repository"]
        assert len(json.loads((Path(fresh)/"import-archive/handoff").read_bytes())["history"]) == 3
        assert Path("vault.json").read_text() == imported
        Path("out-of-service").rename("import-state")
    print("verified fresh client restore, no old grant, preserved retirements and explicit replacement")
    Path("vault.json").unlink()
    run(*migrate, fail=True)
    assert not Path("vault.json").exists()
    Path("ack").touch()
    (source/"repository").rename("offline")
    (source/"recovery.age").rename("offline.age")
    run("admin", "init", root, "recovery", "signer", "--test-vault", "v"*26)
    with agent():
        init = ("infra", "init", "agent-state", "@1password", "--test-vault", "v"*26)
        run(*init, fail=True)
        saved_signer = Path("vault.json").read_bytes()
        assert not Path("agent-state").exists()
        run("ssh-add", "signer")
        expected = " ".join(Path("signer.pub").read_text().split()[:2])
        assert run(*init) == expected
        assert Path("vault.json").read_bytes() == saved_signer
        Path("vault.json").unlink()
    storage = ("infra", "storage-access", root)
    os.environ["SSH_AUTH_SOCK"] = "/mock/agent"
    run("ssh-keygen", "-qt", "ed25519", "-N", "", "-f", "storage")
    Path("storage").unlink()
    first = subprocess.run(storage, input="\n", text=True, capture_output=True)
    pk=" ".join(Path("storage.pub").read_text().split()[:2])
    assert first.returncode and first.stderr.index(pk) < first.stderr.index("Assigned hostname")
    pending = Path("vault.json").read_bytes()
    assert json.loads(pending)["hostname"]=="pending"
    for value in ("invalid", "u123455.your-storagebox.de"):
        run(*storage, data=value+"\n", fail=True)
        assert Path("vault.json").read_bytes()==pending
    # The Mac app saves the two fields while the client waits for confirmation.
    hostname = "u123456.your-storagebox.de"
    run(*storage, data=hostname+"\n\n", fail=True)
    assert Path("vault.json").read_bytes()==pending
    def complete(**changes):
        Path("vault.json").write_bytes(pending)
        with subprocess.Popen(storage, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE, text=True) as client:
            client.stdin.write(hostname+"\n")
            client.stdin.flush()
            line = client.stderr.readline()
            while line and "SFTP verified" not in line:
                line = client.stderr.readline()
            assert line and "infrastructure-storage-box-v1" in line
            fields = client.stderr.readline()
            assert hostname in fields and "username to u123456" in fields
            item = json.loads(pending)
            item.update(hostname=hostname, username="u123456")
            item.update(changes)
            Path("vault.json").write_text(json.dumps(item))
            out, _ = client.communicate("\n", timeout=10)
            if changes:
                assert client.returncode and not out
            else:
                assert client.returncode==0 and out.startswith("Verified test Storage Box")
    complete(id="z"*26)
    complete(**{"public key": Path("publisher.pub").read_text()})
    complete(hostname="u123455.your-storagebox.de", username="u123455")
    complete()
    assert not Path("unsupported-edit").exists()
    Path("replacement.json").write_text(result)
    Path("adoption").write_text(json.dumps(signed))
    with agent():
        run("ssh-add","signer")
        run("infra","backup-permit","import-state","replacement.json","adoption",prefix,fail=True)
        Path("replacement.json").write_text(current_receipt)
        run("infra","backup-permit","import-state","replacement.json","adoption",prefix,fail=True)
        Path("adoption").write_text(run(*adopt))
        permit = json.loads(run("infra","backup-permit","import-state","replacement.json","adoption",prefix))
        assert json.loads(permit["body"])["account"] == "u123456"
    remote=Path("fixture-authorized").absolute()
    os.environ["SSH_AUTH_SOCK"]=str(remote)
    original=Path("storage.pub").read_bytes()
    remote.write_bytes(original)
    access = ["infra","writer-access","import-state","replacement.json"]
    options = [prefix,"storage.pub",hostname,"--apply"]
    run(*access,"grant",*options[:-2],"u123455.your-storagebox.de","--apply",fail=True)
    assert remote.read_bytes()==original
    run(*access,"grant",*options)
    installed=remote.read_bytes()
    assert installed.startswith(original) and json.loads(current_receipt)["public_key"].encode() in installed
    run(*access,"grant",*options)
    assert remote.read_bytes()==installed
    remote.write_bytes(installed+b"# drift\n")
    run(*access,"revoke",*options,fail=True)
    assert remote.read_bytes()==installed+b"# drift\n"
    remote.write_bytes(installed)
    run(*access,"revoke",*options)
    assert remote.read_bytes()==original
    os.environ["SSH_AUTH_SOCK"]="/mock/agent"
    saved = Path("vault.json").read_bytes()
    assert json.loads(saved)["public key"] == Path("storage.pub").read_text()
    assert json.loads(saved)["id"] == json.loads(pending)["id"]
    assert run(*storage).startswith("Verified test Storage Box")
    assert Path("vault.json").read_bytes() == saved
    for marker in ("duplicate", "bad"):
        Path(marker).touch()
        run(*storage, fail=True)
        Path(marker).unlink()
        assert Path("vault.json").read_bytes() == saved
    denied = saved.replace(b"u123456", b"u123455")
    Path("vault.json").write_bytes(denied)
    run(*storage, data="\n", fail=True)
    assert Path("vault.json").read_bytes() == denied
    del os.environ["SSH_AUTH_SOCK"]
    Path("vault.json").unlink()
    Path("ack").unlink()
    pair("vm", "vm")
    host = root / "hosts/vm.json"
    before = host.read_bytes()
    policy_before = (root / "authorized_keys").read_bytes()
    provision("archive", fail=True)
    assert Path("vault.json").exists()
    Path("bad").touch()
    provision("archive", fail=True)
    provision("events", fail=True)
    assert before == host.read_bytes()
    assert (root / "authorized_keys").read_bytes() == policy_before
    Path("bad").unlink()
    provision("archive")
    assert grant("archive", "vm")["escrow"] == "test-" + "a"*26
    item = json.loads(Path("vault.json").read_text())
    assert item["fields"][0]["type"] == "CONCEALED"
    run("admin", "recover-json", repo, data=item["fields"][0]["value"])
    item["id"] = "b"*26
    Path("vault.json").write_text(json.dumps(item))
    provision("archive", fail=True)
    Path("vault.json").rename("previous.json")
    Path("ack").touch()
    Path("duplicate").touch()
    before = host.read_bytes()
    policy_before = (root / "authorized_keys").read_bytes()
    provision("events", fail=True)
    assert before == host.read_bytes() and Path("vault.json").exists()
    assert (root / "authorized_keys").read_bytes() == policy_before
    Path("duplicate").unlink()
    provision("events")
    assert approval()["revision"] == 3
    # A separate provider and private host. Only the host generates the writer.
    Path("vault.json").unlink()
    Path("ack").unlink()
    Path("direct-host").mkdir(mode=0o700)
    pin=run("admin","direct-init","direct-host","vm","archive","signer.pub")
    assert pin==run("admin","direct-init","direct-host","vm","archive","signer.pub")
    run("admin","init","direct-provider","signer","--test-vault","v"*26)
    args=["admin","direct","direct-provider","plans","signer","vm","archive","direct-host"]
    policy=Path("direct-provider/authorized_keys")
    def writer_status():
        rows=json.loads(run("admin","provider-status","direct-provider","plans"))
        return next(row["writer"] for row in rows if row["deployment"]=="archive")
    assert writer_status()=="unprovisioned"
    original=policy.read_bytes()
    peer=Path("direct-host/archive")
    provider=Path("direct-provider/deployments/archive")
    run(*args,"0"*64,fail=True)
    assert not provider.exists()
    run(*args,pin,fail=True)
    assert Path("vault.json").exists() and not (peer/"binding").exists()
    assert writer_status()=="incomplete"
    Path("bad").touch()
    run(*args,pin,fail=True)
    assert policy.read_bytes()==original and not (peer/"binding").exists()
    Path("bad").unlink()
    receipt=run(*args,pin)
    assert receipt==run(*args,pin)
    with agent():
        via_agent = ["@1password" if word == "signer" else word for word in args]
        run("ssh-add", "publisher")
        run(*via_agent, pin, fail=True)
        run("ssh-add", "signer")
        assert receipt == run(*via_agent, pin)
    assert not (provider/"writer.age").exists() and policy.read_bytes()!=original
    binding=json.loads((peer/"binding").read_bytes())
    original_item=Path("vault.json").read_bytes()
    item=json.loads(original_item)
    assert item["title"]=="infrastructure-borg-archive-v1"
    record={f["label"]:f["value"] for f in item["fields"]}
    assert not (provider/"recovery.age").exists()
    assert not ({"host","writer_public","recovery"} & record.keys())
    assert {f["label"] for f in item["fields"] if f["type"]=="CONCEALED"}=={"probe","key_export","passphrase"}
    duplicate=json.loads(original_item)
    duplicate["fields"].append(duplicate["fields"][0])
    run("admin","recover-json",provider/"repository",data=json.dumps(duplicate),fail=True)
    wrong=json.loads(original_item)
    next(f for f in wrong["fields"] if f["label"]=="passphrase")["type"]="STRING"
    run("admin","recover-json",provider/"repository",data=json.dumps(wrong),fail=True)
    assert record["repository"]==binding["repository"]==json.loads(receipt)["repository"]
    assert record["passphrase"]==binding["passphrase"] and record["passphrase"] not in receipt
    assert "PRIVATE KEY" not in json.dumps(record)
    run("admin","recover-json",provider/"repository",data=original_item.decode())
    run("admin","revoke-writer","direct-provider","signer","archive")
    run(*args,pin,fail=True)
    old=json.loads(receipt)["writer"]
    Path("new-host").mkdir(mode=0o700)
    moved=dict(plans["vm"]["provisioning"],id="peer",hostname="peer")
    Path("plans").write_text(json.dumps({"peer":{"provisioning":moved}}))
    fresh=run("admin","direct-init","new-host","peer","archive","signer.pub")
    replace=["admin","direct-session","direct-provider","plans","signer","peer","archive",
             "new-host",fresh,"--replace-revoked",old]
    disabled=policy.read_bytes()
    fd=os.open(provider,os.O_RDONLY)
    try:
        fcntl.flock(fd,fcntl.LOCK_SH)
        assert not run(*replace,fail=True)
    finally:
        os.close(fd)
    assert not run(*replace[:-1],"0"*64,fail=True)
    assert policy.read_bytes()==disabled
    def exchange(lost=False):
        with subprocess.Popen(replace,stdin=subprocess.PIPE,stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL,text=True) as sender:
            message=sender.stdout.readline()
            assert message
            ack=run("admin","direct-accept","new-host/archive",data=message)
            output,_=sender.communicate("" if lost else ack,timeout=45)
            if lost:
                assert sender.returncode and not output
                return
            assert sender.returncode==0
            return json.loads(output)
    exchange(lost=True)
    assert policy.read_bytes()==disabled
    replacement=exchange()
    assert replacement==exchange() and replacement["writer"]!=old
    assert writer_status()=="authorized"
    assert replacement["repository"]==record["repository"] and replacement["host"]=="peer"
    assert original_item==Path("vault.json").read_bytes()
    assert run("admin","direct","direct-provider","plans","signer","peer","archive","new-host",fresh)==json.dumps(replacement,separators=(",",":"))
    assert original_item==Path("vault.json").read_bytes()
    assert policy.read_bytes()!=disabled
    run("admin","revoke-writer","direct-provider","signer","archive")
    assert writer_status()=="revoked"
    assert not run(*replace,fail=True)
    assert not run(*replace[:7],"direct-host",pin,"--replace-revoked",replacement["writer"],fail=True)
    print("direct escrow, draining, lost receipts, replacement and retired writer rejection passed")
    plans["vm"]["provisioning"]["project"] = "prod"
    Path("plans").write_text(json.dumps(plans))
    run("admin", "list", root, "plans", fail=True)
