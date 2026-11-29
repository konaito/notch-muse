#!/bin/bash
# Modified for NotchMuse: optional output bundle path (see gadget/README.md).
set -euo pipefail
cd "$(dirname "$0")/.."
# NotchMuse: optional output bundle path (scripts/install.sh builds into the runtime directory).
app="${1:-build/Muse Mac Gadget.app}"
app_dir="$app/Contents"
mkdir -p "$app_dir/MacOS"
cp native/Info.plist "$app_dir/Info.plist"
xcrun swiftc native/Peripheral.swift -o "$app_dir/MacOS/MuseMacPeripheral" -framework AppKit -framework CoreBluetooth
codesign --force --sign - "$app"
