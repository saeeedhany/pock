#!/usr/bin/env bash
set -euo pipefail

REC_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
SITE_DIR=$(dirname "$REC_DIR")
REPO_DIR=$(dirname "$SITE_DIR")
MEDIA_DIR="$SITE_DIR/media"
POCK_BIN="$REPO_DIR/target/release/pock"
ENGINE_PORT=8766
W=1920
H=1080
export DISPLAY=:77

DEMO=$(mktemp -d /tmp/pock-demo-XXXXXX)
DEMO_HOME="$DEMO/pock-demo-home"
PIDS=()
FFMPEG_PID=""

log() { printf '%s\n' "$*" >>"$DEMO/log"; }

spawn() {
  "$@" >>"$DEMO/log" 2>&1 &
  PIDS+=("$!")
}

demo_env() {
  env TZ=UTC LS_COLORS="di=1;34" HOME="$DEMO_HOME" XDG_CONFIG_HOME="$DEMO_HOME/.config" XDG_DATA_HOME="$DEMO_HOME/.local/share" \
    XDG_STATE_HOME="$DEMO_HOME/.local/state" XDG_CACHE_HOME="$DEMO_HOME/.cache" XDG_RUNTIME_DIR="$DEMO" \
    PATH="$(dirname "$POCK_BIN"):$PATH" DISPLAY=:77 "$@"
}

theme_value() { sed -n "s/^$2=\\(#[0-9a-fA-F]\\{6\\}\\).*/\\1/p" "$REC_DIR/themes/$1"; }

apply_theme() {
  local t="$1" i
  {
    printf 'dwm.normbgcolor: %s\ndwm.selbgcolor: %s\n' "$(theme_value "$t" bg)" "$(theme_value "$t" bg)"
    printf 'dwm.normbordercolor: %s\ndwm.selbordercolor: %s\n' "$(theme_value "$t" line)" "$(theme_value "$t" line2)"
    printf 'dwm.normfgcolor: %s\ndwm.selfgcolor: %s\n' "$(theme_value "$t" fg1)" "$(theme_value "$t" fg)"
    printf 'st.font: 0xProto Nerd Font:size=%s\n' "${ST_SIZE:-18}"
    printf 'st.background: %s\nst.foreground: %s\nst.cursorColor: %s\n' "$(theme_value "$t" bg)" "$(theme_value "$t" fg)" "$(theme_value "$t" cursor)"
    for i in $(seq 0 15); do printf 'st.color%d: %s\n' "$i" "$(theme_value "$t" "color$i")"; done
    printf 'pock.background: %s\npock.foreground: %s\npock.dim: %s\n' "$(theme_value "$t" bg)" "$(theme_value "$t" fg)" "$(theme_value "$t" fg1)"
    printf 'pock.accent: %s\npock.border: %s\n' "$(theme_value "$t" accent)" "$(theme_value "$t" line2)"
  } >"$DEMO/Xresources"
  xrdb -load "$DEMO/Xresources"
  xsetroot -solid "$(theme_value "$t" bg)"
}

signal_demo() {
  local sig=$1 name=$2 pid
  for pid in $(pgrep -x "$name"); do
    if tr '\0' '\n' <"/proc/$pid/environ" 2>/dev/null | grep -qx "DISPLAY=:77"; then
      kill "-$sig" "$pid" 2>/dev/null || true
    fi
  done
}

recolour() {
  apply_theme "$1"
  signal_demo HUP dwm
  signal_demo USR1 st
  status "$STATUS_TEXT"
  demo_env "$POCK_BIN" reload >/dev/null
}

STATUS_TEXT="kb en | sun 29 nov 10:12"
status() { xsetroot -name "$1"; }

write_config() {
  mkdir -p "$DEMO_HOME/.config/pock" "$DEMO_HOME/.local/state/pock"
  cat >"$DEMO_HOME/.config/pock/config.toml" <<CONF
[languages]
primary = "ar"
secondary = "en"

[engines]
order = ["google"]
google_url = "http://127.0.0.1:$ENGINE_PORT/translate_a/single"

[keys]
popup = "super+a"
ocr = "super+shift+a"

[popup]
max_height_ratio = 0.5
font_size = 17
width = 500

[theme]
pywal = false
CONF
  cat >"$DEMO_HOME/.bashrc" <<'RC'
PS1='\[\e[90m\]~\[\e[0m\] \[\e[33m\]❯\[\e[0m\] '
RC
}

wait_for() {
  local tries=$1
  shift
  while ((tries-- > 0)); do
    "$@" >/dev/null 2>&1 && return 0
    sleep 0.05
  done
  return 1
}

