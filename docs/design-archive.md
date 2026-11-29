# pock archive: a first version

## Intent

`docs/design.md` promises an archive window for finding past translations again and managing them. The README says it "comes next". The owner chose a first version: the parts you use every day, keyboard driven, with filters and the rarer actions left for later.

## What it is

1. `pock archive` opens a normal window (class and title `pock`, so dwm rules can float it or put it on a tag). It is its own process: it opens the history file directly, needs no daemon, and exits when closed.
2. Built with iced 0.14, using only its tiny skia renderer and X11 support (no GPU stack). A test build rendered mixed Arabic and English text correctly. It adds about 3 to 4 MB to the binary.
3. Colours come from the same place as the popup's (`[colors]`, Xresources, pywal, defaults), so the window matches the popup and the desktop. Fonts follow the popup's font settings.

## Layout

```
 /  search your history                                   128 entries
 ─────────────────────────────────┬──────────────────────────────────
 ★ run              يجري          │ run
   good morning     صباح الخير    │ يجري                        yajri
   see you tomorrow أراك غدا      │ verb  شغل، ركض، ترشح، جري
   ...                            │ noun  جولة، ركض، ترشيح
                                  │ "I'll run you a nice hot bath"
                                  │ english → arabic, google
                                  │ used 3 times, last on 29 nov
 ─────────────────────────────────┴──────────────────────────────────
 j k move   s star   y copy   d delete   u undo   esc clear or close
```

1. Search box on top. Results update as you type, using the same search as `pock history --search` (both languages, accents ignored). Empty search lists everything, newest first.
2. The list on the left: star mark, source, translation. The selected row is highlighted in the accent colour.
3. The detail pane on the right: the full entry, with the dictionary lines, the first example, languages, engine, how many times it was used and when.
4. A key hint line at the bottom, and a notice there after an action ("Starred, sent to Anki", "Deleted, u to undo", "Copied").

## Keys

1. `/` focuses the search. Typing goes into it, `Enter` or `Escape` leaves it.
2. `j` and `k` (and the arrow keys) move the selection. `g` and `G` go to the top and the bottom.
3. `s` stars or unstars. A star does what it does in the popup: with Anki turned on, the word goes to Anki, and the notice says so.
4. `y` copies the translation, `Y` the source text.
5. `d` deletes the entry from the list at once. `u` brings it back. The row really leaves the database when another delete comes, when the window closes, or after 10 seconds, so undo never has to rebuild a row.
6. `Escape` clears the search, or closes the window when the search is already empty. `q` also closes.
7. The mouse works too: clicking a row selects it.

## Not in this version

Filters (language pair, starred only, dates), export from the window (the CLI already exports), retranslate, speak and open in the popup.

## Calls I made (open to change)

1. Copying from a separate window: the copied text lives on the clipboard while the archive is open. After it closes, the text stays only if a clipboard manager keeps it. Handing it to the daemon instead would fix that, at the cost of a new daemon command, so it waits for a real need.
2. The 10 second delete window and the `u` key.
3. Up to 500 rows in the list at a time. Searching narrows it, and the count shows the full number.

## Testing

1. The window's behaviour lives in a plain state model (keys in, list, selection, notices and effects out), tested without a display, in the same way as the popup's model.
2. The view is checked once by launching the window on a hidden display and looking at it.
