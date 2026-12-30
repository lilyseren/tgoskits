#!/bin/sh
set -eu
source=${1:-/sdcard/starryos/rootfs.img}
mode=${2:-ro}
case "$mode" in ro|rw) ;; *) echo "Mode must be ro or rw" >&2; exit 1 ;; esac
if mountpoint -q /mnt/rootfs; then
    echo "Rootfs is already mounted; use ./rootfs-shell.sh or unmount it first" >&2
    exit 1
fi
if [ -b "$source" ]; then
    options=$mode
elif [ -f "$source" ]; then
    options=loop,$mode
else
    echo "Rootfs image or block device missing: $source" >&2; exit 1
fi
mkdir -p /mnt/rootfs
# BusyBox otherwise retries a failed writable mount read-only and reports
# success, leaving the shell and the desktop logger on a read-only volume.
if [ "$mode" = rw ]; then
    mount -w -t ext4 -o "$options" "$source" /mnt/rootfs
else
    mount -t ext4 -o "$options" "$source" /mnt/rootfs
fi
printf 'Rootfs mounted %s at /mnt/rootfs from %s\n' "$mode" "$source"
ls /mnt/rootfs
