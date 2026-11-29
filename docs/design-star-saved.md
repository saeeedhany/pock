# pock: star key and saved answers

## Intent

Two small features that make pock better for learning words and kinder to the engines.

1. Star a translation from the popup, the moment you decide it is worth keeping. Today starring is only in the command line. This is also the base for sending cards to Anki later.
2. Answer from history. pock already saves every translation, so text you translated before comes back instantly, offline, and without another request to Google, which helps with rate limits.

## Goals

1. `f` in the popup stars or unstars the translation shown. A star mark appears in the popup header while it is starred, and a short notice says `Starred` or `Unstarred`. It is the same star as `pock history star`. With history turned off, `f` says `History is off` instead.
2. A popup that opens on a starred translation shows the star mark.
3. Before asking any engine, the popup and `pock translate` look in history for the same text going to the same target language (and the same source language when one was given). On a hit the saved translation is shown at once, and the popup header reads `google (saved)` with the engine that made it.
4. `r` on a saved answer fetches a fresh one, which replaces the saved one in history.
5. `pock translate --fresh` skips history. Naming an engine with `--engine` also skips it, since the person asked for that engine.
6. A saved answer still counts as a use: its last used time and use count go up, as they do today when the same text is translated again.

## Non goals

1. Fuzzy or partial matches. Only the exact text.
2. Expiring saved answers by age.
3. A separate cache file. History is the cache.

## Approaches

1. Always look in history first, `r` for fresh (chosen by the owner). Instant, offline, fewer engine requests. A poor saved answer keeps coming back until `r` replaces it.
2. Use history only when every engine fails. Always fresh when online, but no speed gain and no fewer requests.

## Calls made while writing this (open to change)

1. The star key is `f`, configurable as `keys.star`.
2. The saved marker is not stored in history and not printed by `--json`, so history never records an answer as saved.
3. `--no-history` keeps its meaning (do not save). Reading history is skipped with `--fresh`.

## Left to the builder

1. The exact look of the star mark in the header, within the popup's existing style.
2. How the lookup chooses between several saved rows for the same text and target with different detected source languages (the most recently used one).
