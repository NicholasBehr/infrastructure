"""Local Nix binary cache acceptance with disposable trust roots and empty stores."""
from pathlib import Path
import os
import subprocess
import sys
import tempfile
import time


def run(*args, data=None, reject=False, env=None):
    p = subprocess.run(args, input=data, capture_output=True, timeout=180, env=env)
    if (p.returncode != 0) != reject:
        raise RuntimeError(f"{args[0]} unexpected exit {p.returncode}: {p.stderr[-600:]!r}")
    return p.stderr if reject else p.stdout


def key(name):
    secret = run("nix", "key", "generate-secret", "--key-name", name)
    public = run("nix", "key", "convert-secret-to-public", data=secret)
    return secret, public.decode().strip()


def exercise(work, target, other):
    cache = work / "cache"
    secret, pin = key("fixture-1")
    signing = work / "key"
    signing.write_bytes(secret)
    start = time.monotonic()
    run("nix", "copy", "--to", f"{cache.as_uri()}?secret-key={signing}&compression=zstd", target)
    signing.unlink()
    print(f"local publication {time.monotonic()-start:.3f}s")
    info = cache / (Path(target).name[:32] + ".narinfo")
    original = info.read_bytes()
    assert b"Sig: fixture-1:" in original

    def restore(case, path=target, trusted=pin, reject=True):
        # Each attempt starts with no store database or cached narinfo.
        store = work / case
        opts = ["--store", store, "--option", "trusted-public-keys", trusted,
                "--option", "require-sigs", "true"]
        env = dict(os.environ, XDG_CACHE_HOME=str(work / (case + "-metadata")))
        start = time.monotonic()
        result = run("nix-store", *opts, "--option", "substituters",
                     cache.as_uri() + "?trusted=false", "--option", "max-jobs", "0",
                     "--option", "builders", "", "--realise", path, env=env, reject=reject)
        elapsed = time.monotonic() - start
        if reject:
            assert not (store / path.lstrip("/")).exists()
            return result
        assert result.decode().strip() == path
        run("nix", "store", "verify", *opts, "--recursive", "--sigs-needed", "1", path, env=env)
        closure = run("nix-store", "--query", "--requisites", path).splitlines()
        assert sorted(closure) == sorted(run("nix-store", *opts, "--query", "--requisites", path).splitlines())
        print(f"{len(closure)} paths restored in {elapsed:.3f}s and verified")

    assert b"not signed" in restore("wrong", trusted=key("other-1")[1])
    info.write_bytes(b"".join(line for line in original.splitlines(True) if not line.startswith(b"Sig:")))
    assert b"not signed" in restore("unsigned")
    info.write_bytes(original)
    assert not (cache / (Path(other).name[:32] + ".narinfo")).exists()
    restore("miss", path=other)
    payload = cache / next(line[5:] for line in original.decode().splitlines() if line.startswith("URL: "))
    assert payload.resolve().is_relative_to(cache.resolve())
    saved = payload.read_bytes()
    payload.write_bytes(saved[:len(saved)//2])
    restore("truncated")
    payload.write_bytes(saved)
    restore("accepted", reject=False)


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("cache checks require assertions")
    os.umask(0o077)
    with tempfile.TemporaryDirectory() as directory:
        exercise(Path(directory), *sys.argv[1:])
