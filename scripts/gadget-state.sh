#!/bin/sh
# Prints the running gadget's GET /state (read-only, no token needed).
# The caption is shortened; the command log is dropped.
set -eu
DATA="$HOME/Library/Application Support/jp.konaito.muse-notch"
PID=$(cat "$DATA/gadget.pid" 2>/dev/null) || { echo "gadget not running (no pidfile)" >&2; exit 1; }
PORT=$(lsof -nP -iTCP -sTCP:LISTEN -a -p "$PID" 2>/dev/null | awk 'NR==2{n=split($9,a,":");print a[n]}')
[ -n "$PORT" ] || { echo "gadget pid $PID is not listening yet" >&2; exit 1; }
curl -sf -H "Host: 127.0.0.1:$PORT" "http://127.0.0.1:$PORT/state" | python3 -c '
import json, sys
d = json.load(sys.stdin)
d.pop("command_log", None)
print(json.dumps(d, ensure_ascii=False, indent=1))'