share_fonts() {
  local data=${XDG_DATA_HOME:-$HOME/.local/share} conf=${XDG_CONFIG_HOME:-$HOME/.config}
  mkdir -p "$DEMO_HOME/.local/share" "$DEMO_HOME/.config"
  [[ -d "$data/fonts" ]] && ln -s "$data/fonts" "$DEMO_HOME/.local/share/fonts"
  [[ -d "$HOME/.fonts" ]] && ln -s "$HOME/.fonts" "$DEMO_HOME/.fonts"
  [[ -d "$conf/fontconfig" ]] && ln -s "$conf/fontconfig" "$DEMO_HOME/.config/fontconfig"
  true
}

desktop_up() {
  [[ -e /tmp/.X11-unix/X77 ]] && { echo "display :77 is already in use" >&2; return 1; }
  [[ -x "$POCK_BIN" ]] || { echo "build pock first: cargo build --release" >&2; return 1; }
  mkdir -p "$DEMO_HOME" "$MEDIA_DIR"
  share_fonts
  write_config
  spawn Xvfb :77 -screen 0 "${W}x${H}x24" -nolisten tcp -noreset
  wait_for 100 xdpyinfo
  apply_theme black
  status "$STATUS_TEXT"
  [[ "${PICOM:-1}" == 1 ]] && spawn picom --config "$REC_DIR/picom.conf"
  spawn dwm
  sleep 0.3
  status "$STATUS_TEXT"
  local record=()
  [[ "${ENGINE_RECORD:-0}" == 1 ]] && record=(--record)
  spawn python3 "$REC_DIR/engine.py" --port "$ENGINE_PORT" --replies "$REC_DIR/replies" "${record[@]}"
  spawn demo_env "$POCK_BIN" daemon
  wait_for 100 demo_env "$POCK_BIN" reload
  printf 'super + a\n    pock popup\n\nsuper + shift + a\n    pock ocr\n' >"$DEMO/sxhkdrc"
  spawn demo_env sxhkd -c "$DEMO/sxhkdrc"
  sleep 0.3
  xdotool mousemove $((W / 2)) $((H / 2))
  sleep 0.5
}

