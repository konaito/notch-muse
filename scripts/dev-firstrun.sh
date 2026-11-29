#!/bin/bash
# Shows the first-run form without touching the real pairing, token or app:
# a separate bundle id (single instance, Keychain, permissions, data folder),
# a fresh gadget state directory and a separate Keychain item.
#
#   scripts/dev-firstrun.sh            build "NotchMuse Dev" and open it expanded
#   scripts/dev-firstrun.sh --no-build open the last build
#
# Stop it with: pkill -f "NotchMuse Dev.app/Contents/MacOS"
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
STATE="${NOTCHMUSE_STATE_DIR:-$(mktemp -d /tmp/notchmuse-dev-state.XXXXXX)}"
if [ "${1:-}" != "--no-build" ]; then
  (cd "$ROOT" && bun run tauri build --bundles app --config src-tauri/tauri.dev.conf.json)
fi
APP="$ROOT/src-tauri/target/release/bundle/macos/NotchMuse Dev.app"
echo "state dir: $STATE"
NOTCHMUSE_STATE_DIR="$STATE" \
NOTCHMUSE_KEYCHAIN_SERVICE="NotchMuse Dev SDK token" \
MUSE_NOTCH_FORCE="${MUSE_NOTCH_FORCE:-expanded}" \
  "$APP/Contents/MacOS/notchmuse" &
echo "pid: $!"
