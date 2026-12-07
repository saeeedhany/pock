#!/bin/sh
set -eu

runtime=$(mktemp -d "${TMPDIR:-/tmp}/pock-sway.XXXXXX")
chmod 700 "$runtime"
cat > "$runtime/config" <<'EOF'
output HEADLESS-1 resolution 1280x1024 position 0 0
default_border none
EOF

env -u DISPLAY -u WAYLAND_DISPLAY -u SWAYSOCK -u HYPRLAND_INSTANCE_SIGNATURE \
    XDG_RUNTIME_DIR="$runtime" WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
    sway --unsupported-gpu -c "$runtime/config" > "$runtime/sway.log" 2>&1 &
sway=$!
trap 'kill $sway 2>/dev/null; wait $sway 2>/dev/null; rm -rf "$runtime"' EXIT INT TERM

i=0
while [ ! -S "$runtime/wayland-1" ] || [ -z "$(ls "$runtime" | grep '^sway-ipc')" ]; do
    i=$((i + 1))
    if [ $i -gt 100 ]; then
        cat "$runtime/sway.log" >&2
        exit 1
    fi
    sleep 0.05
done

ipc=$(ls "$runtime"/sway-ipc.*.sock | head -n 1)
env -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE WAYLAND_DISPLAY="$runtime/wayland-1" SWAYSOCK="$ipc" POCK_TEST_SWAY=1 "$@"
