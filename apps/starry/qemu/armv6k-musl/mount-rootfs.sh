#!/bin/sh
set -eu
image=${1:-/sdcard/starryos/rootfs.img}
mode=${2:-ro}
case "$mode" in ro|rw) ;; *) echo "Mode must be ro or rw" >&2; exit 1 ;; esac
if [ ! -f "$image" ]; then echo "Rootfs image missing: $image" >&2; exit 1; fi
mkdir -p /mnt/rootfs
mount -t ext4 -o "loop,$mode" "$image" /mnt/rootfs
printf 'Rootfs image mounted %s at /mnt/rootfs\n' "$mode"
ls /mnt/rootfs
