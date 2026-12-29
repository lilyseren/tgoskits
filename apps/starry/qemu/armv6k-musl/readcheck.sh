#!/bin/sh
# Do not execute code from the card. Check known library or firmware prefixes.
set -eu
echo 'V50 SD READCHECK - READ ONLY'
root=/mnt/rootfs
mkdir -p "$root"
if mountpoint -q "$root"; then echo 'Already mounted'; exit 1; fi
if mount -t ext4 -o ro /dev/mmcblk0p2 "$root"; then
    source=ext4
else
    echo 'P2 unavailable. Checking FAT read-only.'
    if mountpoint -q "$root"; then exit 1; fi
    mount -t vfat -o ro /dev/mmcblk0p1 "$root"
    source=fat
fi
trap 'umount "$root"' EXIT
trap 'exit 1' HUP INT TERM
if [ "$source" = ext4 ]; then
    grep -qx 'ID=starryos' "$root/etc/os-release"
    grep -qx 'BUILD_ID="arm11-glibc"' "$root/etc/os-release"
    dir=$root/usr/lib
    first=libcairo.so.2
    second=libfreetype.so.6
    hash_a=e5232946d427cf4fb75dbb39ce381ca6c56fd217244079d789fb65e6be5a2f4c
    hash_b=bd69a69e08bd06e82789022ef4c823115c13635c17e0e959332cbaca99937e07
else
    dir=$root/luma/payloads
    first=StarryOS-old3ds-p2-v48.firm
    second=StarryOS-old3ds-p2-v47.firm
    hash_a=d64d6406ab4208cb34e69c805f8e3708b4b747af5dbd42ac3bc6df6f0d00a307
    hash_b=2ff2f1fc5a7d3a5bec0837723fc854297c4c078fae8ea5b19bda42381efe2881
fi
echo "Source: $source 384 KiB per read"
umask 077
tmp=/tmp/readcheck-$$
mkdir "$tmp"
trap 'rm -f "$tmp/data"; rmdir "$tmp"; umount "$root"' EXIT
check() {
    printf '%s ' "$1"
    /bin/readcheck "$dir/$2" "$3" > "$tmp/data"
    actual=$(sha256sum "$tmp/data")
    if [ "${actual%% *}" != "$4" ]; then
        echo "HASH DIFF ${actual%% *}"
        return 1
    fi
    echo 'SHA OK'
}
check A1 "$first" 4 "$hash_a"
check B1 "$second" 64 "$hash_b"
check A2 "$first" 4 "$hash_a"
check B2 "$second" 64 "$hash_b"
rm -f "$tmp/data"
rmdir "$tmp"
trap - EXIT
umount "$root"
echo 'READCHECK OK - SD unmounted'
