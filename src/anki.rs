use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

pub use crate::config::AnkiConfig;
use crate::config::{Config, SpeechConfig, SpeechProvider};
use crate::history::Store;
use crate::lang;
use crate::model::Translation;

pub const NOTE_TYPE: &str = "pock";
pub const NOTE_TYPE_REVERSED: &str = "pock (and reversed card)";
pub const NOTE_FIELDS: [&str; 7] = ["Word", "Translation", "Reading", "Meanings", "Example", "Sound", "Languages"];
pub const POPUP_LIMIT: usize = 10;
const MEANING_GROUPS: usize = 2;
const MEANING_WORDS: usize = 6;

const FRONT: &str = r#"<div class="word" dir="auto">{{Word}}</div>"#;
const BACK: &str = r#"{{FrontSide}}
<hr id="answer">
<div class="translation" dir="auto">{{Translation}}</div>
{{#Reading}}<div class="reading" dir="auto">{{Reading}}</div>{{/Reading}}
{{#Meanings}}<div class="meanings" dir="auto">{{Meanings}}</div>{{/Meanings}}
{{#Example}}<div class="example" dir="auto">{{Example}}</div>{{/Example}}
<div class="langs">{{Languages}}</div>
{{Sound}}"#;
const REVERSE_FRONT: &str = r#"<div class="translation" dir="auto">{{Translation}}</div>"#;
const REVERSE_BACK: &str = r#"{{FrontSide}}
<hr id="answer">
<div class="word" dir="auto">{{Word}}</div>
{{#Reading}}<div class="reading" dir="auto">{{Reading}}</div>{{/Reading}}
{{#Example}}<div class="example" dir="auto">{{Example}}</div>{{/Example}}
<div class="langs">{{Languages}}</div>
{{Sound}}"#;
pub const CSS: &str = ".card { font-family: \"Noto Sans\", \"Noto Sans Arabic\", sans-serif; font-size: 22px; text-align: center; line-height: 1.5; }
.word { font-size: 36px; }
.translation { font-size: 28px; }
.reading, .langs { font-size: 15px; opacity: 0.6; }
.meanings { font-size: 18px; margin-top: 14px; }
.example { font-size: 17px; font-style: italic; margin-top: 14px; opacity: 0.8; }
.langs { margin-top: 18px; }";

pub fn note_type(reverse: bool) -> &'static str {
    if reverse { NOTE_TYPE_REVERSED } else { NOTE_TYPE }
}

pub fn templates(reverse: bool) -> Vec<(&'static str, &'static str, &'static str)> {
    if reverse { vec![("Word", FRONT, BACK), ("Translation", REVERSE_FRONT, REVERSE_BACK)] } else { vec![(NOTE_TYPE, FRONT, BACK)] }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum AnkiError {
    #[error("Anki is not reachable: {0}")]
    Unreachable(String),
    #[error("{0}")]
    Api(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Sent,
    Already,
    Failed(String),
    Waiting,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SyncReport {
    pub sent: usize,
    pub already: usize,
    pub failed: Vec<(String, String)>,
    pub unreachable: bool,
    pub outcomes: Vec<(i64, Outcome)>,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\n', "<br>")
}

pub fn fields(t: &Translation) -> Vec<(&'static str, String)> {
    let reading = t.source_translit.as_ref().or(t.target_translit.as_ref()).map(|r| escape(r)).unwrap_or_default();
    let sep = if lang::is_rtl(&t.target_lang) { "\u{060C} " } else { ", " };
    let meanings: Vec<String> = t
        .dictionary
        .iter()
        .take(MEANING_GROUPS)
        .map(|g| {
            let words: Vec<String> = g.entries.iter().take(MEANING_WORDS).map(|e| escape(&e.word)).collect();
            format!("{}  {}", escape(&g.pos), words.join(sep))
        })
        .collect();
    vec![
        ("Word", escape(&t.source_text)),
        ("Translation", escape(&t.text)),
        ("Reading", reading),
        ("Meanings", meanings.join("<br>")),
        ("Example", t.examples.first().map(|e| escape(e)).unwrap_or_default()),
        ("Sound", String::new()),
        ("Languages", format!("{} \u{2192} {}", lang::name(&t.source_lang), lang::name(&t.target_lang))),
    ]
}

fn search_value(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('*', "\\*").replace('_', "\\_")
}

pub fn search_query(deck: &str, t: &Translation) -> String {
    let f = fields(t);
    let get = |name: &str| f.iter().find(|(n, _)| *n == name).map(|(_, v)| search_value(v)).unwrap_or_default();
    format!("deck:\"{}\" (note:{NOTE_TYPE} OR \"note:{NOTE_TYPE_REVERSED}\") \"Word:{}\" \"Languages:{}\"", search_value(deck), get("Word"), get("Languages"))
}

pub fn pronunciation(speech: &SpeechConfig, timeout: Duration) -> impl Fn(&Translation) -> Option<Vec<u8>> + Send + 'static {
    let google = speech.provider == SpeechProvider::Google;
    let url = speech.google_url.clone().unwrap_or_else(|| crate::speech::TTS_URL.to_string());
    move |t: &Translation| {
        if !google {
            return None;
        }
        let mut bytes = Vec::new();
        for chunk in crate::speech::tts_chunks(&t.source_text) {
            bytes.extend(crate::speech::fetch_google(&url, &chunk, &t.source_lang, timeout).ok()?);
        }
        (!bytes.is_empty()).then_some(bytes)
    }
}

pub struct Anki {
    agent: ureq::Agent,
    url: String,
    deck: String,
    key: Option<String>,
    reverse: bool,
}

impl Anki {
    pub fn new(cfg: &AnkiConfig, timeout: Duration) -> Anki {
        Anki { agent: crate::engine::agent(timeout), url: cfg.url.clone(), deck: cfg.deck.clone(), key: cfg.key.clone(), reverse: cfg.reverse }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    fn call(&self, action: &str, params: Value) -> Result<Value, AnkiError> {
        let mut body = json!({ "action": action, "version": 6, "params": params });
        if let Some(key) = &self.key {
            body["key"] = json!(key);
        }
        let mut resp =
            self.agent.post(&self.url).header("Content-Type", "application/json").send(body.to_string()).map_err(|e| AnkiError::Unreachable(e.to_string()))?;
        let text = resp.body_mut().read_to_string().map_err(|e| AnkiError::Unreachable(e.to_string()))?;
        let reply: Value = serde_json::from_str(&text).map_err(|_| AnkiError::Api(format!("unexpected reply from {}", self.url)))?;
        match reply.get("error").and_then(Value::as_str) {
            Some(e) => Err(AnkiError::Api(e.to_string())),
            None => Ok(reply.get("result").cloned().unwrap_or(Value::Null)),
        }
    }

    pub fn check(&self) -> Result<(), AnkiError> {
        self.call("version", json!({})).map(|_| ())
    }

    fn names(&self, action: &str, params: Value) -> Result<Vec<String>, AnkiError> {
        Ok(self.call(action, params)?.as_array().map(|a| a.iter().filter_map(|n| n.as_str().map(str::to_string)).collect()).unwrap_or_default())
    }

    fn setup(&self) -> Result<(), AnkiError> {
        if !self.names("deckNames", json!({}))?.contains(&self.deck) {
            self.call("createDeck", json!({ "deck": self.deck }))?;
        }
        let name = note_type(self.reverse);
        if self.names("modelNames", json!({}))?.iter().any(|n| n == name) {
            let have = self.names("modelFieldNames", json!({ "modelName": name }))?;
            if !NOTE_FIELDS.iter().all(|f| have.iter().any(|h| h == f)) {
                return Err(AnkiError::Api(format!(
                    "Anki already has a note type called {name} with other fields; rename it in Anki and pock will make its own"
                )));
            }
            return Ok(());
        }
        let cards: Vec<Value> = templates(self.reverse).into_iter().map(|(n, front, back)| json!({ "Name": n, "Front": front, "Back": back })).collect();
        let created = self.call(
            "createModel",
            json!({
                "modelName": name,
                "inOrderFields": NOTE_FIELDS,
                "css": CSS,
                "isCloze": false,
                "cardTemplates": cards,
            }),
        );
        match created {
            Err(AnkiError::Api(e)) if e.contains("already exists") => Ok(()),
            other => other.map(|_| ()),
        }
    }

    fn exists(&self, t: &Translation) -> Result<bool, AnkiError> {
        Ok(self.call("findNotes", json!({ "query": search_query(&self.deck, t) }))?.as_array().is_some_and(|a| !a.is_empty()))
    }

    fn add(&self, t: &Translation, id: i64, sound: Option<Vec<u8>>) -> Result<(), AnkiError> {
        let fields: serde_json::Map<String, Value> = fields(t).into_iter().map(|(k, v)| (k.to_string(), Value::String(v))).collect();
        let mut note = json!({
            "deckName": self.deck,
            "modelName": note_type(self.reverse),
            "fields": fields,
            "options": { "allowDuplicate": true },
            "tags": ["pock"],
        });
        if let Some(bytes) = sound {
            note["audio"] = json!([{
                "data": base64::engine::general_purpose::STANDARD.encode(bytes),
                "filename": format!("pock-{id}.mp3"),
                "fields": ["Sound"],
            }]);
        }
        self.call("addNote", json!({ "note": note }))?;
        Ok(())
    }
}

pub fn sync(anki: &Anki, store: &Store, sound: &dyn Fn(&Translation) -> Option<Vec<u8>>, now: i64, first: Option<i64>, limit: Option<usize>) -> SyncReport {
    let mut report = SyncReport::default();
    let mut pending = match store.pending_anki() {
        Ok(p) => p,
        Err(e) => {
            report.failed.push(("history".to_string(), e.to_string()));
            return report;
        }
    };
    if pending.is_empty() {
        return report;
    }
    if let Some(id) = first
        && let Some(i) = pending.iter().position(|e| e.id == id)
    {
        let entry = pending.remove(i);
        pending.insert(0, entry);
    }
    let mut waiting: Vec<i64> = pending.iter().map(|e| e.id).collect();
    let finish = |mut report: SyncReport, waiting: Vec<i64>| {
        report.outcomes.extend(waiting.into_iter().map(|id| (id, Outcome::Waiting)));
        report
    };
    match anki.setup() {
        Ok(()) => {}
        Err(AnkiError::Unreachable(_)) => {
            report.unreachable = true;
            return finish(report, waiting);
        }
        Err(e) => {
            report.failed.push(("Anki".to_string(), e.to_string()));
            report.outcomes.extend(waiting.into_iter().map(|id| (id, Outcome::Failed(e.to_string()))));
            return report;
        }
    }
    for entry in pending.iter().take(limit.unwrap_or(usize::MAX)) {
        let t = &entry.translation;
        let result = match anki.exists(t) {
            Ok(true) => Ok(Outcome::Already),
            Ok(false) => anki.add(t, entry.id, sound(t)).map(|()| Outcome::Sent),
            Err(e) => Err(e),
        };
        let outcome = match result {
            Ok(o) if store.mark_anki_sent(entry.id, now).is_ok() => o,
            Ok(_) => Outcome::Failed("could not record it in history".to_string()),
            Err(AnkiError::Unreachable(_)) => {
                report.unreachable = true;
                break;
            }
            Err(AnkiError::Api(m)) => Outcome::Failed(m),
        };
        match &outcome {
            Outcome::Sent => report.sent += 1,
            Outcome::Already => report.already += 1,
            Outcome::Failed(m) => report.failed.push((t.source_text.clone(), m.clone())),
            Outcome::Waiting => {}
        }
        waiting.retain(|id| *id != entry.id);
        report.outcomes.push((entry.id, outcome));
    }
    finish(report, waiting)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exported {
    pub words: usize,
    pub with_sound: usize,
}

pub const NOTHING_STARRED: &str = "no starred words yet; star words with f in the popup or s in pock archive";

pub fn export(
    store: &Store,
    out: &std::path::Path,
    cfg: &AnkiConfig,
    sound: &(dyn Fn(&Translation) -> Option<Vec<u8>> + Sync),
    now: i64,
) -> Result<Exported, String> {
    let mut entries = store.search(&crate::history::Query { starred_only: true, ..Default::default() }).map_err(|e| e.to_string())?;
    if entries.is_empty() {
        return Err(NOTHING_STARRED.to_string());
    }
    entries.reverse();
    let per_worker = entries.len().div_ceil(4);
    let sounds: Vec<Option<Vec<u8>>> = std::thread::scope(|s| {
        let workers: Vec<_> =
            entries.chunks(per_worker).map(|chunk| s.spawn(move || chunk.iter().map(|e| sound(&e.translation)).collect::<Vec<_>>())).collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
    });
    let with_sound = sounds.iter().filter(|s| s.is_some()).count();
    let notes: Vec<crate::apkg::Note> = entries
        .into_iter()
        .zip(sounds.into_iter().chain(std::iter::repeat(None)))
        .map(|(e, sound)| crate::apkg::Note { id: e.id, translation: e.translation, sound })
        .collect();
    crate::apkg::write(out, &cfg.deck, &notes, cfg.reverse, now).map_err(|e| e.to_string())?;
    Ok(Exported { words: notes.len(), with_sound })
}

pub fn send_starred(config: &Config, row: i64) -> SyncReport {
    let timeout = Duration::from_millis(config.engines.timeout_ms);
    let anki = Anki::new(&config.anki, timeout);
    let sound = pronunciation(&config.speech, timeout);
    match Store::open(&crate::config::history_path()) {
        Ok(store) => sync(&anki, &store, &sound, crate::history::now(), Some(row), Some(POPUP_LIMIT)),
        Err(e) => SyncReport { failed: vec![("history".to_string(), e.to_string())], ..Default::default() },
    }
}

pub fn star_notice(report: &SyncReport, row: i64) -> Option<String> {
    let outcome = report.outcomes.iter().find(|(id, _)| *id == row).map(|(_, o)| o)?;
    Some(match outcome {
        Outcome::Sent => "Starred, sent to Anki".to_string(),
        Outcome::Already => "Starred, already in Anki".to_string(),
        Outcome::Failed(why) => format!("Starred, Anki said: {why}"),
        Outcome::Waiting if report.unreachable => "Starred, will go to Anki when it is open".to_string(),
        Outcome::Waiting => "Starred, will go to Anki with the next sync".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{Origin, Store};
    use crate::model::{DictEntry, DictGroup, Translation};
    use serde_json::{Value, json};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    type Calls = Arc<Mutex<Vec<(String, Value)>>>;

    fn fake(respond: impl Fn(&str, &Value) -> Value + Send + Sync + 'static) -> (String, Calls) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let calls: Calls = Arc::default();
        let seen = calls.clone();
        let respond = Arc::new(respond);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let seen = seen.clone();
                let respond = respond.clone();
                std::thread::spawn(move || {
                    let mut got = Vec::new();
                    let mut buf = [0u8; 65536];
                    let body = loop {
                        let Ok(n) = stream.read(&mut buf) else { break None };
                        if n == 0 {
                            break None;
                        }
                        got.extend_from_slice(&buf[..n]);
                        let text = String::from_utf8_lossy(&got).to_string();
                        if let Some(end) = text.find("\r\n\r\n") {
                            let len = text[..end]
                                .lines()
                                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()))
                                .unwrap_or(0);
                            if got.len() >= end + 4 + len {
                                break Some(got[end + 4..end + 4 + len].to_vec());
                            }
                        }
                    };
                    let Some(body) = body else { return };
                    let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                    let action = req["action"].as_str().unwrap_or_default().to_string();
                    seen.lock().unwrap().push((action.clone(), req.clone()));
                    let reply = respond(&action, &req["params"]).to_string();
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        reply.len(),
                        reply
                    );
                });
            }
        });
        (url, calls)
    }

    fn fresh_anki(action: &str, _: &Value) -> Value {
        match action {
            "deckNames" | "modelNames" | "findNotes" => json!({"result": [], "error": null}),
            "addNote" => json!({"result": 1500000000000u64, "error": null}),
            _ => json!({"result": null, "error": null}),
        }
    }

    fn cfg(url: &str) -> AnkiConfig {
        AnkiConfig { enabled: true, url: url.to_string(), deck: "pock".to_string(), key: None, reverse: false }
    }

    fn anki(url: &str) -> Anki {
        Anki::new(&cfg(url), Duration::from_secs(2))
    }

    fn run_tr() -> Translation {
        Translation {
            source_text: "run".into(),
            text: "يجري".into(),
            source_lang: "en".into(),
            target_lang: "ar".into(),
            engine: "google".into(),
            target_translit: Some("yajri".into()),
            dictionary: vec![
                DictGroup {
                    pos: "verb".into(),
                    entries: ["ركض", "جري", "شغل"].iter().map(|w| DictEntry { word: w.to_string(), reverse: vec![], score: 0.1 }).collect(),
                },
                DictGroup { pos: "noun".into(), entries: vec![DictEntry { word: "جولة".into(), reverse: vec![], score: 0.1 }] },
                DictGroup { pos: "adjective".into(), entries: vec![DictEntry { word: "x".into(), reverse: vec![], score: 0.1 }] },
            ],
            examples: vec!["I <b>run</b> every day".into(), "second".into()],
            ..Default::default()
        }
    }

    fn starred(s: &Store, t: &Translation, now: i64) -> i64 {
        let id = s.record(t, Origin::Popup, now).unwrap();
        s.set_starred(id, true).unwrap();
        id
    }

    fn starred_store() -> (Store, i64) {
        let s = Store::open_in_memory().unwrap();
        let id = starred(&s, &run_tr(), 10);
        (s, id)
    }

    fn no_sound(_: &Translation) -> Option<Vec<u8>> {
        None
    }

    fn actions(calls: &Calls) -> Vec<String> {
        calls.lock().unwrap().iter().map(|(a, _)| a.clone()).collect()
    }

    fn request(calls: &Calls, action: &str) -> Vec<Value> {
        calls.lock().unwrap().iter().filter(|(a, _)| a == action).map(|(_, r)| r.clone()).collect()
    }

    #[test]
    fn fields_fill_from_a_translation() {
        let f: std::collections::HashMap<_, _> = fields(&run_tr()).into_iter().collect();
        assert_eq!(f["Word"], "run");
        assert_eq!(f["Translation"], "يجري");
        assert_eq!(f["Reading"], "yajri");
        assert_eq!(f["Meanings"], "verb  ركض، جري، شغل<br>noun  جولة");
        assert_eq!(f["Example"], "I &lt;b&gt;run&lt;/b&gt; every day");
        assert_eq!(f["Languages"], "English → Arabic");
        assert_eq!(f["Sound"], "");
        let names: Vec<&str> = fields(&run_tr()).into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, NOTE_FIELDS);
    }

    #[test]
    fn line_breaks_survive() {
        let mut t = run_tr();
        t.source_text = "first line\nsecond line".into();
        let f: std::collections::HashMap<_, _> = fields(&t).into_iter().collect();
        assert_eq!(f["Word"], "first line<br>second line");
    }

    #[test]
    fn source_reading_wins_over_the_translation_reading() {
        let mut t = run_tr();
        t.source_translit = Some("rʌn".into());
        let f: std::collections::HashMap<_, _> = fields(&t).into_iter().collect();
        assert_eq!(f["Reading"], "rʌn");
    }

    #[test]
    fn search_query_names_word_and_languages_safely() {
        let mut t = run_tr();
        t.source_text = "say \"hi\"_*".into();
        let q = search_query("My deck", &t);
        assert_eq!(q, r#"deck:"My deck" (note:pock OR "note:pock (and reversed card)") "Word:say &quot;hi&quot;\_\*" "Languages:English → Arabic""#);
    }

    #[test]
    fn export_writes_starred_words_oldest_first() {
        let store = Store::open_in_memory().unwrap();
        let mut walk = run_tr();
        walk.source_text = "walk".into();
        let mut sit = run_tr();
        sit.source_text = "sit".into();
        starred(&store, &walk, 20);
        store.record(&sit, Origin::Cli, 15).unwrap();
        starred(&store, &run_tr(), 10);
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("deck.apkg");
        let sound = |t: &Translation| (t.source_text == "run").then(|| vec![9u8]);
        let done = export(&store, &out, &cfg("http://unused"), &sound, 30).unwrap();
        assert_eq!(done, Exported { words: 2, with_sound: 1 });
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut zip.by_name("collection.anki2").unwrap(), &mut bytes).unwrap();
        let db = dir.path().join("c.anki2");
        std::fs::write(&db, bytes).unwrap();
        let conn = rusqlite::Connection::open(&db).unwrap();
        let words: Vec<String> = conn.prepare("SELECT sfld FROM notes ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(words, vec!["run", "walk"]);
    }

    #[test]
    fn export_with_nothing_starred_says_how_to_star() {
        let store = Store::open_in_memory().unwrap();
        store.record(&run_tr(), Origin::Cli, 1).unwrap();
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(export(&store, &dir.path().join("x.apkg"), &cfg("http://unused"), &no_sound, 2), Err(NOTHING_STARRED.to_string()));
        assert!(!dir.path().join("x.apkg").exists());
    }

    #[test]
    fn reverse_makes_a_note_type_with_two_cards() {
        let (url, calls) = fake(fresh_anki);
        let (store, _) = starred_store();
        let anki = Anki::new(&AnkiConfig { reverse: true, ..cfg(&url) }, Duration::from_secs(2));
        assert_eq!(sync(&anki, &store, &no_sound, 20, None, None).sent, 1);
        let model = &request(&calls, "createModel")[0]["params"];
        assert_eq!(model["modelName"], NOTE_TYPE_REVERSED);
        let cards = model["cardTemplates"].as_array().unwrap();
        assert_eq!(cards.len(), 2);
        assert!(cards[1]["Front"].as_str().unwrap().contains("{{Translation}}"));
        assert_eq!(request(&calls, "addNote")[0]["params"]["note"]["modelName"], NOTE_TYPE_REVERSED);
    }

    #[test]
    fn sync_creates_deck_and_note_type_once_then_adds() {
        let (url, calls) = fake(fresh_anki);
        let (store, id) = starred_store();
        let report = sync(&anki(&url), &store, &no_sound, 20, None, None);
        assert_eq!((report.sent, report.already, report.failed.len(), report.unreachable), (1, 0, 0, false));
        assert_eq!(report.outcomes, vec![(id, Outcome::Sent)]);
        let a = actions(&calls);
        for needed in ["deckNames", "createDeck", "modelNames", "createModel", "findNotes", "addNote"] {
            assert!(a.contains(&needed.to_string()), "{a:?}");
        }
        let add = &request(&calls, "addNote")[0]["params"]["note"];
        assert_eq!(add["deckName"], "pock");
        assert_eq!(add["modelName"], "pock");
        assert_eq!(add["fields"]["Word"], "run");
        assert!(add.get("audio").is_none());
        assert!(store.pending_anki().unwrap().is_empty());
        calls.lock().unwrap().clear();
        assert_eq!(sync(&anki(&url), &store, &no_sound, 30, None, None).sent, 0);
        assert!(calls.lock().unwrap().is_empty(), "nothing pending means no requests");
    }

    #[test]
    fn the_same_word_in_two_language_pairs_becomes_two_cards() {
        let (url, calls) = fake(fresh_anki);
        let store = Store::open_in_memory().unwrap();
        starred(&store, &run_tr(), 10);
        let mut fr = run_tr();
        fr.target_lang = "fr".into();
        fr.text = "courir".into();
        starred(&store, &fr, 11);
        let report = sync(&anki(&url), &store, &no_sound, 20, None, None);
        assert_eq!(report.sent, 2);
        let queries: Vec<String> = request(&calls, "findNotes").iter().map(|r| r["params"]["query"].as_str().unwrap().to_string()).collect();
        assert!(queries.iter().any(|q| q.contains("Languages:English → French")), "{queries:?}");
    }

    #[test]
    fn a_card_already_there_is_counted_and_gets_no_sound() {
        let (url, calls) = fake(|action, p| match action {
            "findNotes" => json!({"result": [42], "error": null}),
            _ => fresh_anki(action, p),
        });
        let (store, id) = starred_store();
        let fetched = AtomicUsize::new(0);
        let sound = |_: &Translation| {
            fetched.fetch_add(1, Ordering::SeqCst);
            Some(vec![1u8])
        };
        let report = sync(&anki(&url), &store, &sound, 20, None, None);
        assert_eq!((report.sent, report.already), (0, 1));
        assert_eq!(report.outcomes, vec![(id, Outcome::Already)]);
        assert_eq!(fetched.load(Ordering::SeqCst), 0);
        assert!(request(&calls, "addNote").is_empty());
        assert!(store.pending_anki().unwrap().is_empty());
    }

    #[test]
    fn existing_deck_and_note_type_are_not_created_again() {
        let (url, calls) = fake(|action, p| match action {
            "deckNames" => json!({"result": ["Default", "pock"], "error": null}),
            "modelNames" => json!({"result": ["Basic", "pock"], "error": null}),
            "modelFieldNames" => json!({"result": NOTE_FIELDS, "error": null}),
            _ => fresh_anki(action, p),
        });
        let (store, _) = starred_store();
        assert_eq!(sync(&anki(&url), &store, &no_sound, 20, None, None).sent, 1);
        let a = actions(&calls);
        assert!(!a.contains(&"createDeck".to_string()) && !a.contains(&"createModel".to_string()), "{a:?}");
    }

    #[test]
    fn a_foreign_note_type_called_pock_is_reported() {
        let (url, _) = fake(|action, p| match action {
            "modelNames" => json!({"result": ["pock"], "error": null}),
            "modelFieldNames" => json!({"result": ["Front", "Back"], "error": null}),
            _ => fresh_anki(action, p),
        });
        let (store, _) = starred_store();
        let report = sync(&anki(&url), &store, &no_sound, 20, None, None);
        assert!(report.failed.iter().any(|(_, m)| m.contains("other fields")), "{:?}", report.failed);
        assert_eq!(store.pending_anki().unwrap().len(), 1);
    }

    #[test]
    fn a_note_type_made_at_the_same_moment_is_fine() {
        let (url, _) = fake(|action, p| match action {
            "createModel" => json!({"result": null, "error": "Model name already exists"}),
            _ => fresh_anki(action, p),
        });
        let (store, _) = starred_store();
        assert_eq!(sync(&anki(&url), &store, &no_sound, 20, None, None).sent, 1);
    }

    #[test]
    fn an_anki_error_on_add_keeps_the_row_pending() {
        let (url, _) = fake(|action, p| match action {
            "addNote" => json!({"result": null, "error": "valid api key must be provided"}),
            _ => fresh_anki(action, p),
        });
        let (store, id) = starred_store();
        let report = sync(&anki(&url), &store, &no_sound, 20, None, None);
        assert_eq!(report.sent, 0);
        assert_eq!(report.outcomes, vec![(id, Outcome::Failed("valid api key must be provided".into()))]);
        assert_eq!(store.pending_anki().unwrap().len(), 1);
    }

    #[test]
    fn anki_going_away_after_setup_stops_and_keeps_rows() {
        let (url, _) = fake(|action, p| {
            if action == "addNote" {
                std::thread::sleep(Duration::from_millis(1500));
            }
            fresh_anki(action, p)
        });
        let (store, id) = starred_store();
        let slow = Anki::new(&cfg(&url), Duration::from_millis(500));
        let report = sync(&slow, &store, &no_sound, 20, None, None);
        assert!(report.unreachable);
        assert_eq!(report.outcomes, vec![(id, Outcome::Waiting)]);
        assert_eq!(store.pending_anki().unwrap().len(), 1);
    }

    #[test]
    fn closed_anki_is_unreachable() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let (store, id) = starred_store();
        let a = anki(&format!("http://127.0.0.1:{port}"));
        assert!(matches!(a.check(), Err(AnkiError::Unreachable(_))));
        let report = sync(&a, &store, &no_sound, 20, None, None);
        assert!(report.unreachable);
        assert_eq!(star_notice(&report, id).as_deref(), Some("Starred, will go to Anki when it is open"));
        assert_eq!(store.pending_anki().unwrap().len(), 1);
    }

    #[test]
    fn an_answering_anki_with_an_error_is_not_called_unreachable() {
        let (url, _) = fake(|_, _| json!({"result": null, "error": "valid api key must be provided"}));
        assert_eq!(anki(&url).check(), Err(AnkiError::Api("valid api key must be provided".into())));
    }

    #[test]
    fn the_key_goes_with_every_request() {
        let (url, calls) = fake(fresh_anki);
        let mut c = cfg(&url);
        c.key = Some("secret".into());
        Anki::new(&c, Duration::from_secs(2)).check().unwrap();
        assert_eq!(request(&calls, "version")[0]["key"], "secret");
    }

    #[test]
    fn the_starred_word_goes_first_and_the_limit_holds() {
        let (url, _) = fake(fresh_anki);
        let store = Store::open_in_memory().unwrap();
        let mut ids = Vec::new();
        for (i, w) in ["one", "two", "three"].iter().enumerate() {
            let mut t = run_tr();
            t.source_text = w.to_string();
            ids.push(starred(&store, &t, 10 + i as i64));
        }
        let report = sync(&anki(&url), &store, &no_sound, 20, Some(ids[2]), Some(1));
        assert_eq!(report.sent, 1);
        assert_eq!(star_notice(&report, ids[2]).as_deref(), Some("Starred, sent to Anki"));
        assert_eq!(star_notice(&report, ids[0]).as_deref(), Some("Starred, will go to Anki with the next sync"));
        assert_eq!(store.pending_anki().unwrap().len(), 2);
    }

    #[test]
    fn sound_goes_in_as_audio() {
        let (url, calls) = fake(fresh_anki);
        let (store, id) = starred_store();
        let sound = |_: &Translation| Some(vec![1u8, 2, 3]);
        sync(&anki(&url), &store, &sound, 20, None, None);
        let add = &request(&calls, "addNote")[0]["params"]["note"];
        assert_eq!(add["audio"][0]["data"], "AQID");
        assert_eq!(add["audio"][0]["filename"], format!("pock-{id}.mp3"));
        assert_eq!(add["audio"][0]["fields"][0], "Sound");
    }

    #[test]
    fn pronunciation_follows_the_speech_setting() {
        let speech = SpeechConfig { provider: SpeechProvider::Espeak, google_url: Some("http://127.0.0.1:9/tts".into()) };
        assert!(pronunciation(&speech, Duration::from_secs(1))(&run_tr()).is_none());
    }

    #[test]
    fn long_text_is_pronounced_in_chunks() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut s in listener.incoming().flatten() {
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf);
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nAB");
            }
        });
        let speech = SpeechConfig { provider: SpeechProvider::Google, google_url: Some(format!("http://{addr}/tts")) };
        let mut t = run_tr();
        t.source_text = "This is one sentence. ".repeat(30);
        let chunks = crate::speech::tts_chunks(&t.source_text).len();
        assert!(chunks > 1);
        assert_eq!(pronunciation(&speech, Duration::from_secs(2))(&t).unwrap().len(), 2 * chunks);
    }
}
