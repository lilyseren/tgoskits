#!/bin/sh
set -eu
bind=/sys/class/vtconsole/vtcon1/bind
if [ ! -c /dev/fb0 ] || [ ! -r "$bind" ]; then
    echo "The original framebuffer console is unavailable." >&2
    exit 1
fi
if [ "$(cat "$bind")" != 1 ]; then
    echo "The screen is already released; restore the text console before starting Weston." >&2
    exit 1
fi
# Save terminal-wide state in the parent, which also survives child aborts.
saved_tty=$(stty -g)
export XDG_RUNTIME_DIR=/tmp/weston-runtime
export XDG_CACHE_HOME=/tmp/starry-cache
mkdir -p "$XDG_RUNTIME_DIR" "$XDG_CACHE_HOME/fontconfig"
chmod 700 "$XDG_RUNTIME_DIR"
printf 'Starting desktop; Ctrl+Alt+Q returns to the text terminal.\n'
# A failed release on an older kernel must stop startup before any drawing.
printf '0\n' > "$bind"
child=
cleanup() {
    trap - EXIT INT TERM HUP
    if [ -n "$child" ]; then
        kill -TERM "$child" 2>/dev/null || :
        wait "$child" 2>/dev/null || :
    fi
    stty "$saved_tty" || printf 'Failed to restore terminal settings.\n' >&2
    printf '1\n' > "$bind"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
# Explicitly preserve stdin for the compositor's foreground TTY input adapter.
# Keep the preceding attempt before Weston truncates its normal log.
if [ -f /tmp/weston.log ]; then cp /tmp/weston.log /tmp/weston-previous.log; fi
if [ -f /tmp/weston-clients.log ]; then cp /tmp/weston-clients.log /tmp/weston-clients-previous.log; fi
if [ -n "${STARRY_WESTON_ROOT:-}" ]; then
    cp /etc/fbdev-backend.so /tmp/fbdev-backend.so
    cp /etc/weston.ini /tmp/weston.ini
    export WESTON_MODULE_MAP=fbdev-backend.so=/tmp/fbdev-backend.so
    set -- chroot "$STARRY_WESTON_ROOT" /usr/bin/weston --backend=fbdev --renderer=pixman --config=/tmp/weston.ini --log=/tmp/weston.log "$@"
    unset STARRY_WESTON_ROOT
    cat /proc/uptime || :
else
    set -- weston --backend=fbdev --renderer=pixman --config=/etc/xdg/weston/weston.ini --log=/tmp/weston.log "$@"
fi
exec 3<&0
"$@" <&3 3<&- > /tmp/weston-clients.log 2>&1 &
child=$!
exec 3<&-
if wait "$child"; then result=0; else result=$?; fi
child=
# Restore visible text output before reporting a failed compositor startup.
cleanup
if [ "$result" -ne 0 ]; then
    printf 'Weston exited with status %s; recent log:\n' "$result" >&2
    tail -n 25 /tmp/weston.log >&2 || :
    tail -n 8 /tmp/weston-clients.log >&2 || :
    printf 'Full evidence: /tmp/weston.log and /tmp/weston-clients.log (previous attempt retained).\n' >&2
fi
exit "$result"
