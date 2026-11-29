# pock: translate text on screen

## Intent

Translate any text on screen, including text that cannot be selected: labels and menus in programs, and text inside images. The common case is a single line. Larger blocks must still work. It should feel as quick as the selection popup, and the result lands in the same popup with the same keys.

## Goals

1. `pock ocr` freezes the screen: it captures every monitor at once and covers the screen with a fullscreen overlay showing that capture, slightly dimmed, with a crosshair cursor. Anything that disappears when the mouse moves (tooltips, open menus) stays readable.
2. On the frozen screen, a click reads the single line of text under the click point. A drag of at least 4 pixels in either direction reads the dragged box instead. Escape or a right click cancels.
3. While dragging, the box shows the capture undimmed with a 1 pixel accent border, so the user sees exactly what will be read.
4. As soon as the user clicks or releases, the overlay closes and the popup opens at that point in a "Reading text" state, then the usual "Translating" and result states. Every popup key works as usual.
5. A new popup key `e` (configurable as `keys.edit`) turns the source text into an editable line. Enter retranslates the edited text; Escape leaves the edit without changes. It works in every popup, not only after OCR, so a misread word can be fixed in place.
6. A new chord `keys.ocr` (default `super+shift+t`) behaves like `keys.popup`: pressed while the popup is open, it starts a new OCR instead of closing the popup.
7. `pock ocr --print` runs the same overlay and prints the recognised text to stdout instead of opening the popup, so it composes with pipes (`pock ocr --print | pock translate --json`). Cancelling prints nothing and exits 1.
8. Recognition is local: Tesseract runs as a separate program (`tesseract`), English and Arabic by default (`[ocr] languages = ["eng", "ara"]`). Only installed languages are used. If Tesseract or every configured language is missing, the popup (or `--print` on stderr) says so with the exact install command: `sudo pacman -S tesseract tesseract-data-eng tesseract-data-ara`.
9. The image is enlarged before recognition (default 2x, `[ocr] scale`) so small interface fonts and Arabic read better.
10. OCR entries are saved in history with origin `ocr`, like popup entries.

## Non goals

1. Reading the text under the pointer without a click (no live hover detection).
2. Translating a whole window or the whole screen at once.
3. Placing translations over the original text.
4. Handwriting, vertical text, or languages beyond what the installed Tesseract data offers.
5. Bundling Tesseract or its data with pock.

## Anti goals

1. The overlay must never get stuck: any failure (capture, grab, rendering) closes it and leaves the keyboard and pointer free.
2. Moving the mouse on the overlay must stay smooth on a 2560x1440 monitor plus a laptop panel. No full screen image upload per motion event.
3. When nothing readable is found, the user is told so in the popup ("No text found here"), never shown an empty translation.
4. Nothing leaves the machine except the recognised text sent to the translation engine, as with selected text.

## Constraints

1. The overlay is drawn by the daemon, which already owns the X connection, the popup, the keyboard grab and the history. `pock ocr` is a new IPC request; like `pock popup`, it starts the daemon if needed.
2. The capture is uploaded to the X server once per OCR (as the dimmed and undimmed versions in server side pixmaps). Drawing the box uses server side copies and rectangles only.
3. The overlay grabs both keyboard and pointer while open and releases both when it closes, including on errors.
4. Line mode reads a band around the click: the full width of the monitor under the click, 3 line heights tall, where a line height is estimated as 48 pixels before scaling. From Tesseract's word boxes (TSV output), it picks the line whose box contains the click's y position (or the nearest line if none does), and joins that line's words. If the clicked word belongs to a line that spans the band, the whole line is taken, not only the clicked word.
5. Box mode reads the whole box as a block and keeps line breaks as spaces within a paragraph and newlines between paragraphs.
6. Arabic words must come out in reading order. Tesseract's TSV order for right to left lines is verified with a test image before relying on it.
7. Time from the shortcut to the overlay appearing: under 100 ms. Time from click to the recognised text in the popup for one line: under 400 ms on this machine, measured after Tesseract is installed.
8. The project rules still apply: no code comments, no dash punctuation in docs and messages, errors printed as `pock: <message>`.
9. If a popup is open when OCR starts, the popup closes first. Starting OCR while the overlay is already open does nothing.
10. `pock ocr` returns as soon as the overlay is shown, like `pock popup`. `pock ocr --print` waits, with no timeout, until the overlay closes, and gets the text back over the socket.
11. The edit line must accept Arabic typed on the `ara` layout. Key events are mapped with the XKB group from the event state, and the legacy Arabic keysyms (0x5ac to 0x5f2) map to their Unicode characters.

## Calls made while writing this (open to change)

1. Line mode band width: the monitor width, capped at 1600 pixels and centred on the click, to keep a single line read fast.
2. The edit line edits at the end only, like the language picker: typing appends, Backspace removes a character, Ctrl+U clears the line.
3. Default `keys.ocr` is `super+shift+t` to match the default `super+t`. This machine's config uses `super+a`, so it gets `super+shift+a` and a matching sxhkd binding.

## Approaches

1. **Point and press.** Hover and press a shortcut; pock reads the line under the pointer. Fastest, but picks wrong lines in dense text and cannot take blocks or image regions. Rejected.
2. **Drag a box only.** Always precise, but a single label costs a shortcut and a drag. Rejected as the only mode.
3. **Freeze, then click a line or drag a box (chosen).** One key and one click for the common single line, a drag for anything larger, and the frozen capture keeps transient text readable.

## Left to the builder

1. How the overlay is structured in code and how the daemon switches between overlay and popup states.
2. The exact layout of the "Reading text" state and the edit line, within the current popup style.
3. Image scaling method, as long as the result reads small fonts at least as well as Tesseract on the unscaled image.
4. Tesseract page segmentation modes for line and box mode, chosen by measurement on test images.
