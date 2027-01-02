"""Ephemeral test publication. The protected job exports only the bare Git bundle."""
import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile
from publication import setup, call, write, bundle as export_bundle


def publish(out, admin, inventory, iso, image):
    git, _, _, emit = setup(admin, inventory, iso, image, None, sha, None, "6"*64, "7"*64)
    generation, oid = emit().decode().split()
    assert generation == "1" and git("rev-parse", tag).decode() == oid
    export_bundle(out)
    pins = dict(oid=oid, sha=sha, bundle=hashlib.sha256(out.read_bytes()).hexdigest())
    for role in ("admin", "publisher"):
        pins[role] = " ".join(Path(role+".pub").read_text().split()[:2])
    print(json.dumps(pins, separators=(",", ":")))


def verify(bundle, planner, inventory, contracts):
    pins = json.loads(os.environ["FLEET_PINS"])
    assert pins["sha"] == sha and pins["bundle"] == hashlib.sha256(bundle.read_bytes()).hexdigest()
    call("git", "init", "--bare", "--object-format="+("sha256" if len(sha)==64 else "sha1"), "mirror")
    def git(*args):
        return call("git", "--git-dir=mirror", *args)
    git("fetch", "--no-tags", str(bundle), "refs/heads/main:refs/heads/main", tag+":"+tag)
    assert git("rev-parse", tag).decode() == pins["oid"]
    assert git("rev-parse", tag+"^{}") == git("rev-parse", "main")
    Path("mirror/infrastructure-test-remote").touch()
    Path("checkpoint").mkdir()
    for role in ("admin", "publisher"):
        Path(role+".pub").write_text(pins[role]+"\n")
    os.environ["FIXTURE_ROOT"] = os.getcwd()
    write("rows", [])
    result = json.loads(call(planner, "fleet", "rows", str(bundle), "checkpoint", "vm", "a"*64,
                             "admin.pub", "publisher.pub", "1", pins["oid"]))
    assert result["guests"]["demo"]["plan"]["action"] == "prepare-install"
    body = git("cat-file", "tag", tag).split(b"\n\n",1)[1].rsplit(b"-----BEGIN SSH SIGNATURE-----",1)[0]
    contents = json.loads(body)["contents"]
    assert contents["hosts"] == {"vm":json.loads(Path(inventory).read_bytes())["vm"]["runtime"]}
    assert json.loads(git("show","main:enrollments/test.json")) == contents["enrollments"]
    assert set(contents["catalog"]) == {"reference","incus"}
    # Derive expected output paths from the verifier's clean checkout.
    # Publisher-supplied digests alone cannot identify the intended build.
    for target,medium in (("incus","iso"),("reference","image")):
        contract=json.loads((Path(contracts)/(target+".json")).read_bytes())
        entry=contents["catalog"][target]
        release, = entry["releases"]
        build=release["build"]
        assert release["revision"] == sha and release["version"]=="1.0.0"
        assert entry["withdrawn"]==[] and build["target"]==target
        assert build["kind"]==contract["kind"] and build["system"]==contract["system"]
        assert build["closure"]==contract["artifacts"]["closure"]["storePath"]
        assert build["artifact"]==contract["artifacts"][medium]["storePath"]
    print("Verified the protected test publication for", sha)


if __name__=="__main__":
    if not __debug__ or os.environ["GITHUB_REPOSITORY"] != "NicholasBehr/infrastructure":
        raise RuntimeError("wrong test repository")
    if os.environ["GITHUB_REF"] != "refs/heads/decentralized-backups":
        raise RuntimeError("wrong test branch")
    sha = os.environ["GITHUB_SHA"]
    assert call("git","rev-parse","HEAD").decode() == sha
    tag = "refs/tags/state/00000000000000000001"
    os.umask(0o077)
    action, bundle, *inputs = sys.argv[1:]
    with tempfile.TemporaryDirectory() as tmp:
        os.chdir(tmp)
        {"publish":publish,"verify":verify}[action](Path(bundle),*inputs)
