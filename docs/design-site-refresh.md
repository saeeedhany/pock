# Site refresh for 0.3.0

## Why

The page stopped at 0.1.0: nothing about translate on select, the archive, review, `pock window`, DeepL or the AUR packages. Its first screen was a clip of a plain article where the popup, the product itself, showed up small and late. And every section had the same shape, heading, paragraph and grey clip, nine times over.

## What changes

1. **Hero you can try.** The hero clip gives way to the article from the clips, as a page of its own. Selecting a sentence opens a copy of the real popup under the pointer, built from its measurements and colours: the same header, source line, rule, translation and buttons. It follows the pointer, `space` pins it (with the accent dot), `escape` closes it, and `y`, `Y`, `s`, `a`, `p` and `f` work. A single word gets a translation and its reading; `run` gets the real dictionary from the test fixture, with `a` for the full list. Every translation is saved in the page, taken from the recordings' replies where they exist. On a phone a tap opens it under the sentence; from the keyboard, Enter on a sentence opens it pinned and Escape gives focus back. The earlier static replica was dropped because it repeated the clip next to it; this one does something the clip cannot.
2. **Install offers arch and cargo** in the hero, as a small switch above the command, and the install section lists `yay -S pock-bin`, `yay -S pock`, cargo and the releases page.
3. **Two new sections with new clips,** recorded with the same harness and saved replies:
   1. `select`, "or skip the key": a sentence and an Arabic line translated with no key pressed.
   2. `archive`, "everything you looked up": the archive window, a search, the starred filter and a short review.
4. **Smaller additions:** `pock window` in the screen section, `pock anki export` in the anki keys, the engines in the terminal section, and `[select]` in the sample config.
5. **Rhythm:** rows swap sides one after another (hero, translate, select, follow; then keys, archive, anki), and the space between sections drops from 128 to 112 pixels.
6. **Translate clip fix:** a piece of the dwm bar showed in its top left corner. The recording now paints that corner with the page colour (`COVER` in `clip_stop`), and the popup, which rises over the bar there, stays whole.

## Kept

Palette, fonts, lowercase copy, the selection highlight on the headline, the bar with only pock and github, every existing clip and its buttons.
