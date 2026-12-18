#!/bin/sh
set -eu
if [ ! -c /dev/dri/card0 ]; then
    echo "Weston 16 requires the original DRM/KMS device; ARM32 DRM is not ready yet." >&2
    exit 1
fi
export XDG_RUNTIME_DIR=/tmp/weston-runtime
mkdir -p "$XDG_RUNTIME_DIR"
chmod 700 "$XDG_RUNTIME_DIR"
exec weston --backend=drm --renderer=pixman --config=/etc/xdg/weston/weston.ini "$@"
