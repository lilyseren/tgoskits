#!/bin/sh
# Run once in the prepared rootfs. Keep the FAT volume offline until Weston exits.
set -eu
root=$1
device=/dev/mmcblk0p1
dest=/mnt/weston-export
mkdir -p "$dest"
report=/tmp/startup.txt
snapshot() {
    printf '%s\n' "$1"
    cat /proc/uptime /proc/meminfo 2>/dev/null || :
    stty -a || :
}
snapshot before > "$report"
printf 'Weston SD diagnostic: starting automatically, no typing needed.\n'
rc=0
if [ -x /etc/weston-launch.sh ]; then
    export STARRY_WESTON_ROOT="$root"
    set -- /etc/weston-launch.sh
else
    set -- chroot "$root" /root/weston.sh
fi
HOME=/root SHELL=/bin/bash LC_ALL=C TERM=vt100 STARRY_SD_ROOTFS=1 \
    PATH=/bin:/usr/bin:/sbin:/usr/sbin "$@" \
    > /tmp/launcher.log 2>&1 || rc=$?
printf 'weston.sh exit=%s\n' "$rc" >> "$report"
snapshot after >> "$report"
printf 'Weston launcher exit %s. Saving logs; keep the card inserted.\n' "$rc"
[ -b "$device" ] || { echo "Missing $device" >&2; exit 1; }
if mountpoint -q "$dest" || grep -q "^$device " /proc/mounts; then
    echo 'Log device or mount point already in use.' >&2
    exit 1
fi
mount -t vfat -o rw "$device" "$dest"
trap 'umount "$dest" || echo "Log volume still mounted" >&2' EXIT
trap 'exit 1' HUP INT TERM
mkdir -p "$dest/starryos"
n=0
while [ "$n" -lt 100 ]; do
    dir="$dest/starryos/w40-$n"
    if [ ! -e "$dir" ]; then break; fi
    n=$((n+1))
done
[ "$n" -lt 100 ] || exit 1
mkdir "$dir"
for name in startup.txt launcher.log weston.log weston-clients.log; do
    if [ ! -f "/tmp/$name" ]; then
        printf 'Missing %s\n' "$name" >> "$dir/missing.txt"
        continue
    fi
    cp "/tmp/$name" "$dir/$name"
    fsync "$dir/$name"
    cmp "/tmp/$name" "$dir/$name"
done
sync
umount "$dest"
trap - EXIT HUP INT TERM
printf 'SD LOG SAVED: /starryos/w40-%s (unmounted)\n' "$n"
