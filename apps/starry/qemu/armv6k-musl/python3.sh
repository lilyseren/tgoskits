#!/tmp/starry-tools/busybox sh
# The archive is optional. Install only verified bytes, once per boot.
set -eu
bb=/tmp/starry-tools/busybox
home=/tmp/starry-python
if [ ! -x "$home/bin/python3" ]; then
    stage=/tmp/starry-python.stage
    device=/dev/mmcblk0p1
    dest=$stage/card
    "$bb" mkdir -m 700 "$stage" || { echo 'Python installer busy' >&2; exit 1; }
    mounted=no
    cleanup() {
        if [ "$mounted" = yes ]; then
            "$bb" umount "$dest" || return 1
        fi
        "$bb" rm -rf "$stage"
    }
    trap cleanup EXIT
    trap 'exit 1' INT TERM HUP
    if "$bb" grep -q "^$device " /proc/mounts; then
        echo 'FAT in use; retry after unmount' >&2
        exit 1
    fi
    "$bb" mkdir "$dest" "$stage/runtime"
    echo 'Loading CPython from SD into RAM...' >&2
    "$bb" mount -t vfat -o ro "$device" "$dest"
    mounted=yes
    "$bb" cp "$dest/starryos/py314.tgz" "$stage/py314.tgz"
    "$bb" umount "$dest"
    mounted=no
    echo "Checking Python archive..." >&2
    sum=$("$bb" sha256sum "$stage/py314.tgz")
    if [ "${sum%% *}" != '@SHA256@' ]; then
        echo 'Python archive verification failed' >&2
        exit 1
    fi
    echo "Unpacking Python runtime..." >&2
    "$bb" tar -xzf "$stage/py314.tgz" -C "$stage/runtime"
    [ -x "$stage/runtime/bin/python3" ] && [ ! -e "$home" ] || exit 1
    "$bb" mv "$stage/runtime" "$home"
    echo "Python ready in RAM." >&2
    cleanup
    trap - EXIT INT TERM HUP
fi
export PYTHONHOME="$home" PYTHONDONTWRITEBYTECODE=1
exec "$home/bin/python3" "$@"
