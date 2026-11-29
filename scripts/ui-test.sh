#!/bin/sh
# Builds the page, serves it with a Tauri stand-in, and runs scripts/ui-test/tests.js
# in agent-browser. Prints the results as JSON; exits 1 if any test fails.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
WORK=$(mktemp -d)
(cd "$ROOT" && bun run build >/dev/null)
cp -R "$ROOT/dist/." "$WORK/"
cp "$ROOT/scripts/ui-test/mock.js" "$ROOT/scripts/ui-test/tests.js" "$WORK/"
python3 - "$WORK/index.html" <<'PY'
import sys
p = sys.argv[1]; s = open(p).read()
s = s.replace('<head>', '<head><script src="/mock.js"></script><script src="/tests.js"></script>', 1)
open(p, 'w').write(s)
PY
PORT=$(python3 -c "import socket;s=socket.socket();s.bind(('127.0.0.1',0));print(s.getsockname()[1])")
python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$WORK" >/dev/null 2>&1 &
SERVER=$!
trap 'kill $SERVER 2>/dev/null; rm -rf "$WORK"' EXIT
sleep 0.5
agent-browser --session notchmuse-uitest set viewport 548 524 >/dev/null
# Japanese first, then the page again with an English macOS language.
agent-browser --session notchmuse-uitest open "http://127.0.0.1:$PORT/" >/dev/null
sleep 1
agent-browser --session notchmuse-uitest eval "window.__runTests().then(r => JSON.stringify(r))" > "$WORK/out.txt" 2>&1 || true
agent-browser --session notchmuse-uitest open "http://127.0.0.1:$PORT/#en" >/dev/null
agent-browser --session notchmuse-uitest reload >/dev/null 2>&1 || true
sleep 1
agent-browser --session notchmuse-uitest eval "window.__runTests().then(r => JSON.stringify(r))" > "$WORK/out-en.txt" 2>&1 || true
agent-browser --session notchmuse-uitest close >/dev/null 2>&1 || true
python3 - "$WORK/out.txt" "$WORK/out-en.txt" <<'PY'
import json, sys
r = []
for path in sys.argv[1:]:
    raw = open(path).read().strip().splitlines()[-1]
    try:
        r += json.loads(json.loads(raw))
    except Exception:
        print("could not run tests:", raw[:300]); sys.exit(2)
bad = 0
for t in r:
    print(("PASS " if t["ok"] else "FAIL ") + t["name"], json.dumps(t["detail"], ensure_ascii=False))
    bad += not t["ok"]
sys.exit(1 if bad else 0)
PY
