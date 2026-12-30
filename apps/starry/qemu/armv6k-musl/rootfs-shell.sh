#!/bin/sh
set -eu
root=${1:-/mnt/rootfs}
root=$(CDPATH= cd "$root" && pwd -P)
case "$root" in /mnt/*) ;; *) echo "Rootfs must be mounted below /mnt" >&2; exit 1 ;; esac
if ! mountpoint -q "$root"; then
    echo "Rootfs mount not recognized: $root; use ./mount-rootfs.sh first" >&2
    exit 1
fi
if [ ! -x "$root/bin/bash" ]; then
    echo "Rootfs Bash missing or not executable: $root/bin/bash" >&2
    exit 1
fi
for name in dev proc sys sdcard; do
    if [ ! -d "$root/$name" ]; then echo "Rootfs directory missing: /$name" >&2; exit 1; fi
    if ! mountpoint -q "$root/$name"; then mount --bind "/$name" "$root/$name"; fi
done
if ! mountpoint -q "$root/tmp"; then
    # Share frontend calibration exports and temporary files with this shell.
    mount --bind /tmp "$root/tmp"
    chmod 1777 "$root/tmp"
fi
if [ -x /etc/desktop.sh ] && [ "${STARRY_PARTITION_READY:-0}" = 1 ]; then
    tools=/tmp/starry-tools
    mkdir -p "$tools"
    chmod 700 "$tools"
    # Preserve the initramfs's relative BusyBox links in one process.
    cp -df /bin/busybox /bin/starry-stat /bin/cat /bin/chmod /bin/mkdir /bin/mount /bin/mountpoint \
        /bin/umount /bin/sync /bin/tail /bin/cp /bin/fsync /bin/cmp /bin/grep /bin/sleep /bin/rm \
        /etc/gui-shell /etc/gui-terminal /etc/gui.rc /etc/desktop.rc /etc/desktop.sh \
        /etc/weston.ini /etc/fbdev-backend.so "$tools/"
    if [ -x /etc/python3 ]; then
        cp /etc/python3 "$tools/python3"
    fi
    if [ -r /proc/boot_observer ]; then
        cat /proc/boot_observer | tee -a "$root/root/boot-observer.log"
    fi
    echo 'Entering writable rootfs Bash. Start the desktop with ./weston.sh'
    rc=0
    read -r STARRY_CHROOT_START unused < /proc/uptime || STARRY_CHROOT_START=unknown
    export STARRY_CHROOT_START
    STARRY_SD_ROOTFS=1 HOME=/root SHELL=/bin/bash HISTFILE=/tmp/rootfs-history \
        chroot "$root" /bin/bash --noprofile --rcfile /tmp/starry-tools/desktop.rc -i || rc=$?
    if [ "$rc" = 85 ] && [ -f "$tools/request" ]; then
        action=$(cat "$tools/request")
        rm -f "$tools/request"
        exec /etc/power.sh "$action"
    fi
    exit "$rc"
fi
if [ -x /etc/weston-sd-log.sh ] && [ "${STARRY_PARTITION_READY:-0}" = 1 ]; then
    /etc/weston-sd-log.sh "$root" || echo 'SD LOG FAILED; inspect /tmp in RAM before reboot.' >&2
fi
printf 'Entering SD rootfs; exit returns to the original terminal.\n'
printf 'Prepared mounts remain until ./unmount-rootfs.sh is run.\n'
STARRY_SD_ROOTFS=1 HOME=/root SHELL=/bin/bash HISTFILE=/tmp/rootfs-history PS1='rootfs:\w# ' exec chroot "$root" /bin/sh -c 'cd /root && exec /bin/bash --noprofile -i'
