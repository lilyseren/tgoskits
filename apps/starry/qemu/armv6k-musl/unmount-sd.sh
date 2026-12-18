#!/bin/sh
set -eu
if mountpoint -q /mnt/rootfs; then
    echo "Unmount the rootfs first with ./unmount-rootfs.sh" >&2; exit 1
fi
sync
if mountpoint -q /sdcard; then umount /sdcard; fi
echo "SD unmounted."
