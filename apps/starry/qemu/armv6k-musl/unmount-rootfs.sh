#!/bin/sh
set -eu
root=${1:-/mnt/rootfs}
root=$(CDPATH= cd "$root" && pwd -P)
case "$root" in /mnt/*) ;; *) echo "Rootfs must be mounted below /mnt" >&2; exit 1 ;; esac
# Never force or lazily detach a busy filesystem. Flush and propagate errors.
sync
for name in tmp sdcard sys proc dev; do
    if mountpoint -q "$root/$name"; then umount "$root/$name"; fi
done
if mountpoint -q "$root"; then umount "$root"; fi
printf 'Rootfs unmounted; /sdcard remains mounted.\n'
