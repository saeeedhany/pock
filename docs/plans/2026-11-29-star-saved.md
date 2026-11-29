# Star key and saved answers Implementation Plan

**Goal:** star translations from the popup with `f`, and answer from history before asking any engine, in the popup and in `pock translate`.

**Architecture:** history is the cache. `Store::find_saved` finds the most recently used row for a text and target, `route::saved` picks the target the same way routing does and asks the store, and both the CLI and the daemon call it before the engines. The popup learns a translation came from history through a runtime flag on `Translation` that is never serialized. Starring goes through a new `Action::Star` and `Effect::Star`, handled by the daemon against the store.

**Tech Stack:** Rust, rusqlite, x11rb, the existing X test harness under Xvfb.

**Spec:** `docs/design-star-saved.md`

## Global Constraints

1. The star key is `f`, configurable as `keys.star`.
2. The saved marker is never written to history and never printed by `--json`.
3. `--no-history` keeps meaning "do not save". `--fresh` and `--engine` skip reading history.
4. A saved answer counts as a use (last used and use count go up through the existing `Store::record` upsert).
5. Popup header text on a saved answer: `<engine> (saved)`. Notices: `Starred`, `Unstarred`, `History is off`, `Not in history yet`.
6. No comments in code, no dash punctuation in docs.

## Review Focus

1. History turned off in config: no lookup, no saving, `f` says `History is off`. Pinned in Task 1 (CLI) and Task 3 (popup).
2. The same text saved twice with different detected source languages: the most recently used row wins. Pinned in Task 1.
3. A saved answer made for an explicit `--to fr` must not answer a plain lookup that routes to Arabic. Pinned in Task 1.
4. `r` on a saved answer must reach an engine, not history again. Pinned in Task 2.
5. Starring a translation that failed to record (history write error) must not crash; it says `Not in history yet`. Pinned in Task 3.

---

### Task 1: saved answers in the store, routing and the CLI

**Files:**
1. Modify: `src/model.rs` (Translation gains `#[serde(skip)] pub saved: bool`)
2. Modify: `src/history/mod.rs` (new `find_saved`)
3. Modify: `src/route.rs` (new `saved`)
4. Modify: `src/app.rs`, `src/cli.rs`, `src/main.rs` (`--fresh`, lookup in `translate_one`)
5. Modify: `README.md` (`--fresh` in the translate options)

**Interfaces:**
1. Produces: `Store::find_saved(&self, source_text: &str, source_lang: Option<&str>, target_lang: &str) -> Result<Option<Entry>, HistoryError>`, most recent `last_used` first.
2. Produces: `route::saved(store: &Store, text: &str, source: Option<&str>, explicit_target: Option<&str>, langs: &Languages) -> Option<Translation>`, target from `pick_target`, returned translation has `saved = true`.
3. Produces: `TranslateOpts.fresh: bool`.

**Step 1: Write the failing tests.**
In `history/mod.rs`: `find_saved_matches_text_and_target` (record "run" en→ar, `find_saved("run", None, "ar")` is Some, `find_saved("run", None, "fr")` is None, `find_saved("run", Some("de"), "ar")` is None); `find_saved_prefers_the_latest_use` (record "ok" with source "en" at now 10 and source "tl" at now 20, both to ar, result source_lang is "tl"); `saved_flag_is_never_stored` (record a translation with `saved = true`, read it back with `get`, `saved` is false, and `serde_json::to_string` of a saved translation has no "saved").
In `route.rs`: `saved_answer_uses_the_routed_target` (store holds "hello" en→ar and "hello" en→fr; with ar_en languages and no explicit target, `saved` returns the ar one with `saved == true`; with explicit "fr" it returns the fr one).
In `app.rs` tests (existing fake chain `inputs` counter): `saved_answer_skips_the_engines` (record "hello" en→ar in the store, translate "hello", engine `inputs` stays empty, output is the stored text); `fresh_asks_the_engines` (same with `fresh: true`, `inputs` has "hello"); `history_off_never_reads` (config history disabled, engine is asked).

**Step 2:** `cargo test --lib` fails to compile (no `find_saved`, `saved`, `fresh`).

**Step 3: Implement.** `find_saved` uses `source_lang = ?2 OR ?2 IS NULL` and `ORDER BY last_used DESC LIMIT 1`. `translate_one` checks `!opts.fresh && config.history.enabled && store` first, records the saved answer when `opts.record` (so use count rises), and returns it. `main.rs` sets `fresh = args.fresh || args.engine.is_some()`. CLI help: `--fresh  Ask the engines even if history has this text`.

