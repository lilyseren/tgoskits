#!/bin/sh
# Invoked by the bundled static shell. Keep the partition's launcher intact.
set -eu
read -r launch_start unused < /proc/uptime || launch_start=unknown
tools=/tmp/starry-tools
export PATH="$tools:/bin:/usr/bin:/sbin:/usr/sbin"
bind=/sys/class/vtconsole/vtcon1/bind
[ "$(cat "$bind")" = 1 ] || { echo 'Console already released.' >&2; exit 1; }
saved=$("$tools/busybox" stty -g)
logs=/root/weston-logs
export XDG_RUNTIME_DIR=/tmp/weston-runtime XDG_CACHE_HOME=/tmp/starry-cache
export WESTON_MODULE_MAP=fbdev-backend.so=$tools/fbdev-backend.so STARRY_DEFER_CONSOLE=1
mkdir -p "$logs" "$XDG_RUNTIME_DIR" "$XDG_CACHE_HOME/fontconfig"
chmod 700 "$XDG_RUNTIME_DIR"
mkdir "$tools/running" || { echo 'Weston launch already active.' >&2; exit 1; }
child=
reader=
ticker=
cleanup() {
    trap - EXIT INT TERM HUP
    for pid in "$child" "$reader" "$ticker"; do
        if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || :; wait "$pid" 2>/dev/null || :; fi
    done
    # Only signal shells registered by this launch, verifying their rcfile.
    for record in "$tools"/running/bash-*; do
        [ -f "$record" ] || continue
        pid=$(cat "$record")
        case "$pid" in ''|*[!0-9]*) continue ;; esac
        if "$tools/busybox" tr '\000' '\n' < "/proc/$pid/cmdline" | grep -qx /tmp/starry-tools/gui.rc; then
            kill -HUP "$pid" 2>/dev/null || :
        fi
        rm -f "$record"
    done
    rm -f "$tools/running/compositor" "$tools/running/action"
    "$tools/busybox" stty "$saved" || echo 'TTY restore failed' >&2
    printf '1\n' > "$bind"
    "$tools/busybox" rmdir "$tools/running"
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP
rm -f "$XDG_RUNTIME_DIR/pointer"
: > "$logs/weston.log"
: > "$logs/weston-clients.log"
{
    printf 'mount_start=%s mount_done=%s chroot_start=%s bash_ready=%s launch_start=%s\n' \
        "${STARRY_MOUNT_START:-unknown}" "${STARRY_MOUNT_DONE:-unknown}" \
        "${STARRY_CHROOT_START:-unknown}" "${STARRY_BASH_READY:-unknown}" "$launch_start"
    cat /proc/uptime
} > "$logs/startup.txt"
"$tools/busybox" stty -a >> "$logs/startup.txt"
echo "Starting Weston. Logs in $logs. Ctrl+Alt+Q to return."
tail -f "$logs/weston.log" "$logs/weston-clients.log" &
reader=$!
(
    while sleep 10; do
        [ "$(cat "$bind")" = 1 ] || break
        printf 'Waiting for first frame. Uptime: '
        cat /proc/uptime
    done
) &
ticker=$!
exec 3<&0
/usr/bin/weston --backend=fbdev --renderer=pixman --config="$tools/weston.ini" \
    --log="$logs/weston.log" "$@" <&3 3<&- >"$logs/weston-clients.log" 2>&1 &
child=$!
echo "$child" > "$tools/running/compositor"
exec 3<&-
rc=0
wait "$child" || rc=$?
child=
action=
if [ -f "$tools/running/action" ]; then action=$(cat "$tools/running/action"); fi
cleanup
echo "Weston exit $rc. Saving logs."
echo "exit=$rc" >> "$logs/startup.txt"
cat /proc/uptime >> "$logs/startup.txt"
if [ -r /proc/boot_observer ]; then cat /proc/boot_observer >> "$logs/startup.txt"; fi
"$tools/busybox" stty -a >> "$logs/startup.txt"
sync
device=/dev/mmcblk0p1
dest=/tmp/weston-export
mkdir -p "$dest"
if mountpoint -q "$dest" || grep -q "^$device " /proc/mounts; then
    echo "FAT in use, logs retained in $logs" >&2
    exit 1
fi
mount -t vfat -o rw "$device" "$dest"
trap 'umount "$dest" || echo "FAT still mounted" >&2' EXIT
trap 'exit 1' HUP INT TERM
dir=$dest/starryos/weston
mkdir -p "$dir"
for name in startup.txt weston.log weston-clients.log; do
    cp "$logs/$name" "$dir/$name"
    fsync "$dir/$name"
    cmp "$logs/$name" "$dir/$name"
done
sync
umount "$dest"
trap - EXIT HUP INT TERM
echo 'SD LOG SAVED: /starryos/weston (unmounted)'
case "$action" in
    poweroff|reboot) echo "$action" > "$tools/request"; exit 85 ;;
esac
exit "$rc"
