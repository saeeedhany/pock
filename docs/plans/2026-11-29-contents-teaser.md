# Contents and teaser Implementation Plan

**Goal:** replace the bar's section links with a contents block under the hero, and add a script that makes a wide teaser video, per `docs/design-site-contents-teaser.md`.

**Architecture:** the contents change touches only `site/index.html`, `site/site.css` and `site/test/page.test.mjs`. The teaser is `site/record/teaser.sh`, which renders title cards and captions from `site/record/teaser/card.html` with chromium (playwright-core from `site/test`), then cuts and joins the clips in `site/media` with ffmpeg into `site/record/out/teaser.mp4`.

**Tech Stack:** HTML, CSS grid, playwright-core, bash, ffmpeg.

**Spec:** `docs/design-site-contents-teaser.md`

## Global Constraints

1. The bar holds only `pock` and `github`, at every width.
2. Contents: `01 translate`, `02 follow`, `03 screen`, `04 keys`, `05 terminal`, `06 history`, `07 themes`, `08 install`, linking to `#translate #follow #ocr #keys #cli #history #themes #install`, in a `nav` labelled `contents`.
3. Teaser: 1920x1080, h264, yuv420p, 30 fps, no audio, 35 to 45 seconds, under 8 MB.
4. No comments in code. Palette and fonts from `site/site.css`.

## Review Focus

1. Phones at 390 px: the contents block must not scroll sideways and every link must be on screen. Pinned by a test at 390.
2. A contents jump landing under the sticky bar. Pinned by moving the jump test to the contents links.
3. Clips of different sizes (1440x810, 1600x900, 1120x630, 1600x600) must sit centred in the frame without stretching. Pinned by probing the output and checking the frames visually.
4. Running the teaser script twice must overwrite cleanly, and a missing clip must stop it with a message.

### Task 1: contents instead of a nav

**Files:** Modify `site/index.html`, `site/site.css`, `site/test/page.test.mjs`

1. Tests: replace `every menu link is on screen on a phone` with `every contents link is on screen on a phone` (`nav.contents a`, 8 links, all inside 0..390); add `the bar holds only pock and github` (at 1440 and 390, `.bar a` texts are exactly `pock`, `github`, both visible); add `the contents list every section in order` (hrefs as in Global Constraints); change `a menu jump shows the heading below the bar` to click `nav.contents a[href='#themes']`.
2. Run `cd site/test && node --test`, see them fail.
3. Remove the bar's `nav`, add `<nav class="contents" aria-label="contents">` with an `ol` right after the hero section inside `main`. Style: four columns over 900 px, two under, mono numbers in the accent colour, links in fg.
4. Run the tests, all pass. Run `site/check.sh`, passes.
5. Commit `feat: a contents list instead of the section links`.

### Task 2: the teaser

**Files:** Create `site/record/teaser.sh`, `site/record/teaser/card.html`, `site/record/teaser/cards.mjs`; modify `.gitignore` (add `site/record/out/`)

1. `cards.mjs <outdir>` renders `title.png`, `end.png` and one `cap-<name>.png` per beat at 1920x1080 from `card.html?kind=...&text=...`, transparent for captions.
2. `teaser.sh` checks every clip exists, renders cards, makes each beat a 1920x1080 segment (clip scaled to fit a 1600 wide box, centred above its caption, trimmed and sped up per a table in the script), joins them with short crossfades, writes `site/record/out/teaser.mp4`.
3. Verify: ffprobe shows 1920x1080, h264, yuv420p, 30 fps, no audio stream, duration 35 to 45 s, size under 8 MB; look at frames from every beat.
4. Commit `feat: a teaser video made from the site clips`.
