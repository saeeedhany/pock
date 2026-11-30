# Translate on select

## Goal

Highlight text and its translation appears by itself, with no shortcut. It is off by default, and it must never get in the way of the program you are reading or typing in.

## Behaviour

1. Turned on with `enabled = true` under `[select]`, or at any time with `pock select on`, `pock select off` or `pock select` (toggle). The command starts the daemon when needed and prints the new state. `pock reload` applies a changed `enabled` from the config.
2. The daemon watches the primary selection through XFixes. When it changes, pock waits until the mouse buttons are up and then `delay_ms` more (350 by default), so a drag or a double click settles first.
3. It then reads the selection and shows a peek: the normal popup, opened at the pointer and pinned there.
4. A peek does not hold the keyboard. Your keys keep reaching your program, and any key press (other than a bare modifier) closes the peek. A click outside closes it as before.
5. Clicking the peek turns it into the full popup: pock takes the keyboard and every popup key works. Its buttons can be clicked directly.
6. Nothing is shown when the text is empty, has no letters, is longer than `max_chars` (400 by default), or is what the popup already shows; when a full popup is open or the screen is frozen for OCR; or when the focused window's class or instance is in `ignore`. The default `ignore` lists common terminals, where selecting usually means copying.
7. Shown translations go to history like any popup.

## Config

```toml
[select]
enabled = false
delay_ms = 350
max_chars = 400
ignore = ["st-256color", "St", "Alacritty", "kitty", "XTerm", "UXTerm", "URxvt", "foot", "org.wezfurlong.wezterm", "com.mitchellh.ghostty", "Gnome-terminal", "konsole", "xfce4-terminal", "Tilix"]
```

## Design

1. `x11::watch_primary` asks XFixes for selection owner changes on the daemon's control window. Apps claim the selection again for each new selection, so each one arrives as an event.
2. A debounce thread (`select::Debounce`) keeps only the newest deadline and sends one tick when it passes, so a burst of events during a drag gives one tick.
3. On a tick the daemon checks the buttons with `query_pointer`; while one is held it waits again. Otherwise it reads PRIMARY only (never the clipboard), checks the rules above with `select::wanted` and `select::ignored`, and opens the popup.
4. The peek is opened unpinned, so the first draw places it beside the pointer, then pinned so it stays there when the translation arrives and the pointer moves toward it.
5. While a popup is visible the daemon already follows raw XInput motion and button presses; raw key presses are added, and close a peek.
6. The focused window comes from `_NET_ACTIVE_WINDOW`, or the input focus when the window manager does not set it, walking up to the first window with `WM_CLASS`.
