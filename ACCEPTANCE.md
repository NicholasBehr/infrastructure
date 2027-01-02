# Qualification ledger

This document separates demonstrated behavior from rollout requirements. All
machine tests below used the restricted Incus test project, isolated machines
and synthetic data. Only explicitly authorized Storage Box exercises used
hosted backup storage. No production secrets were used.

## Remote reference recovery

Two sequential disposable test VMs passed the paired scenario with
synthetic keys, a local SSH Borg provider and a networkless guest. The
host exposed a separate local socket to the unprivileged admin. Test
setup supplied an offline image mirror and paired writer fixtures.
The initial install request rejected an untrusted signer and reconciliation
rejected a damaged image. The signed install, patch and subsequent
single-use capture passed. The source was removed before replacement.

The replacement refused an incorrect installation pin, mismatched writer
and truncated payload. The admin socket accepted the signed point,
reconstructed the exact archived image and persist stream and returned
the observed UUID and GUID. The probe and pre-capture data matched.
Post-capture data was absent. Signed adoption refused a stale writer,
wrong GUID, wrong probe and replay. Reboot preserved reconciliation.
Two scheduled windows captured distinct points with duplicate suppression.
Independent extraction verified all three generations. Cleanup verified
both VMs and ISO volumes absent.

One earlier run lost the lab connection during restart. A second found
an incomplete PATH in the synthetic capture wrapper. Both cleaned up
before the successful run. The wrapper now uses an absolute executable.
The lab exercises the recovery socket as admin with a local transport.
The Mac sender and enrollment are tested separately. Live QR scanning,
Tailscale transport of the full recovery stream and hosted backup through
this socket remain unqualified.

The same build passed both manual and unattended takeover. A lost ISO
import acknowledgement was resolved by checking operations and removing
the detached test ISO before using a fresh VM. Both runs cleaned up.
The unattended path rejected a request before signer enrollment.

## Unattended test installation

A fresh Debian cloud VM downloaded the earlier manual Incus release
from GitHub in 36 seconds. Discovery resolved the disk, MAC and static
IPv6 configuration. The operator confirmed the plan, set the console
password and rebooted. The console showed both IP families, both Incus
ZFS pools, zram, disk swap and zero failed units.

