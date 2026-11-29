# pock: the website

## Intent

A single landing page that shows what pock does, in motion. Someone who finds the repo, or gets a link, should understand pock in seconds: select text, press a key, the translation appears next to the mouse. Then they scroll through every feature, each shown by a short real recording, and leave knowing how to install it. The page is minimal, calm and smooth, and belongs to the same family as dots (dots.saeed.cool) without being part of it.

## Goals

1. One static page, published from the pock repo with GitHub Pages at `pock.saeed.cool` (and `saeeedhany.github.io/pock` until the DNS record exists). The repo's homepage field points to it.
2. Every feature has its own section: a looping video, two or three lines of plain text, and the keys or command involved. Sections, in order:
   1. **Hero:** the name, one line ("translate anything on your screen, english and arabic, without leaving the keyboard"), the main clip (select a sentence in a browser, press super+a, the popup shows the Arabic translation), the install command with a copy button, and a GitHub link.
   2. **Select and translate:** both directions (English to Arabic, Arabic to English), the dictionary and alternatives with `a`, translation into another language with `t`.
   3. **Follows the mouse:** the popup follows the pointer, `space` pins it, a pinned popup is dragged away.
   4. **Text on screen:** the screen freezes and dims, a click reads a label in an app, a drag reads a box over an image with Arabic and English text, `e` fixes a misread word.
   5. **The keys:** one clip showing copy `y` (the "Copied" notice, then pasting the translation), swap `s`, and scrolling a long translation, with the full key list beside it. Speaking (`p`, `P`) has nothing to see, so it is only listed, not shown.
   6. **Command line:** a terminal clip: `pock translate`, a pipe, `--json`, and `pock ocr --print | pock translate`.
   7. **History:** a terminal clip: `pock history`, a search, an export.
   8. **Fits your desktop:** the popup changing colours as the desktop theme changes (black, blue, gruvbox, white from dots), showing that pock reads the theme from Xresources.
   9. **Install and set up:** `cargo install`, the optional Tesseract line, the sxhkd and dwm bindings, a short config example, and a link to the README for everything else.
   10. **Footer:** GitHub, MIT license, the privacy line from the README.
3. Videos are real recordings of pock, made by a script in the repo that anyone (the owner) can rerun with one command whenever pock changes. The script builds a clean demo desktop on a virtual screen (Xvfb): the owner's dwm build with a plain fake status text, picom for rounded corners and shadows, st, firefox or chromium for web pages, feh for images, and the black theme from dots. xdotool drives the mouse and keys, ffmpeg records each scene.
4. Translations in the recordings come from saved real Google replies served by a local fake engine (the existing `google_url` setting), so every rerun gives the same frames, offline, with no rate limits.
5. The pointer moves smoothly in the clips (many small steps, eased), and is visible.
6. Each clip loops cleanly: the last frame matches the first.
7. Clips play muted and looping only while on screen, pause when scrolled away, show a poster frame before they load, and respect `prefers-reduced-motion` (poster plus a play button instead of autoplay).
8. Each clip has a text description for screen readers.

## Non goals

1. A documentation site. The README stays the reference; the page links to it.
2. A blog, changelog or download counter.
3. Recolouring the page itself with a theme switcher (the theme section shows that in video instead).
4. Sound in the clips.

## Anti goals

1. A slow page: the first screen must paint fast. Hero video and poster under 1.5 MB together, the whole page under 12 MB, no layout shift when videos load.
2. Clips that look fake, stutter, or show anything personal (real windows, files, names, history).
3. A page that is just the README with pictures.
4. Any mention of AI, and dash punctuation in the copy.

## Constraints

1. Plain HTML, CSS and a little JavaScript. No framework, no build step, no third party scripts, no tracking.
2. Fonts: JetBrains Mono for headings, keys and code (as on dots), plus a sans serif for prose that also renders Arabic samples well (Noto Sans and Noto Sans Arabic), loaded from Google Fonts like dots.
3. Colours from the dots black palette (`--bg #161717`, `--fg #c8c5bf`, `--fg1 #8f8c86`, `--accent #c2a46a`, `--line #3b3e3e`).
4. Voice: short lowercase sentences, like the dots page.
5. Works on phones: videos scale to the width, the key lists wrap, no horizontal scroll.
6. Video formats: WebM (VP9) first, MP4 (H.264) as a fallback, plus a WebP poster per clip. Recorded at 1920x1080, 30 fps, then cropped to the part of the screen that matters.
7. Hosting: a GitHub Actions workflow publishes the `site/` folder to Pages on every push to main that touches it. `site/CNAME` holds `pock.saeed.cool`. The owner adds a CNAME DNS record `pock` pointing to `saeeedhany.github.io`, the same way as dots.
8. Recording runs only on the virtual screen, never on the real display.

## Approaches

1. **Scripted recordings on a virtual screen (chosen).** Real pock, identical look every time, nothing personal on screen, rerun with one command. Costs the work of building the demo scene and choreographing each clip.
2. **Recording the real desktop by hand.** Most authentic, but manual retakes, personal windows in frame, and no easy way to redo after changes. Rejected.
3. **Animated HTML recreations instead of video.** Crisp and tiny, but not the real program, and the owner asked for videos. Rejected.

For the page: plain static HTML (chosen) over Astro, because a single landing page gains nothing from a build step.

## Calls made while writing this (open to change)

1. Domain `pock.saeed.cool`, matching `dots.saeed.cool`.
2. Same family look as dots (palette, mono font, dwm flavour), but its own layout built around the videos rather than the dots tiled screen sketch.
3. Saved real Google replies for the recordings instead of live requests.
4. The recording script lives in `site/record/` and the finished clips are committed in `site/media/`.

## Left to the builder

1. The exact choreography and timing of each scene, and the sample texts (neutral, public domain or self written, no personal data).
2. The layout of each section within the constraints above.
3. Encoding settings, as long as the size limits hold.
4. Whether the browser in the scenes is firefox or chromium, whichever records more cleanly.
