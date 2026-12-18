#!/bin/sh
set -eu
target=$1
mkdir -p "$target/mnt/rootfs" "$target/sdcard" "$target/root"
# Override the generic Buildroot identity after skeleton processing.
cp "$BR2_EXTERNAL_STARRY_ARM32_PATH/board/overlay/etc/os-release" "$target/usr/lib/os-release"
chmod 755 "$target/root/weston.sh"
