#!/bin/sh
set -eu
mode=${1:-ro}
source=${2:-/sdcard/starryos/rootfs.img}
policy=${3:-manual}
case "$mode" in ro|rw) ;; *) echo "Usage: sd-rootfs.sh [ro|rw] [image-or-partition]" >&2; exit 1 ;; esac
# Use helpers from the bootstrap root, even when invoked through PATH.
case "$policy" in
    starry-partition)
        if [ ! -b "$source" ]; then
            echo "Expected a block device at $source; no image fallback." >&2
            exit 1
        fi
        read -r STARRY_MOUNT_START unused < /proc/uptime || STARRY_MOUNT_START=unknown
        export STARRY_MOUNT_START
        if [ -r /proc/boot_block_io ] &&
           read -r disk reads sectors rest < /proc/boot_block_io && [ "$disk" = 0 ]; then
            export STARRY_START_READS="$reads" STARRY_START_SECTORS="$sectors"
        fi
        mkdir -p /sdcard
        printf 'Direct ext4 rootfs: %s (checking identity)\n' "$source"
        ;;
    manual)
        case "$source" in
            /sdcard/*) /root/mount-sd.sh "" "$mode" ;;
        esac
        ;;
    *) echo "Unknown rootfs policy: $policy" >&2; exit 1 ;;
esac
initial=$mode
if [ "$policy" = starry-partition ]; then initial=ro; fi
/root/mount-rootfs.sh "$source" "$initial"
if [ "$policy" = starry-partition ]; then
    # Reject an unrelated partition before starting programs from it.
    if ! grep -qx 'ID=starryos' /mnt/rootfs/etc/os-release ||
       ! grep -qx 'BUILD_ID="arm11-glibc"' /mnt/rootfs/etc/os-release; then
        echo "Unexpected rootfs on $source; refusing chroot." >&2
        umount /mnt/rootfs
        exit 1
    fi
    if [ "$mode" = rw ]; then
        umount /mnt/rootfs
        /root/mount-rootfs.sh "$source" rw
    fi
    read -r STARRY_MOUNT_DONE unused < /proc/uptime || STARRY_MOUNT_DONE=unknown
    export STARRY_MOUNT_DONE STARRY_PARTITION_READY=1
fi
if /root/rootfs-shell.sh; then
    echo "Returned to the bootstrap terminal."
else
    result=$?
    echo "Rootfs shell failed ($result); bootstrap root is retained." >&2
    echo "Run ./unmount-rootfs.sh to release prepared mounts." >&2
    exit "$result"
fi
echo "Run ./unmount-rootfs.sh then ./unmount-sd.sh before removing the card."
