# pock site: contents instead of a nav, and a teaser

## Intent

Two changes. The bar's eight section links wrap into a mess on phones, and the owner would rather the page carry a table of contents than a nav. And pock needs a short wide video to post on reddit, x and similar places, showing everything it does, to bring people to the site.

## Contents

1. The bar keeps `pock` on the left and `github` on the right, with nothing between them, at every width. `github` stays visible on phones.
2. Under the hero, a numbered contents block in mono: `01 translate`, `02 follow`, `03 screen`, `04 keys`, `05 terminal`, `06 history`, `07 themes`, `08 install`, each linking to its section. It is a `nav` labelled contents.
3. Wide screens show it in four columns, phones in two. No JavaScript needed.

## Teaser

1. One mp4, 1920x1080, h264, yuv420p, 30 fps, silent, about 40 seconds, under 8 MB so every platform takes it without recompressing badly.
2. Shape: a title card (pock, translate anything on your screen), then one beat per clip in page order (hero, translate, follow, screen, keys, terminal, history, themes), then an end card with the install command and pock.saeed.cool.
3. Each beat is the clip trimmed to its best moment, sped up where it drags, placed on the page background with a short caption under it in the site's fonts and colours.
4. Made by `site/record/teaser.sh` from the clips in `site/media`, so it can be made again after a clip is rerecorded. Cards and captions are rendered in chromium from html using the site's fonts, then put together with ffmpeg.
5. The output lands in `site/record/out/teaser.mp4`, ignored by git, and is not on the site.

## Approaches

1. Contents: a block under the hero (picked) or a sticky rail beside the page. The rail would need the column to shrink, which changes the layout just approved, and phones would still need the block.
2. Teaser: cut from the existing clips (picked) or a new recording made for it. A new recording flows better but costs new staging for every scene.

## Calls made while writing this

1. The exact trims, speeds and captions are the builder's, keeping the whole thing near 40 seconds.
2. Short crossfades between beats, no music.
