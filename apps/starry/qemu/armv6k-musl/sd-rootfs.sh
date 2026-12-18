#!/bin/sh
set -eu
mode=${1:-ro}
source=${2:-/sdcard/starryos/rootfs.img}
case "$mode" in ro|rw) ;; *) echo "Usage: sd-rootfs.sh [ro|rw] [image-or-partition]" >&2; exit 1 ;; esac
# Use helpers from the bootstrap root, even when invoked through PATH.
case "$source" in
    /sdcard/*) /root/mount-sd.sh "" "$mode" ;;
esac
/root/mount-rootfs.sh "$source" "$mode"
if /root/rootfs-shell.sh; then
    echo "Returned to the bootstrap terminal."
else
    result=$?
    echo "Rootfs shell failed ($result); bootstrap root is retained." >&2
    echo "Run ./unmount-rootfs.sh to release prepared mounts." >&2
    exit "$result"
fi
echo "Run ./unmount-rootfs.sh then ./unmount-sd.sh before removing the card."
