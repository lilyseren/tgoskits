#!/bin/sh
set -eu
case "$1" in poweroff|reboot) ;; *) exit 2 ;; esac
echo "Preparing $1. Keep the card inserted."
if mountpoint -q /mnt/rootfs; then /root/unmount-rootfs.sh; fi
if mountpoint -q /sdcard; then /root/unmount-sd.sh; fi
sync
echo "Filesystems released. Requesting $1."
exec /bin/busybox "$1" -f
