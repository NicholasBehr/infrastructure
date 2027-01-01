#!/bin/sh
# Run from the verified bundle on the disposable source OS.
set -eu
[ "$#" -eq 1 ] && [ "$1" = --boot-installer ] || exit 2
[ "$(id -u)" = 0 ] && [ "$(uname -m)" = x86_64 ] && [ -d /sys/firmware/efi ] || exit 1
case "$(systemd-detect-virt --vm)" in kvm|qemu) ;; *) exit 1;; esac
[ "$(cat /sys/kernel/kexec_loaded)" = 0 ] || exit 1
[ "$(cat /proc/sys/kernel/kexec_load_disabled)" = 0 ] || exit 1
sha256sum -c SHA256SUMS
[ -f plan.json ] && [ ! -L plan.json ] && [ "$(wc -c <plan.json)" -le 16384 ] || exit 1
umask 077
image=$(mktemp ./initrd.XXXXXXXX)
trap 'rm -f "$image"' EXIT
cp initrd "$image"
# The kernel accepts concatenated archives at four-byte boundaries.
truncate -s %4 "$image"
printf '%s\n' plan.json | cpio -o -H newc >> "$image"
kexec --load ./kernel --initrd="$image" --command-line="$(cat cmdline)"
systemctl kexec
