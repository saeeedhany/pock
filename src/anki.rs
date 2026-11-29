use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

pub use crate::config::AnkiConfig;
use crate::history::Store;
use crate::lang;
use crate::model::Translation;

pub const NOTE_TYPE: &str = "pock";
pub const NOTE_FIELDS: [&str; 7] = ["Word", "Translation", "Reading", "Meanings", "Example", "Sound", "Languages"];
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
const CSS: &str = ".card { font-family: \"Noto Sans\", \"Noto Sans Arabic\", sans-serif; font-size: 22px; text-align: center; line-height: 1.5; }
.word { font-size: 36px; }
.translation { font-size: 28px; }
.reading, .langs { font-size: 15px; opacity: 0.6; }
.meanings { font-size: 18px; margin-top: 14px; }
.example { font-size: 17px; font-style: italic; margin-top: 14px; opacity: 0.8; }
.langs { margin-top: 18px; }";

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum AnkiError {
    #[error("Anki is not reachable: {0}")]
    Unreachable(String),
    #[error("already in Anki")]
    Duplicate,
    #[error("{0}")]
    Api(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SyncReport {
    pub sent: usize,
    pub already: usize,
    pub failed: Vec<(String, String)>,
    pub unreachable: bool,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn language_name(code: &str) -> String {
    lang::info(code).map_or_else(|| code.to_string(), |i| i.name.to_string())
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
        ("Languages", format!("{} \u{2192} {}", language_name(&t.source_lang), language_name(&t.target_lang))),
    ]
}

pub struct Anki {
    agent: ureq::Agent,
    url: String,
    deck: String,
}

impl Anki {
    pub fn new(cfg: &AnkiConfig, timeout: Duration) -> Anki {
        Anki { agent: crate::engine::agent(timeout), url: cfg.url.clone(), deck: cfg.deck.clone() }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    fn call(&self, action: &str, params: Value) -> Result<Value, AnkiError> {
        let body = json!({ "action": action, "version": 6, "params": params }).to_string();
        let mut resp = self
            .agent
            .post(&self.url)
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|e| AnkiError::Unreachable(e.to_string()))?;
        let text = resp.body_mut().read_to_string().map_err(|e| AnkiError::Unreachable(e.to_string()))?;
        let reply: Value = serde_json::from_str(&text).map_err(|_| AnkiError::Api(format!("unexpected reply from {}", self.url)))?;
        match reply.get("error").and_then(Value::as_str) {
            Some(e) if e.contains("duplicate") => Err(AnkiError::Duplicate),
            Some(e) => Err(AnkiError::Api(e.to_string())),
            None => Ok(reply.get("result").cloned().unwrap_or(Value::Null)),
        }
    }

    pub fn reachable(&self) -> bool {
        self.call("version", json!({})).is_ok()
    }

    fn has(&self, action: &str, name: &str) -> Result<bool, AnkiError> {
        Ok(self.call(action, json!({}))?.as_array().is_some_and(|names| names.iter().any(|n| n.as_str() == Some(name))))
    }

    fn setup(&self) -> Result<(), AnkiError> {
        if !self.has("deckNames", &self.deck)? {
            self.call("createDeck", json!({ "deck": self.deck }))?;
        }
        if !self.has("modelNames", NOTE_TYPE)? {
            self.call(
                "createModel",
                json!({
                    "modelName": NOTE_TYPE,
                    "inOrderFields": NOTE_FIELDS,
                    "css": CSS,
                    "isCloze": false,
                    "cardTemplates": [{ "Name": NOTE_TYPE, "Front": FRONT, "Back": BACK }],
                }),
            )?;
        }
        Ok(())
    }

    fn add(&self, t: &Translation, id: i64, sound: Option<Vec<u8>>) -> Result<(), AnkiError> {
        let fields: serde_json::Map<String, Value> = fields(t).into_iter().map(|(k, v)| (k.to_string(), Value::String(v))).collect();
        let mut note = json!({
            "deckName": self.deck,
            "modelName": NOTE_TYPE,
            "fields": fields,
            "options": { "allowDuplicate": false, "duplicateScope": "deck" },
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

pub fn star_notice(report: &SyncReport) -> Option<String> {
    if report.sent > 0 {
        Some("Starred, sent to Anki".to_string())
    } else if report.already > 0 {
        Some("Starred, already in Anki".to_string())
    } else if report.unreachable {
        Some("Starred, will go to Anki when it is open".to_string())
    } else {
        report.failed.first().map(|(_, why)| format!("Starred, Anki said: {why}"))
    }
}

pub fn sync(anki: &Anki, store: &Store, sound: &dyn Fn(&Translation) -> Option<Vec<u8>>, now: i64) -> SyncReport {
    let mut report = SyncReport::default();
    let pending = match store.pending_anki() {
        Ok(p) => p,
        Err(e) => {
            report.failed.push(("history".to_string(), e.to_string()));
            return report;
        }
    };
    if pending.is_empty() {
        return report;
    }
    match anki.setup() {
        Ok(()) => {}
        Err(AnkiError::Unreachable(_)) => {
            report.unreachable = true;
            return report;
        }
        Err(e) => {
            report.failed.push(("Anki".to_string(), e.to_string()));
            return report;
        }
    }
    for entry in pending {
        let t = &entry.translation;
        let mark = |r: &mut usize| {
            if store.mark_anki_sent(entry.id, now).is_ok() {
                *r += 1;
            }
        };
        match anki.add(t, entry.id, sound(t)) {
            Ok(()) => mark(&mut report.sent),
            Err(AnkiError::Duplicate) => mark(&mut report.already),
            Err(AnkiError::Unreachable(_)) => {
                report.unreachable = true;
                break;
            }
            Err(AnkiError::Api(m)) => report.failed.push((t.source_text.clone(), m)),
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{Origin, Store};
    use crate::model::{DictEntry, DictGroup, Translation};
    use serde_json::{Value, json};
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
                        let len = text[..end].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap_or(0);
                        if got.len() >= end + 4 + len {
                            break Some(got[end + 4..end + 4 + len].to_vec());
                        }
                    }
                };
                let Some(body) = body else { continue };
                let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                let action = req["action"].as_str().unwrap_or_default().to_string();
                seen.lock().unwrap().push((action.clone(), req["params"].clone()));
                let reply = respond(&action, &req["params"]).to_string();
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", reply.len(), reply);
            }
        });
        (url, calls)
    }

    fn fresh_anki(action: &str, _: &Value) -> Value {
        match action {
            "deckNames" | "modelNames" => json!({"result": [], "error": null}),
            "addNote" => json!({"result": 1500000000000u64, "error": null}),
            _ => json!({"result": null, "error": null}),
        }
    }

    fn cfg(url: &str) -> AnkiConfig {
        AnkiConfig { enabled: true, url: url.to_string(), deck: "pock".to_string() }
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
                DictGroup { pos: "verb".into(), entries: ["ركض", "جري", "شغل"].iter().map(|w| DictEntry { word: w.to_string(), reverse: vec![], score: 0.1 }).collect() },
                DictGroup { pos: "noun".into(), entries: vec![DictEntry { word: "جولة".into(), reverse: vec![], score: 0.1 }] },
                DictGroup { pos: "adjective".into(), entries: vec![DictEntry { word: "x".into(), reverse: vec![], score: 0.1 }] },
            ],
            examples: vec!["I <b>run</b> every day".into(), "second".into()],
            ..Default::default()
        }
    }

    fn starred_store() -> (Store, i64) {
        let s = Store::open_in_memory().unwrap();
        let id = s.record(&run_tr(), Origin::Popup, 10).unwrap();
        s.set_starred(id, true).unwrap();
        (s, id)
    }

    fn no_sound(_: &Translation) -> Option<Vec<u8>> {
        None
    }

    fn actions(calls: &Calls) -> Vec<String> {
        calls.lock().unwrap().iter().map(|(a, _)| a.clone()).collect()
    }

    #[test]
    fn star_notice_reads_the_report() {
        let r = |sent, already, failed: &[(&str, &str)], unreachable| SyncReport {
            sent,
            already,
            failed: failed.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
            unreachable,
        };
        assert_eq!(star_notice(&r(1, 0, &[], false)).as_deref(), Some("Starred, sent to Anki"));
        assert_eq!(star_notice(&r(0, 1, &[], false)).as_deref(), Some("Starred, already in Anki"));
        assert_eq!(star_notice(&r(0, 0, &[], true)).as_deref(), Some("Starred, will go to Anki when it is open"));
        assert_eq!(star_notice(&r(0, 0, &[("Anki", "valid api key must be provided")], false)).as_deref(), Some("Starred, Anki said: valid api key must be provided"));
        assert_eq!(star_notice(&r(0, 0, &[], false)), None);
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
    fn source_reading_wins_over_the_translation_reading() {
        let mut t = run_tr();
        t.source_translit = Some("rʌn".into());
        let f: std::collections::HashMap<_, _> = fields(&t).into_iter().collect();
        assert_eq!(f["Reading"], "rʌn");
    }

    #[test]
    fn sync_creates_deck_and_note_type_once_then_adds() {
        let (url, calls) = fake(fresh_anki);
        let (store, id) = starred_store();
        let anki = Anki::new(&cfg(&url), std::time::Duration::from_secs(2));
        let report = sync(&anki, &store, &no_sound, 20);
        assert_eq!((report.sent, report.already, report.failed.len(), report.unreachable), (1, 0, 0, false));
        let a = actions(&calls);
        for needed in ["deckNames", "createDeck", "modelNames", "createModel", "addNote"] {
            assert!(a.contains(&needed.to_string()), "{a:?}");
        }
        let add = calls.lock().unwrap().iter().find(|(a, _)| a == "addNote").unwrap().1.clone();
        assert_eq!(add["note"]["deckName"], "pock");
        assert_eq!(add["note"]["modelName"], "pock");
        assert_eq!(add["note"]["fields"]["Word"], "run");
        assert_eq!(add["note"]["options"]["allowDuplicate"], false);
        assert!(add["note"].get("audio").is_none());
        assert!(store.pending_anki().unwrap().is_empty());
        assert!(store.get(id).unwrap().is_some());
        calls.lock().unwrap().clear();
        let again = sync(&anki, &store, &no_sound, 30);
        assert_eq!(again.sent, 0);
        assert!(calls.lock().unwrap().is_empty(), "nothing pending means no requests");
    }

    #[test]
    fn existing_deck_and_note_type_are_not_created_again() {
        let (url, calls) = fake(|action, _| match action {
            "deckNames" => json!({"result": ["Default", "pock"], "error": null}),
            "modelNames" => json!({"result": ["Basic", "pock"], "error": null}),
            "addNote" => json!({"result": 1, "error": null}),
            _ => json!({"result": null, "error": null}),
        });
        let (store, _) = starred_store();
        sync(&Anki::new(&cfg(&url), std::time::Duration::from_secs(2)), &store, &no_sound, 20);
        let a = actions(&calls);
        assert!(!a.contains(&"createDeck".to_string()) && !a.contains(&"createModel".to_string()), "{a:?}");
    }

    #[test]
    fn duplicate_counts_as_already_there() {
        let (url, _) = fake(|action, p| match action {
            "addNote" => json!({"result": null, "error": "cannot create note because it is a duplicate"}),
            _ => fresh_anki(action, p),
        });
        let (store, _) = starred_store();
        let report = sync(&Anki::new(&cfg(&url), std::time::Duration::from_secs(2)), &store, &no_sound, 20);
        assert_eq!((report.sent, report.already, report.failed.len()), (0, 1, 0));
        assert!(store.pending_anki().unwrap().is_empty());
    }

    #[test]
    fn anki_error_keeps_the_row_pending() {
        let (url, _) = fake(|_, _| json!({"result": null, "error": "valid api key must be provided"}));
        let (store, _) = starred_store();
        let report = sync(&Anki::new(&cfg(&url), std::time::Duration::from_secs(2)), &store, &no_sound, 20);
        assert_eq!(report.sent, 0);
        assert!(report.failed.iter().any(|(_, m)| m.contains("valid api key")), "{:?}", report.failed);
        assert_eq!(store.pending_anki().unwrap().len(), 1);
    }

    #[test]
    fn closed_anki_is_unreachable() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let (store, _) = starred_store();
        let anki = Anki::new(&cfg(&format!("http://127.0.0.1:{port}")), std::time::Duration::from_secs(2));
        assert!(!anki.reachable());
        let report = sync(&anki, &store, &no_sound, 20);
        assert!(report.unreachable);
        assert_eq!(store.pending_anki().unwrap().len(), 1);
    }

    #[test]
    fn sound_goes_in_as_audio() {
        let (url, calls) = fake(fresh_anki);
        let (store, id) = starred_store();
        let sound = |_: &Translation| Some(vec![1u8, 2, 3]);
        sync(&Anki::new(&cfg(&url), std::time::Duration::from_secs(2)), &store, &sound, 20);
        let add = calls.lock().unwrap().iter().find(|(a, _)| a == "addNote").unwrap().1.clone();
        assert_eq!(add["note"]["audio"][0]["data"], "AQID");
        assert_eq!(add["note"]["audio"][0]["filename"], format!("pock-{id}.mp3"));
        assert_eq!(add["note"]["audio"][0]["fields"][0], "Sound");
    }
}
