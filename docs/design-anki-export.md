# Anki export and reverse cards

## Goal

Starred words reach Anki without the AnkiConnect addon (AnkiDroid, or Anki without addons), and cards can be learned both ways.

## Behaviour

1. `pock anki export [PATH]` writes every starred word, oldest first, to `PATH` (`pock.apkg` by default) as an Anki deck package. It works with `[anki]` turned off and never marks words as sent, so it does not affect `pock anki sync`.
2. Cards are the same as the AnkiConnect ones: same fields, templates and style, the deck name from `anki.deck`, and the pronunciation when the speech provider is Google (`--no-sound` leaves it out). Pronunciations are fetched four at a time.
3. Each note's guid comes from the word and its language pair, so importing a later export updates the notes you already have instead of adding copies, and the same word in another language pair stays its own note.
4. `anki.reverse = true` uses a second note type, `pock (and reversed card)`, with a second card that shows the translation first. AnkiConnect creates it beside `pock` when needed and looks for existing notes in both types; the export uses it too. Words already sent keep their single card.

## Format

1. The package is a zip with `collection.anki2` (the legacy schema 11 collection: `col`, `notes`, `cards`, `revlog`, `graves`), the media files named `0`, `1` and so on, and a `media` JSON map from those names to `pock-<id>.mp3`.
2. The note types and decks have fixed ids (the deck id comes from its name), so repeated imports land in the same note type and deck.
3. `sfld` and `csum` follow Anki: the first field without HTML, and the first eight hex digits of its SHA-1.
4. Checked by importing with Anki 26.09's own importer: new notes, cards in the named deck, media present, and a second newer export updating instead of duplicating.
