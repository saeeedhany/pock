# pock

A fast translator for Linux desktops: X11 window managers like dwm, i3 and bspwm, and Wayland compositors like sway and Hyprland.

Select text in any program, press your shortcut, and a popup next to the mouse shows the translation. It can also read text you cannot select, such as labels, menus and text inside images. pock is also a command line translator that works in pipes and scripts, with automatic fallback between engines and a searchable local history.

## Install

On Arch Linux, from the AUR: `yay -S pock` builds it from source, and `yay -S pock-bin` takes the prebuilt binary.

With rust:

```sh
cargo install --git https://github.com/saeeedhany/pock
```

Or take the prebuilt binary for x86_64 Linux from the [releases](https://github.com/saeeedhany/pock/releases) page and put `pock` somewhere on your `PATH`. It needs `alsa-lib` for sound.

## Configure

pock works without a config file. Create `~/.config/pock/config.toml` to set your languages:

```toml
[languages]
primary = "ar"
secondary = "en"

[engines]
order = ["google", "mymemory"]
timeout_ms = 4000

[history]
enabled = true
```

With `primary = "ar"` and `secondary = "en"`, English text is translated to Arabic and Arabic text to English, with no flags.

Engines:

1. `google`: Google Translate's free endpoint. Full results with dictionary entries, alternatives, definitions, examples and transliteration.
2. `mymemory`: MyMemory's free public API, used automatically when Google fails or rate limits. Plain translation only, about 5000 characters a day. Set `mymemory_email` under `[engines]` to raise that limit.

3. `libretranslate`: a [LibreTranslate](https://libretranslate.com) server, usually one running on your own machine, so text never leaves it. Plain translation with a few alternatives. It is not in the default order; add it yourself.
4. `deepl`: [DeepL](https://www.deepl.com/pro-api), often the most natural phrasing, with your own API key (the free plan allows 500,000 characters a month). Plain translation. Set `deepl_key` under `[engines]` and add `deepl` to the order, for example `order = ["deepl", "google"]` to fall back to Google when the quota runs out. Free keys end in `:fx` and go to the free API by themselves.

To send Google requests to a mirror or proxy that speaks the same API, set `google_url` under `[engines]` (it must start with `http://` or `https://`). Pronunciation has its own `google_url` under `[speech]` for the same purpose.

## Offline translation

Run LibreTranslate locally, loading only the languages you use (the first start downloads their models):

```sh
docker run -d --name libretranslate -p 5000:5000 libretranslate/libretranslate --load-only en,ar
```

Then put it first, or alone for nothing to go online:

```toml
[engines]
order = ["libretranslate"]                # or ["libretranslate", "google"] to fall back online
libretranslate_url = "http://127.0.0.1:5000"   # the default
libretranslate_key = ""                    # only for servers that need an API key

[speech]
provider = "espeak"                        # pronounce offline too
```

`pock translate --engine libretranslate "good morning"` checks that it answers. A public LibreTranslate server works the same way with its URL and key.

## Popup

Bind a key to `pock popup`. In dwm, add this to `config.h` and rebuild:

```c
{ MODKEY, XK_t, spawn, SHCMD("pock popup") },
```

With sxhkd:

```
super + t
    pock popup
```

In sway:

```
bindsym $mod+t exec pock popup
```

In Hyprland:

```
bind = SUPER, T, exec, pock popup
```

`pock popup` starts the daemon the first time if it is not running. To have it ready from login, add `pock daemon &` to `.xinitrc` or your autostart, `exec pock daemon` to the sway config, or `exec-once = pock daemon` to the Hyprland config.

The popup translates whatever is highlighted (the primary selection, or the clipboard when nothing is highlighted). It never touches your clipboard unless you copy, and it only appears on its own when you turn on translate on select (below).

The popup follows the mouse, a little below and to the right of it, so moving the mouse moves it off the text you are reading. Press `space` to pin it where it is; a small dot in the header shows it is pinned. A pinned popup can be dragged anywhere with the left mouse button. Press `space` again and it follows the mouse once more. Every new popup starts out following.

Keys while the popup is open:

1. `y` copy the translation, `Y` copy the original
2. `s` swap: translate the result back the other way
3. `p` hear the translation, `P` hear the original (press again to stop)
4. `t` translate into another language: type to filter, arrows to choose, Enter to translate
5. `a` show or hide the full dictionary, definitions and examples
6. `r` retry after an error, or ask the engines again when the answer came from history
7. `f` star the translation, or unstar it (a star shows in the header; `pock history --starred` lists them)
8. `j` and `k`, arrows or the mouse wheel (while pinned) to scroll long text
9. `space` pin the popup in place, or let it follow the mouse again
10. `e` edit the original text: type to fix it, Enter to translate it again, Escape to leave it as it was (Ctrl+W or Ctrl+Backspace deletes a word, Ctrl+U clears the line)
11. `Escape` or a click anywhere outside to close (the click still reaches what you clicked)

Text you translated before comes back from history at once, and the header says `(saved)` next to the engine name.

Every button in the popup can also be clicked.

Popup settings, all optional, shown with their defaults:

```toml
[popup]
font = "Noto Sans"
font_size = 15
width = 460
max_height_ratio = 0.7
corner_radius = 10
border_width = 1
padding = 14

[theme]
pywal = true

[speech]
provider = "google"

[keys]
copy = "y"
copy_source = "Y"
swap = "s"
speak = "p"
speak_source = "P"
target = "t"
alternatives = "a"
retry = "r"
close = "Escape"
popup = "super+t"
pin = "space"
ocr = "super+shift+t"
edit = "e"
star = "f"
```

Set `keys.popup` to the same shortcut you bound to `pock popup`. While the popup is open pock holds the keyboard, so pressing that shortcut again reopens the popup with the new selection, and any other Super, Alt or Ctrl shortcut closes the popup so your window manager keys keep working.

To override colours, add only the ones you want under `[colors]`, for example:

```toml
[colors]
accent = "#e5a50a"
```

The roles are `background`, `foreground`, `dim`, `accent` and `border`. Colours come from `[colors]` first, then Xresources (`pock.background`, `pock.accent` and so on), then pywal (`wal/colors.json` under `$XDG_CACHE_HOME`, usually `~/.cache`), then the generic Xresources `*.background`, `*.foreground`, `*.color4` and `*.color8`, and finally built in defaults. Rounded corners need a compositor such as picom; without one the popup is square. Set `provider = "espeak"` to pronounce offline with espeak-ng.

After changing the config, run `pock reload`. `pock quit` stops the daemon.

## Translate on select

Turn it on and the popup appears by itself a moment after you highlight text, with no shortcut:

```sh
pock select on      # or off; plain `pock select` toggles
```

Bind `pock select` to a key to flip it whenever you like. To have it on from the start, set it in the config:

```toml
[select]
enabled = true
delay_ms = 350      # wait after the mouse button comes up
max_chars = 400     # longer selections are left alone
ignore = ["Emacs"]  # window classes where nothing shows; replaces the built in terminal list
close_after_ms = 8000  # Wayland only: close the peek after this long, 0 keeps it
```

This popup is a peek: it stays where it opened and leaves the keyboard with your program, so you can keep typing. Any key press or a click outside closes it. On Wayland pock cannot see those, so the peek closes by itself after `close_after_ms`, and stays as long as the mouse is on it. Click it to make it a full popup with all the popup keys. Without `ignore`, nothing shows in common terminals (st, Alacritty, kitty, xterm, urxvt, foot, WezTerm, Ghostty and others), where selecting usually means copying; set `ignore = []` to allow them. `xprop WM_CLASS` tells you a window's class; on sway, `swaymsg -t get_tree` shows each window's `app_id`, and on Hyprland `hyprctl clients` shows its `class`.

## Text on screen

`pock ocr` reads text that cannot be selected: labels, menus, buttons and text inside images. It needs Tesseract with the English and Arabic data:

```sh
sudo pacman -S tesseract tesseract-data-eng tesseract-data-ara
```

Bind a key to it next to your popup key. In dwm:

```c
{ MODKEY|ShiftMask, XK_t, spawn, SHCMD("pock ocr") },
```

With sxhkd:

```
super + shift + t
    pock ocr
```

In sway, `bindsym $mod+Shift+t exec pock ocr`; in Hyprland, `bind = SUPER SHIFT, T, exec, pock ocr`.

The screen freezes and dims, so menus and tooltips stay put. Then:

1. Click a line of text to read that line.
2. Drag a box to read everything inside it.
3. Press Escape or right click to cancel.

The popup opens where you clicked, shows "Reading text" and then the translation, with all the usual keys. If a word was misread, press `e` to fix it and Enter to translate again.

Set `keys.ocr` to the same shortcut you bound to `pock ocr`, so pressing it while the popup is open starts a new read. If your `keys.popup` already uses the default `super+shift+t`, the OCR shortcut steps aside (and so does `e` if another key already uses it); the daemon log says so, and you can pick another key.

`pock ocr --print` prints the text instead of translating it, so it works in pipes:

```sh
pock ocr --print | pock translate --json
```

It exits with status 1 when you cancel or nothing readable is found.

Settings, shown with their defaults:

```toml
[ocr]
languages = ["eng", "ara"]
scale = 2
```

`languages` lists Tesseract languages to try; only the installed ones are used, and each line keeps the language that read it most confidently. `scale` (1 to 4) enlarges the image before reading, which helps with small interface fonts.

`pock window` reads all the text in the focused window at once, with no clicking, and shows its translation in the popup. Paragraphs stay apart, and long text scrolls with `j` and `k`. Bind it next to the others, for example `super+shift+w`. When the window manager does not say which window is focused, the window under the mouse is read. `pock window --print` prints the text instead, like `pock ocr --print`.

## Wayland

pock runs natively on Wayland compositors that offer the wlroots protocols it needs: layer shell for the popup and the screen overlay, data control for the selection and clipboard, and screencopy for reading the screen. sway and Hyprland have all of them, and other wlroots compositors such as river and Wayfire should too, though sway is the one pock is tested on. Without layer shell, as on GNOME, pock falls back to X11 through XWayland, where it only sees X11 programs. Set `POCK_BACKEND=x11` or `POCK_BACKEND=wayland` to choose.

A few things work differently, because Wayland keeps programs from watching each other:

1. The popup opens next to the mouse and stays there. It cannot follow the mouse across other windows, but `space` still pins it so you can drag it.
2. A click outside closes the popup, and that click does not reach the window under it.
3. A translate on select peek cannot see your key presses, so it closes by itself after a few seconds (`select.close_after_ms`) unless the mouse is on it.
4. `pock window` reads the focused window, which pock learns from sway or Hyprland.

## Pronunciation

```sh
pock speak "good morning"
pock speak -l ar "صباح الخير"
echo "hello there" | pock speak --provider espeak
```

## Translate

```sh
pock translate good morning
echo "The weather is nice today." | pock translate
echo "الجو جميل اليوم" | pock translate
pock translate -t fr "see you tomorrow"
pock translate -s en -t ar run
pock translate --json run | jq .dictionary
pock translate --lines < sentences.txt
pock translate --engine mymemory thank you
pock translate --no-history "something private"
pock translate --fresh run
```

Plain output is the translation only, so it composes with other tools:

```sh
xclip -o | pock translate | xclip -selection clipboard
```

`--json` prints the full result on one line. With `--lines`, each line is translated on its own and blank lines stay blank (`null` in JSON mode).

Text you translated before is answered from history at once, without asking any engine. `--fresh` asks the engines anyway and saves the new answer over the old one. Naming an engine with `--engine` always asks it.

## History

Every translation is saved locally in `~/.local/share/pock/history.db`.

```sh
pock history
pock history --search weather
pock history --from en --to ar --starred
pock history --since 2026-11-01 --until 2026-11-30
pock history --limit 0 --json | jq '.[].text'
pock history --tsv
pock history | dmenu -l 20
pock history star 12
pock history star 12 --off
pock history delete 12
pock history export --format csv > history.csv
pock history clear --yes
```

Search matches word prefixes in both the source and the translation, and ignores Arabic diacritics, tatweel and alef or yaa variants, so `احمد` finds `أَحْمَد`.

Formats:

1. Plain (default): `id`, source and translation separated by tabs, one entry per line.
2. `--tsv`: a header line and every field, with tabs, newlines and backslashes escaped as `\t`, `\n` and `\\`.
3. `--csv`: the same columns as standard CSV.
4. `--json`: an array with every stored detail.

## Archive

```sh
pock archive
```

opens a window to browse the history: a search box on top (results change as you type, with the same matching as `pock history --search`), the list on the left and the full entry on the right. It is its own window with the class `pock`, so you can float it or give it a tag in dwm, and it needs no daemon. Its colours and font come from the same settings as the popup.

Keys:

1. `/` search, `Enter` or `Escape` to leave the search box.
2. `j` and `k` (or the arrows) move, `g` and `G` jump to the top and the bottom.
3. `s` stars or unstars. With Anki turned on, a star sends the word to Anki, the same as in the popup.
4. `S` shows only starred entries, and `S` again shows them all.
5. `l` steps through the language pairs in your history (english → arabic, then arabic → english and so on), then back to all. The filters in use show next to the count.
6. `Enter` opens the entry in the popup, in the language it was translated to, to hear it, swap it or change the language. It starts the daemon when needed.
7. `r` asks the engines again and replaces the saved translation with the new answer.
8. `v` starts a review of your starred words (see below).
9. `y` copies the translation, `Y` the source.
10. `d` deletes, and `u` brings it back within 10 seconds.
11. `Escape` clears the search, or closes the window when the search is empty. `q` closes it too.

Copied text stays on the clipboard while the window is open; after it closes, it stays only if you run a clipboard manager.

## Review

```sh
pock review
```

quizzes you on your starred words in the same window (`v` in the archive does the same). You see the word; `space` shows the translation, its reading, the dictionary lines and an example, and `p` pronounces the word. Then grade yourself: `1` again, `2` hard, `3` good, `4` easy. Words you get wrong come back at the end of the session; the rest come back after a gap that grows each time you know them (one day, then a few days, then weeks). New stars join the next review. `Escape` goes back to the list.

The schedule lives in your history file, so it needs nothing else and works with or without Anki.

## Anki

pock can turn the words you star into Anki flashcards. It talks to the [AnkiConnect](https://ankiweb.net/shared/info/2055492159) addon, so the Anki desktop app needs that addon installed (Tools, Add-ons, Get Add-ons, code `2055492159`). Turn it on in the config:

```toml
[anki]
enabled = true
url = "http://127.0.0.1:8765"
deck = "pock"
```

If you gave AnkiConnect an API key, add it as `key = "..."` in the same section.

Star a word in the popup with `f`. If Anki is open, the word becomes a card at once and the popup says `Starred, sent to Anki`. If Anki is closed, the star still counts and the word waits; it goes the next time a star reaches Anki (up to 10 waiting words go with each star, the one you just starred first), or when you run:

```sh
pock anki sync
pock anki status
```

The first time, pock creates a deck and a note type, both called `pock`. A card shows the word on the front, and on the back the translation, its transliteration, up to two dictionary lines, an example and the pronunciation. Each word is sent once: deleting a card in Anki does not bring it back, a word already in the deck counts as already there, and unstarring never removes anything from Anki.

To also learn the other way round, set `reverse = true` under `[anki]`. Each word then gets a second card with the translation on the front and the word on the back, in a note type called `pock (and reversed card)`. It applies to words sent from then on.

Without AnkiConnect (on AnkiDroid, or Anki without the addon), write your starred words to a deck file and import that:

```sh
pock anki export              # writes pock.apkg here
pock anki export ~/words.apkg --no-sound
```

It needs no `enabled = true` and does not count as sending. Every starred word goes in, with the same cards, the pronunciation (unless you pass `--no-sound`) and the deck name and `reverse` setting from `[anki]`. Open the file in Anki (File, Import) or AnkiDroid (Import). Importing a newer export later adds the new words and updates the ones you already have instead of making copies.

## Languages

```sh
pock langs
pock langs --json
```

Languages can be given as codes (`ar`, `zh-CN`), locale names (`ar_EG.UTF-8`) or English names (`arabic`).

## Privacy

Text is sent only to the engine that translates it; with `order = ["libretranslate"]` pointing at your own server and `provider = "espeak"`, translating and pronouncing never leave your machine. Reading text on screen happens on your machine with Tesseract; only the text it finds is translated. History stays on your machine. Nothing else leaves your computer.
