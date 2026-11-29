# pock design

Date: 2026-11-29

## Intent

Existing translators break on some programs, look dated, feel slow, or throw away most of what the translation service returns. pock is a system wide translator for X11 tiling window manager setups (dwm, i3, bspwm and similar). You select text in any program, press your shortcut, and a clean popup next to the cursor shows the translation instantly. The same binary is a proper Unix command, so translations and history can be piped into anything.

Success means: it works in every X11 program the same way, it opens faster than anything else the user runs, it never shows up uninvited, and it looks like it belongs on a carefully configured desktop.

## Goals

1. Translate the current X11 selection from any program when a shortcut is pressed.
2. Show the result in a floating popup at the mouse pointer that the window manager does not manage (never tiled). Close it with Escape or a click outside.
3. Popup actions: copy the result, swap source and target and translate again, hear pronunciation of the source or the translation, see alternatives and dictionary info (word class, meanings, examples, transliteration) when the engine provides them, change the target language on the spot.
4. Translate text that cannot be selected by drawing a box on screen and running OCR on it.
5. Keep a local history of every translation, and an archive window to search it, filter it, star entries and delete them.
6. Be a complete command line tool: read stdin, write stdout, offer JSON output, query and manage history, so it works in pipes, scripts, dmenu, status bars.
7. Work with no API keys: Google's free endpoint as the main engine, MyMemory's free public API as an automatic fallback. Keep a clean slot for keyed engines (such as DeepL) to be added later.
8. Match the user's desktop: colours and font from Xresources or pywal, overridable in config. Render right to left scripts (Arabic, Hebrew, Persian) with correct shaping and direction.

## Non goals

1. Wayland, Windows, macOS.
2. A browser extension.
3. Google Docs or other canvas rendered text (OCR covers part of this).
4. Vocabulary learning, flashcards, spaced repetition. The archive is for finding things again, not studying.
5. Popup on selection without a shortcut.
6. Offline translation in the first version.
7. Whole window translation (`pock window`, as a text list first and an overlay later). Deferred until every basic function is complete and polished.

## Anti goals

These would make it a failure even if it technically works:

1. A popup that appears without the user asking.
2. Touching the clipboard unless the user explicitly copies.
3. Disturbing the window manager layout or stealing a tile.
4. Feeling heavy: noticeable delay before the popup appears, or large memory use while idle.
5. Sending text anywhere other than the translation engine being used. No telemetry, no accounts.

## Constraints

1. X11 only, aimed at minimal window managers.
2. No API keys available now.
3. Rust, shipped as a single binary.
4. Main user runs Arch Linux.
5. Google's free endpoint is unofficial and can change or rate limit. MyMemory is official but limited (about 500 bytes per request, about 5000 characters a day without an email, no auto detect). Parsing must be defensive and the fallback must be automatic.
6. The main machine runs dwm with picom and pywal. espeak-ng is installed. Tesseract is not installed yet.

## Performance targets

These are design calls, not user numbers, and can be tuned:

1. Popup visible within 30 ms of the shortcut when the daemon is running.
2. Daemon idle memory under 30 MB.
3. Translation shown as soon as the engine replies, with nothing added on top of network time beyond a few milliseconds.

## Approaches

1. Rust single native binary with a background daemon and a native GPU or software drawn UI. Fastest, smallest, fits the dwm philosophy. Most work to build, polish takes more care. **Chosen**, because speed and lightness were stated goals and this is what will feel better than existing tools on a minimal setup.
2. Tauri (Rust core, web UI). Easiest to make beautiful, but every window runs a web engine (100MB or more, startup delay unless kept warm). Rejected as too heavy next to a dwm setup.
3. Python with GTK. Quickest to write and tweak, but slower to start, more dependencies, hardest to make feel instant. Rejected.

## Decisions made with the user

1. Name: pock. Free on crates.io, AUR and the Arch repos. The only notable collision is pock/pock on GitHub, a macOS Touch Bar widget manager, inactive since 2022, different platform.
2. X11 tiling window managers only.
3. Shortcut only. The user binds it in their own config (dwm config.h, sxhkd, i3 config). Escape or clicking outside closes the popup.
4. Engines: free Google first, a free fallback, keyed engines later. The fallback was planned as Microsoft's Edge endpoint, but that endpoint was found shut down (404) on 2026-11-29, so MyMemory replaces it.
5. Popup actions: copy, swap, pronunciation, alternatives.
6. History plus an archive window for search and management (archive and search, not learning).
7. Everything controllable through pipes.
8. Rust.

## Design

### Shape

One binary, `pock`, with subcommands:

