#!/bin/sh
# Verifies NotchMuse without taking the user's focus or stopping the resident app.
#   ui   : scripts/ui-test.sh (built page + Tauri stand-in, headless agent-browser)
#   rust : cargo test --lib in src-tauri (hover gate, backend, official-app reader)
#   gadget : pytest in gadget/ (reply stream folding: text, reactions, link cards)
#   all  : all three (default)
# Evidence: <main checkout>/artifacts/verify-notchmuse/<run>/ (gitignored, survives worktree removal).
# Exit code: 0 when every selected part passed, 1 when a test failed, 2 when the doctor failed.
set -u
PART="${1:-all}"
ROOT=$(git rev-parse --show-toplevel) || exit 2
MAIN=$(cd "$(git rev-parse --git-common-dir)/.." && pwd)
RUN=$(date +%Y%m%d-%H%M%S)-$(git -C "$ROOT" rev-parse --short HEAD)
OUT="$MAIN/artifacts/verify-notchmuse/$RUN"
mkdir -p "$OUT"

# ---------- Doctor (read-only, apart from installing missing node_modules) ----------
{
  echo "root: $ROOT"
  echo "main checkout: $MAIN"
  echo "branch: $(git -C "$ROOT" branch --show-current) $(git -C "$ROOT" rev-parse HEAD)"
  echo "dirty files: $(git -C "$ROOT" status --porcelain | wc -l | tr -d ' ')"
  tools="bun agent-browser cargo python3"
  # uv only runs the gadget's tests.
  if [ "$PART" = gadget ] || [ "$PART" = all ]; then tools="$tools uv"; fi
  for tool in $tools; do
    if command -v "$tool" >/dev/null; then echo "tool $tool: $(command -v "$tool")"; else echo "tool $tool: MISSING"; fi
  done
} > "$OUT/doctor.txt"
if grep -q MISSING "$OUT/doctor.txt"; then cat "$OUT/doctor.txt"; echo "doctor failed: $OUT/doctor.txt"; exit 2; fi
[ -d "$ROOT/node_modules" ] || (cd "$ROOT" && bun install >/dev/null 2>&1) || { echo "bun install failed"; exit 2; }

status=0
summary=""
if [ "$PART" = ui ] || [ "$PART" = all ]; then
  sh "$ROOT/scripts/ui-test.sh" > "$OUT/ui-test.txt" 2>&1
  code=$?
  pass=$(grep -c '^PASS ' "$OUT/ui-test.txt"); fail=$(grep -c '^FAIL ' "$OUT/ui-test.txt")
  summary="$summary\"ui\":{\"exit\":$code,\"pass\":$pass,\"fail\":$fail},"
  [ $code -eq 0 ] || status=1
fi
if [ "$PART" = rust ] || [ "$PART" = all ]; then
  # Reuse the main checkout's target dir: a worktree would otherwise build everything again.
  (cd "$ROOT/src-tauri" && CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$MAIN/src-tauri/target}" cargo test --lib) > "$OUT/cargo-test.txt" 2>&1
  code=$?
  line=$(grep '^test result:' "$OUT/cargo-test.txt" | tail -1)
  summary="$summary\"rust\":{\"exit\":$code,\"result\":\"$line\"},"
  [ $code -eq 0 ] || status=1
fi
if [ "$PART" = gadget ] || [ "$PART" = all ]; then
  # uv makes gadget/.venv (gitignored) from gadget/uv.lock on the first run.
  (cd "$ROOT/gadget" && uv run -q --extra test python -m pytest -q) > "$OUT/gadget-test.txt" 2>&1
  code=$?
  line=$(grep -E '[0-9]+ (passed|failed)' "$OUT/gadget-test.txt" | tail -1)
  summary="$summary\"gadget\":{\"exit\":$code,\"result\":\"$line\"},"
  [ $code -eq 0 ] || status=1
fi
printf '{%s"part":"%s","run":"%s"}\n' "$summary" "$PART" "$RUN" > "$OUT/summary.json"
grep -h '^FAIL \|^test .* FAILED\|panicked\|^FAILED ' "$OUT"/*.txt 2>/dev/null | cut -c1-240
cat "$OUT/summary.json"
echo "evidence: $OUT"
exit $status
