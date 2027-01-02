# Public artifact distribution v1

Git declares non-secret desired state. GitHub Releases carries inspected
bytes. The host authorizes actions against its independently verified plan.
Cachix is optional CI acceleration within the 5 GB budget. A host needs
neither a GitHub account nor a cache key. Never publish credentials, mutable
volumes, machine identities, application data or backup journals.

## Addresses

The origin is fixed to
`https://github.com/NicholasBehr/infrastructure/releases/download/<tag>/<file>.NNN`.
All digests are lowercase SHA-256. The image ID is the Incus fingerprint of
the concatenated compressed metadata and root filesystem, in that order.

| Tag | Files before splitting | Expected digest source |
| --- | --- | --- |
| `image-<fingerprint>` | `metadata.tar.xz`, `rootfs.tar.xz` | Two inspection hashes plus the combined fingerprint |
| `controller-<digest>` | `controller` | Operator-pinned executable hash |
| `iso-<digest>` | `host.iso` | Inspected ISO hash |
| `closure-<digest>` | `closure.zst` | Hash of an independently approved compressed Nix store export |

Every file starts at part `.000`. Split at 1 GiB, with no empty parts.
The client hashes the accumulated bytes after each part and finishes on an
exact digest match. A short unmatched part fails immediately. Bound each
metadata file at 1 MiB, each controller at 64 MiB and other files at 16 GiB.
This stays below the [GitHub per-asset limit](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases).
Do not derive addresses from mutable branch names, latest-release URLs,
or filenames in remote responses. GitHub may redirect HTTPS to its CDN.
No authentication headers, SSH agent, curl config or bearer tokens are used.

## Producer and consumer

Build `nix build 'path:.#reference-controller'` on x86_64 Linux.
The following commands take trusted, precomputed pins and existing local
files. Stage into a new private directory. Discard the staging directory
after any error and never publish a partial set.

```sh
result/bin/release-assets stage "$tag" "$name" "$digest" "$source" "$staging"
result/bin/release-assets fetch "$tag" "$name" "$digest" "$destination"
```

Run stage per file. Verify the combined fingerprint against the inspection
receipt before publishing an image. Use a draft targeting the exact source
commit, verify the asset set, byte counts and hashes, then publish. Reuse
an existing tag only if every byte matches. Never replace an asset under
an existing tag. Consumers download to private scratch space and expose
only a verified file at a previously absent destination. Neither command
imports a Nix store export, selects a version, installs software or boots it.

For the test guest the paired operator signs the installation, host, Borg
repository, writer and exact compiled plan. The verified test controller
fetches both parts, validates the Incus fingerprint before and after import,
then performs isolated first placement. Use `result/bin/lifecycle check-release`
to exercise the anonymous download without touching Incus. The networkless
test harness supplies the two files locally and still checks the same hashes.

The signed fleet rehearsal uses the same part names and reader through
a loopback HTTP fixture. Run `nix run path:.#infra-test -- native rotation`
to test the download and admission boundary. The fixture caps the root
at 512 MiB and serves no credentials. It cannot qualify GitHub freshness,
HTTPS redirects or public availability.

## Trust and retention

A public release is a mirror. Its tag or GitHub checksum alone grants no
execution authority. Authenticate the initial controller digest out of band.
The test controller pins the original plan and one independently authorized
[offline patch](ADMIN.md#authorize-one-isolated-reference-patch). Run
`result/bin/lifecycle check-patch` to verify the candidate anonymously.
The timer only stages a patch after authorization and never follows changing Git refs.
A production upgrade still requires protected publication, freshness and
revocation checks, independent build evidence and a signed release selection.
Keep PR tokens read-only. Publication in this qualification is manual and
limited to synthetic assets. No automatic writes, ISO publication, closure
import or production activation are enabled. The transport supports the
ISO and closure file formats for future qualification.

Retain every artifact referenced by an active deployment or rollback.
Keep the separate encrypted offsite recovery copy for every retained backup.
Do not rely on GitHub availability or cache retention for disaster recovery.

## Pinned takeover

The static x86_64 launcher uses two independent SHA-256 pins. Obtain both
from the approved build record before contacting the mirror. Never accept
pins from the download itself. The address of the executable is
`launcher-<binary digest>/infra-install.000`. The bundle index is
`kexec-<manifest digest>/bundle.json.000`. Its exact bytes bind the host
role and the six file hashes. Kernel, initrd, command line, resolver,
takeover script and checksum list use the same numbered parts as images.
No install plan enters a release.

For a **local rehearsal** in a private Linux working directory, set
`tool` to the built `infra-install` executable and `bundle` to the realized
`incus-kexec` or `gateway-kexec` directory. Use a new mirror each time.

```sh
mkdir -m 700 mirror
binary=$(sha256sum "$tool" | cut -d' ' -f1)
mkdir "mirror/launcher-$binary"
"$tool" stage "launcher-$binary" infra-install "$binary" "$tool" "mirror/launcher-$binary"
pin=$("$tool" stage-installer "$bundle" mirror)
"$tool" verify-installer "$pin" disposable-01 --offline mirror
```

The index is staged last. Discard incomplete output on error. Keep each
referenced launcher and bundle available through the recovery window.
CI inspects builds only. The [first public rehearsal](ACCEPTANCE.md#anonymous-incus-installer-retrieval)
covered only the test launcher and Incus bundle at `563c1e9`.

### Verify the published Incus test installer

Use a trusted copy of these pins on x86_64 Linux. A root operator can run
this in a new private directory on the disposable VM. The verification
also works unprivileged. Allow 3 GiB free for the download and staging.
This checks the release without booting or modifying disk partitions.

```sh
(
  set -eu
  umask 077
  binary=6c2a62adaed6da3a201aae6c7ea617c0e02c228f6d4537c2d51a4f7b71c6465d
  pin=b5dc0b4e0a60971e866a0bf0968cc5f23343176c43c4a5fbcac825343f2e9d57
  test ! -e infra-install && test ! -L infra-install || exit 1
  test "${#binary}" = 64
  case "$binary" in *[!0-9a-f]*) exit 1 ;; esac
  curl -q -fsSL --proto '=https' --proto-redir '=https' --max-filesize 67108864 \
    "https://github.com/NicholasBehr/infrastructure/releases/download/launcher-$binary/infra-install.000" -o infra-install
  echo "$binary  infra-install" | sha256sum -c -
  chmod 700 infra-install
  ./infra-install verify-installer "$pin" trial-01
)
```

The launcher caches complete verified files in the working directory
and hashes them again before every use. It refuses a mismatched cached
file. Inspect any mismatch before using a new directory. Verification
checks the bundle and plan scope. Disk discovery and full machine checks
run during [takeover](INSTALL.md#pinned-launcher).