**Step 4:** `cargo test && cargo clippy --all-targets -- -D warnings` pass.

**Step 5: Commit** `feat: answer from history before asking the engines, --fresh to skip it`

### Task 2: saved answers in the popup

**Files:**
1. Modify: `src/popup/model.rs` (`Effect::Refresh`, Retry on a saved answer)
2. Modify: `src/daemon.rs` (lookup before spawning, `Effect::Refresh` skips it)
3. Modify: `src/popup/render.rs` (header `<engine> (saved)`)
4. Test: `tests/x11.rs`

**Interfaces:**
1. Consumes: `route::saved`, `Translation.saved` from Task 1.
2. Produces: `Effect::Refresh { id: u64, text: String, source: Option<String>, target: Option<String> }`.

**Step 1: Write the failing tests.**
Model: `retry_on_a_saved_answer_refreshes` (translated with a saved translation, `Action::Retry` returns `Effect::Refresh` with the same text and a new id, phase Loading); `retry_on_a_fresh_answer_does_nothing` (unchanged behaviour for a non saved Ready).
Render: `saved_answer_says_so_in_the_header` (frame for a saved Ready has more header ink on the right than the same translation unsaved).
X test `popup_answers_from_history_then_r_refreshes`: daemon with the fake Google that counts requests; popup "good morning", wait for history; Escape; popup "good morning" again; fake request count unchanged and history use count 2; press `r`; request count goes up by one.

**Step 2:** the new tests fail.

**Step 3: Implement.** In the daemon, `Effect::Translate` first calls `route::saved` when history is on and a store exists, and on a hit sends `Msg::Translated(id, Ok(t))` through the channel instead of spawning. `Effect::Refresh` runs the existing engine path. The fake Google in `tests/x11.rs` gains a request counter.

**Step 4:** unit tests, clippy and the full X suite pass.

**Step 5: Commit** `feat: the popup answers from history at once, r asks the engines again`

### Task 3: the star key

**Files:**
1. Modify: `src/config.rs` (`keys.star`, default "f"), `src/x11/keys.rs` (`action_for("star")`)
2. Modify: `src/popup/model.rs` (`Action::Star`, `Effect::Star`, `Popup.starred`, `Controller::set_starred`)
3. Modify: `src/daemon.rs` (handle `Effect::Star`, set the mark after `Record`)
4. Modify: `src/popup/render.rs` (accent star before the engine name)
5. Modify: `README.md` (`f` in the key list and the defaults block), `site/index.html` (`f` in the keys grid)
6. Test: `tests/x11.rs`

**Interfaces:**
1. Produces: `Action::Star`, `Effect::Star { translation: Translation, on: bool }`, `Popup.starred: bool`, `Controller::set_starred(&mut self, on: bool, notice: Option<&str>) -> Vec<Effect>`.

**Step 1: Write the failing tests.**
Config: `star_key_defaults_to_f` and it parses `[keys] star = "x"`.
Model: `star_toggles_through_an_effect` (Ready popup, `Action::Star` gives `Effect::Star { on: true, .. }`; after `set_starred(true, Some("Starred"))` the popup is starred with that notice; a second `Action::Star` gives `on: false`); `star_does_nothing_while_loading`.
Render: `starred_popup_shows_the_mark` (more accent ink in the header than unstarred).
X tests: `f_stars_the_shown_translation` (popup "good morning", wait for history, press `f`, `pock history --starred` lists it, press `f`, it is gone); `f_with_history_off_says_so` (config `[history] enabled = false`, press `f`, popup still open, `history --starred` empty); `reopened_starred_translation_shows_starred` covered by the model test `record_reports_starred_state` (after `set_starred(true, None)` no notice is shown).

**Step 2:** the new tests fail.

**Step 3: Implement.** `Effect::Star` in the daemon: history off gives the notice `History is off`; otherwise `find_exact` on the translation's text and languages, `set_starred`, then `set_starred(on, Some(Starred or Unstarred))`; no row gives `Not in history yet`. After `Effect::Record`, read the row's `starred` and call `set_starred(starred, None)`.

**Step 4:** unit tests, clippy and the full X suite pass; reinstall and check by hand on the demo screen.

**Step 5: Commit** `feat: f stars the translation in the popup`