1. `pock daemon` runs in the background (started from .xinitrc or the WM autostart). It owns the UI, engines, history database and audio, and listens on a Unix socket at `$XDG_RUNTIME_DIR/pock.sock`.
2. `pock popup` asks the daemon to read the selection and show the popup. This is what the user binds to a key.
3. `pock ocr` starts the area selector, runs OCR, and shows the popup with the result.
4. `pock archive` opens the archive window.
5. `pock translate [TEXT] [-s SRC] [-t TGT] [--engine NAME] [--json] [--lines] [--no-history]` translates TEXT or stdin and prints to stdout. Works without the daemon.
6. `pock history [--search Q] [--from LANG] [--to LANG] [--starred] [--since DATE] [--until DATE] [--limit N] [--json|--tsv|--csv]`, plus `pock history star ID`, `pock history delete ID`, `pock history clear`, `pock history export`.
7. `pock speak TEXT [-l LANG]` plays pronunciation.
8. `pock langs` lists language codes and names.

If `pock popup`, `pock ocr` or `pock archive` find no daemon, they start one and continue (slower the first time only).

### Selection

1. Read the X11 PRIMARY selection (whatever is highlighted), not the clipboard. If PRIMARY is empty, fall back to CLIPBOARD. If both are empty, show a small popup saying there is nothing selected. Trim surrounding whitespace, keep inner line breaks.
2. The selection is read fresh on every press. X11 keeps the last highlighted text in PRIMARY after deselecting, so pressing the shortcut with nothing highlighted translates the last highlighted text. This is accepted. If the text equals the last translated text, the popup shows the stored result instantly without a network call.
3. For programs that never publish PRIMARY, an opt in config option (`selection.copy_fallback`, off by default) sends Ctrl+C, reads CLIPBOARD, then restores the previous clipboard contents. It is off by default because of the anti goal about the clipboard.

### Popup

1. Override redirect window placed at the pointer position, clamped to the monitor the pointer is on (RandR or Xinerama). It is drawn directly inside the daemon (x11rb for the window, tiny skia for drawing, cosmic text for shaping and bidirectional text), with no GPU context, to meet the startup and memory targets.
2. Uses a 32 bit ARGB visual when a compositor is running, for rounded corners, soft borders and transparency. Without a compositor it falls back to square corners.
3. Grabs keyboard and pointer while open so Escape and clicks outside are caught without depending on WM focus behaviour. A click outside closes the popup and is passed through to the window underneath (synchronous pointer grab, then replay), so closing never costs an extra click.
4. Appears immediately with the source text and a loading state, then fills in the translation as soon as the engine replies.
5. Layout: source language and detected language at the top, translation in a large readable size, then alternatives and dictionary info in a compact section below. Long text scrolls.
6. Mouse clickable buttons for every action, plus keyboard shortcuts. Default keys (configurable): `y` copy translation, `Y` copy source, `s` swap and retranslate, `p` speak translation, `P` speak source, `t` open a fuzzy target language picker, `a` expand or collapse alternatives, `Enter` on an alternative copies it, `o` open the entry in the archive, `Escape` close.
7. Copying writes to CLIPBOARD (and stays available after the popup closes, which the daemon handles since it stays running).
8. The popup follows the pointer, `space` pins it, and a pinned popup can be dragged. See `docs/design-follow.md`.
8. The popup follows the pointer, `space` pins it, and a pinned popup can be dragged. See `docs/design-follow.md`.

### Language logic

1. Source defaults to auto detect.
2. Config sets a primary target and a secondary target. If the detected source equals the primary target, translate into the secondary target instead. This makes one shortcut work in both directions for someone who reads two languages.
3. Defaults for the main user: primary target Arabic, secondary target English. Selecting English gives Arabic, selecting Arabic gives English, with one shortcut. Other users get a primary target from `$LANG` until configured.
4. Mixed text (an English word inside an Arabic sentence, or the reverse) uses the language the engine detects for the whole selection.

### Engines

1. A trait for engines: given text, source, target, return a result containing translation, detected source, alternatives, dictionary entries, transliteration, examples, and the engine name. Fields the engine does not provide are empty.
2. Google: the free `translate.googleapis.com/translate_a/single` endpoint with `client=gtx` and the data types for translation, alternatives, dictionary, definitions, examples and transliteration.
3. MyMemory: `api.mymemory.translated.net/get` with an explicit language pair (source from local detection when set to auto), text chunked to fit its 500 byte limit, stray inline markup such as `<g id="..."/>` stripped from results, an optional email in config to raise the daily quota. It returns only the main translation.
4. Language detection runs locally first (whatlang, with a script check that is exact for Arabic versus English), so routing and MyMemory both work without an extra network call.
5. Fallback order is configurable. An engine fails over on timeout, HTTP error, rate limit, or a response that does not parse. The popup shows which engine answered.
6. Long text is split at sentence boundaries to stay inside endpoint limits and joined back.
7. Keyed engines (such as DeepL) plug into the same trait later. Config already has a place for them.

### Pronunciation

