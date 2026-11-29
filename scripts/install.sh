#!/bin/bash
# Builds NotchMuse from this checkout and installs it for the current user.
#
#   scripts/install.sh               build, install to ~/Applications, start it
#   scripts/install.sh --build-only  build only; the .app stays in src-tauri/target
#
# Puts the gadget runtime (Python venv and the Bluetooth helper) in
#   ~/Library/Application Support/NotchMuse/gadget   (override: MUSE_GADGET_DIR)
# Signs with your "Apple Development" certificate when you have one, else ad-hoc
# (override: APPLE_SIGNING_IDENTITY). No token or pairing is read or written here.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
RUNTIME="${MUSE_GADGET_DIR:-$HOME/Library/Application Support/NotchMuse/gadget}"
APP_DIR="${NOTCHMUSE_APP_DIR:-$HOME/Applications}"
BUILD_ONLY=0
for arg in "$@"; do
  case "$arg" in
    --build-only) BUILD_ONLY=1 ;;
    -h|--help) sed -n '2,10p' "$0"; exit 0 ;;
    *) echo "unknown option: $arg" >&2; exit 2 ;;
  esac
done

step() { printf '\n==> %s\n' "$*"; }
missing() { printf 'Missing: %s\n  %s\n' "$1" "$2" >&2; exit 1; }

step "Checking prerequisites"
[ "$(uname -s)" = Darwin ] || missing "macOS" "NotchMuse runs only on macOS."
xcode-select -p >/dev/null 2>&1 || missing "Xcode Command Line Tools" "xcode-select --install"
xcrun --find swiftc >/dev/null 2>&1 || missing "swiftc" "xcode-select --install"
command -v cargo >/dev/null || missing "Rust (cargo)" "curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
command -v bun >/dev/null || missing "bun" "curl -fsSL https://bun.sh/install | bash"
command -v uv >/dev/null || missing "uv" "curl -LsSf https://astral.sh/uv/install.sh | sh"
echo "ok: $(xcrun swiftc --version 2>&1 | head -1)"
echo "ok: $(cargo --version), bun $(bun --version), $(uv --version)"

step "Gadget runtime in $RUNTIME"
mkdir -p "$RUNTIME"
chmod 700 "$RUNTIME"
if [ ! -x "$RUNTIME/.venv/bin/python" ]; then
  uv venv --quiet --python 3.12 "$RUNTIME/.venv"
fi
REQS=$(mktemp)
trap 'rm -f "$REQS"' EXIT
# Same pinned versions as gadget/uv.lock (the Muse Gadget SDK is pinned to a commit).
(cd "$ROOT/gadget" && uv export --quiet --frozen --no-dev --no-emit-project --no-hashes -o "$REQS")
uv pip install --quiet --python "$RUNTIME/.venv/bin/python" -r "$REQS"
uv pip install --quiet --python "$RUNTIME/.venv/bin/python" --no-deps --reinstall-package muse-gadget-macos "$ROOT/gadget"
"$ROOT/gadget/scripts/build-native.sh" "$RUNTIME/Muse Mac Gadget.app" >/dev/null
"$RUNTIME/.venv/bin/muse-mac" --help >/dev/null
echo "ok: muse-mac and the Bluetooth helper are installed"

step "Signing identity"
if [ -z "${APPLE_SIGNING_IDENTITY:-}" ]; then
  APPLE_SIGNING_IDENTITY=$(security find-identity -v -p codesigning 2>/dev/null | sed -n 's/.*"\(Apple Development: [^"]*\)".*/\1/p' | head -1)
fi
if [ -z "$APPLE_SIGNING_IDENTITY" ] || [ "$APPLE_SIGNING_IDENTITY" = "-" ]; then
  APPLE_SIGNING_IDENTITY="-"
  cat <<'EOF'
No "Apple Development" certificate found: signing ad-hoc.
With ad-hoc signing, every rebuild has a new signature, so macOS asks again
for the Bluetooth permission and the Keychain asks again before NotchMuse can
read your SDK token. A free Apple Development certificate (Xcode > Settings >
Accounts) keeps those permissions across rebuilds.
EOF
else
  echo "ok: signing with your Apple Development certificate"
fi
export APPLE_SIGNING_IDENTITY

step "Building NotchMuse"
cd "$ROOT"
bun install --frozen-lockfile
bun run tauri build --bundles app
BUILT="$ROOT/src-tauri/target/release/bundle/macos/NotchMuse.app"
codesign --verify --deep --strict "$BUILT"
echo "ok: $BUILT"

if [ "$BUILD_ONLY" = 1 ]; then
  exit 0
fi

step "Installing to $APP_DIR"
mkdir -p "$APP_DIR"
DEST="$APP_DIR/NotchMuse.app"
PID=$(pgrep -f "^$DEST/Contents/MacOS/notchmuse" || true)
if [ -n "$PID" ]; then
  # NotchMuse stops its gadget on SIGTERM before exiting.
  kill -TERM $PID
  for _ in $(seq 1 50); do kill -0 $PID 2>/dev/null || break; sleep 0.2; done
fi
if [ -d "$DEST" ]; then
  rm -rf "$DEST.previous"
  mv "$DEST" "$DEST.previous"
fi
ditto "$BUILT" "$DEST"
open -g "$DEST"
echo "ok: NotchMuse is running. Hover over the notch to open it."
[ -d "$DEST.previous" ] && echo "The previous version is kept at $DEST.previous"
exit 0
