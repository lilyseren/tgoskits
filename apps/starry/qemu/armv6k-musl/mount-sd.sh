#!/bin/sh
set -eu
source=${1:-}
mode=${2:-ro}
case "$mode" in ro|rw) ;; *) echo "Mode must be ro or rw" >&2; exit 1 ;; esac
if [ -z "$source" ]; then
    if [ -b /dev/mmcblk0p1 ]; then source=/dev/mmcblk0p1
    elif [ -b /dev/mmcblk0 ]; then source=/dev/mmcblk0
    else echo "SD block device unavailable; inspect boot logs and /dev/mmcblk*" >&2; exit 1
    fi
fi
mkdir -p /sdcard
mount -t vfat -o "$mode" "$source" /sdcard
printf 'SD mounted %s at /sdcard from %s\n' "$mode" "$source"
ls /sdcard
