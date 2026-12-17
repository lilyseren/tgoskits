#!/bin/sh
# Read-only, single-process activity sample. No tracing callbacks are enabled.
set -eu
if [ "$#" -ne 0 ]; then
    echo "Tracing is disabled on ARM32 pending the observed foreground stall."
    exit 1
fi
exec /init --irq-rate
