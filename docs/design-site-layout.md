# pock site: a new layout

## Intent

The owner likes the site's idea, colours and clips, but not how things are aligned. Today every section is the same stack: a narrow column of text on the left, then a clip the full width of the page underneath, so text and clip never share a line and the page repeats one shape nine times. The new layout keeps everything the page says and shows, and changes the arrangement: side by side as the base, with the page changing shape where the content asks for it. Chosen from mockups by the owner.

## The page, top to bottom

1. **Bar.** `pock`, the section links, `github`. Unchanged.
2. **Hero, side by side, large.** Left: the highlighted headline, the lead sentence, the install command with copy. Right: the hero clip. The popup replica under the headline goes away; the clip shows the real popup.
3. **Translate, side by side.** Text, keys and caption left; clip right.
4. **Follow, flipped.** Clip left; text right.
5. **Screen, wide.** Heading and paragraph side by side across the top, keys under the paragraph, then the clip at full width.
6. **Keys, keycaps.** A grid of large keycaps (key and what it does) beside a smaller keys clip with the heading above it.
7. **Terminal, a pair.** One wide head (heading and paragraph side by side), then the cli and history clips next to each other, each with a small label.
8. **Themes, strip.** Wide head, then the wide desktop clip across the page.
9. **Install, two columns.** Numbered steps left; the sxhkd, dwm and config blocks right.
10. **Footer.** The privacy line, the source link and licence, and `built by saeed` linking to saeed.cool.

## Rules that stay

1. Colours from the dots black palette, JetBrains Mono for headings, keys and code, Noto Sans for prose.
2. Every clip keeps its play and full screen buttons, its description for screen readers, its poster, lazy loading, the reduced motion behaviour, and controls without JavaScript.
3. Rows line up: in a side by side row the text block is centred against the clip, both share the page's grid, and the gap between columns is the same everywhere.
4. Phones: every row becomes one column, text first, then the clip; the keycap grid becomes three or two across; no sideways scroll.
5. No layout shift as clips load, page weight and the existing checks unchanged.

## Non goals

1. New clips or recordings. The Anki feature gets a line in the keys grid and the install config, not a section of its own, until there is a clip for it.
2. Changing the words, apart from the hero losing the popup replica and the footer gaining the credit.

## Calls made while writing this (open to change)

1. Clips take about three fifths of a side by side row, text two fifths.
2. The keycap grid lists the popup keys including `f` (star) and `e` (edit), twelve caps in four columns.
3. The credit reads exactly `built by saeed`, linking to https://saeed.cool.

## Left to the builder

1. Exact spacing, type sizes and the keycap styling, within the palette.
2. Whether section headings in the wide rows grow a little to mark the change of shape.
