# Review

## Goal

Learn the starred words inside pock, without Anki: a short daily quiz in the archive window.

## Behaviour

1. `pock review`, or `v` in the archive, opens a review of the starred words that are due: words already reviewed whose time has come, oldest due first, then words never reviewed, oldest starred first. At most 100 per session.
2. The word is shown alone. `space` (or Enter) shows the translation, reading, two dictionary lines, an example and the language pair. `p` pronounces the word with the configured speech provider.
3. Grades: `1` again comes back at the end of this session and in 10 minutes otherwise; `2` hard grows the gap by 1.2 (at least a day); `3` good starts at a day and grows by 2.5; `4` easy starts at four days and grows by 4. Gaps stop at ten years.
4. When nothing is left, the window says when the next word is due. `Escape` goes back to the list.

## Design

1. History schema 3 adds `review_due` and `review_interval` to `entries`; a word with no `review_due` is new. `Store::due_reviews`, `set_review` and `next_review` read and write them.
2. `review::schedule` is the scheduler and `review::when` words the next due time. `archive::review::Session` is the session as a state machine: keys in, effects (save, speak, leave) out.
3. The archive window keeps one optional session; while it is set, keys go to it and the review screen is drawn instead of the list.
