use std::time::Duration;

use serde_json::{Value, json};

use crate::engine::{Engine, EngineError, Request, agent, chunk, status_error, transport_error};
use crate::lang;
use crate::model::Translation;

pub const LIBRE_MAX_BYTES: usize = 4800;
pub const DEFAULT_URL: &str = "http://127.0.0.1:5000";
const ALTERNATIVES: u32 = 3;

pub struct LibreTranslate {
    agent: ureq::Agent,
    url: String,
    key: Option<String>,
}

pub fn endpoint(base: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    if base.ends_with("/translate") { base.to_string() } else { format!("{base}/translate") }
}

pub fn code_for(code: &str) -> &str {
    match code {
        "iw" => "he",
        "jw" => "jv",
        "zh-CN" => "zh-Hans",
        "zh-TW" => "zh-Hant",
        other => other,
    }
}

fn message(body: &str) -> String {
    serde_json::from_str::<Value>(body).ok().and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string)).unwrap_or_default()
}

pub fn error_for(status: u16, body: &str) -> EngineError {
    let m = message(body);
    if status == 400 && (m.contains("is not supported") || m.contains("is not available as a target")) {
        return EngineError::Unsupported(m);
    }
    status_error(status)
}

impl LibreTranslate {
    pub fn new(timeout: Duration, url: Option<String>, key: Option<String>) -> LibreTranslate {
        LibreTranslate { agent: agent(timeout), url: endpoint(url.as_deref().unwrap_or(DEFAULT_URL)), key }
    }

    fn post(&self, text: &str, source: &str, target: &str, alternatives: u32) -> Result<(u16, String), EngineError> {
        let mut body = json!({ "q": text, "source": source, "target": target, "format": "text", "alternatives": alternatives });
        if let Some(key) = &self.key {
            body["api_key"] = json!(key);
        }
        let mut resp = self.agent.post(&self.url).header("Content-Type", "application/json").send(body.to_string()).map_err(transport_error)?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().map_err(transport_error)?;
        Ok((status, text))
    }

    fn call(&self, text: &str, source: &str, target: &str, alternatives: u32) -> Result<Translation, EngineError> {
        let (mut status, mut body) = self.post(text, source, target, alternatives)?;
        if status == 400 && alternatives > 0 && message(&body).to_lowercase().contains("alternatives") {
            (status, body) = self.post(text, source, target, 0)?;
        }
        if status != 200 {
            return Err(error_for(status, &body));
        }
        parse(&body, text, source, target)
    }
}

pub fn parse(body: &str, source_text: &str, source: &str, target: &str) -> Result<Translation, EngineError> {
    let root: Value = serde_json::from_str(body).map_err(|_| EngineError::BadResponse("not JSON".to_string()))?;
    let text = root.get("translatedText").and_then(Value::as_str).unwrap_or_default().to_string();
    if text.trim().is_empty() {
        return Err(EngineError::BadResponse("empty translation".to_string()));
    }
    let detected = root.get("detectedLanguage").and_then(|d| d.get("language")).and_then(Value::as_str).and_then(lang::normalize);
    let source_lang = match lang::normalize(source) {
        Some(code) if source != "auto" => code.to_string(),
        _ => detected.map(str::to_string).or_else(|| lang::detect(source_text)).unwrap_or_else(|| "en".to_string()),
    };
    let mut alternatives: Vec<String> = Vec::new();
    for a in root.get("alternatives").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
        if !a.trim().is_empty() && a.trim() != text.trim() && !alternatives.iter().any(|x| x == a) {
            alternatives.push(a.to_string());
        }
    }
    Ok(Translation {
        source_text: source_text.to_string(),
        text,
        source_lang,
        target_lang: target.to_string(),
        engine: "libretranslate".to_string(),
        alternatives,
        ..Default::default()
    })
}