The subsequent [unattended mode](INSTALL.md#unattended-disposable-vm)
passed in a networkless disposable KVM VM with an occupied disk. The
launcher refused a non-HTTPS enrollment plan before kexec. The approved
fixture ran without stdin, replaced the disk, rebooted and reached the
restricted tty1 service. Root was locked, no node or signer had been
enrolled, the admin account remained unprivileged and public SSH was
inactive. The provisioning socket was active with no failed units.
A second VM passed manual confirmation, cancellation, tamper refusal,
password setup and disk boot. Both VMs and their ISO volumes were removed.

The cloud-config wiring test substitutes a local launcher and hostname.
The VM test exercises the actual launcher with an offline mirror. The subsequent live
cloud-init rehearsal on a disposable Debian VM reached the restricted
console with root locked. The operator approved Tailscale, compared the
administrator fingerprint, paired and logged in as unprivileged admin.
The provisioning socket was active with no failed units. Dual-stack
connectivity, direct IPv6 Tailscale transport, zram and disk swap passed.
This rehearsal predates QR display and the remote recovery socket.

## Anonymous Incus installer retrieval

The launcher and Incus test bundle were published manually as GitHub
prereleases tagged at `563c1e9`. The [verification command](DISTRIBUTION.md#verify-the-published-incus-test-installer)
records both independent pins. The initrd includes the installable system.
Inspection found upstream example keys in the pinned packages and no
deployment credentials or machine plan. All nine uploaded parts matched
their local sizes and SHA-256 digests before publication.

In an empty directory the builder fetched the launcher without GitHub
credentials, verified it before execution and ran it with an empty
environment. Bundle retrieval and verification took 48.6 seconds. The six
reassembled files matched the Nix build byte for byte. The embedded
checksum list passed and verification repeated with an absent offline
mirror. This was a download test. The earlier disposable VM boot used
the same Incus bundle digest from a local mirror. Gateway publication,
cloud boot from public downloads and production activation remain open.

## Installer, workstation loss and resumed backup

The [acceptance driver](HARNESS.md) recorded the following gates on
the development builder. Times include build work and depend on store
contents. The private runner records used temporary local storage.

| Revision | Gate | Elapsed | Observed result |
| --- | --- | --- | --- |
| `539df00` | paired | 411 s | Paired over loopback SSH, patched the guest, rebooted, captured, destroyed the source and reconstructed on a fresh VM. Rejected stale adoption and checked the original data. Two distinct scheduled windows completed after adoption. A disconnected duplicate did no upload. All three points extracted independently. |
| `539df00` | local | 788 s | All twelve contract and artifact checks passed. Both kexec roles staged and verified offline. The isolated cache restored and verified 24 paths. The synthetic vault test rebuilt a fresh administrative client from a pinned signed checkpoint and rejected retired writers. |
| `539df00` | takeover | 122 s | A missing second initrd part failed closed. Verified retry, reuse without the mirror, RAM handoff, plan tampering and cancellation refusals, confirmed replacement, disk boot and bootstrap. |
| `f7ead8e` | cross-host | 528 s | Two simultaneous SSH writers, overcommit rejection, independent progress during denial and offline recovery on two fresh hosts passed after batching fixture setup. |

Two paired attempts and two cross-host attempts ended on remote Incus
transport errors. Each fixture was removed and checked before a fresh run.
Only explicitly read-only exec calls gained retries for a lost operation.
The driver reused the completed paired evidence on the same commit.
The final cross-host change only grouped nested test setup commands.

These checks used a local release mirror, simulated vault and synthetic
SSH storage. The workstation-loss test and native replacement ran separately.
The replacement test invoked the installed service with the timer paused
for the relay. It did not qualify a live recurring writer, wall-clock
timer delivery, public installer retrieval or physical boot.

## Numbered release downloads in the rotation rehearsal

The disposable `native rotation` VM pulled signed state and numbered
image parts from its loopback forge. Corrupt metadata and a missing
root part zero with part one present both failed before image import
or a transition journal. The host refused a stale generation, backed up
under a hold, resumed the same admitted plan after a provider outage
and committed with distinct pre- and post-upgrade recovery points.
Payload checks, timer re-observation, a no-op retry and fixture cleanup
passed. This used no Cachix delivery or live release publisher. An earlier
run lost the lab connection during an interface check and cleaned up.
Only read-only observations gained connection retries.

## Successive replacements from one retained point

A third disposable cloud installation booted with the discovered uplink,
disk and IPv6 configuration. The operator paired its new installation,
verified an empty project and healthy ZFS pool, and reconstructed the
original reference release from the Mac's encrypted cold copy with a
fresh agent signature. The guest had no NIC or profiles, autostart was
disabled, and the offline check and original token digest matched.

The operator used the admin client at `82b8e72` to supersede the revoked
writer while keeping the same 1Password item and Borg repository. Signed
adoption passed. After reboot, the restored container ran without manual
startup. Two successive offline checks reported the same instance UUID
and persist filesystem GUID as before reboot. No systemd units had failed.

A separately authorized capture verified a second offsite point. The
operator revoked the temporary grant and confirmed the downloaded
authorization file matched the administrator-only baseline byte for byte.
From one fresh encrypted copy (273 MiB on the Mac), the operator used
1Password escrow to extract both generations independently. Each manifest
matched its own host journal. The image metadata and root archives were
byte-identical across generations. Each persist stream measured 47 KiB.

The original point was boot-tested. The second passed verified extraction
only. This exercise used an isolated synthetic workload, a manual capture
and an operator-staged installer. Cumulative network bytes were not metered.

The local admin contract reproduced the earlier three-field reservation
without an acknowledgement. It rejected a wrong previous host and key,
retried an explicitly authorized replacement, retired a further writer,
and rejected old receipts, stale adoption proofs and writer reuse.
The escrow item and repository identity were unchanged. Provider changes
in this local test used the synthetic SFTP fixture.

## Administrative handoff qualification

The offline admin contract exercised an agent-signed recovery witness from
the verified original bytes, delivery acknowledgment, adoption and a
separately signed backup permit. A synthetic SFTP process checked the
staged rename, readback, idempotent grant, revocation and exact restoration
of the administrator file. Changed authorization bytes, destination and
peer, unsafe namespace and invalid volume identity were refused. The mock
uses a local file and no external SSH connection. The subsequent cloud trial above
exercised signed recovery, adoption, a backup permit and revocation.

## Console takeover on an occupied disk

`tests/takeover.py` created a GPT and ext4 partition in an isolated VM,
resolved its stable disk ID and booted the installer in RAM. A mounted
partition, modified plan, noninteractive invocation and cancelled prompt
all failed before writes. After cancellation the source files still
matched. The first implementation encountered a busy device lock and
caught the unchanged GPT in the blank-disk check. With the bounded lock
wait, the confirmed run prepared the disk, installed offline, checked
the EFI fallback loader, set a console password via PTY and booted with
the ISO detached. Local bootstrap passed with unprivileged admin and no
OpenSSH service. VM and ISO cleanup passed. IPv6 discovery used synthetic
routes. No live cloud, physical firmware or post-erasure rescue test ran.

## Replacement with signed files only

The paired lab rehearsal now supplies the replacement with the staged image,
persist stream, manifest, signed proof, witness public key and independent
pins. Only the extraction client reads the mock Borg recovery item. After
source removal the replacement refused a missing or incorrect source host,
reconstructed the isolated guest and passed the application probe, payload
checksum and post-capture marker checks. Cleanup of both VMs and ISO volumes
was verified. This run used a local Borg server.

The extended offline rehearsal in `tests/provision-socket.py` paired a new
writer with that same repository after source removal. Adoption rejected
the previous writer, an incorrect filesystem GUID, a mismatched probe and
replay. The replacement reconciled after reboot, preserved the payload,
captured a distinct second point and refused duplicate capture. Independent
extraction with the mock vault verified both points after rotation. The
second capture sent about 2.3 MB from the VM and received 281 MB including
image verification. Both VM and ISO cleanups passed.

In the separate operator-run cloud test, the Mac recovered the original
enrollment probe from local encrypted escrow, imported it into native
1Password fields and verified the seed downloaded from hosted storage.
The source captured the upgraded test guest. The operator restored the
original authorization file and confirmed the writer was denied with no
established port-23 session. The Mac verified the cold copy against the
source journal digest and verified the signed files with the administrator
agent key.

With the source powered off, the operator installed a fresh cloud VM with
an empty Incus test project and a new Tailscale identity. The console
verified the tool digest and witness fingerprint, then reconstructed
reference 1.0.1 from the signed files. The restore used no Borg credentials
on the replacement. An early readiness poll reported command not found.
The subsequent offline application check passed, the restored token matched
the source checksum and the container was running without a NIC. The
replacement received a fresh deployment writer using the same escrow
and repository. The operator installed the restricted grant, verified the
authorization file, then restored the original file and confirmed admin
access before deleting both disposable servers. The offsite point remains.
The third installation above completed adoption, reboot and a second capture.

## Deployment escrow and cross-host recovery

Two separate exercises cover handoff and reconstruction. The local provider
test moved the inventory owner from `vm` to `peer` with a fresh writer,
required the old grant to be revoked and drained, simulated a lost receipt,
then verified the repository ID and complete mock vault item were unchanged.
It rejected a retired writer, duplicate fields and a plaintext passphrase.

The [paired rehearsal](tests/provision-socket.py) installed a disposable
source and provisioned without a local age recovery file. The guest upgraded
to 1.0.1, then backed up to a synthetic Borg server over SSH. The source was
removed. On a new installation with a different inventory ID the controller
refused missing and incorrect capture-host arguments before creating recovery
datasets. With the signed source host selected explicitly, it restored the
pinned root and one fast volume. The probe and random payload matched and
the later marker was absent. Both VMs and the temporary ISO were removed.

This run used a local provider and mock vault. The earlier hosted exercise
below used the previous escrow format. The Mac checks below cover native fields and agent access separately.
The third cloud installation above also exercised hosted writer replacement.

## Mac qualification with 1Password CLI 2.44.0

On Apple Silicon, the operator ran the native field escrow probe with
4cba9a1. It recovered a synthetic Borg probe independently. Initializing
the administrator signer verified an agent signature. The client generated
a separate pending Storage Box key before the endpoint was assigned.

After DNS became available, pinned SFTP succeeded. The CLI refused to edit
the SSH Key item. The operator completed its endpoint fields in the Mac app.
The same client then verified the saved endpoint over SFTP without an
enrollment prompt. This demonstrated read access only. The updated prompt
and rejection of changed keys or endpoints are exercised with a mock vault.

## Paired reference offsite recovery

A disposable host upgraded the isolated reference container to 1.0.1.
After an interrupted harness run, the test resumed from the committed
placement. A separate enrolled maintenance VM seeded one fresh encrypted
repository and installed a single restricted append-only writer. The host
verified the image, snapshot stream and manifest, resumed the guest and
refused a second capture. The original authorization file was restored
byte for byte and the new writer was denied on a new connection.

The maintenance VM retrieved a cold copy after revocation. The test removed
the source VM before reconstruction. A fresh networkless installation
recovered the pinned image and one 4 GiB fast volume using a synthetic
escrow export and signed manifest. The original probe and 2 MiB random
payload checksum matched. A file created after capture was absent. The
fixture used a mock vault and a test witness. The live VPS was unchanged.

Hosted storage measured 6 KiB before, 274,182 KiB during and 6 KiB after.
The source interface recorded 565,958,876 bytes and the maintenance
interface 283,180,822. Including the previous 44,524,011 byte allowance,
budget 900,000,000 bytes used against the 4 GiB cumulative limit. The storage
limit is 1 GiB. The synthetic repository, writer, disposable source, target
and ISO were removed. The original test login remains on its disconnected,
stopped VM. No live 1Password SSH agent was involved in this exercise.

## Timer-driven isolated reference patch

The [paired host rehearsal](tests/provision-socket.py) ran on a fresh,
networkless VM with the original installer and previously published controller
for first placement. The replacement controller rejected a first-install
signature for patch authorization. A missing image part and then a 3 GiB
shared quota each left 1.0.0 running without a transition journal. With the
8 GiB test quota restored, the timer upgraded to 1.0.1. The candidate marker,
persistent probe, original instance UUID, filesystem GUID and shutdown
snapshot were verified. Another pass left the committed journal unchanged.
A repeated activation and a simulated Rebuilding journal were refused.
The upgraded guest recovered after host reboot. The harness verified cleanup.

The original run with the installer minimum of 1 GiB failed during rebuild.
This prompted a pre-shutdown space check. Its success cannot exclude a
concurrent allocation. The VM used locally supplied image parts and no guest
NIC. Actual power interruption, rollback and offsite recovery remain separate
gates. This test authorizes no production workload.

On the disposable cloud host, the paired patch reached Committed and the
next timer pass reported the same healthy guest UUID and persist GUID.
After reboot the first reconciliation reported incomplete host preparation.
The next attempt started 30 seconds later and reported the guest healthy
five seconds after that. Incus confirmed the guest was running and systemd
reported no failed units. The original unit could race provisioning because
both services followed host bootstrap. The updated unit requires and follows
identity preparation. The VM regression delays identity startup and checks
ordering, then checks the reboot journal for preparation failures. The cloud
host still needs a new generation to pick up the unit change.

## GitHub policy rehearsal

The [proposed repository controls](PRODUCTION.md#github-trust-model)
cover main, the temporary provisioning ref and the frozen state tag namespace.
The publication test evaluates the merge job against 96 combinations of
validation, target selection and artifact outcomes. It also checks action
pins, checkout credentials, token permissions, test environment isolation
and ruleset scope. These are local checks of the proposed configuration.
Ruleset API acceptance and enforcement require a separate live readback.

## Trust qualification during bootstrap

The [production readiness decision](PRODUCTION.md#production-readiness-decision)
remains blocked. The read-only GitHub audit at base `6fbd61e` reported
unprotected main and no repository rulesets. The only listed environments
were `fleet-test` and `cachix-test`. Their branch policies selected
`decentralized-backups` and `cachix-test` respectively. Neither listed a
required-reviewer rule. Recheck these mutable settings before any rollout.

The publication contract rejected a valid publisher signature carrying
an administrative enrollment absent from the tagged commit. It rejected
divergent main history and unpublished changes to enrollments without
advancing the checkpoint. A descendant commit with unchanged grants
remained usable. Capture and release interruption tests passed when
revocation became visible during those operations. These tests assume
the supplied mirror accurately reports its refs. They cannot detect a
mirror that consistently withholds newer commits and tags.

A local rehearsal of the clean-runner verifier accepted a synthetic
publication and rejected each of four mismatched Nix output paths for the
Incus and reference closures, ISO and image. This checks the intended
outputs without independently reproducing the artifact bytes.

The disposable `native selection` rehearsal ran the default lifecycle
binary as root against a paired test fleet. It rejected fleet pairing,
both reconciliation modes, apply, select, host staging and confirmation.
The isolated build then passed backup, duplicate suppression, selection,
withdrawal, writer mismatch and revocation. Two earlier attempts lost the
lab connection. All three verified VM and ISO cleanup. No live signing,
hosted storage, vault or tailnet enrollment was used.

## Cross-host backups

`native cross-host` passed with two independently installed Incus VMs,
one signed Git publication and one restricted local SSH provider. Each
host reserved one of two slots. CI and the VM harness used the same
publication test to reject excess allocations and conflicting limits.

Both Borg uploads crossed 1 MiB while their sessions were open together.
The initial relay runs took 18.58 and 18.89 seconds. On the next simulated
window the provider denied peer authentication. The peer retained its
previous point with no completed window or pending incident. The other
host advanced its point in 11.74 seconds. Restoring access let the peer
catch up in 11.51 seconds. The refusal occurred before guest shutdown.

After both source VMs and staged copies were removed, two fresh installations
each restored their own image and both ZFS volumes from separate repositories.
Original credentials and payload hashes matched. Post-capture writes were
absent. The harness verified cleanup of all four VMs and ISO volumes.

This trial tested static allocations, small synthetic payloads, a mock
vault and offline recovery. It did not measure hosted storage performance,
transfer slots between live generations, interrupt a transfer midstream
or authorize production network release.

## Two-guest disaster recovery

`native multi-recovery` passed with two reference deployments, one local
Borg slot, separate encrypted repositories and synthetic vault records.
The harness removed the staged copies and source VM before installing a
new VM from the ISO. Each restore used the witnessed image and two ZFS
streams retrieved from Borg. Both guests passed offline checks with their
original tokens and distinct payload hashes. Writes made after capture
were absent. Each deployment has its own recovery point.

The replacement used a new installation key. Both prior writers were
revoked and each replacement writer completed a fresh isolated backup.
Swapping escrow records failed before reconstruction. Missing permits,
swapped signed permits and a missing publication each left both guests
without a NIC. Correct permits allowed release to the isolated bridge.
Both services came up with matching data and credentials and both plans
reported current. Source teardown through final checks took 167.8 seconds
in this run. This is a lab measurement with small synthetic payloads.

Two earlier runs stopped during verification. An offline-only probe was
used after release, then a transport timeout interrupted a read-only NIC
check. The harness now separates online and offline checks and retries
those reads on connection failure. All three runs verified cleanup.

The original single-guest `native recovery` regression passed in 131.7
seconds from teardown through final checks. Two prior attempts lost the
lab connection during release verification or enrollment. Each attempt
verified cleanup before the next fresh install.

## Native concurrency

The first run lost its Incus connection during enrollment and verified
cleanup. A fresh `native multi` run completed on one disposable Incus VM.
Two reference containers had distinct tokens, writers, Borg repositories,
persistent volumes and recovery points. Scheduled capture and the joint
upgrade each observed one exclusive holder and a waiting worker on the
same writer slot. Borg ran against the local restricted test provider.

With demo held, second reached 1.0.1 while all 351 probes of demo passed.
Both then committed 1.0.2 in one pass from different prior versions.
The observed demo probe gap during that pass was bounded by 45.97 seconds.
Both data hashes and both credentials survived. Only demo was continuously
probed. This run establishes no availability guarantee.

Substituting demo's latest point for second's or holding second blocked
host staging. The host drained both guests, automatically fell back when
the mirror was withheld, then promoted the candidate on retry. Another
boot retained the host identity and both guest bindings. Both services
passed health and data checks and reconciliation reported both unchanged.
The harness verified cleanup. This trial did not reconstruct both guests
on a replacement host or exercise a shared provider limit across hosts.

## Milestone 6 consolidation

The signed two-deployment fixture reported a revoked deployment as blocked
and its sibling as eligible for placement with a single writer slot. It used
simulated observations. Concurrent mutation of multiple guests on a physical
host remains unqualified.

The occupied VM rejected a damaged publication, a replay and incomplete
image delivery. The systemd timer failed closed without its publisher.
After publication resumed, the missing Borg relay left the admitted plan
at PreBackup. A fresh invocation resumed that binding and committed both
recovery points. The observed rotation probe gap was bounded by 53.96 s
in this run. A hold was observed on the next timer pass.

A Git-only increase from 512 to 768 MiB kept the writer peer, UUID and
payload hashes. A scheduled capture refreshed the recovery evidence.
The VM drained the guest, rejected a candidate without its mirror and
returned to the prior root. Retry promoted the signed candidate. After
another cold boot the timer converged, the old staging key was unavailable
and a fresh encrypted capture succeeded. The test removed the VM and ISO.

The gateway refused a simulated interrupted preparation. It fell back
when the signed mirror was withheld, promoted the retry and accepted two
more distinct signed patches on that installation. The installation key
remained unchanged. The VM and ISO were removed. This covers userspace
rejection and a preparation marker. It does not prove automatic recovery
from a firmware hang or arbitrary power loss.

The Prowlarr rehearsal used the inspected test images and synthetic
credentials with the same Rust backup, reconstruction, release and
rotation paths. The source rejected startup without persistence. Three
API tags and the configuration digest survived destruction of the first
VM and restoration from a witnessed image and two encrypted Borg-backed
ZFS streams. After writer rotation and replacement capture the new VM
released the application onto an isolated bridge. The hardened image
committed with distinct pre- and post-upgrade points. SQLite integrity,
configuration, tags and the replacement persist GUID were checked again.
The measured 206.1 seconds includes teardown, replacement and the upgrade.
Both machines and their installation media were removed.

This is a synthetic two-volume layout for the same upstream application
version. No live vault, tailnet, hosted repository, public cache upload,
physical firmware or production workload participated.

## Milestone 5 delivery, host maintenance and migration

The isolated reference VM rejected a damaged bundle and an older signed
generation. With the publisher offline, the watcher failed closed despite
the original local mirror. Once the publication returned, it downloaded
the candidate evidence and image using the original independent builder
pin. An incorrect metadata part failed before image import. With Borg
unavailable, the admitted plan remained at PreBackup. A fresh process
resumed that binding, verified both captures and committed the rotation.
The first run measured a 42.685-second gap between successful probes.

The first occupied boot exposed an initrd failure importing the system
pool after the volatile staging key disappeared. The pinned NixOS import
unit enumerated encrypted descendants, including an unmounted dataset.
The Incus installer uses no encrypted boot datasets. Its early import now
requests no keys and the lab creates staging with explicit mounting.

On the rebuilt host a hold blocked staging. After release the worker
verified the committed reference deployment and its recovery point,
drained the guest and armed a one-shot boot. With signed state withheld,
the candidate rebooted to the original default and Incus restarted the
guest. The same trial succeeded on explicit retry. A subsequent reboot
preserved the promoted system, installation key, guest credential, both
payload hashes and volume identities. Reconciliation returned unchanged.
The prior staging key remained unavailable. The fixture created a fresh
encrypted spool and a due backup passed with a 2.357-second probe gap.
The full scenario removed its VM and ISO. This tests one committed guest.
Host closure transport, boot-time publication and fresh staging allocation
were supplied by the harness.

The offline Prowlarr scenario created three tags through the application
API. It encrypted and verified a Borg recovery pair before changing roots.
The hardened candidate enforced a read-only system with writable persistence.
The harness removed the source, installed a fresh VM and imported the
extracted image. Startup without the required mount was blocked. The
restored application and repeated upgrade preserved all three tags and
the configuration digest on a different ZFS GUID. SQLite quick checks
passed and both VMs were removed. This uses a legacy-layout fixture and
the same upstream Prowlarr version on both sides. It exercises service
packaging and recovery independently of provider enrollment.

## Earlier Milestone 5 isolated qualification

[Protected test run 52993087301](https://github.com/NicholasBehr/infrastructure/actions/runs/52993087301)
published the inspected reference image and its two store dependencies
from `c5c4a5f`. A separate runner rejected the unrelated key and restored
the signed image in 5.55 seconds. An empty local store independently
restored it in 4.175 seconds and matched the local inspection fingerprint.
The three public narinfo FileSize fields total 278,605,131 bytes
(5.57% of the 5 GB allowance). This excludes unrelated cache contents.
These timings measure substitution only. Host VMs still consume staged files.

A stopped guest blocked Incus host staging before a trial was armed.
After the fixture removed that guest, both Incus and gateway VMs rejected
the candidate with the signed bundle withheld. Both promoted it after
restoration and explicit retry, retained the new default across reboot
and preserved their installation identity. Cleanup passed on both roles.

The offline Prowlarr rehearsal installed an Incus VM with both pools and
ran the application with loopback only. A tag created through the API
survived a same-image root rebuild on the original ZFS GUID. The harness
stopped the application, copied its private state to an encrypted Borg
archive and archived both image parts separately on the test client.
It verified the repository and extracted image fingerprint, then restored
the state onto a new GUID. The guest reused the matching local Incus image.
The tag, configuration digest and SQLite quick check passed after recovery.
The VM and repository were disposable. This tests synthetic state on one
version. A populated legacy migration, a distinct candidate release and
controller-managed recovery of this application remain open.

The native rotation scenario delivered signed Git bundles to the host.
With a newer patch eligible and an upgrade hold set, the running guest
completed a due Borg capture for the installed image. The next pass skipped
a duplicate. Releasing the hold permitted the patch and post-upgrade backup.
The foreground watcher respected its singleton lock. The VM was removed.

On test account `u768728`, two fresh restricted append-only Borg writers
were used in sequence. The first could still list its archive over an
existing SSH control connection after new authentication was denied.
After closing that transport, the replacement extracted the first archive
and created a second. Both writers were denied after cleanup. Independent
maintenance verified both 1 MiB payloads and ran `borg check --verify-data`.
The test repository and temporary keys were removed, the original access
file was restored byte for byte and the enrolled test VM was disconnected
and stopped. Its pre-existing test login remains. See the
[writer replacement procedure](BACKUPS.md#replacing-a-hosted-writer).

Observed storage was 6 KiB before, 2,130 KiB during and 6 KiB after the
exercise. Interface counters recorded 8,918,522 bytes plus 34,524,011
previously, or 43,442,533 bytes observed. Budget 44,524,011 bytes used
including rounding up this run. Limits are 1 GiB stored and 4 GiB
cumulative transfer. No live vault, tailnet or physical installation was used.

## Milestone 4 disposable host rehearsals

The native rotation gate started with an empty Incus host. A damaged image
part failed before placement. Using the signed enrollment and inspected
release, the controller imported the image, created both exclusive volumes
and recorded their identities after offline health passed. Following a host
restart it verified an isolated Borg recovery point before network release.
The harness extracted both streams with the synthetic escrow record.

Generation 2 introduced a patch. A missing builder pin and a truncated
artifact both failed before journal creation. With Borg disconnected, the
controller persisted the pre-backup plan and left the guest unchanged.
A new process resumed the same binding and committed after two distinct
verified backup points. The guest token and both data hashes matched.
Removing only the synthetic window receipt triggered a scheduled backup
of the new release. The next pass transferred zero Borg bytes. The observed
readiness gaps were 43.10 seconds during rotation and 2.14 seconds during
scheduled capture. These are single lab observations. The foreground
controller detected a hold and rejected concurrent execution. Cleanup passed.

A separate selection VM rejected a mismatched writer, excluded a withdrawn
candidate and blocked a revoked deployment. Cleanup passed.

The replacement rehearsal ran on two successive installations. It verified
the original backup and deleted the source VM and ISO before re-staging from
Borg using a synthetic vault record. The replacement received a new host key
and writer. The controller refused network release without a signed permit
and again with the mirror absent. It then verified the restored identity,
both filesystems and the replacement backup before releasing the guest.
The measured interval from source teardown through release was 151.9 seconds.
An earlier attempt timed out importing tools into the replacement. Both
installations were cleaned up before the successful rerun.

Both gateway and Incus one-shot trials withheld the signed mirror during
candidate boot. Each VM returned automatically to the previous generation.
A deliberate retry with the mirror restored promoted the candidate. A further
reboot verified the persistent default and unchanged host identity. The first
Incus installation hit a transport timeout before staging. Its VM and ISO
were removed before retry. Cleanup passed for both completed trials.

The tests exercise an empty networkless VM per role, locally transferred
closures, a synthetic vault, a restricted local Borg server and explicit
administrative authorization for recovery. They do not qualify a real
vault, remote publication freshness, physical hardware, occupied host
updates or automatic reset before userspace.

## Milestone 4.1 host controller

On 2026-12-31 the native rotation scenario ran a whole-host pass on a
fresh networkless VM. It selected the reference patch, committed with
separate pre- and post-upgrade Borg receipts, preserved the credential
and both data hashes, and transferred zero Borg bytes on the next pass.
The observed rotation probe gap was 42.67 seconds. The foreground watcher
then reported current, excluded a concurrent pass and detected a hold
at the same publication generation. A second VM exercised candidate
withdrawal, writer mismatch and deployment revocation. An executing pass
reported the revoked guest as blocked. Both VM and ISO cleanups passed.

These runs used one preinstalled guest, a local signed mirror, staged
artifacts and a synthetic Borg provider. Multiple simultaneous real guest
upgrades, first placement, remote freshness and boot-time activation
remain separate gates.

## Direct enrollment and signed fleet recovery

On 2026-12-31 the native recovery harness completed a two-installation
rehearsal with the identity-only ISO and native runner. The source created
its own writer, accepted a signed binding over the private Incus channel
and captured the reference guest. The harness removed the source and
staged copy. The replacement restored both protected ZFS streams and the
application identity from the witnessed pair using mock vault escrow.
The provider revoked the original writer. A different host-generated
writer completed a fresh backup. Release failed with the mirror removed,
then succeeded on an isolated bridge with the mirror restored. Both VMs
and their ISO volumes were removed. Source teardown through release took
143.6 seconds in this run.

This first rehearsal used the administrative fixture's direct-session
commands with the native runner. A repeat with the public admin build
completed in 143.5 seconds. No encrypted host grant, renewal job,
standalone deployment grant or release index was supplied.

The public binaries also passed `native selection` and `native rotation`.
The VM retained its peer and guest identity over reboot. The client
rejected the retired pairing and approval operations. Withdrawing the
candidate kept the current version. A mismatched writer required review.
Revoked enrollment blocked reconciliation. Removing the builder pin
blocked mutation before journal creation. With the pin restored, a
generation 1 rotation committed with two distinct verified backups, both
volume hashes and the original token. A repeat required no Borg traffic.
The synthetic service probe measured a 39.6 second gap during rotation.

The restricted Incus connection timed out during earlier attempts. Each
failed VM was cleaned up. Retries cover reads, identical test uploads
and failed API discovery before command submission. The harness leaves
ambiguous mutations for inspection. The older entries below record
earlier revisions and their historical interfaces.

## Signed replacement after complete host loss

On 2026-12-31, `infra-test native recovery` installed two sequential
networkless Incus VMs from the inspected ISO. The first host captured a
reference container with 2 MiB of persistent state and 8 MiB of protected
data over restricted SSH. The test verified both streams, discarded the
staged copy, then removed the VM and disk. The replacement retrieved the
witnessed pair from encrypted Borg with synthetic escrow. Its new Incus
database and ZFS filesystems recovered the original application token and
both payload hashes. A later marker was absent as expected.

The replacement received a new installation identity and writer, signed
enrollments and a fresh recovery point. The controller checked removal of
the source VM, disk and old writer authorization. The Rust runner checked
the signed fleet and recovery permit before releasing the guest to an
isolated bridge. The service, token, hashes and NIC passed after release.
Both disposable installations and ISO volumes were removed.

The first run sampled probe gaps of 2.12 s and 2.50 s during capture,
respectively. These are synthetic measurements. The controller supplies
a local Git mirror, mock vault, independent witness and real Borg server
outside the VMs. It drives initial placement, credential delivery and
explicit release. This exercise does not qualify unattended production
enrollment, hosted vault access, live ingress or provider session revocation.

## Signed rotation and direct provisioning

On 2026-12-31 the restricted native rotation scenario installed a fresh
networkless Incus VM and ran the test reference container on an isolated
bridge. The host admitted the signed patch at fleet generation 1, verified
a fresh pre-upgrade Borg capture, fenced the container, snapshotted both
ZFS volumes and rebuilt its root. The offline reference probe passed.
An independent post-upgrade capture completed before release. The journal
reached Committed with distinct recovery points bound to the same plan.
Both data hashes and the guest credential matched. A second reconcile
reported already current and transferred zero Borg bytes. The fixture
verified removal of the VM and ISO.

The scheduled capture showed a 2.07 second readiness gap. The 44.14 second
rotation had a 39.10 second interval from the last successful probe before
the first failure to the first success after the last failure. That span
can include intervening successes. It is a single lab observation.
The simulator separately rejected a revoked deployment at admission,
after capture and immediately before network release. The final case
left the guest stopped without a NIC.

The direct provider test used a local subprocess pipe, a synthetic op CLI
and real encrypted Borg. It verified lost-create recovery, refusal of
incorrect vault readback, repeat delivery, recovery from the vault record
and writer revocation. The receiver generated its own private key. The
rotation used the existing paired writer. Direct transport and rotation
remain separate acceptance gates.

The operator authorized the branch-restricted fleet-test environment.
Local publication and verification exercised the workflow driver with
Nix inspection receipts and rejected a corrupted Git bundle. Hosted
publication and cross-runner verification require a successful Actions run.

## Signed fleet rehearsal

On 2026-12-31 the local publication check raced two administrative
reservations against a disposable bare Git repository. Exactly one won.
A fresh process verified the reservation. The synthetic forge merged the
signed batch before publication. Tests rejected unmerged records, wrong
pins, changed history, replay and excessive memory. They distinguished
withdrawn candidates from withdrawn installations and exercised holds,
resource drift and revocation.

The native selection run installed an Incus host from its ISO in a
single-disk test VM, registered both pools, rebooted and checked persistent
guest data. A real ZFS and Borg capture showed a 1.99 second probe gap
during quiescence. The duplicate pass transferred no archive. With the
test backup server offline, the installed host read signed Git mirrors,
selected the inspected patch, stopped selecting the withdrawn candidate,
required review for a different signed writer fingerprint and blocked
selection after revocation. Both guest data hashes matched at the end.
The harness verified removal of the VM and ISO.

This covers advisory selection with synthetic signers and the existing
paired test credential. It does not qualify live GitHub freshness, external
escrow, unattended root replacement or provider-side credential revocation
through the new protocol. See [the cutover gates](FLEET.md#cutover-gates).

## Milestone 2 hosted recovery and distribution probe

On 2026-12-31 a dedicated Debian VM in the restricted test project checked
the port 23 Ed25519 key against [Hetzner's published fingerprint](https://docs.hetzner.com/storage/storage-box/general/).
The operator authorized this disposable account for 20 GiB occupied and
100 GiB cumulative transfer. The VM ran Borg 1.4.5 against borg-1.4 1.4.4.
Each fresh writer used a separate forced command with `restrict`,
`--append-only` and `--restrict-to-repository` for its exact test path.

- Two writers initialized separate encrypted repositories and
  concurrently archived 4 MiB each. Both extracted payloads matched.
  Both cross-repository requests failed with a path denial and both SFTP
  sessions were denied.
- After writer A was revoked, a new SSH connection failed and B created
  another archive. After each revocation the independent maintenance key
  ran a full data check and extracted that repository's payload byte for byte.
- The Rust publisher and receiver used the compiled lab inventory. The
  maintenance client staged and compared encrypted signed bundles over
  SFTP, renamed them and checked the published bytes. The receiver accepted
  generations 1, 2 and 3 (grant, renewal, withdrawal), rejected replay of
  generation 1 and retained the withdrawal.
- The temporary directory was removed. Both writer keys were rejected again.
  The original authorization file matched byte for byte with mode 0644.
  Reported usage went from 128 KiB to an observed 8,576 KiB and back to
  128 KiB. Combined VM interface counters reached 34,524,011 bytes before
  shutdown. The operator-installed test login remained in place.

This exercise used fresh SSH connections and synthetic files. It did not
test revocation of an established session, physical retention after compact,
the native ZFS controller against hosted Borg, or the Rust SFTP transport
under independent publisher and read-only subaccounts. Keep the maintenance
credential out of hosts and CI.

## Milestone 2 public cache probe

[Run 52950673927](https://github.com/NicholasBehr/infrastructure/actions/runs/52950673927)
on `05f9b33` published the 25-byte synthetic fixture to
`nb-infrastructure-test` in a 27-second job. A separate 25-second job
independently evaluated the path, rejected an unrelated key, substituted
anonymously with builders disabled and verified the pinned signature and
exact contents. A third empty store reproduced the result locally.
These job times include setup. This establishes transport and signature
verification only. Real artifact publication, cache performance and release
promotion remain open. The private repository plan rejected mandatory
reviewers. The test environment restricts deployment to the exact
`cachix-test` branch.

## Milestone 1 qualification

The local driver passed versions, inventory, targets, install, bootstrap,
admin, lifecycle, fleet, publisher, artifact-incus, artifact-gateway and
artifact-reference. Rust and Nix formatting, isolated cache verification
and the reference inspection step from the workflow also passed locally.

At `c46669c`, `infra-test native selection` installed the inspected Incus
ISO on a single virtual disk and registered both pools. The paired deployment
kept its UUID, host checkpoint, credential and both payload hashes through
a reboot. The synthetic SSH Borg provider transferred 289,690,712 bytes
to the VM and 289,657,264 bytes from it in 18.957 seconds. The readiness
probe bounded one gap at 2.153 seconds across 140 probes. The measured
staging peak was 278,597,596 bytes. These observations describe one lab run.

Independent recovery staging verified 2,151,456 bytes for persist and
8,456,776 for data. The repeat opened no SSH session. The host rejected
a changed receipt, stale timestamp, wrong signature domain, withdrawn
release and replay. Withdrawing the paired deployment blocked selection
and left the guest running with both hashes unchanged. The harness verified
removal of its VM and ISO on success and on the earlier attempt that lost
the Incus connection during guest enrollment.

Native selection used two inspected images and synthetic revision labels.
The standing upgrade grant and locked mutation path ran in the lifecycle
fixture only. This run did not switch a native root, restore an empty host,
publish live artifacts or contact a hosted backup provider.

## Baseline and build selection

The development baseline at `bce09b9` contained 12 commits beyond main.
The local catalog evaluated and the versions, inventory, targets, install,
bootstrap, admin, lifecycle, artifact-gateway, artifact-incus and
artifact-reference checks passed sequentially. [GitHub Actions run 52834568963](https://github.com/NicholasBehr/infrastructure/actions/runs/52834568963)
passed all four jobs at `60536d6`. Validation took 6m43s. The gateway, Incus
and reference jobs ran in parallel and took 1m50s, 3m08s and 2m34s respectively.
These are job durations for that commit. They do not establish cold versus
warm cache performance. [Run 52838221747](https://github.com/NicholasBehr/infrastructure/actions/runs/52838221747)
passed all four jobs at `709102d` after the revocation fix.
All four hosted jobs passed at `d4a4587` with the fleet check enabled and at
`3df3ab3` with witnessed recovery. All four passed at `e4ec74b` with native receive
and at `617e671` with fenced reference reconstruction. All four hosted checks
also passed on `69f740f` with installation replacement and `cd3bc88` with
excluded-data recovery.

A temporary copy of the baseline changed only fixture retention from seven to
eight daily points. The three artifact check derivations stayed identical.
Adding a probe to the shared host module changed both host derivations and
kept the reference derivation identical. The comparison measured build
selection, not cache transfer or wall-clock savings.

## Acceptance matrix

| Scenario | Evidence | Required follow-up |
| --- | --- | --- |
| Fresh installation | Two offline Incus host VM installations and booted closure checks | Physical disks, Secure Boot, gateway routing |
| Normal upgrade | Real encrypted Borg repository with simulated Incus and ZFS, plus a separate real offline root rebuild | One run combining restricted SSH, native datasets and real guest health |
| Interrupted upgrade | Fault injection around backup, rebuild, health and network release | Power interruption at each durable phase in a disposable host |
| Host loss | Native scheduled capture and replacement with protected data, separate excluded-data drill | Repeat combined run with excluded data and measure outage |
| Reassignment | Same-host reinstallation with fresh SSH keys tested separately | Fence the former owner and verify the new guest is the only active identity |
| Rollback | Recover both versions from one repository with independent escrow | Restore while preserving newer writes and prove the selected version stays held |

For each integrated run, retain the immutable release revision and image digest,
manifest digest, volume GUIDs, before and after data checks, elapsed restore time,
bytes uploaded and downloaded, peak staging bytes and offline interval. Record
unmeasured values as unknown. Fixture durations do not establish production
recovery objectives.

## Integrated escrow and lifecycle check

The lifecycle derivation provisions a deployment with the administrative
client and decrypts the grant with a synthetic host identity. It uses the
enrollment repository for scheduled and upgrade captures. The administrative
ledger is moved out of the way before the first backup. A fresh recovery
directory receives only the repository, the encrypted escrow record, its
disaster key and the selected point IDs and manifest digests. The recovery
command stages both old and new releases and compares their image contents
and protected streams. The exercise does not rewrite the archived manifests.

The test runner identifies fixture archives as test material even though its
simulated Incus API exercises production project checks. A mismatched writer
is rejected before shutdown. The negative recovery case injects a synthetic
expanded writer to demonstrate that an earlier escrow record cannot recover a
new protected set. No live credentials or hosted repositories are involved.

## Disposable storage recovery drill

1. Boot the Incus ISO twice on separate UEFI VMs with 2 CPUs, 3072 MiB RAM,
   a blank 12 GiB disk and no NIC. Install the single-disk test plan. Detach
   the medium and verify the installed closure on both boots. The source
   reported healthy ZFS storage, fast and bulk Incus datasets, active zram
   and disk swap. Both machines reported no failed systemd units.
2. Populate two dedicated test ZFS datasets with a random 1 MiB payload and
   markers. Snapshot each and change one live marker. Export full ZFS sends.
   These datasets were synthetic, outside the Incus-managed volume tree.
3. Provision the reference deployment, move the disposable encrypted repository
   and escrow out of the administrative ledger and use the test archive builder
   to store both real streams and both parts of the real reference image.
   Stage the point with `admin recover-point` using a trusted manifest digest.
   Reimport the escrowed Borg key independently of the embedded repository key.
4. Delete the disposable source VM. Receive the staged streams into new
   datasets on the second installation. Mount read-only with devices, exec
   and setuid disabled. Both snapshot GUIDs and the payload hash matched.
   The recovered marker contained the older snapshot value.
5. Import the staged image into the restricted outer test project. Its full
   fingerprint was `b7cfc0fd236446675d81cd41bb665f3078cd0c499397d36c809c0634b2a3cc9f`.
   Copy the recovered files into two fresh Incus volumes on an isolated
   container. Enroll a new synthetic reference credential and restart. Offline
   readiness succeeded and all three payload files compared byte-for-byte.
6. Remove the task-owned VMs, container, ISO, volumes and image. A final
   inventory check found no corresponding resources.

## Concurrent writer check

Two host fixtures run the Rust runner against separate deployments of the
reference service. They use distinct grants, repositories and SSH keys on
one synthetic provider with sshd over pipes. A swapped key and a revoked
writer fail before shutdown. The other host completes another capture.
The disaster credential recovers both original points after revocation.
Incus and ZFS are simulated in this check.

## Active writer revocation

All four hosted checks passed at `86ed08e`. The subsequent local
[writer check](tests/writers.py) held a real Borg command open through
OpenSSH over pipes. It observed the shared directory lock, revoked the
writer and verified that a fresh login failed. A new channel through the
already authenticated control socket failed the command's policy check.
Replacement failed before journal creation while the original command was
still running. After the client closed that command, a repeated revocation
succeeded. Replaying each original forced command after replacement failed
the key fingerprint check. This verifies cooperative draining on the local
provider. It does not test forced termination or a hosted storage account.

## Renewal with the administrative client offline

All four hosted checks passed on `7abbdeb`. The following local admin
check extended one host approval from revision 3 to 4 and verified that
only the revision and deadline changed. It rejected a changed provisioning
plan, an untrusted signer, a repeated revision and a revoked writer.
The independent publisher signed the resulting index.

A separate Rust test paired two receiver directories with distinct age
identities and encrypted grants for two deployments of the reference
service. It removed the synthetic admin private key and advanced a
test-only clock. At 48 hours both hosts rejected their expired checkpoints
and accepted fresh hourly indexes from the publisher. They rejected each
other's bundles. At 60 seconds before the 30-day deadline the final leases
lasted only 60 seconds. At the deadline both status and renewal failed.

This test exercises the receiver and real signing and encryption tools on
local files. It does not exercise SFTP, a hosted publisher, elapsed wall
time or a malicious publisher withholding a withdrawal. The 30-day window
is opt-in for synthetic installations. Upgrade approval is unchanged.

## Receiver checkpoint loss and missed withdrawal

All four hosted checks passed at `857b27f`. The subsequent Rust receiver
test skipped the generation 3 withdrawal. Its generation 2 lease passed
one second before expiry and failed at expiry on a simulated clock.
Generation 4 carried the withdrawal forward. Reconciliation held an
absent guest and flagged a running guest for review.

The test also removed the checkpoint, retained the installation keys,
ran initialization again and presented the original bundle with its
correct digest and pins while valid. Both pairing and receipt failed.
The checkpoint remained absent. This exercises local files and synthetic
keys. It does not cover restoring an entire stale disk or a publisher
that continues renewing an old administrator approval.

## Local publication and withdrawal

All four hosted checks passed at `3e29ddd`. The subsequent
historical local publisher test paired a test
receiver and published a withdrawal. It recreated the state after the
private checkpoint commit but before the reader rename. Retrying restored
the exact signed bytes without advancing generation 2. The publisher
refused to reissue the older grant. The paired receiver independently
rejected that grant under a fresh generation 99 signature after observing
the withdrawal.

The test rejected a second initialization, lock contention, conflicting
approval, incorrect signing key, corrupted delivery file and backwards
clock. It renewed after a simulated two-hour outage and refused to
initialize over an existing reader bundle after checkpoint loss.
A separate CLI exercise removed the administrator key, then published,
renewed and withdrew a synthetic grant at generations 1 through 3. A stale
approval failed and the reader file remained byte-identical.

This covers one trusted local filesystem and synthetic keys. A rollback
of all publisher state or a host missing a withdrawal still requires
independent evidence. No hosted publisher or SFTP delivery was exercised.

## Synthetic SFTP delivery

All four hosted checks passed at `ec522c6`. The next local Linux check ran
the retired transport against OpenSSH in inetd
mode over pipes. It used synthetic credentials without opening a listener.
The reader downloaded the originally paired bundle. An unrelated client
key failed, an incorrect host pin blocked both roles and a read-only
reader could not replace the bundle. The publisher refused an unexpected
remote predecessor without overwriting it.

A partial pending file left the original reader file intact. The uploader
replaced the pending bytes with the signed withdrawal, verified readback,
renamed it and checked the final file. Retrying left its inode unchanged.
The reader downloaded the exact withdrawal. The transport then delivered
generation 4 from a confirmed generation 2 while skipping an intermediate
generation. A rollback to generation 1 blocked another update. Removing
the reader authorization denied the next connection while the uploader
could still read the published bytes.

The test used a single synthetic account and per-key commands. It did not
test confinement between storage accounts, termination of active reader
sessions, a hosted filesystem or a GitHub Actions publishing credential.
The server must enforce directory isolation and exclusive publisher access.

## Signed inventory publication

All four hosted checks passed at `6e944af`. The next local
historical publisher rehearsal used the compiled gateway and
two Incus host fixtures. It signed each runtime alongside the assignments
and encrypted records, removed the administrator private key and published
two generations per host. Bundles retained the exact runtime and omitted
the installation plan and plaintext synthetic writer values. The publisher
rejected a forged connection limit and a different host's approval without
changing the reader file. A public inventory with an extra secret field
failed approval.

The Rust tests rejected a change back to an approval without runtime at
both publisher and receiver. The gateway reconciled with no local runtime
file. The SFTP rehearsal transported a signed runtime with a withdrawal.
The workflow runs this check with disposable credentials. It has no
persistent publisher state, deployment secrets or hosted delivery access.

## Paired backup credentials

All four hosted jobs passed on `d8a8de8`. The subsequent
[fleet test](tests/fleet.py) enrolled one simulated host with a signed
runtime and an encrypted writer record. Its peer retained the file interface.
The paired runner requested one credential over a private socket and backed
up through restricted SSH to real Borg. Removing the empty volatile directory
between captures forced the second invocation to recreate it. The second
backup succeeded while the other host's retired key failed.

The test supplied a valid loose writer file and separately exercised a
changed runtime, corrupted checkpoint, expired lease, persistent mount and
signed withdrawal. Each blocked
capture before the guest stop. The test uses simulated Incus, mount tables
and ZFS. It constructs the checkpoint from a signed bundle in the fixture.
All four hosted jobs passed on `938098c`. A separate
[native rehearsal](BACKUPS.md#repeatable-native-harness) booted
a single-disk Incus installation without a NIC. It paired generation 1
with the installed recipient. After reboot the boot ID changed, the
checkpoint digest and container UUID matched, and the volatile writer
directory was absent. The explicitly started reference container passed
offline checks with unchanged 2 MiB and 8 MiB payloads.

With no writer file supplied, capture through restricted SSH to local
Borg produced manifest
`cc575f641c377342db41ff3691c7235bbf9afdd0a328c9bd0d74d9c897ddd98f`.
Independent staging with synthetic escrow verified the pinned image and
both ZFS streams. The sampled readiness gap was 2.05 seconds. A repeat
in the same window transferred zero SSH bytes. The writer directory was
empty. A scan of the current boot journal, checkpoint, reconciliation
report, backup receipt and controller capture logs found no test passphrase,
probe token or OpenSSH or age private key markers.

Generation 2 withdrew the grant at revision 4. Reconciliation reported
`review` with the guest running before and after rejecting generation 1.
The controller supplied the initial trust pins. Provider revocation,
abrupt process death and production delivery were outside this drill.

### Paired capture interruption

All four hosted jobs passed on `8a9a560`. The subsequent fleet fixture
paused the SSH proxy before authentication and checked that the runner
held two unlinked files with an empty credential directory. SIGKILL
terminated the isolated capture process group. Both descriptor paths
disappeared, the directory remained empty, and captured output contained
neither the synthetic passphrase nor the OpenSSH private key header.
There was no guest stop or latest receipt. A retry failed on interrupted
staging. The fixture removed only the inspected empty directory with
`rmdir` and repeated capture through real SSH and Borg.

This test uses simulated guest and ZFS state. It covers preflight death
and leaves the separate post-snapshot recovery rules in force.

## Replacement installation grants

The admin check replaces two writers on one logical host while leaving a
third deployment withdrawn. It rejects partial selection, a still-active
writer, an untrusted signer, the disaster recipient, an existing pairing and
a retired recipient. A publication failure after journal creation leaves
the old keys disabled. Retrying commits the original signed approval. A
simulated retry after a later emergency revocation keeps the new key disabled.
The original installation cannot decrypt the replacement grants. The archive
escrow remains byte-identical.

The fleet check rotates the east writer after revocation. The west approval
remains byte-identical. A fresh connection with the retired east key fails
before shutdown. The replacement runs a successful capture without the old
Borg cache or backup journals. The original disaster escrow recovers the
predecessor and successor points from the same repository. The predecessor
uses a separately signed test manifest. The successor uses the fixture's
expected manifest digest. The runner uses simulated Incus and ZFS commands.

These checks exercise a local provider, one authoritative administrative
ledger and an unchanged placement. They do not terminate established SSH
sessions, prove the old installation is offline, rotate the Borg encryption
key or authorize a move to another host.

## Witnessed point selection

Before writer revocation the fleet fixture independently extracts both
manifests over local Borg, compares them with capture receipts and signs the
exact bytes with a dedicated test key. After revocation the recovery client
uses the pinned public key, signed record and disaster escrow to plan, stage
and verify both historical pairs. It needs no access to the writer journals.
The fixture shares a test process and checks the host digest. It cannot
detect an already compromised source at capture time.

The admin check moves the original ledger aside. It rejects the wrong signer,
a writer as witness, a different signature namespace, modified signed bytes,
a mismatched repository and malformed release metadata. Reverification
rejects modified image parts, persistence, manifest and completion marker,
and an extra symlink. This covers offline verification before import.
Independent production publication and freshness policy remain open.

## Encrypted staging trial

A fresh single-disk Incus host VM used an AES-256-GCM ZFS staging dataset
and a 128 MiB declared protected volume. A missing mount, a 192 MiB staging
quota and leftover files each blocked capture before shutdown. With a 512 MiB
quota, capture of 32 MiB random content took 5.39 seconds. Staging was empty
after success. The admin client recovered a 33,680,880-byte stream from local
append-only Borg. Manual receive into a fresh isolated dataset preserved the
snapshot GUID and payload hash. The disposable VM and ISO were removed.

This trial used the fixture runner with synthetic Incus responses and an
adapter for native ZFS snapshots. It used real ZFS send and receive. It
preceded the change to the enrollment schema. Capture duration includes
local verification and does not measure downtime or remote transfer.

## Native quarantine receive

A networkless, single-disk Incus test VM booted the installed target closure
with two CPUs, 3 GiB RAM and a 12 GiB disk. Two native snapshots each held
8 MiB of random content. The full streams totaled 16,910,304 bytes.
The test used the synthetic split image and manifest builder from the admin
fixture, real Borg staging, a separate test witness and the installed ZFS CLI.
The VM served as both source and isolated receive target.

The first run took 0.241 s. A second run used separately signed manifest
bytes and deliberately set the ancestor state to verified. With explicit
local state on the manifest dataset, the receive command took 0.234 s.
These measurements include staged file verification and receive only.
The second run reused the streams with new signed metadata outside Borg.
Both snapshot GUIDs matched. Independent read-only clones matched the
original files byte for byte. The received datasets stayed unmounted.

A wrong target ID was refused. A signed but incorrect second GUID left
the set in local receiving state. A complete pair advanced to local verified
state. Repeating the successful command refused to overwrite it. The VM,
ISO and scratch credentials were removed. These checks require a disposable
VM. Hosted CI exercises rejection of missing and changed staged inputs.
The trial did not reconstruct a guest or test loss of the source host.

## Protected reference recovery after source deletion

Two successive blank 14 GiB single-disk VMs each used two CPUs, 3 GiB RAM,
no NIC, the Incus ISO and the same test deployment ID. The source ran the
reference image at `e4ec74b` with fingerprint
`b7cfc0fd236446675d81cd41bb665f3078cd0c499397d36c809c0634b2a3cc9f`.
Both fast persist and bulk data were Incus-managed 128 MiB shifted custom
filesystems. The offline application enrolled a synthetic credential.
After shutdown the fixture created Incus snapshots and sent 48,512 and
8,456,776 bytes respectively. The original snapshot GUIDs were
17601189513616358802 and 15302654945825513849.

The fixture archived those streams and the split image in disposable local
Borg, signed the exact test manifest and moved the ledger aside. The staged
point preceded source VM deletion. The source VM was confirmed absent
before creating the replacement. The new host received only staged material,
test escrow and witness inputs. Its fresh Incus database had no guests.

The reconstruction command took 15.09 s including staged verification,
receive, image import and attachment. The stopped guest had a new UUID,
no profiles or NICs and autostart disabled. After explicit startup the
original token passed verification without enrollment. The 8 MiB random
payload retained SHA-256
`dbdfd7e7df623192d9a0ea44f2ec460981d4e9be214dcc43b07aea8d9bb5a35a`.
After stopping the guest and rebooting the host it remained stopped.
Both checks passed again after explicit startup.

A second capture from the rebuilt guest produced another 8,505,288 bytes
of native streams. Both points were independently staged again and verified
from the same Borg repository. The two VMs, ISO, local repository and
scratch credentials were removed. Overall downtime, peak storage and loss
window were not measured. The capture and witness were test fixtures.
This did not exercise the scheduled writer, independent signer custody,
production reassignment, excluded data or network release.

## Excluded data after source deletion

The same two-installation procedure used reference fingerprint
`4e784ec584b663a3b19d4985031f837ff3584f2cdeb95f0ed9a2597eb5557793`.
The fixture used this digest as its synthetic revision. It did not verify a
published Git revision. The source held a random 8 MiB file on excluded
bulk data and a 1 MiB file on protected persist. The service refused to
initialize a populated volume. Only the persist snapshot (GUID
10783639111402112697) was exported, producing a 1,100,384-byte stream.
The [archive helper](tests/stage-reference.py) created a local Borg pair,
moved the test ledger aside and verified the staged material before the
source VM was deleted.

On a fresh host, omitting `--empty-data` failed before dataset creation.
With explicit consent reconstruction took 15.743 s, excluding host install,
staging and health checks. The persist file retained SHA-256
`dc6bf53d00019d424aed8b514d885f63cc7480835f245469ec9e78bd40804f6a`.
The new data volume was empty. Verification failed before initialization.
The wrong credential failed. The original credential allowed initialization
once, repeated initialization failed, and offline verification then passed.
Only the readiness marker existed on data. The excluded payload was absent.
A second 1,100,384-byte persist stream was archived after recovery. Both
points staged and verified again without a data stream. The test VMs, ISO,
local repository and scratch credentials were removed.

Separately, the fleet check runs `capture-due` with the new SSH grant,
an empty client cache and no old journals. A second call in the same window
returns the same receipt without another stop. This exercises scheduling
with real Borg over SSH and simulated Incus and ZFS, without enabling a timer.

## Integrated scheduled backup and clean-host restore

A networkless single-disk Incus test VM ran the reference guest from
`cd3bc88` with both 128 MiB custom volumes protected. The native lab build
used real Incus, ZFS, encrypted staging, SSH and append-only Borg on an
independent test filesystem outside both VMs. The test transport carried
encrypted SSH traffic through the restricted VM agent. The Rust runner
exported the image and produced the manifests and streams directly.

| Capture | Elapsed | SSH bytes to provider | SSH bytes to VM |
| --- | ---: | ---: | ---: |
| Source | 15.085 s | 287,545,656 | 287,559,472 |
| Replacement | 11.247 s | 8,604,606 | 287,439,598 |

The second capture reused the archived image and still read it back for
verification. Each capture produced 48,512 bytes of persist and 8,456,776
bytes of data streams. A second invocation in the same window transferred
zero SSH bytes on each installation. These measurements include transport
startup and verification. They do not measure service downtime.

The test witness extracted the manifest independently, checked the source
receipt and signed the exact bytes. After staging with disaster escrow the
source VM was deleted and confirmed absent. A newly installed host with no
prior Incus database reconstructed the fenced guest in 15.633 s. Offline
verification accepted the original credential. The payload retained SHA-256
`e3c37ed7822e96d70c268e069c6511fe60d01bd64853a22892333f12e072ad2c`.

The replacement had a new instance UUID and two new filesystem GUIDs.
The administrator rotated both the recipient and restricted writer. The
old key failed authentication before shutdown with no pending or latest
receipt. The new grant completed scheduled capture against the same
repository. The replacement point verified with original escrow. Restaging
the first point produced byte-identical streams. The guest passed another
offline health check. Both VMs, ISO, provider, keys and scratch files were
removed.

## Integrated recovery with excluded data

All four PR checks passed at `2e7144e`. A separate native drill at this
revision used two successive networkless installations with 14 GiB disks.
The source held 2 MiB of random protected content and 8 MiB of random
excluded content. Both witnessed manifests contained only a persist
snapshot and a 2,151,456-byte persist stream. Neither stage contained a
data stream.

| Capture | Elapsed | Readiness gap bound | Largest staging sample | SSH bytes to provider | SSH bytes to VM |
| --- | ---: | ---: | ---: | ---: | ---: |
| Source | 24.524 s | 12.686 s | 278,597,596 B | 281,229,866 | 281,225,590 |
| Replacement | 10.248 s | 2.020 s | 2,153,123 B | 2,302,576 | 281,116,144 |

The probe verified the original credential and both mounts. It observed
92 failures in 180 probes on the source and 14 in 76 on the replacement.
The bounds enclose observed failures. Staging samples count logical file
bytes and can miss peaks. The replacement reused the image and read it
back for verification. Repeating either capture in its window transferred
zero SSH bytes.

The recovery point was prepared 114.801 seconds before the last source
timestamp preceding shutdown. The snapshot followed preparation. A marker
synced 22.552 seconds before that final timestamp was absent after restore.
This brackets the loss window for this run. It does not establish a
scheduled recovery objective.

The controller measured 96.040 seconds from starting the final source
health check through successful offline verification on the replacement.
This includes source deletion, a fresh install, reconstruction and explicit
data regeneration. The ISO and independently verified recovery pair were
already staged. The replacement started with empty data and the original
protected payload matched SHA-256
`a010c85f49ea9ea3f7f438708db13c45b477cb3a95617646719a4c5b2ff77234`.
The instance UUID and both filesystem GUIDs changed.

The revoked writer failed before shutdown with no pending or latest receipt.
The new writer completed capture and the witness verified the result with
the original escrow. Restaging the source reproduced its exact persist
stream without data. Final health passed. Both VMs, their disks, the ISO
and the private provider directory with synthetic credentials were removed.

## Signed bindings after host loss

All four PR checks passed on `97138a0`. The next native test runner required
a [signed backup enrollment](BACKUPS.md#approve-a-host-binding). A synthetic
administrator signed exact runtime, binding and SSH pin digests outside the
VM. Two successive single-disk installations used the same release and
repository with distinct UUIDs and new GUIDs for both volumes. A transient
agent timeout before source deletion required repeating the final source
health check. The source was confirmed absent before target creation.

| Replacement input | Observed result |
| --- | --- |
| Source registry with replacement signature | Rejected before SSH |
| Original signed source registry | Live identity mismatch before SSH |
| Replacement registry with source signature | Rejected before SSH |
| Approved replacement with revoked writer | Borg authentication failed, guest running, no pending or latest receipt |
| Approved replacement with new writer | Verified persist-only point, same-window retry transferred zero SSH bytes |

The original point replayed byte for byte after replacement. The guest
verified its original token and retained payload. Final inspection found
only root, persist and data disks with autostart disabled. Both VMs, the
ISO and private provider directory were removed.

The fleet fixture separately rejected validly signed stale filesystem
GUIDs, including a mismatch confined to excluded data. Changing runtime
bytes, the pinned SSH host file or the administrator key failed before
shutdown. These tests exercise local authorization. They do not establish
pin provenance, index freshness or exclusive ownership after a partition.

## Recovery release rehearsal

All four hosted jobs passed on `883bdc6`. The subsequent fleet check used
real restricted SSH, Borg and escrow with simulated Incus, ZFS and guest
health. After verifying both historical and replacement recovery points,
the fixture [rehearsed explicit release](BACKUPS.md#rehearse-release-after-recovery).
The old UUID came from the original signed manifest. The replacement had
a fresh UUID, two fresh filesystem GUIDs and a new restricted writer.

An unreachable prior owner, missing writer revocation, unrelated origin,
mismatched receipt, expired lease, substituted witness signature,
duplicate guest identity and failed health check all blocked release
before shutdown. The approved case finished online with autostart enabled.
A repeated request failed.

| Simulated interruption | Guest state at inspection | Autostart |
| --- | --- | --- |
| Stop completed but command reported failure | Stopped, no NIC | Off |
| NIC attached but command reported failure | Stopped with NIC | Off |
| Start failed | Stopped with NIC | Off |
| Autostart update failed | Running with NIC | Off |

Every interrupted operation blocked backup and release. For all three cases
where the NIC had returned, acknowledging the incident and restoring the
fence still could not reuse the spent point. No real network release,
physical power fencing or independent ownership service was tested.
The witness and administrator were synthetic keys on the same machine.

## Interrupted two-volume receive

All four hosted checks passed on `2ed855e`. The next administrator build
ran the [partial receive drill](tests/native-resume.py) on a fresh
networkless VM after deleting the source. The native runner captured
8 MiB of random data and 2 MiB of random persistence with both roles
protected. A test witness verified and staged the original Borg point.

The drill constructed an interrupted import by receiving the complete
data stream and sending only 65,536 bytes of the persist stream to ZFS.
ZFS rejected the truncated input and left no persist dataset. An ordinary
receive, premature reconstruction, a concurrent resume and a resume with
an unexpected child all failed. The extra child was moved aside for
inspection. Resume retained the data filesystem GUID, imported persist
and verified both snapshot GUIDs. Both completed receive and completed
reconstruction rejected replay.

The new guest was stopped with only disk devices and autostart disabled.
After isolated startup, the original token passed and the two payload
hashes matched. The marker written after capture was absent. The old
binding and revoked writer failed. A new signed binding and replacement
writer produced another independently verified pair. The same-window
retry transferred zero SSH bytes. Restaging the first point reproduced
both streams byte for byte. The two VMs, ISO, provider and synthetic keys
were removed.

This tested a real short ZFS stream and recovery between filesystem
receives. It did not simulate a power loss during Incus volume population.

## Interrupted Incus volume population

All four hosted jobs passed on `aa9bbd5`. The next native drill repeated
the short ZFS receive and then forced a separate failure during Incus
volume population. On the fresh test installation the administrator
process had a 4 MiB per-file limit. The 2 MiB persist payload fit and
the 8 MiB data copy failed. Both temporary volumes were detached and
unmounted. Neither final volume name existed and the project had no guest.

The ordinary reconstruction command refused replay. Explicit
[resume-reference](ADMIN.md#reconstruct-the-offline-reference-fixture)
retained both temporary filesystem GUIDs, copied a new pair and created
a stopped guest with only disk devices. A second resume failed. After
isolated startup, the original credential passed and both payload hashes
matched. The post-capture marker was absent. The replacement completed
a witnessed backup and both original streams replayed byte for byte.
Cleanup removed the two disposable VMs, their disks, ISO and test provider.

This injected a copy error with normal unmount handling. It did not
simulate sudden power loss, a surviving child process or failure between
final volume renames. The retry costs another pair of volumes.

## Power loss between volume renames

All four hosted checks passed at `cf78f3d`. The subsequent
[publication drill](tests/native-publication.py) used two successive
single-disk test installations. After source deletion and witnessed
recovery, the fixture stopped its own administrator while the first
Incus rename completed. It checked the persisted GUIDs against the final
persist name and temporary data name. The controller checked the test
VM, disk and marker, forcibly powered off the VM and verified a different
boot ID on restart.

After restoring the volatile test inputs, changing the recorded data
GUID blocked publication. Both filesystems remained under their prior
names. Restoring the original record allowed the client to finish the
data rename. Both original filesystem GUIDs survived. A repeated resume
failed. The reconstructed guest was stopped, disk-only and excluded
from autostart. Its original token and both file hashes passed after
offline startup. The later marker was absent.

The replacement writer produced a fresh witnessed point. Replaying the
source yielded identical streams for both roles. Both VMs, disks, ISO
and synthetic provider were removed. This exercised a VM power cut
between completed operations. It did not interrupt Incus inside its
rename transaction or during image import, instance creation or attachment.

## Interrupted image import, guest creation and attachment

All four hosted checks passed at `17f7708`. The next
[reconstruction drill](tests/native-publication.py) used two networkless
installations, real Incus, ZFS and a witnessed two-volume Borg point.
It interrupted the administrator after successful image import and again
after guest creation, before the client processed each reply.

The initial build rejected the stopped guest because this Incus build
reports the Unix epoch for a never-started instance. Inspection showed
only the root disk, autostart off and the expected identity tags. The
corrected client continued on that same installation. It rejected a
substituted attempt ID before the first attachment. The controller checked
the stopped guest with persist attached and cut power to the disposable
host. The boot ID changed. After restoring the volatile inputs the client
rejected a changed UUID record before attaching data. The fixture then
interrupted the administrator after the data attachment. A final retry
validated both disks, retained the guest UUID and marked the point
complete. Replay failed.

The guest stayed stopped without a NIC until the separate offline test.
Its original credential and both payload hashes matched. The later marker
was absent. The replacement produced another verified backup. The original
streams replayed byte for byte. Both test VMs, disks, ISO and private
provider directory were removed. The drill covered lost command replies
and a VM power cut between attachments. It did not interrupt the internal
Incus database transactions or authorize network release.

## Native release on a private bridge

All four hosted checks passed on `758bf27`. A separate native run used
revision `758bf279ba88af3c4bbeb2d2f501956e25c510ea16a034b1ebdef8a6c20a6cd2`
and reference image `4e784ec584b663a3b19d4985031f837ff3584f2cdeb95f0ed9a2597eb5557793`.
After staging both streams and the image, the controller deleted the
source VM and installed a replacement from the ISO. It verified the
absence of the former VM name, UUID and root volume in the test project.
The replacement passed offline enrollment verification, both payload
comparisons and the absence check for a post-capture marker. SSH rejected
the retired key before shutdown. The replacement writer completed a
fresh backup. Repeating the same window transferred zero bytes. Both
original streams still matched on replay.

| Measurement | Source | Replacement |
| --- | --- | --- |
| Manifest SHA-256 | `f350ed35da30b491c26cce9d7ea84d9bcfa22afe3083836debfe5af05b4c66a2` | `216d81bbb0b6dc2c7c2a2a315f3a1ea4d12e99bcc5b8523c398b41d72e96e989` |
| Persist filesystem GUID | 5525780627211887130 | 6774022893735555389 |
| Data filesystem GUID | 9634461395928245495 | 3224579873506170423 |
| SSH bytes from / to VM | 289666036 / 289667844 | 10730582 / 289561854 |
| Sampled staging peak in bytes | 278597596 | 10610103 |
| Observed capture readiness gap in seconds | 2.344 | 2.451 |

Total restore time and release downtime were not measured. The 2 MiB
persist payload hashed to `c37c541dc7c58d09b2beac7ec194035f03114dc784097b770edc327643fda283`
and the 8 MiB data payload to `f3485ce798f4dd2023aba8ff4d2c21edd38adf2784f8d25463997734c2bb0a9d`
before backup, after reconstruction and after release.

The [native release drill](BACKUPS.md#rehearse-release-after-recovery)
rejected a missing bridge and an extra host interface before shutdown.
Both refusals left the guest running without NICs, autostart disabled
and no pending incident. With only loopback and an empty bridge present,
release attached eth0, started the container, enabled autostart and
recorded `online`. The bridge had one guest port and no uplink. A second
release was refused. The offline probe rejected the new NIC as designed.
Direct checks verified the active unit, mounts, readiness markers,
original token and both payloads. Cleanup removed both VMs, the ISO
and private scratch directory.

Two keys on one synthetic controller signed the permit. This test cannot
prove independent custody, physical fencing, termination of active writer
sessions or replay protection after host loss.

## Limits and remaining gates

The drill invoked the scheduling command directly. Inventory installation,
writer materialization and witness signing were test setup. The replacement
grant still required the administrative ledger. This was a separate test
repository on the development machine, without hosted storage or a production
signer. The reference guest had no external connectivity. The protected-data test
build preceded a retention prefix and diagnostic cleanup. The final local
contract checks compile the updated build.

Measure production-sized staging and recovery under realistic load.
Qualify independent publication, ownership
fencing, interrupted recovery and network release before rollout. Further
gates include hosted provider acceptance, physical hardware, release
signing, real service qualification and explicit cutover approval.

## Artifact matrix selection

All four hosted checks passed on `e14109f`. The next workflow's planning
step ran locally on archived trees with one Nix evaluator at a time.
These are single local planning measurements, excluding builds, checkout
and runner startup.

| Comparison | Selected artifact jobs | Planning time |
| --- | --- | --- |
| Bootstrap main `0848a56` to the proposed contracts with a synthetic host budget change | gateway, incus, reference | 15.8 s |
| `e14109f` to the planner change with a test guest allocation reduced from 4096 to 3840 MiB | none | 31.3 s |
| `e14109f` to the planner change with a gateway-only file added to its system closure | gateway | 32.0 s |

The allocation edit changed the compiled inventory digest. The version
check exercised synthetic production image changes with and without a
bump, a test-only inspection change, missing versions, removal and
regression. Hosted empty-matrix behavior and cold versus warm cache
performance remain unmeasured.

## Signed cache rehearsal

All four hosted checks passed on `72481e3`. On the development guest a
forced single-core rebuild of `provision` with dependencies present took
32.781 seconds. A separate [local cache test](tests/cache.py) published
the closure in 0.408 seconds and substituted all 27 paths into an empty
store in 0.334 seconds. It then verified content and signatures recursively
and compared the complete path set with the original. Verification time
is outside the substitution measurement.

Separate stores rejected the wrong public key, an unsigned root and a
truncated archive. Requesting the lab executor variant was a cache miss.
The rehearsal uses synthetic keys and a local file cache. It measures
neither a fully cold dependency build nor transfer between hosted runners.
No shared signer, external cache or release authorization was enabled.

## Artifact identity

All four hosted checks passed on `2e1d9a1`. With the subsequent inspection
changes, independent local hashing reproduced both ISO digests, both
compressed container member digests and the Incus fingerprint. The check
outputs each directly referenced the exact closure and distribution
artifact in the Nix store.

| Target | ISO SHA-256 or Incus fingerprint |
| --- | --- |
| gateway | `07b026aaf72bd63c9de2b6745c40e115e2b6cca3dc4d23f669ce48e83576ea30` |
| incus | `53cc79acd4efe891b94fdbc3e0a119bcde6a37afb43a95c5eec8a9fe585a81d8` |
| reference | `4e784ec584b663a3b19d4985031f837ff3584f2cdeb95f0ed9a2597eb5557793` |

The reference fingerprint matched the earlier paired reboot drill. Local
execution of the summary step rejected a crossed target, mismatched commit
and missing fingerprint. This check inspected the current host media
offline. It did not boot either ISO or sign or promote any artifact.

## Upgrade holds and release eligibility

All four hosted checks passed on `7752b2a`. The subsequent local lifecycle
check used disposable dual signatures. A patch upgrade succeeded. A minor
upgrade succeeded under minor policy and failed under patch policy. Manual
policy, major upgrade, downgrade and the legacy repository were rejected
before guest commands.

The fixture applied a hold twice, queried a sibling without creating
state, rejected a concurrent unhold under the deployment lock and refused
a dangling hold symlink. While held, a fresh upgrade created no operation
journal and issued no guest commands. Scheduled capture still succeeded
against local encrypted Borg. Removing the hold twice allowed the approved
upgrade. A hold blocked a PreBackup retry. A PostBackup retry completed
under renewed signatures with exactly one rebuild and retained the hold.

These tests use simulated Incus and ZFS. They exercise local admission
for a specific transition. Release selection, replacement-host hold
transfer and production activation remain outside this gate.

## Advisory release selection

All four hosted checks passed on `5509175`. The subsequent lifecycle
fixture signed a synthetic release history for an installed 1.0.0 guest.
The same history yielded 1.0.10 under patch policy, 1.1.0 under minor
policy and no selection under manual policy. The selector skipped 2.0.0.
A hold suppressed selection while recording generation 3. After the hold
cleared, withdrawal of 1.0.10 left backport 1.0.2 eligible.

The test rejected the wrong signing role, foreign repository or service,
invalid time windows, installed image mismatch, duplicate version,
inventory drift, replay, conflicting generations, rescinded withdrawal,
history truncation and rewritten pins. Rejected reads preserved the last
checkpoint. An identical read preserved its inode. Selection created no
transition journal and issued no guest stop.

The test used real SSH signatures with simulated Incus and ZFS state.
The local publisher input is independent of CI inspection receipts.
No release signing infrastructure or autonomous execution was enabled.

## Release reauthorization during upgrade

All four hosted checks passed on `f4c761a`. The subsequent lifecycle
fixture exercised the transition gate with disposable SSH signatures and
simulated Incus, ZFS and backup timing. Missing release history and an
already superseded plan failed before a transition journal was created.
A signed withdrawal during capture or under the backup lock kept the
original guest online without a stop. Removing the checkpoint during
capture blocked progress and retry.

A withdrawal during shutdown snapshots left the guest stopped and fenced
in Capturing without rebuilding. A withdrawal during the final isolated
stop left the new root stopped and fenced in Releasing. A newer patch
published after fencing without withdrawing the selected image allowed
the original transition to commit. These checks use local signed files.
They do not measure remote distribution latency or prove CI provenance.

## Pre-fencing cancellation

All four hosted checks passed on `5eb019e`. In the subsequent lifecycle
fixture, removing the synthetic writer interrupted generation 4 during
PreBackup. Restoring the writer alone left scheduled capture blocked.
Cancellation failed with a wrong binding, a busy instance lock, a pending
backup incident, changed live fingerprint and a different signed plan.
The journal remained byte-identical after these failures.

The matching expired dual-signed plan could identify the operation for
cancellation while execution remained blocked. Only the journal phase
changed. The guest stayed online and an existing hold remained set.
Renewing the cancelled generation failed. Scheduled capture succeeded
against local encrypted Borg and generation 5 completed rotation and
escrow recovery. Separate withdrawal cases refused cancellation after
fencing and during release. These tests simulated Incus and ZFS.

## Independent build evidence

All four hosted checks passed on `4312ed0`. Locally the simulated
lifecycle executor accepted the inspected reference image from that tree,
fingerprint `4e784ec584b663a3b19d4985031f837ff3584f2cdeb95f0ed9a2597eb5557793`.
The fixture's `--inspection` mode used the actual check output with the
job summary fields, added synthetic version 1.0.1 and signed the result
with a disposable builder key. Incus and ZFS were simulated.

The lifecycle check rejected missing evidence, a publisher signature,
an overlapping builder pin, a different service, revision, version or
fingerprint, an invalid store path and a modified signed document. Loss
of the signature after fencing left the guest stopped and disconnected
before root replacement. No protected signer, release publication or
production keys were used.

## Reference inspection in the artifact job

All four hosted checks passed on `8bd31ff`. In a local rehearsal against
that revision the planner selected only the reference job when its
verification package changed. The job's summary step compared the receipt
with the Nix check output, recomputed both component hashes and verified
fingerprint `4e784ec584b663a3b19d4985031f837ff3584f2cdeb95f0ed9a2597eb5557793`.
The Rust executor accepted the fixture's disposable signature in a
simulated rotation.

Changing the enriched receipt alone failed the comparison. Changing
both input records to agree on an incorrect metadata hash, rootfs hash
or combined fingerprint failed independent hashing in each case. These
tests used the original compressed store files. The fixture did not boot
the guest, upload the image or issue a trusted build signature.

## Rotation capture freshness

All four checks passed on `d26bd1e`. The [hosted reference job](https://github.com/NicholasBehr/infrastructure/actions/runs/52925563813/job/163860796598)
reported verified fingerprint `4e784ec584b663a3b19d4985031f837ff3584f2cdeb95f0ed9a2597eb5557793`.

The next local lifecycle test completed pre-upgrade and isolated
post-upgrade capture with the real backup runner and encrypted local
Borg. Both cleaned receipts contained the operation binding. Under the
instance lock, the runner rejected the prior point's digest, a digest
computed with one extra byte, the wrong operation binding and reuse of
the correct post-upgrade receipt after network release. None created a
new incident marker. Escrow recovery verified both recovery pairs.

A simulated runner also returned empty and duplicate receipt output.
Both failures left the original guest online before lock handoff.
Incus and ZFS were simulated throughout this lifecycle test.

## Scheduled backup journal integrity

All four hosted checks passed on `5f2e6a3`. A fresh single-disk Incus
test VM booted from the installed system, paired, rebooted and retained
its checkpoint and reference guest UUID. The guest had no NIC. The new
runner captured the same reference image as above and both protected
volumes to a disposable SSH Borg provider. Independent escrow verification
covered the image and the 2,151,456-byte persist and 8,456,776-byte data
streams. Both live payload hashes still matched after capture.

The controller sent 289,681,676 bytes and received 289,645,684 bytes in
18.79 seconds. The sampled staging peak was 278,597,596 bytes. Fifteen
of 140 readiness probes failed within a 2.104-second interval. A repeat
in the same window transferred zero SSH bytes.

Appending a space to the cleaned journal caused the next scheduled run
to fail with `capture receipt changed`. The guest boot ID stayed constant,
with no pending incident or writer left behind. Restoring the original
bytes allowed another zero-transfer repeat. The VM, ISO and private
provider directory were removed. This drill covered scheduled capture.
The online rotation handoff still needs native qualification.

## Retention across scheduled and rotation captures

All four hosted checks passed on `575da59`. The next local lifecycle
test used encrypted local Borg with simulated Incus and ZFS. With
`last = 1`, a scheduled capture followed by a complete rotation kept
the scheduled point, both rotation points and both referenced images.
A one-byte change to the scheduled journal blocked the advisory report
without emitting a partial plan. Restoring the bytes reproduced the plan.

After the fixture expanded the protected set and captured the stopped
guest, only the earlier scheduled point entered review. Both rotation
points and the new two-volume point remained protected. No archive was
deleted or compacted.

## Native locked freshness

All four hosted checks passed on `3d5375a`. A new single-disk Incus test
VM paired and rebooted with an isolated reference container. Its scheduled
capture took 18.654 seconds over disposable SSH Borg. The controller sent
289,685,920 bytes and received 289,645,316 bytes. The sampled staging peak
was 278,597,596 bytes. Fifteen of 138 readiness probes failed within a
2.108-second interval. Independent verification covered the image and
both ZFS streams. The same-window repeat transferred zero SSH bytes.

[The lab test](tests/native-freshness.py) accepted the exact journal
digest and capture time, rejected a different digest and rejected a
minimum timestamp one nanosecond later. The kernel showed the verifier
waiting on the instance lock. The test changed one byte by appending a
space while holding that lock. After acquiring it the verifier refused
the changed receipt. Restoring the original bytes passed. The guest boot
ID stayed constant and no incident or writer remained.

The lab executable rejected rotation. Signed withdrawal and replay
rejection passed with the guest running. The VM, ISO and private provider
directory were removed. This proves the shared freshness checks on an
isolated scheduled capture. The signed online rotation and re-executed
worker still require a native drill.

## Native signed selection

All four hosted checks passed on `2a9fa10`. The first lab run gave both
images the same revision. Selection correctly returned no candidate even
with an increased version. The offline credential probe also refused to
run after eth0 attachment. The repeat verified the credential before
attachment and used a fresh host with a new release history.

The installed 1.0.0 image used revision `2a9fa10`. The inspected lab
candidate at `3c1e0cc` used test version 1.0.1 and fingerprint
`ca5a345baf72dab77a95e76e808548fc5e75f2c5d10a2f0ee7ca7c6be5bb8551`.
The controller independently hashed both compressed files and their
concatenation. The runner and candidate check derivations evaluated at
the candidate commit matched the outputs used by the drill.

After pairing and reboot, the scheduled Borg capture took 16.801 seconds.
The controller sent 289,679,684 bytes and received 289,661,464 bytes.
Fourteen of 123 readiness probes failed within a 2.037-second interval.
The sampled staging peak was 278,597,596 bytes. Escrow verification passed
and a repeat transferred zero SSH bytes.

The networkless VM hosted demo on an otherwise empty unaddressed bridge.
The native selector rejected production namespaces for both index and
build signatures made with synthetic keys. It selected the signed test
candidate twice, returned no candidate after withdrawal and rejected
replay of generation one. Guest configuration, devices, status and both
payload hashes stayed unchanged. Both VMs, ISOs and private providers
were removed. Candidate import, signed execution and root replacement
remain separate native gates.
