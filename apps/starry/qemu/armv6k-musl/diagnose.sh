#!/bin/sh
# Observe the original kernel through its existing tracing and proc interfaces.
set -eu
/init --irq-rate
t=/sys/kernel/debug/tracing
d=/tmp/starry-activity
mkdir -p "$d"
cleanup() {
    printf '0\n' > "$t/events/raw_syscalls/sys_enter/enable"
    printf '0\n' > "$t/events/sched/sched_switch/enable"
}
[ -f "$t/events/sched/sched_switch/enable" ] || { echo "Original scheduler trace unavailable"; exit 1; }
# Do not overwrite an already active tracing session.
read -r sched_enabled < "$t/events/sched/sched_switch/enable"
read -r calls_enabled < "$t/events/raw_syscalls/sys_enter/enable"
[ "$sched_enabled" = 0 ] && [ "$calls_enabled" = 0 ] || { echo "Tracing already active; preserving it"; exit 1; }
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
cat /proc/interrupts > "$d/irq.before"
cat /proc/stat > "$d/cpu.before"
for f in /proc/[0-9]*/stat; do cat "$f"; done > "$d/tasks.before"
printf '0\n' > "$t/trace"
printf '1\n' > "$t/events/sched/sched_switch/enable"
printf '1\n' > "$t/events/raw_syscalls/sys_enter/enable"
printf 'ACTIVITY OUTPUT: 0123456789 abcdefghijklmnopqrstuvwxyz\n'
sleep 2
cleanup
# Allow deferred trace workers to publish the captured records after disabling producers.
sleep 1
cat "$t/trace" > "$d/trace"
cat /proc/interrupts > "$d/irq.after"
cat /proc/stat > "$d/cpu.after"
for f in /proc/[0-9]*/stat; do cat "$f"; done > "$d/tasks.after"
trap - EXIT
printf '\nTIMER IRQ before / after:\n'
cat "$d/irq.before"; echo; cat "$d/irq.after"; echo
printf '\nCPU before / after (USER_HZ=100):\n'
head -n 1 "$d/cpu.before"; head -n 1 "$d/cpu.after"
printf '\nMOST OBSERVED SYSCALLS (count task NR):\n'
awk '/sys_enter\(NR / { if (match($0,/sys_enter\(NR [0-9]+/)) { n=substr($0,RSTART,RLENGTH); sub(/sys_enter\(NR /,"",n); c[$1 " " n]++ } } END { for(k in c) print c[k],k }' "$d/trace" | sort -nr | head -n 8
printf '\nMOST SCHEDULED THREAD IDS (switches, not CPU time):\n'
awk '/sched_switch\(/ { if (match($0,/next_tid=[0-9]+/)) { n=substr($0,RSTART,RLENGTH); c[n]++ } } END { for(k in c) print c[k],k }' "$d/trace" | sort -nr | head -n 8
printf '\nLAST 6 EVENTS:\n'
tail -n 6 "$d/trace"
printf '\nRaw trace and task states: %s\n' "$d"
