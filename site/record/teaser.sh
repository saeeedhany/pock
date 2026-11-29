#!/usr/bin/env bash
set -euo pipefail
REC_DIR=$(cd "$(dirname "$0")" && pwd)
SITE_DIR=$(dirname "$REC_DIR")
MEDIA="$SITE_DIR/media"
OUT="$REC_DIR/out"
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

FPS=30
FADE=0.4
TOP=56
BOX_W=1600
BOX_H=850

beats=(
  "hero|1.2|5.7|1.0|1|select any text, press super+a"
  "translate|1.5|15.5|2.33|1|a word comes with its dictionary, t picks any language"
  "follow|2.0|15.0|2.6|1|it follows your mouse, space pins it"
  "ocr|2.5|20.5|3.0|1|freeze the screen and read text you cannot select"
  "keys|1.5|11.5|2.2|1|every action has a key: scroll, copy, swap"
  "anki|1.0|15.0|2.5|1|star a word with f and it becomes an anki card"
  "cli|1.0|13.5|2.8|0.55|a command line for pipes, scripts and json"
  "history|1.5|11.5|2.5|0.6|a local history you can search and export"
  "themes|0.0|8.5|1.4|1|colours from xresources and pywal"
)

for b in "${beats[@]}"; do
  name=${b%%|*}
  [[ -f "$MEDIA/$name.webm" ]] || { echo "missing clip $MEDIA/$name.webm" >&2; exit 1; }
done
[[ -d "$SITE_DIR/test/node_modules/playwright-core" ]] || { echo "run npm install in $SITE_DIR/test first" >&2; exit 1; }

cards="$WORK/cards.tsv"
printf 'title-plain\ttitle\tplain\ntitle-sel\ttitle\tsel\nend\tend\n' > "$cards"
n=0
for b in "${beats[@]}"; do
  IFS='|' read -r name _ _ _ keep text <<< "$b"
  n=$((n + 1))
  read -r cw ch < <(ffprobe -v error -select_streams v:0 -show_entries stream=width,height -of csv=p=0:s=x "$MEDIA/$name.webm" | tr x ' ')
  ch=$(awk -v h="$ch" -v k="$keep" 'BEGIN { print int(h * k / 2) * 2 }')
  read -r w h < <(awk -v cw="$cw" -v ch="$ch" -v bw="$BOX_W" -v bh="$BOX_H" 'BEGIN { s = bw / cw; if (bh / ch < s) s = bh / ch; w = int(cw * s / 2) * 2; h = int(ch * s / 2) * 2; print w, h }')
  x=$(( (1920 - w) / 2 ))
  y=$(( TOP + (BOX_H - h) / 2 ))
  echo "$name $w $h $x $y $ch" >> "$WORK/boxes"
  printf '%s-front\tfront\t%s\t%s\t%s\t%s\t%02d\t%s\n' "$name" "$x" "$y" "$w" "$h" "$n" "$text" >> "$cards"
done
node "$REC_DIR/teaser/cards.mjs" "$SITE_DIR/test" "$WORK" < "$cards"

enc=(-c:v libx264 -preset veryfast -crf 12 -pix_fmt yuv420p -r "$FPS" -an)

ffmpeg -loglevel error -y -loop 1 -t 1.2 -i "$WORK/title-plain.png" -loop 1 -t 2.0 -i "$WORK/title-sel.png" \
  -filter_complex "[0:v]fps=$FPS,format=yuv420p[a];[1:v]fps=$FPS,format=yuv420p[b];[a][b]xfade=transition=wiperight:duration=0.7:offset=0.5" \
  "${enc[@]}" "$WORK/seg-00.mp4"
ffmpeg -loglevel error -y -loop 1 -t 4.0 -i "$WORK/end.png" -vf "fps=$FPS,format=yuv420p" "${enc[@]}" "$WORK/seg-99.mp4"

segs=("$WORK/seg-00.mp4")
durs=(2.5)
i=0
for b in "${beats[@]}"; do
  IFS='|' read -r name from to speed _ _ <<< "$b"
  read -r _ w h x y ch < <(grep "^$name " "$WORK/boxes")
  i=$((i + 1))
  dur=$(awk -v a="$from" -v b="$to" -v s="$speed" 'BEGIN { printf "%.3f", (b - a) / s }')
  seg=$(printf '%s/seg-%02d.mp4' "$WORK" "$i")
  ffmpeg -loglevel error -y \
    -f lavfi -i "color=c=0x161717:s=1920x1080:r=$FPS" \
    -ss "$from" -to "$to" -i "$MEDIA/$name.webm" \
    -loop 1 -i "$WORK/$name-front.png" \
    -filter_complex "[1:v]setpts=(PTS-STARTPTS)/$speed,fps=$FPS,crop=iw:$ch:0:0,scale=$w:$h:flags=lanczos,tpad=stop_mode=clone:stop_duration=1[c];[0:v][c]overlay=$x:$y[a];[a][2:v]overlay=0:0,format=yuv420p" \
    -t "$dur" "${enc[@]}" "$seg"
  segs+=("$seg")
  durs+=("$dur")
done
segs+=("$WORK/seg-99.mp4")
durs+=(4.0)

inputs=()
for s in "${segs[@]}"; do inputs+=(-i "$s"); done
graph=""
prev="0:v"
offset=0
for ((k = 1; k < ${#segs[@]}; k++)); do
  offset=$(awk -v o="$offset" -v d="${durs[k-1]}" -v f="$FADE" 'BEGIN { printf "%.3f", o + d - f }')
  graph+="[$prev][$k:v]xfade=transition=fade:duration=$FADE:offset=$offset[x$k];"
  prev="x$k"
done
graph=${graph%;}

mkdir -p "$OUT"
ffmpeg -loglevel error -y "${inputs[@]}" -filter_complex "$graph" -map "[$prev]" \
  -c:v libx264 -preset slow -crf 20 -profile:v high -pix_fmt yuv420p -r "$FPS" -movflags +faststart -an "$OUT/teaser.mp4"

size=$(stat -c %s "$OUT/teaser.mp4")
length=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$OUT/teaser.mp4")
echo "$OUT/teaser.mp4: ${length}s, $((size / 1024)) KB"
