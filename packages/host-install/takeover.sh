#!/bin/sh
# Run from the verified bundle on the disposable source OS.
set -eu
[ "$#" -eq 1 ] || exit 2
case "$1" in --boot-installer|--boot-unattended) ;; *) exit 2;; esac
[ "$(id -u)" = 0 ] && [ "$(uname -m)" = x86_64 ] && [ -d /sys/firmware/efi ] || exit 1
case "$(systemd-detect-virt --vm)" in kvm|qemu) ;; *) exit 1;; esac
[ "$(cat /sys/kernel/kexec_loaded)" = 0 ] || exit 1
[ "$(cat /proc/sys/kernel/kexec_load_disabled)" = 0 ] || exit 1
sha256sum -c SHA256SUMS
[ -f plan.json ] && [ ! -L plan.json ] && [ "$(wc -c <plan.json)" -le 16384 ] || exit 1
umask 077
stage=$(mktemp -d ./handoff.XXXXXXXX)
image=$stage/initrd
trap 'rm -f "$image" "$stage/plan.json"; rmdir "$stage"' EXIT
size=$(./resolve "$stage/plan.json")
hash=$(sha256sum "$stage/plan.json")
hash=${hash%% *}
cat "$stage/plan.json"
printf '\nPlan SHA256 %s, disk bytes %s\n' "$hash" "$size"
cp initrd "$image"
# The kernel accepts concatenated archives at four-byte boundaries.
truncate -s %4 "$image"
(cd "$stage" && printf '%s\n' plan.json | cpio -o -H newc) >> "$image"
mode=
if [ "$1" = --boot-unattended ]; then
  mode=" infrastructure.erase=$hash"
fi
kexec --load ./kernel --initrd="$image" --command-line="$(cat cmdline) infrastructure.plan=$hash:$size$mode"
systemctl kexec
