# Site layout Implementation Plan

**Goal:** rearrange the pock page into side by side rows with varied shapes, per `docs/design-site-layout.md`.

**Architecture:** only `site/index.html`, `site/site.css` and `site/test/page.test.mjs` change. Each section uses one of a few layout classes: `row` (text beside clip), `row flip` (clip first), `wide` (a head of heading and paragraph side by side, then the clip at full width), `caps` (keycap grid beside a smaller clip), `pair` (two clips side by side), and `columns` for install. The script, clips and checks stay.

**Tech Stack:** HTML, CSS grid, playwright-core page tests.

**Spec:** `docs/design-site-layout.md`

## Global Constraints

1. Palette, fonts and copy unchanged apart from the hero replica removal and the footer credit `built by saeed` linking to https://saeed.cool.
2. Every clip keeps its buttons, label, poster and lazy loading; 8 clips in total.
3. Under 700 px every row is one column with the text first; no sideways scroll.
4. No comments in code.

## Review Focus

1. A row where the text is taller than the clip: the clip stays centred against it, nothing overlaps. Pinned by the side by side test measuring overlap.
2. The sticky bar covering a section heading when jumping from the menu. Pinned by keeping scroll padding and checking the heading is visible after a jump.
3. Phone widths between 390 and 700 px with the four column keycap grid: it must reflow. Pinned by the phone test at 390.

### Task 1: the page tests describe the new layout

**Files:** Modify: `site/test/page.test.mjs`

**Step 1:** Update `every section is there` to `top, translate, follow, ocr, keys, cli, themes, install` (history becomes the second clip of the terminal pair, anchored `#history`). Add: `rows sit side by side on a desktop and stack on a phone` (`#top`, `#translate`, `#follow`, `#keys`: at 1440 the `.side` text block and the first `figure` do not overlap horizontally and do overlap vertically; at 390 the figure starts below the text); `follow puts its clip first`; `wide sections show the clip at full width` (`#ocr`, `#themes`: figure width at least 95 percent of the section's width); `the terminal shows two clips side by side`; `the keys are keycaps` (12 caps, including `f` and `e`); `install puts steps beside the config`; `the footer credits saeed`; `the hero has no popup copy`; `a menu jump shows the heading below the bar`.

**Step 2:** `cd site/test && node --test` fails on the new tests.

**Step 3:** Commit nothing yet; Task 2 makes them pass.

### Task 2: the new layout

**Files:** Modify: `site/index.html`, `site/site.css`

**Step 1: Implement** the sections per the design, top to bottom.

**Step 2:** `node --test` passes, `bash site/check.sh` passes; screenshots at 1440, 1024 and 390 are looked at.

**Step 3: Commit** `feat: a new site layout, side by side with a rhythm`
