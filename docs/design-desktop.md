# A desktop layer under the daemon

## Why

People ask for Wayland. The daemon talked to x11rb directly in about forty places: its event loop matched X events, and it owned the popup window, the clipboard, the keymap and the screen overlay. A second backend could not sit next to that. This step puts a seam between the daemon and the display without changing what pock does.

## Shape

1. `src/desktop.rs` holds the `Desktop` trait and a small `Input` enum, plus the plain code both backends share: monitor geometry (`Monitor`, `place`, `clamp`, `monitor_at`) and screen capture shapes (`Capture`, `Gesture`, `gesture`, `dim`, `subtract`), moved from `x11` with their tests.
2. `src/keys.rs` holds key names, chords, `classify`, typing keys and `Bindings`. They work on keysyms, which xkbcommon on Wayland uses too. The X keycode table, XKB setup and the X group bits moved to `src/x11/keymap.rs`.
3. `src/x11/desktop.rs` is `X11Desktop`. It connects, owns the popup window, clipboard, keymap and overlay, and turns X events into `Input`s. Serving the clipboard, reloading the keymap and repainting on expose stay inside it, since the daemon never needed to see them.
4. `daemon.rs` is generic over `Desktop` and has no x11rb in it; `run` picks `X11Desktop`.

`Input` carries what the daemon acts on: a key in the popup (keysym, keysym in the active layout, modifier bits), any key while a peek is open, a press or release on the popup, a click outside it, pointer motion, a new primary selection, and the overlay's press, motion, release and cancel.

## Ordering

The old loop handled each X event as it arrived, and later events were filtered against state the earlier ones had just changed (a key that closes the popup makes the next raw key irrelevant). So the trait hands over one input at a time: `wait` blocks for an event, `poll` returns the next input or nothing, and `queued` drains only events buffered while reading a selection, as `drain_messages` did with its pending queue. The daemon still checks visibility, peek and select state itself when handling each input.

## Kept

The `pock::x11` module keeps its public paths through re-exports, so the X11 test suite runs unchanged against the real daemon. The archive and review window read Xresources from X when it is there, and on Wayland size themselves from the Wayland outputs.

## Wayland

`src/wayland/` is the second backend, aimed at sway and Hyprland, and any compositor with the same wlroots protocols. The daemon picks it when `WAYLAND_DISPLAY` is set and the compositor has layer shell, and falls back to X11 (XWayland) otherwise. `POCK_BACKEND=x11` or `POCK_BACKEND=wayland` forces one.

1. The popup is a layer shell surface on the overlay layer, anchored top left and placed with margins on the output under it. It is drawn by the same renderer into a shared memory buffer, so it looks the same.
2. Keys come through xkbcommon. `sym` is looked up in the first layout and `text_sym` in the active one, as on X11, so bindings keep working in a second layout and typing gives that layout's letters. Wayland leaves key repeat to the client, so pock repeats held keys itself at the rate the compositor gives.
3. Taking the keyboard means exclusive keyboard interactivity. A click elsewhere cannot be seen on Wayland, so while the popup holds the keyboard pock also puts a clear surface on the top layer under it; a click there closes the popup and is not passed on, as with popup menus.
4. Where to open: Wayland never tells a client where the pointer is. On Hyprland pock asks `cursorpos` over its socket. Elsewhere it maps a clear full screen surface for a moment and reads where the pointer enters it. Sway only reports that after the cursor moves, so pock asks sway to move it by zero first.
5. Dragging: sway measures pointer positions during a drag from where the surface was when the button went down, Hyprland from where it is now. pock follows each.
6. The selection and clipboard go through wlr data control: the primary selection first, then the clipboard, with the same time and size limits. A new primary selection is reported as `SelectionChanged`.
7. The focused app and its window come from sway or Hyprland IPC.
8. Screen reading: each output is copied through wlr screencopy and laid into one image in global logical coordinates, shrunk to logical size on scaled outputs, so OCR regions mean the same thing as on X11. The overlay is a layer surface per output with exclusive keyboard, showing the dimmed copy with the dragged box bright and outlined, and a crosshair through the cursor shape protocol. `pock window` reads the rectangle sway or Hyprland reports for the focused window.

A translate on select peek cannot be dismissed by a key press elsewhere, since Wayland hides those, so on Wayland it closes after `select.close_after_ms` (8 seconds by default), unless the pointer is over it then, in which case it waits another round. The `Desktop` trait says whether a backend sees outside keys and whether the pointer is over the popup.

Not there yet: following the pointer (Wayland has no global motion) and rotated outputs when reading the screen. The archive window is a normal Wayland window through iced, sized for the output under the pointer (Hyprland) or the focused window (sway).

## Tests

`tests/wayland.rs` drives a headless sway started by `tests/sway-run.sh`. It types through the virtual keyboard protocol, moves and clicks through the virtual pointer protocol, sets and reads selections through data control, and finds the popup on screen through screencopy, so it checks what a user would see.

## Next

A try on real Hyprland, then a release.
