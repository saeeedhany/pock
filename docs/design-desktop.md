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

The `pock::x11` module keeps its public paths through re-exports, so the X11 test suite runs unchanged against the real daemon. The archive and review window still read monitors and resources from X directly; that belongs to the Wayland step.

## Next

A Wayland `Desktop`: layer shell for the popup and overlay, data control for the selection and clipboard, foreign toplevel for the focused app, screencopy or the portal for capture, xkbcommon for keys. Opening at the pointer and following it is the open question, since Wayland gives no global pointer position.
