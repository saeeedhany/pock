#!/usr/bin/env bash
set -euo pipefail
CACHE=${XDG_CACHE_HOME:-$HOME/.cache}/pock-record
VENV="$CACHE/anki-venv"
ADDON="$CACHE/ankiconnect"
TEMPLATE="$CACHE/anki-base"
ANKI_VERSION=26.9.4
ADDON_URL="https://ankiweb.net/shared/download/2055492159?v=2.1&p=260904"

if [[ ! -x "$VENV/bin/anki" ]]; then
  echo "installing anki $ANKI_VERSION into $VENV"
  python3 -m venv "$VENV"
  "$VENV/bin/pip" install -q "aqt[qt6]==$ANKI_VERSION"
fi

if [[ ! -f "$ADDON/__init__.py" ]]; then
  echo "downloading ankiconnect into $ADDON"
  dl=$(mktemp -d)
  curl -fsSL -o "$dl/addon.zip" "$ADDON_URL"
  mkdir -p "$ADDON"
  unzip -q -o "$dl/addon.zip" -d "$ADDON"
  rm -rf "$dl"
fi

if [[ ! -f "$TEMPLATE/prefs21.db" ]]; then
  echo "answering anki's first run questions into $TEMPLATE"
  [[ -e /tmp/.X11-unix/X78 ]] && { echo "display :78 is already in use" >&2; exit 1; }
  mkdir -p "$TEMPLATE"
  Xvfb :78 -screen 0 1920x1080x24 -nolisten tcp >/dev/null 2>&1 &
  xvfb=$!
  trap 'kill "$xvfb" 2>/dev/null' EXIT
  sleep 1
  DISPLAY=:78 QT_QPA_PLATFORM=xcb QTWEBENGINE_CHROMIUM_FLAGS=--disable-gpu HOME="$TEMPLATE" "$VENV/bin/anki" -b "$TEMPLATE" >/dev/null 2>&1 &
  anki=$!
  for _ in $(seq 100); do DISPLAY=:78 xdotool search --name '^Anki$' >/dev/null 2>&1 && break; sleep 0.2; done
  sleep 2
  DISPLAY=:78 xdotool key Return
  sleep 2
  DISPLAY=:78 xdotool key alt+y
  for _ in $(seq 100); do DISPLAY=:78 xdotool search --name ' - Anki$' >/dev/null 2>&1 && break; sleep 0.2; done
  sleep 2
  DISPLAY=:78 xdotool key ctrl+q
  for _ in $(seq 100); do kill -0 "$anki" 2>/dev/null || break; sleep 0.2; done
  kill "$anki" 2>/dev/null || true
  [[ -f "$TEMPLATE/prefs21.db" ]] || { echo "anki did not finish its first run" >&2; exit 1; }
fi
echo "anki is ready in $CACHE"
