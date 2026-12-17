set -eu
echo "ARM32 SHELL START: ${BASH_VERSION:-BusyBox ash}"
trap 'echo ARM32_SHELL_SIGNAL_TRAP_PASS' USR1
kill -USR1 $$
/bin/busybox printf 'one\ntwo\n' | /bin/busybox wc -l > /tmp/shell-lines
lines=$(/bin/busybox cat /tmp/shell-lines)
[ "$lines" -eq 2 ]
value=$(/bin/busybox sh -c 'printf external-command')
[ "$value" = external-command ]
/bin/busybox sh -c 'exit 7' && exit 90 || status=$?
[ "$status" -eq 7 ]
/bin/busybox uname -m
echo ARM32_SHELL_PIPE_EXEC_WAIT_PASS
