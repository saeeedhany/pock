use std::time::Duration;

use serde_json::Value;

pub use crate::engine::status_error;
use crate::engine::{Engine, EngineError, Request, agent, chunk, transport_error};
use crate::model::{Definition, DefinitionGroup, DictEntry, DictGroup, Translation};

pub const GOOGLE_MAX_BYTES: usize = 4800;

const URL: &str = "https://translate.googleapis.com/translate_a/single";
const DATA_TYPES: &[&str] = &["t", "bd", "at", "md", "rm", "ex"];

pub struct Google {
    agent: ureq::Agent,
    url: String,
}

impl Google {
    pub fn new(timeout: Duration, url: Option<String>) -> Google {
        Google { agent: agent(timeout), url: url.unwrap_or_else(|| URL.to_string()) }
    }

    fn call(&self, text: &str, source: &str, target: &str) -> Result<Translation, EngineError> {
        let mut req = self
            .agent
            .post(&self.url)
            .query("client", "gtx")
            .query("sl", source)
            .query("tl", target)
            .query("hl", "en")
            .query("ie", "UTF-8")
            .query("oe", "UTF-8")
            .query("dj", "1");
        for dt in DATA_TYPES {
            req = req.query("dt", *dt);
        }
        let mut resp = req.send_form([("q", text)]).map_err(transport_error)?;
        let status = resp.status().as_u16();
        if status != 200 {
            return Err(status_error(status));
        }
        let body = resp.body_mut().read_to_string().map_err(transport_error)?;
        parse(&body, text, target)
    }
}

impl Engine for Google {
    fn name(&self) -> &'static str {
        "google"
    }

    fn translate(&self, req: &Request) -> Result<Translation, EngineError> {
        let source = req.source.unwrap_or("auto");
        let chunks = chunk::split(req.text, GOOGLE_MAX_BYTES);
        if chunks.len() == 1 {
            return self.call(req.text, source, req.target);
        }
        let mut texts = Vec::with_capacity(chunks.len());
        let mut source_lang = String::new();
        for c in &chunks {
            if c.trim().is_empty() {
                texts.push(c.to_string());
                continue;
            }
            let t = self.call(c, source, req.target)?;
            if source_lang.is_empty() {
                source_lang = t.source_lang;
            }
            texts.push(t.text);
        }
        Ok(Translation {
            source_text: req.text.to_string(),
            text: chunk::join(&chunks, &texts),
            source_lang,
            target_lang: req.target.to_string(),
            engine: "google".to_string(),
            ..Default::default()
        })
    }
}

fn str_of(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

fn non_empty(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.trim().is_empty())
}

fn array<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    array(v, key).iter().filter_map(Value::as_str).map(str::to_string).collect()
}

fn strip_bold(s: &str) -> String {
    s.replace("<b>", "").replace("</b>", "")
}

