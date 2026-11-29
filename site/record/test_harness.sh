#!/usr/bin/env bash
set -u
REC=$(cd "$(dirname "$0")" && pwd)
SITE=$(dirname "$REC")
fails=0
fail() { echo "FAIL: $*"; fails=$((fails + 1)); }

leftovers() {
  pgrep -ax Xvfb | grep -q " :77" && echo "Xvfb"
  for pid in $(pgrep -x pock); do
    tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null | grep -q "pock-demo-home" && echo "pock"
  done
  pgrep -a python3 | grep -q "engine.py --port 8765" && echo "engine"
  pgrep -ax ffmpeg | grep -q "x11grab" && echo "ffmpeg"
  true
}

rm -f "$SITE"/media/smoke.* "$SITE"/media/broken.*
bash "$REC/record.sh" smoke >/dev/null 2>&1 || fail "record.sh smoke exited non zero"
for ext in webm mp4 webp; do
  [[ -s "$SITE/media/smoke.$ext" ]] || fail "missing smoke.$ext"
done
if [[ -s "$SITE/media/smoke.webm" ]]; then
  d=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$SITE/media/smoke.webm")
  awk -v d="$d" 'BEGIN { exit !(d >= 2 && d <= 6) }' || fail "smoke duration $d"
fi
[[ -z "$(leftovers)" ]] || fail "left running after smoke: $(leftovers | paste -sd' ')"

bash "$SITE/check.sh" >/dev/null 2>&1 || fail "check.sh rejects a complete clip"
mv "$SITE/media/smoke.mp4" "$SITE/media/smoke.mp4.away"
out=$(bash "$SITE/check.sh" 2>&1) && fail "check.sh accepts a clip without mp4"
grep -q smoke <<<"$out" || fail "check.sh does not name the clip: $out"
mv "$SITE/media/smoke.mp4.away" "$SITE/media/smoke.mp4"

printf 'clip_start broken\nsleep 1\nfalse\n' > "$REC/scenes/broken.sh"
bash "$REC/record.sh" broken >/dev/null 2>&1 && fail "record.sh broken exited zero"
[[ -z "$(leftovers)" ]] || fail "left running after broken: $(leftovers | paste -sd' ')"
ls "$SITE"/media/broken.* >/dev/null 2>&1 && fail "half written broken clip in media"

rm -f "$REC/scenes/broken.sh" "$SITE"/media/smoke.* "$SITE"/media/broken.*
[[ $fails -eq 0 ]] && echo "harness: ok" || { echo "harness: $fails failed"; exit 1; }
