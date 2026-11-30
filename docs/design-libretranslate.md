# LibreTranslate engine

## Goal

Translate without sending text to anyone: a LibreTranslate server on the same machine becomes an engine like Google and MyMemory. With espeak for speech, nothing leaves the computer.

## Behaviour

1. The engine is called `libretranslate`. It is never in the default order; you add it to `engines.order` (first, or alone) or pick it with `pock translate --engine libretranslate`.
2. `engines.libretranslate_url` is the server, `http://127.0.0.1:5000` by default. Either the base URL or the full `/translate` URL works. `engines.libretranslate_key` is sent as `api_key` when set, for public servers that need one.
3. Requests are `POST /translate` with a JSON body: `q`, `source` (`auto` when pock does not know it), `target`, `format: "text"` and `alternatives: 3`. A server that refuses alternatives is asked again without them.
4. pock codes are mapped to LibreTranslate's (`iw` to `he`, `jw` to `jv`, `zh-CN` to `zh-Hans`, `zh-TW` to `zh-Hant`), and the detected language comes back through the usual language aliases.
5. Text over 4800 bytes goes in pieces split at sentence ends; later pieces reuse the language detected for the first.
6. Errors map onto the shared engine errors: 429 is rate limited (and cools down like Google), an unsupported language or pair is unsupported, a closed port is a network error ("LibreTranslate can't be reached"), and anything else is an HTTP error.
