# Whole window translation

## Goal

Translate everything a window shows in one step, without dragging a box: `pock window`, bound to a key like `pock popup` and `pock ocr`.

## Behaviour

1. The daemon picks the focused window from `_NET_ACTIVE_WINDOW`, then the input focus, then the window under the pointer, and climbs to its top level window. Nothing there gives "No window to read here".
2. An open popup is closed first and given a moment to leave the screen, so it is not read.
3. The window's rectangle, clipped to the screen, is read like an OCR box (block reading, then the panel fallback, then sparse text) and shown in the popup at the pointer with origin `ocr`. `--print` prints the text and fails when there is none, like `pock ocr --print`.
4. Paragraphs stay apart: besides Tesseract's paragraphs, a gap of more than 1.2 line heights between two lines starts a new paragraph. This also improves `pock ocr` boxes.

## Design

`Daemon::recognise` is the shared tail of `pock ocr` and `pock window`: read a region of a capture on a thread, then answer the waiting client or show the result in the popup. `x11::target_window` and `x11::window_rect` find the window and its place on the root.
