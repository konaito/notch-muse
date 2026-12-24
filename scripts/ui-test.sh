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
AB="agent-browser --session notchmuse-uitest"
# agent-browser gives up on a command with no answer after 30s and the tests take
# about 23s (measured 2026-12-25): start them, then ask for the result until it is there.
run_tests() {
  $AB eval "window.__results = null; window.__runTests().then((r) => { window.__results = JSON.stringify(r); }, (e) => { window.__results = 'threw: ' + e; }); 'started'" >/dev/null 2>&1 || true
  n=0
  while [ "$n" -lt 150 ]; do
    sleep 1
    $AB eval "window.__results" > "$1" 2>&1 || true
    [ "$(tail -1 "$1")" != "null" ] && return 0
    n=$((n + 1))
  done
}
$AB set viewport 548 524 >/dev/null
# Japanese first, then the page again with an English macOS language.
$AB open "http://127.0.0.1:$PORT/" >/dev/null
sleep 1
run_tests "$WORK/out.txt"
$AB open "http://127.0.0.1:$PORT/#en" >/dev/null
$AB reload >/dev/null 2>&1 || true
sleep 1
run_tests "$WORK/out-en.txt"
# Real keystrokes in a fresh page: Shift+Return adds a line, Return sends.
$AB open "http://127.0.0.1:$PORT/" >/dev/null
sleep 1
$AB focus ".composer [name=text]" >/dev/null
$AB eval "JSON.stringify(window.__composerProbe())" > "$WORK/keys-empty.txt" 2>&1 || true
$AB keyboard type "line one" >/dev/null
$AB press Shift+Enter >/dev/null
$AB keyboard type "line two" >/dev/null
$AB eval "JSON.stringify(window.__composerProbe())" > "$WORK/keys-typed.txt" 2>&1 || true
$AB press Enter >/dev/null
sleep 0.3
$AB eval "JSON.stringify(window.__composerProbe())" > "$WORK/keys-sent.txt" 2>&1 || true
$AB close >/dev/null 2>&1 || true
python3 - "$WORK/out.txt" "$WORK/out-en.txt" "$WORK/keys-typed.txt" "$WORK/keys-sent.txt" "$WORK/keys-empty.txt" <<'PY'
import json, sys
r = []
def last(path):
    return json.loads(json.loads(open(path).read().strip().splitlines()[-1]))
for path in sys.argv[1:3]:
    try:
        r += last(path)
    except Exception:
        print("could not run tests:", open(path).read()[:300]); sys.exit(2)
try:
    typed, sent = last(sys.argv[3]), last(sys.argv[4])
except Exception:
    print("could not run key tests:", open(sys.argv[3]).read()[:300]); sys.exit(2)
detail = {"emptyRects": last(sys.argv[5])["rects"], "typed": typed["value"], "sentWhileTyping": typed["sent"], "sent": sent["sent"], "after": sent["value"], "focused": typed["focused"]}
r.append({"name": "real keys: Shift+Return adds a line and does not send", "ok": typed["focused"] and typed["value"] == "line one\nline two" and typed["sent"] == [], "detail": detail})
r.append({"name": "real keys: Return sends the lines as typed and clears the field", "ok": sent["sent"] == ["line one\nline two"] and sent["value"] == "", "detail": detail})
bad = 0
for t in r:
    print(("PASS " if t["ok"] else "FAIL ") + t["name"], json.dumps(t["detail"], ensure_ascii=False))
    bad += not t["ok"]
sys.exit(1 if bad else 0)
PY
