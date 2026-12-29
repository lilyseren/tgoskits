#!/bin/sh
# Do not execute code from the card. Compare against the exact v37 image prefixes.
set -eu
echo 'V49 SD READCHECK - READ ONLY'
root=/mnt/rootfs
mkdir -p "$root"
if mountpoint -q "$root"; then echo 'Already mounted'; exit 1; fi
mount -t ext4 -o ro /dev/mmcblk0p2 "$root"
trap 'umount "$root"' EXIT
trap 'exit 1' HUP INT TERM
grep -qx 'ID=starryos' "$root/etc/os-release"
grep -qx 'BUILD_ID="arm11-glibc"' "$root/etc/os-release"
umask 077
tmp=/tmp/readcheck-$$
mkdir "$tmp"
trap 'rm -f "$tmp/data"; rmdir "$tmp"; umount "$root"' EXIT
check() {
    printf '%s ' "$1"
    /bin/readcheck "$root/usr/lib/$2" "$3" > "$tmp/data"
    actual=$(sha256sum "$tmp/data")
    if [ "${actual%% *}" != "$4" ]; then
        echo "HASH DIFF ${actual%% *}"
        return 1
    fi
    echo 'SHA OK'
}
cairo=e5232946d427cf4fb75dbb39ce381ca6c56fd217244079d789fb65e6be5a2f4c
font=bd69a69e08bd06e82789022ef4c823115c13635c17e0e959332cbaca99937e07
check A1 libcairo.so.2 4 "$cairo"
check B1 libfreetype.so.6 64 "$font"
check A2 libcairo.so.2 4 "$cairo"
check B2 libfreetype.so.6 64 "$font"
rm -f "$tmp/data"
rmdir "$tmp"
trap - EXIT
umount "$root"
echo 'READCHECK OK - SD unmounted'
