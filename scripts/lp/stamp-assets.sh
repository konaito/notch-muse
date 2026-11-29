#!/usr/bin/env bash
# Stamps site/index.html's links to style.css and main.js with a hash of their contents (?v=<8 hex>).
# GitHub Pages serves every file with max-age=600, so without the stamp a visitor who reloads right after a
# deploy gets the new index.html with the old cached style.css (the avatar then showed unclipped).
# Run after editing site/style.css or site/main.js. --check exits 1 when a stamp is out of date.
set -euo pipefail
cd "$(dirname "$0")/../../site"

check=0
[[ "${1:-}" == "--check" ]] && check=1
status=0

for asset in style.css main.js; do
  hash=$(shasum -a 256 "$asset" | cut -c1-8)
  count=$(grep -cE "\"${asset}(\?v=[0-9a-f]{8})?\"" index.html || true)
  if [[ "$count" != 1 ]]; then
    echo "stamp-assets: expected exactly 1 link to $asset in index.html, found $count" >&2
    exit 2
  fi
  if grep -q "\"${asset}?v=${hash}\"" index.html; then
    continue
  fi
  if (( check )); then
    echo "stamp-assets: $asset is not stamped with v=$hash" >&2
    status=1
  else
    sed -i.bak -E "s/\"${asset}(\?v=[0-9a-f]{8})?\"/\"${asset}?v=${hash}\"/" index.html && rm index.html.bak
    echo "stamp-assets: $asset -> v=$hash"
  fi
done
exit $status