impl Engine for LibreTranslate {
    fn name(&self) -> &'static str {
        "libretranslate"
    }

    fn translate(&self, req: &Request) -> Result<Translation, EngineError> {
        let mut source = req.source.map_or("auto", code_for).to_string();
        let target = code_for(req.target);
        let chunks = chunk::split(req.text, LIBRE_MAX_BYTES);
        if chunks.len() == 1 {
            let mut t = self.call(req.text, &source, target, ALTERNATIVES)?;
            t.target_lang = req.target.to_string();
            return Ok(t);
        }
        let mut texts = Vec::with_capacity(chunks.len());
        let mut source_lang = String::new();
        for c in &chunks {
            if c.trim().is_empty() {
                texts.push(c.to_string());
                continue;
            }
            let t = self.call(c, &source, target, 0)?;
            if source_lang.is_empty() {
                source_lang = t.source_lang;
                source = code_for(&source_lang).to_string();
            }
            texts.push(t.text);
        }
        Ok(Translation {
            source_text: req.text.to_string(),
            text: chunk::join(&chunks, &texts),
            source_lang,
            target_lang: req.target.to_string(),
            engine: "libretranslate".to_string(),
            ..Default::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};

    struct Fake {
        url: String,
        bodies: Arc<Mutex<Vec<Value>>>,
    }

    fn fake(replies: Vec<(u16, &'static str)>) -> Fake {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let seen = bodies.clone();
        std::thread::spawn(move || {
            for (status, reply) in replies {
                let (mut s, _) = listener.accept().unwrap();
                let mut got = Vec::new();
                let mut buf = [0u8; 8192];
                let body = loop {
                    let n = s.read(&mut buf).unwrap();
                    got.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&got).into_owned();
                    if let Some(end) = text.find("\r\n\r\n") {
                        let len = text[..end]
                            .lines()
                            .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap()))
                            .unwrap_or(0);
                        if got.len() >= end + 4 + len {
                            assert!(text.starts_with("POST /translate "), "{text}");
                            break text[end + 4..].to_string();
                        }
                    }
                };
                seen.lock().unwrap().push(serde_json::from_str(&body).unwrap());
                write!(s, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len())
                    .unwrap();
            }
        });
        Fake { url, bodies }
    }

    fn engine(f: &Fake, key: Option<&str>) -> LibreTranslate {
        LibreTranslate::new(Duration::from_secs(5), Some(f.url.clone()), key.map(str::to_string))
    }

    const MORNING: &str =
        r#"{"translatedText":"صباح الخير","detectedLanguage":{"confidence":92.0,"language":"en"},"alternatives":["صباح الخير","صباح النور"]}"#;

    #[test]
    fn translates_and_reads_detection_and_alternatives() {
        let f = fake(vec![(200, MORNING)]);
        let t = engine(&f, Some("k")).translate(&Request { text: "good morning", source: None, target: "ar" }).unwrap();
        assert_eq!((t.text.as_str(), t.source_lang.as_str(), t.target_lang.as_str(), t.engine.as_str()), ("صباح الخير", "en", "ar", "libretranslate"));
        assert_eq!(t.alternatives, vec!["صباح النور"]);
        let sent = f.bodies.lock().unwrap()[0].clone();
        assert_eq!(sent, json!({ "q": "good morning", "source": "auto", "target": "ar", "format": "text", "alternatives": 3, "api_key": "k" }));
    }

    #[test]
    fn codes_follow_libretranslate() {
        let f = fake(vec![(200, r#"{"translatedText":"שלום"}"#)]);
        let t = engine(&f, None).translate(&Request { text: "你好", source: Some("zh-CN"), target: "iw" }).unwrap();
        let sent = f.bodies.lock().unwrap()[0].clone();
        assert_eq!((sent["source"].as_str(), sent["target"].as_str()), (Some("zh-Hans"), Some("he")));
        assert!(sent.get("api_key").is_none());
        assert_eq!((t.source_lang.as_str(), t.target_lang.as_str()), ("zh-CN", "iw"));
        assert_eq!(parse(r#"{"translatedText":"x","detectedLanguage":{"language":"zh-Hant"}}"#, "x", "auto", "en").unwrap().source_lang, "zh-TW");
        assert_eq!(parse(r#"{"translatedText":"x","detectedLanguage":{"language":"he"}}"#, "x", "auto", "en").unwrap().source_lang, "iw");
    }

    #[test]
    fn a_server_without_alternatives_is_asked_again() {
        let f = fake(vec![(400, r#"{"error":"Invalid request: alternatives (3) exceeds limit (0)"}"#), (200, r#"{"translatedText":"Bonjour"}"#)]);
        let t = engine(&f, None).translate(&Request { text: "hello", source: Some("en"), target: "fr" }).unwrap();
        assert_eq!(t.text, "Bonjour");
        let bodies = f.bodies.lock().unwrap();
        assert_eq!((bodies[0]["alternatives"].as_u64(), bodies[1]["alternatives"].as_u64()), (Some(3), Some(0)));
    }

    #[test]
    fn errors_map_to_engine_errors() {
        assert_eq!(error_for(429, r#"{"error":"Slowdown: 80 per 1 minute"}"#), EngineError::RateLimited);
        assert!(matches!(error_for(400, r#"{"error":"xx is not supported"}"#), EngineError::Unsupported(_)));
        assert!(matches!(error_for(400, r#"{"error":"Arabic (ar) is not available as a target language from Welsh (cy)"}"#), EngineError::Unsupported(_)));
        assert_eq!(error_for(403, r#"{"error":"Invalid API key"}"#), EngineError::Http(403));
        assert_eq!(error_for(502, "<html>"), EngineError::Http(502));
        assert!(matches!(parse(r#"{"translatedText":""}"#, "x", "en", "ar"), Err(EngineError::BadResponse(_))));
        assert!(matches!(parse("nope", "x", "en", "ar"), Err(EngineError::BadResponse(_))));
    }

    #[test]
    fn a_closed_port_is_a_network_error() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let e = LibreTranslate::new(Duration::from_secs(2), Some(format!("http://127.0.0.1:{port}")), None)
            .translate(&Request { text: "hi", source: None, target: "ar" })
            .unwrap_err();
        assert!(matches!(e, EngineError::Network(_)), "{e:?}");
    }

    #[test]
    fn endpoint_accepts_a_base_or_the_full_path() {
        assert_eq!(endpoint("http://127.0.0.1:5000"), "http://127.0.0.1:5000/translate");
        assert_eq!(endpoint("http://127.0.0.1:5000/"), "http://127.0.0.1:5000/translate");
        assert_eq!(endpoint("https://lt.example.org/translate"), "https://lt.example.org/translate");
        assert_eq!(endpoint("https://example.org/lt/"), "https://example.org/lt/translate");
    }

    #[test]
    fn long_text_goes_in_pieces_with_the_first_detection() {
        let f = fake(vec![(200, r#"{"translatedText":"A.","detectedLanguage":{"language":"en"}}"#), (200, r#"{"translatedText":"B."}"#)]);
        let text = format!("{} {}", "a".repeat(4000) + ".", "b".repeat(2000) + ".");
        let t = engine(&f, None).translate(&Request { text: &text, source: None, target: "ar" }).unwrap();
        assert_eq!(t.text, "A. B.");
        let bodies = f.bodies.lock().unwrap();
        assert_eq!((bodies[0]["source"].as_str(), bodies[1]["source"].as_str()), (Some("auto"), Some("en")));
        assert_eq!(bodies[1]["alternatives"].as_u64(), Some(0));
    }
}
