#!/bin/sh
# Run from the bootstrap shell after leaving the mounted partition shell.
set -eu
root=/mnt/rootfs
device=/dev/mmcblk0p1
dest=/tmp/bench-export
mountpoint -q "$root" && mountpoint -q "$root/tmp" &&
    grep -qx 'ID=starryos' "$root/etc/os-release" &&
    grep -qx 'BUILD_ID="arm11-glibc"' "$root/etc/os-release" ||
    { echo 'Expected mounted StarryOS and shared tmp. Exit rootfs Bash first.' >&2; exit 1; }
umask 077
ram=/tmp/starry-bench-$$
sd=/root/starry-bench-$$
mkdir "$ram"
mkdir "$root$sd" || { rmdir "$ram"; exit 1; }
cleanup() {
    for dir in "$ram" "$root$sd"; do
        rm -f "$dir/big" "$dir"/small[0-9] "$dir"/small1[01]
    done
    rm -f "$root$sd/bench" "$ram/ld-linux-armhf.so.3" "$ram/libc.so.6" \
        "$ram/libhistory.so.8" "$ram/libncurses.so.6" "$ram/libreadline.so.8"
    rm -f "$ram/bench" "$ram/bash" "$ram/native" "$ram/result"
    rmdir "$ram" "$root$sd"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
cp /bin/bench "$ram/bench"
cp /bin/bench "$root$sd/bench"
cp "$root/lib/ld-linux-armhf.so.3" "$root/lib/libc.so.6" "$root/usr/lib/libhistory.so.8" \
    "$root/usr/lib/libncurses.so.6" "$root/usr/lib/libreadline.so.8" "$ram/"
cp "$root/bin/bash" "$ram/bash"
sync
[ -x "$root$ram/bench" ] || { echo 'Shared tmp missing.' >&2; exit 1; }
log=/tmp/starry-bench.log
echo 'Benchmark running. Leave the SD card inserted.'
# Do not run a console reader or a pipe consumer during timed operations.
set +e
(
    set -e
    echo 'ARM32 bench v1, monotonic microseconds, buffered files'
    cat /proc/meminfo
    echo 'Testing bootstrap...' >&3
    cp /bin/bash "$ram/native"
    "$ram/bench" bootstrap "$ram" "$root$sd" "$ram/bench" "$ram/native" "$ram/ld-linux-armhf.so.3" "$root$sd/bench"
    echo 'Testing rootfs...' >&3
    cp "$root/bin/bash" "$ram/native"
    chroot "$root" "$ram/bench" rootfs "$ram" "$sd" "$ram/bench" "$ram/native" "$ram/ld-linux-armhf.so.3" "$sd/bench"
    echo BENCH_COMPLETE
) 3>&1 >"$ram/result" 2>&1
status=$?
set -e
if [ "$status" != 0 ]; then
    cat "$ram/result" >&2
    cp "$ram/result" "$log"
    exit 1
fi
while IFS= read -r line; do printf '%s\n' "$line"; done < "$ram/result"
cp "$ram/result" "$log"
grep -qx BENCH_COMPLETE "$log" || { echo "Incomplete run. See $log"; exit 1; }
cp "$log" "$root/root/starry-bench.log"
sync
cleanup
trap - EXIT
mkdir -p "$dest"
if mountpoint -q "$dest" || grep -q "^$device " /proc/mounts; then
    echo 'FAT busy. See /mnt/rootfs/root/starry-bench.log' >&2
    exit 1
fi
mount -t vfat -o rw "$device" "$dest"
trap 'umount "$dest" || echo "FAT still mounted" >&2' EXIT
mkdir -p "$dest/starryos"
out=$dest/starryos/bench.txt
cp "$log" "$out"
fsync "$out"
cmp "$log" "$out"
sync
umount "$dest"
trap - EXIT HUP INT TERM
echo 'BENCH SAVED: /starryos/bench.txt (FAT unmounted)'
