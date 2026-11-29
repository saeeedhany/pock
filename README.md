# pock

A fast translator for X11 desktops like dwm, i3 and bspwm.

This release is the core: a command line translator that works in pipes and scripts, with automatic fallback between engines and a searchable local history. The popup, the archive window and OCR come next.

## Install

```sh
cargo install --path .
```

## Configure

pock works without a config file. Create `~/.config/pock/config.toml` to set your languages:

```toml
[languages]
primary = "ar"
secondary = "en"

[engines]
order = ["google", "mymemory"]
timeout_ms = 4000

[history]
enabled = true
```

With `primary = "ar"` and `secondary = "en"`, English text is translated to Arabic and Arabic text to English, with no flags.

Engines:

1. `google`: Google Translate's free endpoint. Full results with dictionary entries, alternatives, definitions, examples and transliteration.
2. `mymemory`: MyMemory's free public API, used automatically when Google fails or rate limits. Plain translation only, about 5000 characters a day. Set `mymemory_email` under `[engines]` to raise that limit.

## Translate

```sh
pock translate good morning
echo "The weather is nice today." | pock translate
echo "الجو جميل اليوم" | pock translate
pock translate -t fr "see you tomorrow"
pock translate -s en -t ar run
pock translate --json run | jq .dictionary
pock translate --lines < sentences.txt
pock translate --engine mymemory thank you
pock translate --no-history "something private"
```

Plain output is the translation only, so it composes with other tools:

```sh
xclip -o | pock translate | xclip -selection clipboard
```

`--json` prints the full result on one line. With `--lines`, each line is translated on its own and blank lines stay blank (`null` in JSON mode).

## History

Every translation is saved locally in `~/.local/share/pock/history.db`.

```sh
pock history
pock history --search weather
pock history --from en --to ar --starred
pock history --since 2026-11-01 --until 2026-11-30
pock history --limit 0 --json | jq '.[].text'
pock history --tsv
pock history | dmenu -l 20
pock history star 12
pock history star 12 --off
pock history delete 12
pock history export --format csv > history.csv
pock history clear --yes
```

Search matches word prefixes in both the source and the translation, and ignores Arabic diacritics, tatweel and alef or yaa variants, so `احمد` finds `أَحْمَد`.

Formats:

1. Plain (default): `id`, source and translation separated by tabs, one entry per line.
2. `--tsv`: a header line and every field, with tabs, newlines and backslashes escaped as `\t`, `\n` and `\\`.
3. `--csv`: the same columns as standard CSV.
4. `--json`: an array with every stored detail.

## Languages

```sh
pock langs
pock langs --json
```

Languages can be given as codes (`ar`, `zh-CN`), locale names (`ar_EG.UTF-8`) or English names (`arabic`).

## Privacy

Text is sent only to the engine that translates it. History stays on your machine. Nothing else leaves your computer.
