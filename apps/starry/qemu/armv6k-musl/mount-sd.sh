#!/bin/sh
set -eu
source=${1:-}
mode=${2:-ro}
case "$mode" in ro|rw) ;; *) echo "Mode must be ro or rw" >&2; exit 1 ;; esac
# Reuse an existing FAT mount only if its policy and requested source agree.
if mountpoint -q /sdcard; then
    while read -r device target type options rest; do
        [ "$target" = /sdcard ] || continue
        case "$type" in vfat|fat32) ;; *) echo "/sdcard is not a FAT mount" >&2; exit 1 ;; esac
        if [ -n "$source" ] && [ "$device" != "$source" ]; then
            echo "/sdcard is already mounted from $device" >&2; exit 1
        fi
        case ",$options," in
            *,"$mode",*) printf 'Reusing SD mounted %s at /sdcard\n' "$mode"; exit 0 ;;
            *) echo "/sdcard has a different access mode; unmount it first" >&2; exit 1 ;;
        esac
    done < /proc/mounts
    echo "Cannot identify the existing /sdcard mount" >&2; exit 1
fi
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