pub fn parse(body: &str, source_text: &str, target: &str) -> Result<Translation, EngineError> {
    let root: Value = serde_json::from_str(body).map_err(|_| EngineError::BadResponse("not JSON".to_string()))?;
    let sentences = array(&root, "sentences");
    let mut text = String::new();
    let mut found = false;
    let mut source_translit = None;
    let mut target_translit = None;
    for s in sentences {
        if let Some(t) = s.get("trans").and_then(Value::as_str) {
            text.push_str(t);
            found = true;
        }
        if s.get("translit").is_some() || s.get("src_translit").is_some() {
            target_translit = non_empty(str_of(s, "translit"));
            source_translit = non_empty(str_of(s, "src_translit"));
        }
    }
    if !found || text.trim().is_empty() {
        return Err(EngineError::BadResponse("no translation in response".to_string()));
    }

    let dictionary = array(&root, "dict")
        .iter()
        .map(|g| DictGroup {
            pos: str_of(g, "pos").unwrap_or_default(),
            entries: array(g, "entry")
                .iter()
                .map(|e| DictEntry {
                    word: str_of(e, "word").unwrap_or_default(),
                    reverse: strings(e, "reverse_translation"),
                    score: e.get("score").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                })
                .filter(|e| !e.word.is_empty())
                .collect(),
        })
        .filter(|g| !g.entries.is_empty())
        .collect();

    let segments = array(&root, "alternative_translations");
    let mut alternatives: Vec<String> = Vec::new();
    if segments.len() == 1 {
        for a in array(&segments[0], "alternative") {
            if let Some(w) = str_of(a, "word_postproc")
                && w.trim() != text.trim()
                && !alternatives.contains(&w)
            {
                alternatives.push(w);
            }
        }
    }

    let definitions = array(&root, "definitions")
        .iter()
        .map(|g| DefinitionGroup {
            pos: str_of(g, "pos").unwrap_or_default(),
            items: array(g, "entry")
                .iter()
                .filter_map(|e| str_of(e, "gloss").map(|gloss| Definition { gloss, example: non_empty(str_of(e, "example")) }))
                .collect(),
        })
        .filter(|g| !g.items.is_empty())
        .collect();

    let examples =
        root.get("examples").map(|ex| array(ex, "example").iter().filter_map(|e| str_of(e, "text")).map(|t| strip_bold(&t)).collect()).unwrap_or_default();

    Ok(Translation {
        source_text: source_text.to_string(),
        text,
        source_lang: str_of(&root, "src").unwrap_or_default(),
        target_lang: target.to_string(),
        engine: "google".to_string(),
        source_translit,
        target_translit,
        dictionary,
        alternatives,
        definitions,
        examples,
        saved: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORD: &str = include_str!("../../tests/fixtures/google_word_en_ar.json");
    const MULTI: &str = include_str!("../../tests/fixtures/google_multiline_en_ar.json");

    fn serve_once(body: &'static str) -> (String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/translate_a/single", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = vec![0u8; 65536];
            let mut got = Vec::new();
            loop {
                let n = s.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got);
                if let Some(end) = text.find("\r\n\r\n") {
                    let len = text[..end]
                        .lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap()))
                        .unwrap_or(0);
                    if got.len() >= end + 4 + len {
                        break;
                    }
                }
            }
            write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
            String::from_utf8_lossy(&got).into_owned()
        });
        (url, handle)
    }

    #[test]
    fn custom_url_is_used() {
        let (url, server) = serve_once(WORD);
        let g = Google::new(Duration::from_secs(5), Some(url));
        let t = g.translate(&Request { text: "run", source: Some("en"), target: "ar" }).unwrap();
        assert!(!t.text.is_empty());
        let request = server.join().unwrap();
        assert!(request.starts_with("POST /translate_a/single?"), "{request}");
        assert!(request.contains("q=run"), "{request}");
    }
    const AR_EN: &str = include_str!("../../tests/fixtures/google_ar_en.json");
    const BLOCKED: &str = include_str!("../../tests/fixtures/google_blocked.html");

    #[test]
    fn word_has_dictionary() {
        let t = parse(WORD, "run", "ar").unwrap();
        assert_eq!(t.source_lang, "en");
        assert_eq!(t.target_lang, "ar");
        assert_eq!(t.engine, "google");
        assert_eq!(t.source_text, "run");
        assert!(!t.text.is_empty() && t.text.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c)));
        assert!(t.target_translit.is_some());
        assert_eq!(t.dictionary[0].pos, "verb");
        assert!(t.dictionary[0].entries.iter().any(|e| e.word == "ركض"));
        assert!(!t.alternatives.is_empty());
        assert!(!t.alternatives.contains(&t.text));
        assert_eq!(t.definitions[0].pos, "verb");
        assert!(t.examples.iter().all(|e| !e.contains("<b>")));
        assert!(!t.examples.is_empty());
    }

    #[test]
    fn multiline_keeps_break() {
        let t = parse(MULTI, "Hello world.\nSecond line.", "ar").unwrap();
        assert_eq!(t.text.lines().count(), 2);
    }

    #[test]
    fn arabic_source_detected() {
        let t = parse(AR_EN, "كيف حالك اليوم؟", "en").unwrap();
        assert_eq!(t.source_lang, "ar");
        assert!(t.text.to_lowercase().contains("how"));
    }

    #[test]
    fn html_is_bad_response() {
        assert!(matches!(parse(BLOCKED, "x", "ar"), Err(EngineError::BadResponse(_))));
    }

    #[test]
    fn empty_json_is_bad_response() {
        assert!(matches!(parse("{}", "x", "ar"), Err(EngineError::BadResponse(_))));
    }

    #[test]
    fn status_mapping() {
        assert_eq!(status_error(429), EngineError::RateLimited);
        assert_eq!(status_error(503), EngineError::Http(503));
    }
    #[test]
    fn empty_translation_is_bad_response() {
        let body = r#"{"sentences":[{"trans":"","orig":"x"}],"src":"en"}"#;
        assert!(matches!(parse(body, "x", "ar"), Err(EngineError::BadResponse(_))));
    }
}
