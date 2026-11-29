#!/usr/bin/env bash
set -euo pipefail
A="$(cd "$(dirname "$0")" && pwd)/assets"
shot() {
  local name=$1 w=$2 h=$3 tmp
  [[ "$A/$name.png" -nt "$A/$name.html" ]] && return 0
  tmp=$(mktemp -d)
  chromium --headless --disable-gpu --no-first-run --user-data-dir="$tmp" --hide-scrollbars \
    --window-size="$w,$h" --screenshot="$A/$name.png" "file://$A/$name.html" >/dev/null 2>&1
  rm -rf "$tmp"
  [[ -s "$A/$name.png" ]]
}
shot settings 720 380
shot poster 640 560
if [[ ! "$A/desk.png" -nt "$A/settings.png" || ! "$A/desk.png" -nt "$A/poster.png" ]]; then
  magick -size 1920x1056 xc:'#161717' "$A/settings.png" -geometry +250+250 -composite "$A/poster.png" -geometry +1080+180 -composite "$A/desk.png"
fi