1. Speech providers are configurable: Google's translate TTS endpoint (default, best quality) or espeak-ng (local, nothing leaves the machine). Keyed engines can add their own later.
2. Google text is split into chunks the endpoint accepts and played in sequence from the daemon. Pressing speak again stops playback.

### OCR

1. `pock ocr` freezes the screen in a fullscreen override redirect overlay and lets the user drag a rectangle. Escape cancels.
2. The region is passed to Tesseract. Tesseract and its language data are an optional runtime dependency, only needed for OCR.
3. OCR languages are configurable and default to the installed Tesseract languages that match the configured targets plus English.
4. The recognised text goes into the normal popup, and the user can edit it before retranslating if OCR got something wrong.

### History

1. SQLite at `$XDG_DATA_HOME/pock/history.db`, with FTS5 full text search over source and translation.
2. Each entry: id, first and last time used, use count, source text, source language, target language, translation, engine, extra data (alternatives and dictionary as JSON), starred, origin (popup, ocr, cli).
3. Translating the same text with the same language pair again updates the existing entry (count and last used) instead of adding a duplicate.
4. History can be turned off in config, and `--no-history` skips it per command.

### Archive window

1. A normal window with class `pock` so users can add WM rules (float it, put it on a tag). It runs as a separate process (`pock archive`) built with iced, launched on demand and exiting on close, so the daemon never carries its weight.
2. Search box at the top with instant results as you type, filters for language pair, starred, and date range, a result list, and a detail pane with the full entry.
3. Actions on an entry: copy, star, delete, retranslate, speak, open in the popup.
4. Export the current filtered view as JSON, TSV or CSV.
5. Keyboard driven: `/` search, `j` and `k` move, `s` star, `d` delete (with undo), `y` copy, `Escape` clear search or close.

### Pipes and output

1. Default output is the plain translation only, so it composes cleanly.
2. `--json` prints the full result including alternatives and dictionary data.
3. `--lines` translates each input line separately and prints one result per line.
4. Errors go to stderr with a nonzero exit code.

### Look

1. Colours from Xresources (`pock.*` keys, then `*.background`, `*.foreground`, `*.color0` to `*.color15`), or pywal's `colors.json` if present and enabled, then config overrides.
2. Font from config, defaulting to the Xresources font if set.
3. Text shaping and bidirectional layout handled properly so Arabic and similar scripts render correctly, with the popup's direction following the text.
4. Rounded corners, a thin border and padding by default, all configurable.

### Config

`$XDG_CONFIG_HOME/pock/config.toml`: languages (primary, secondary, OCR), engine order and timeouts, keyed engine settings (empty for now), keybindings, colours, font, sizes, history on or off, pywal on or off. The daemon reloads it on SIGHUP or `pock reload`.

### Privacy

Text goes only to the engine handling the request and, when pronunciation is used, to the configured speech provider (choose espeak-ng to keep it local). Nothing else leaves the machine. History is local and can be cleared.

### Test list

Selection, popup placement, click through and copy are verified in each of these before a step counts as done:

1. Terminals: st, alacritty, kitty, including text selected inside tmux and vim.
2. Browsers: Firefox and a Chromium browser, including the built in PDF viewer, text fields and iframes.
3. Electron apps: Discord, VS Code, Obsidian.
4. Qt and GTK apps: Telegram, file managers, LibreOffice.
5. Document readers: zathura, Okular.
6. Java apps (known to publish PRIMARY late or oddly).
7. Fullscreen windows and multi monitor setups, with the popup kept on the pointer's monitor.
8. Arabic and English in both directions, mixed direction text, long paragraphs, single words with dictionary data.
9. No network, one engine failing, both engines failing, rate limiting.

Any program that cannot work through PRIMARY is listed in the README with the `selection.copy_fallback` option as the fix.

### Build order

1. CLI translate with both engines, fallback and JSON output.
2. History database and `pock history` commands.
3. Daemon, socket, selection reading and the popup with copy, swap and the language picker.
4. Alternatives, dictionary info and pronunciation in the popup.
5. Archive window.
6. OCR.
7. Packaging (PKGBUILD for the AUR).

## Proposed library choices

1. Popup: drawn directly with x11rb, tiny skia and cosmic text inside the daemon, for speed and low memory.
2. Archive window: iced, which also uses cosmic text, so right to left text renders the same as in the popup.
3. X11 access (selection, pointer, grabs, monitors, screen capture): x11rb.
3. HTTP: reqwest with rustls.
4. Database: rusqlite with the bundled SQLite (FTS5 included).
5. Audio: rodio.
6. CLI parsing: clap.

## Left to the builder

1. Socket message format.
3. Exact timeouts and retry counts, as config defaults.
4. Whether Tesseract is called through a library binding or its command.
5. Exact visual spacing and sizes, within the look described above.
6. Swapping any proposed library if it turns out unable to do what the design needs, as long as RTL shaping and the performance targets are preserved.
