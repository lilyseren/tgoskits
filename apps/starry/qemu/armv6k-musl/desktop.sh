#!/bin/sh
# Invoked by the bundled static shell. Keep the partition's launcher intact.
set -eu
read -r launch_start unused < /proc/uptime || launch_start=unknown
tools=/tmp/starry-tools
export PATH="$tools:/bin:/usr/bin:/sbin:/usr/sbin"
bind=/sys/class/vtconsole/vtcon1/bind
[ "$(cat "$bind")" = 1 ] || { echo 'Console already released.' >&2; exit 1; }
saved=$("$tools/busybox" stty -g)
persist_logs=/root/weston-logs
logs=/tmp/weston-logs
# Record cumulative counters in RAM so sampling cannot generate SD traffic.
sample() {
    read -r stamp unused < /proc/uptime || stamp=unknown
    counters=unavailable
    if [ -r /proc/boot_block_io ]; then
        read -r counters < /proc/boot_block_io || counters=unavailable
    fi
    printf '%s %s %s\n' "$stamp" "$1" "$counters"
}
# Keep the block rows unchanged. CPU ticks cover currently visible tasks
# only and may fall when a process exits. Faults are system-wide.
profile() {
    sample "$1"
    free_pages=NA faults=NA user_ticks=NA sys_ticks=NA
    if [ -r /proc/vmstat ]; then
        while read -r field value rest; do
            case "$field" in
                nr_free_pages) free_pages=$value ;;
                pgfault) faults=$value ;;
            esac
        done < /proc/vmstat || :
    fi
    if [ -r /proc/stat ]; then
        read -r tag user_ticks nice sys_ticks rest < /proc/stat ||
            { user_ticks=NA; sys_ticks=NA; }
    fi
    printf '%s vm pgfault=%s free_pages=%s user=%s sys=%s\n' \
        "$stamp" "$faults" "$free_pages" "$user_ticks" "$sys_ticks"
}
export XDG_RUNTIME_DIR=/tmp/weston-runtime XDG_CACHE_HOME=/tmp/starry-cache
export WESTON_MODULE_MAP=fbdev-backend.so=$tools/fbdev-backend.so STARRY_DEFER_CONSOLE=1
mkdir -p "$logs" "$persist_logs" "$XDG_RUNTIME_DIR" "$XDG_CACHE_HOME/fontconfig"
chmod 700 "$XDG_RUNTIME_DIR"
mkdir "$tools/running" || { echo 'Weston launch already active.' >&2; exit 1; }
trace=$tools/running/timeline
profile launch > "$trace"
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
    rm -f "$trace"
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
    i=0
    while [ "$i" -lt 90 ]; do
        sleep 2
        i=$((i+1))
        state=
        read -r state < "$bind" || :
        if [ "$state" = 0 ]; then
            profile console_released >> "$trace"
            break
        fi
        profile waiting >> "$trace"
        if [ "$((i % 5))" = 0 ]; then
            printf 'Waiting for first frame. Uptime: '
            cat /proc/uptime
        fi
    done
) &
ticker=$!
profile exec >> "$trace"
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
if [ -n "$ticker" ]; then
    kill "$ticker" 2>/dev/null || :
    wait "$ticker" 2>/dev/null || :
    ticker=
fi
profile exited >> "$trace"
cat "$trace" >> "$logs/startup.txt"
cleanup
echo "Weston exit $rc. Saving logs."
echo "exit=$rc" >> "$logs/startup.txt"
cat /proc/uptime >> "$logs/startup.txt"
if [ -r /proc/boot_observer ]; then cat /proc/boot_observer >> "$logs/startup.txt"; fi
"$tools/busybox" stty -a >> "$logs/startup.txt"
# Flush the rootfs once. The FAT files are separately fsynced, checked
# and normally unmounted, so do not sync every mounted device a second time.
progress() {
    sample "$1" >> "$tools/export-times"
    printf 'Saving logs: %s (uptime %s)\n' "$1" "$stamp"
}
: > "$tools/export-times"
for name in weston.log weston-clients.log startup.txt; do
    cp "$logs/$name" "$persist_logs/$name"
done
progress sync_root
sync
progress mount_fat
device=/dev/mmcblk0p1
dest=/tmp/weston-export
mkdir -p "$dest"
if mountpoint -q "$dest" || grep -q "^$device " /proc/mounts; then
    echo "FAT in use, logs retained in $logs" >&2
    exit 1
fi
mount -w -t vfat -o rw "$device" "$dest"
trap 'umount "$dest" || echo "FAT still mounted" >&2' EXIT
trap 'exit 1' HUP INT TERM
dir=$dest/starryos/weston
mkdir -p "$dir"
for name in weston.log weston-clients.log startup.txt; do
    progress "$name"
    if [ "$name" = startup.txt ]; then
        cat "$tools/export-times" >> "$logs/startup.txt"
        cp "$logs/startup.txt" "$persist_logs/startup.txt"
        fsync "$persist_logs/startup.txt"
    fi
    # O_TRUNC frees the entire FAT chain before the first write. Reuse
    # existing clusters and trim any stale suffix only after a good copy.
    size=$("$tools/busybox" stat -c %s "$logs/$name")
    "$tools/busybox" dd if="$logs/$name" of="$dir/$name" bs=32k conv=notrunc status=none
    "$tools/busybox" truncate -s "$size" "$dir/$name"
    sample "$name.copied" >> "$tools/export-times"
    fsync "$dir/$name"
    sample "$name.synced" >> "$tools/export-times"
    cmp "$logs/$name" "$dir/$name"
done
progress unmount_fat
umount "$dest"
trap - EXIT HUP INT TERM
progress complete

echo 'SD LOG SAVED: /starryos/weston (unmounted)'
case "$action" in
    poweroff|reboot) echo "$action" > "$tools/request"; exit 85 ;;
esac
exit "$rc"
