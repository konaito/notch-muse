#!/bin/sh
# Runs the scripted UI bench against a built NotchMuse.app, without the gadget.
# Usage: scripts/bench.sh <path/to/NotchMuse.app> <label>
# Stops the installed NotchMuse first (single instance) and restarts it after.
set -eu
APP="$1"; LABEL="$2"
INSTALLED="$HOME/Applications/NotchMuse.app/Contents/MacOS/notchmuse"
echo "front before: $(lsappinfo info -only name "$(lsappinfo front)" | head -1)" >&2
pkill -TERM -f "$INSTALLED" 2>/dev/null || true
i=0; while pgrep -f "$INSTALLED" >/dev/null && [ $i -lt 40 ]; do sleep 0.25; i=$((i+1)); done
MUSE_NOTCH_BENCH="$LABEL" MUSE_GADGET_DIR=/nonexistent "$APP/Contents/MacOS/notchmuse" >/dev/null 2>&1 &
PID=$!
i=0; while kill -0 $PID 2>/dev/null && [ $i -lt 240 ]; do sleep 0.5; i=$((i+1)); done
kill -0 $PID 2>/dev/null && { kill -TERM $PID; echo "bench timed out" >&2; }
echo "front after: $(lsappinfo info -only name "$(lsappinfo front)" | head -1)" >&2
# Bring the resident app (and its gadget) back.
open -g "$HOME/Applications/NotchMuse.app"
ls -t "$HOME/Library/Application Support/jp.konaito.macmuse/bench/$LABEL"-*.json | head -1
