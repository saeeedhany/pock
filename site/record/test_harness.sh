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
  pgrep -a python3 | grep -q "engine.py --port 8766" && echo "engine"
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

decoys=$(mktemp -d)
cp /usr/bin/sleep "$decoys/st"
cp /usr/bin/sleep "$decoys/dwm"
"$decoys/st" 120 &
st_decoy=$!
"$decoys/dwm" 120 &
dwm_decoy=$!
printf 'recolour blue\nrecolour black\n' > "$REC/scenes/recolour.sh"
bash "$REC/record.sh" recolour >/dev/null 2>&1 || fail "record.sh recolour exited non zero"
kill -0 "$st_decoy" 2>/dev/null || fail "recolour signalled an st outside the demo"
kill -0 "$dwm_decoy" 2>/dev/null || fail "recolour signalled a dwm outside the demo"
kill "$st_decoy" "$dwm_decoy" 2>/dev/null
wait "$st_decoy" "$dwm_decoy" 2>/dev/null
rm -rf "$decoys" "$REC/scenes/recolour.sh"

printf 'demo_env fc-match -f "%%{family}" "0xProto Nerd Font" >"$REC_DIR/fonts.out"\n' > "$REC/scenes/fonts.sh"
bash "$REC/record.sh" fonts >/dev/null 2>&1 || fail "record.sh fonts exited non zero"
grep -q "0xProto" "$REC/fonts.out" 2>/dev/null || fail "demo terminal font falls back to $(cat "$REC/fonts.out" 2>/dev/null)"
rm -f "$REC/scenes/fonts.sh" "$REC/fonts.out"

longtmp=$(mktemp -d)/$(printf 'deep%.0s' $(seq 1 25))
mkdir -p "$longtmp"
printf '[[ -S "$DEMO/pock.sock" ]] && echo inside >"$REC_DIR/sock.out"\ntrue\n' > "$REC/scenes/longtmp.sh"
TMPDIR="$longtmp" bash "$REC/record.sh" longtmp >/dev/null 2>&1 || fail "record.sh fails when TMPDIR is a long path"
grep -q inside "$REC/sock.out" 2>/dev/null || fail "demo daemon socket is outside the demo folder when TMPDIR is a long path"
rm -rf "$(dirname "$longtmp")" "$REC/scenes/longtmp.sh" "$REC/sock.out"

ffmpeg -loglevel error -y -f lavfi -i color=c=black:s=320x240:d=3 -c:v libvpx-vp9 "$SITE/media/seam.webm"
ffmpeg -loglevel error -y -f lavfi -i color=c=black:s=320x240:d=3 -vf "drawbox=x=100:y=100:w=24:h=24:color=white:t=fill:enable='gte(t,2.5)'" -c:v libx264 -pix_fmt yuv420p "$SITE/media/seam.mp4"
ffmpeg -loglevel error -y -f lavfi -i color=c=black:s=320x240:d=1 -frames:v 1 "$SITE/media/seam.webp"
out=$(bash "$SITE/check.sh" 2>&1)
grep -q "seam.mp4" <<<"$out" || fail "check.sh misses a small jump at the end of an mp4: $out"
rm -f "$SITE"/media/seam.*

rm -f "$REC/scenes/broken.sh" "$SITE"/media/smoke.* "$SITE"/media/broken.*
[[ $fails -eq 0 ]] && echo "harness: ok" || { echo "harness: $fails failed"; exit 1; }
