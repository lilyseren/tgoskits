#!/bin/sh
set -eu
root=${1:-/mnt/rootfs}
root=$(CDPATH= cd "$root" && pwd -P)
case "$root" in /mnt/*) ;; *) echo "Rootfs must be mounted below /mnt" >&2; exit 1 ;; esac
if ! mountpoint -q "$root" || [ ! -x "$root/bin/bash" ]; then
    echo "Mount the rootfs image first with ./mount-rootfs.sh" >&2
    exit 1
fi
for name in dev proc sys sdcard; do
    if [ ! -d "$root/$name" ]; then echo "Rootfs directory missing: /$name" >&2; exit 1; fi
    if ! mountpoint -q "$root/$name"; then mount --bind "/$name" "$root/$name"; fi
done
if ! mountpoint -q "$root/tmp"; then
    mount -t tmpfs tmpfs "$root/tmp"
    chmod 1777 "$root/tmp"
fi
printf 'Entering SD rootfs; exit returns to the original terminal.\n'
printf 'Prepared mounts remain until ./unmount-rootfs.sh is run.\n'
STARRY_SD_ROOTFS=1 HOME=/root SHELL=/bin/bash HISTFILE=/tmp/rootfs-history PS1='rootfs:\w# ' exec chroot "$root" /bin/sh -c 'cd /root && exec /bin/bash --noprofile -i'
