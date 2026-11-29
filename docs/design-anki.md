# pock: cards in Anki

## Intent

Someone who uses pock to read in another language asked for a way to turn the words they look up into Anki flashcards. The star key (`f`) is already the gesture for "this one is worth keeping", so Anki builds on it: a starred word becomes a card, without leaving the popup and without retyping anything. The card carries what pock already has: the word, its translation, the transliteration, the dictionary lines, an example, and the pronunciation.

## Goals

1. With Anki support turned on, starring a translation in the popup also sends it to Anki as a new note, through the AnkiConnect add-on. The popup notice says `Starred, sent to Anki`.
2. When Anki is closed, starring still works and the word waits. The notice says `Starred, will go to Anki when it is open`. The waiting words are sent the next time a star reaches Anki, and by `pock anki sync` at any time.
3. `pock anki sync` sends every starred translation not sent yet and prints how many went, how many were already in Anki, and how many failed and why. `pock anki status` says whether Anki is reachable and how many starred words are waiting.
4. Each translation is sent at most once. pock remembers what it sent in history, so a card deleted in Anki is not sent again. A word Anki already has (same front, same deck) is counted as already there, not as an error.
5. pock creates its own note type `pock` and deck `pock` the first time it sends, if they do not exist. The card front shows the word; the back shows the translation, the transliteration, up to two dictionary lines, one example, and plays the pronunciation.
6. The pronunciation is the word in its own language, fetched from the same speech source pock already uses and stored in Anki's media. If it cannot be fetched, the card is sent without sound.
7. Unstarring does not touch Anki. Cards are the person's once they are in Anki.

## Non goals

1. Two way sync, reading reviews or due counts from Anki.
2. AnkiDroid, AnkiWeb, or any route that does not go through AnkiConnect on this machine. (A file export for those can come later.)
3. Cloze cards, images, or editing a card before it is sent.
4. Sending every lookup automatically. Only starred ones go.

## Anti goals

1. Losing a starred word because Anki was closed.
2. Duplicate cards from repeated stars or repeated syncs.
3. The popup stalling while Anki is slow or closed. Sending happens off the popup's thread.
4. Touching notes pock did not create, or changing the person's own note types.

## Constraints

1. AnkiConnect listens on `http://127.0.0.1:8765` by default and speaks JSON with `"version": 6`. Actions used: `version`, `deckNames`, `createDeck`, `modelNames`, `createModel`, `addNote` (with `audio` data), and duplicate detection through `addNote` options (`allowDuplicate: false`, `duplicateScope: "deck"`).
2. The site's demo engine also uses port 8765; it moves to 8766.
3. History gains a schema version 2 that adds a nullable `anki_sent` time to each entry. Opening a version 1 database upgrades it in place.
4. Off by default. Turned on in config:
   ```toml
   [anki]
   enabled = true
   url = "http://127.0.0.1:8765"
   deck = "pock"
   ```
5. Same code rules as the rest of pock: no comments, plain English messages, tests first, X tests only under Xvfb.

## Approaches

1. **One keep key: star sends now, queues when Anki is closed, `pock anki sync` catches up (chosen by the owner).** One gesture, nothing lost, still useful without Anki.
2. A separate "send to Anki" key with immediate send only. Fastest to build, but a second key to learn, and words are lost when Anki is closed.
3. Export a file for import. Works without the add-on and with phones, but manual every time.

## Calls made while writing this (open to change)

1. The note type is pock's own (`pock`, fields `Word`, `Translation`, `Reading`, `Meanings`, `Example`, `Sound`, `Languages`), not Anki's Basic, so the card can lay these out well and pock never edits a note type it did not make.
2. One card per note, word on the front. A reverse card is a later option.
3. Deck `pock` by default, configurable.
4. The front is the source text, since that is the word being learned; the sound is in the source language.
5. A word already in Anki is matched by its front field in the same deck, using AnkiConnect's own duplicate check.
6. Pending words are flushed whenever a star reaches Anki, and by `pock anki sync`; there is no background timer.
7. Field contents: `Word` is the source text, `Translation` the translation, `Reading` the source transliteration when there is one and otherwise the translation's, `Meanings` up to two dictionary lines (part of speech, then words), `Example` the first example, `Languages` like `English → Arabic`.
8. AnkiConnect's optional API key is not supported at first; if Anki answers that a key is needed, sync says so plainly.

## Left to the builder

1. The card template HTML and CSS, plain and readable in Anki's light and dark modes, with Arabic shown right to left.
2. How the Meanings field formats dictionary lines.
3. Timeouts for AnkiConnect requests (short, a second or two).