desktop_down() {
  local code=$?
  set +e
  if [[ -n "$FFMPEG_PID" ]]; then
    kill -INT "$FFMPEG_PID" 2>/dev/null
    wait "$FFMPEG_PID" 2>/dev/null
  fi
  demo_env "$POCK_BIN" quit >/dev/null 2>&1
  local i
  for ((i = ${#PIDS[@]} - 1; i >= 0; i--)); do
    pkill -TERM -P "${PIDS[i]}" 2>/dev/null
    kill "${PIDS[i]}" 2>/dev/null
  done
  for pid in "${PIDS[@]}"; do wait "$pid" 2>/dev/null; done
  if grep -q '^miss:' "$DEMO/log" 2>/dev/null; then
    grep '^miss:' "$DEMO/log" >&2
    code=1
  fi
  [[ $code -ne 0 ]] && tail -20 "$DEMO/log" >&2
  rm -rf "$DEMO"
  exit "$code"
}
trap desktop_down EXIT

pause() { sleep "$(awk -v m="$1" 'BEGIN { printf "%.3f", m / 1000 }')"; }

glide() {
  local tx=$1 ty=$2 ms=${3:-600} x y
  eval "$(xdotool getmouselocation --shell | grep -E '^(X|Y)=')"
  x=$X y=$Y
  awk -v x0="$x" -v y0="$y" -v x1="$tx" -v y1="$ty" -v n=$((ms / 12)) 'BEGIN {
    if (n < 1) n = 1
    for (i = 1; i <= n; i++) {
      t = i / n; e = t < 0.5 ? 4 * t * t * t : 1 - (-2 * t + 2) ^ 3 / 2
      printf "mousemove %d %d sleep 0.012\n", x0 + (x1 - x0) * e, y0 + (y1 - y0) * e
    }
  }' | xdotool -
}

tap() { xdotool key --delay 90 "$@"; }
typed() { xdotool type --delay 55 "$1"; }
press() { xdotool mousedown 1; }
release() { xdotool mouseup 1; }
click() { xdotool click "${1:-1}"; }
clicks() { xdotool click --repeat "$1" --delay 70 1; }
text_file() { printf '%s\n' "$2" >"$DEMO_HOME/$1"; }
prefill() { demo_env "$POCK_BIN" translate "$@" >/dev/null; }

term() {
  local x=$1 y=$2 w=$3 h=$4 size=${5:-15}
  shift 5 || true
  local run=("$@")
  [[ ${#run[@]} -eq 0 ]] && run=(bash --rcfile "$DEMO_HOME/.bashrc" -i)
  spawn demo_env st -f "0xProto Nerd Font:size=$size" -g "$((w / 10))x$((h / 20))+$x+$y" \
    -e env HOME="$DEMO_HOME" sh -c 'cd "$HOME" && exec "$@"' sh "${run[@]}"
  sleep 0.6
}

clip_start() {
  local name=$1
  ffmpeg -loglevel error -y -f x11grab -framerate 30 -video_size "${W}x${H}" -draw_mouse 1 -i :77 \
    -c:v libx264rgb -crf 0 -preset ultrafast "$DEMO/$name.mkv" </dev/null >>"$DEMO/log" 2>&1 &
  FFMPEG_PID=$!
  sleep 0.3
}

clip_stop() {
  local name=$1 x=$2 y=$3 w=$4 h=$5 out="$DEMO/out"
  kill -INT "$FFMPEG_PID"
  wait "$FFMPEG_PID" || true
  FFMPEG_PID=""
  mkdir -p "$out"
  local crop="crop=$w:$h:$x:$y,${COVER:+$COVER,}scale='min(1600,iw)':-2:flags=lanczos,format=yuv420p"
  ffmpeg -loglevel error -y -i "$DEMO/$name.mkv" -vf "$crop" -an -c:v libvpx-vp9 -b:v 0 -crf 38 -row-mt 1 -deadline good -cpu-used 2 "$out/$name.webm"
  ffmpeg -loglevel error -y -i "$DEMO/$name.mkv" -vf "$crop" -an -c:v libx264 -crf 28 -preset slow -movflags +faststart "$out/$name.mp4"
  ffmpeg -loglevel error -y -ss "${POSTER_AT:-0}" -i "$DEMO/$name.mkv" -vf "$crop" -frames:v 1 -c:v libwebp -quality 82 "$out/$name.webp"
  mv "$out/$name.webm" "$out/$name.mp4" "$out/$name.webp" "$MEDIA_DIR/"
}

browser() {
  spawn chromium --app="file://$REC_DIR/assets/$1" --user-data-dir="$DEMO/chromium" --no-first-run \
    --no-default-browser-check --disable-gpu --disable-features=Translate,TranslateUI --password-store=basic \
    --force-device-scale-factor=1 --hide-scrollbars
  wait_for 200 xdotool search --onlyvisible --class chromium
  sleep 1.5
}

viewer() {
  spawn feh --borderless --image-bg "#161717" -g 1920x1056+0+24 "$REC_DIR/assets/$1"
  wait_for 100 xdotool search --onlyvisible --class feh
  sleep 0.5
}

snap() { ffmpeg -loglevel error -y -f x11grab -video_size "${W}x${H}" -draw_mouse 1 -i :77 -frames:v 1 -update 1 "$1"; }

ANKI_PORT=8767
ANKI_CACHE=${XDG_CACHE_HOME:-$HOME/.cache}/pock-record

anki_call() { curl -sf -X POST "http://127.0.0.1:$ANKI_PORT" -d "$1"; }

anki_up() {
  local base="$DEMO/anki"
  [[ -f "$ANKI_CACHE/anki-base/prefs21.db" ]] || { echo "run $REC_DIR/anki.sh first" >&2; return 1; }
  cp -r "$ANKI_CACHE/anki-base" "$base"
  mkdir -p "$base/addons21"
  cp -r "$ANKI_CACHE/ankiconnect" "$base/addons21/2055492159"
  printf '{"mod": 4102444800, "disabled": false, "config": {"apiKey": null, "apiLogPath": null, "webBindAddress": "127.0.0.1", "webBindPort": %d, "webCorsOriginList": ["http://localhost"], "ignoreOriginList": []}}\n' \
    "$ANKI_PORT" >"$base/addons21/2055492159/meta.json"
  cat >>"$DEMO_HOME/.config/pock/config.toml" <<CONF

[anki]
enabled = true
url = "http://127.0.0.1:$ANKI_PORT"

[speech]
provider = "espeak"
CONF
  demo_env "$POCK_BIN" reload >/dev/null
  spawn demo_env env QT_QPA_PLATFORM=xcb QTWEBENGINE_CHROMIUM_FLAGS=--disable-gpu "$ANKI_CACHE/anki-venv/bin/anki" -b "$base"
  wait_for 600 anki_call '{"action":"version","version":6}'
  wait_for 600 xdotool search --onlyvisible --name ' - Anki$'
  sleep 1.5
}
