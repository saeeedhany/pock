use std::time::Duration;

use serde_json::{Value, json};

use crate::engine::{Engine, EngineError, Request, agent, status_error, transport_error};
use crate::lang;
use crate::model::Translation;

const FREE_URL: &str = "https://api-free.deepl.com/v2/translate";
const PRO_URL: &str = "https://api.deepl.com/v2/translate";
const QUOTA_EXCEEDED: u16 = 456;

pub struct DeepL {
    agent: ureq::Agent,
    url: String,
    key: String,
}

pub fn url_for(key: &str) -> &'static str {
    if key.trim().ends_with(":fx") { FREE_URL } else { PRO_URL }
}

pub fn target_code(code: &str) -> String {
    match code {
        "en" => "EN-US".to_string(),
        "pt" => "PT-BR".to_string(),
        "zh-CN" => "ZH-HANS".to_string(),
        "zh-TW" => "ZH-HANT".to_string(),
        other => source_code(other),
    }
}

pub fn source_code(code: &str) -> String {
    match code {
        "zh-CN" | "zh-TW" => "ZH".to_string(),
        "iw" => "HE".to_string(),
        "no" => "NB".to_string(),
        other => other.to_uppercase(),
    }
}

pub fn error_for(status: u16, body: &str) -> EngineError {
    let message = serde_json::from_str::<Value>(body).ok().and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_string)).unwrap_or_default();
    match status {
        QUOTA_EXCEEDED => EngineError::RateLimited,
        400 if message.contains("not supported") => EngineError::Unsupported(message),
        other => status_error(other),
    }
}

pub fn parse(body: &str, source_text: &str, source: Option<&str>, target: &str) -> Result<Translation, EngineError> {
    let root: Value = serde_json::from_str(body).map_err(|_| EngineError::BadResponse("not JSON".to_string()))?;
    let first = root.get("translations").and_then(Value::as_array).and_then(|a| a.first());
    let text = first.and_then(|t| t.get("text")).and_then(Value::as_str).unwrap_or_default();
    if text.trim().is_empty() {
        return Err(EngineError::BadResponse("empty translation".to_string()));
    }
    let detected = first.and_then(|t| t.get("detected_source_language")).and_then(Value::as_str).and_then(lang::normalize);
    let source_lang = source.map(str::to_string).or(detected.map(str::to_string)).or_else(|| lang::detect(source_text)).unwrap_or_else(|| "en".to_string());
    Ok(Translation {
        source_text: source_text.to_string(),
        text: text.to_string(),
        source_lang,
        target_lang: target.to_string(),
        engine: "deepl".to_string(),
        ..Default::default()
    })
}

impl DeepL {
    pub fn new(timeout: Duration, key: String, url: Option<String>) -> DeepL {
        DeepL { agent: agent(timeout), url: url.unwrap_or_else(|| url_for(&key).to_string()), key: key.trim().to_string() }
    }
}

impl Engine for DeepL {
    fn name(&self) -> &'static str {
        "deepl"
    }

    fn translate(&self, req: &Request) -> Result<Translation, EngineError> {
        let mut body = json!({ "text": [req.text], "target_lang": target_code(req.target) });
        if let Some(source) = req.source {
            body["source_lang"] = json!(source_code(source));
        }
        let mut resp = self
            .agent
            .post(&self.url)
            .header("Authorization", &format!("DeepL-Auth-Key {}", self.key))
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(transport_error)?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().map_err(transport_error)?;
        if status != 200 {
            return Err(error_for(status, &text));
        }
        parse(&text, req.text, req.source, req.target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};

    fn fake(status: u16, reply: &'static str) -> (String, Arc<Mutex<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v2/translate", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(String::new()));
        let keep = seen.clone();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 8192];
            while let Ok(n) = s.read(&mut buf) {
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).into_owned();
                if let Some(end) = text.find("\r\n\r\n") {
                    let len = text[..end]
                        .lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()))
                        .unwrap_or(0);
                    if got.len() >= end + 4 + len {
                        *keep.lock().unwrap() = text;
                        break;
                    }
                }
            }
            let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
        });
        (url, seen)
    }

    #[test]
    fn sends_the_key_and_reads_the_detected_language() {
        let (url, seen) = fake(200, r#"{"translations":[{"detected_source_language":"EN","text":"صباح الخير"}]}"#);
        let t =
            DeepL::new(Duration::from_secs(5), "abc:fx".into(), Some(url)).translate(&Request { text: "good morning", source: None, target: "ar" }).unwrap();
        assert_eq!((t.text.as_str(), t.source_lang.as_str(), t.target_lang.as_str(), t.engine.as_str()), ("صباح الخير", "en", "ar", "deepl"));
        let request = seen.lock().unwrap().clone();
        assert!(request.starts_with("POST /v2/translate "), "{request}");
        assert!(request.to_ascii_lowercase().contains("authorization: deepl-auth-key abc:fx"), "{request}");
        let body: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!(body, json!({ "text": ["good morning"], "target_lang": "AR" }));
    }

    #[test]
    fn an_explicit_source_is_sent_in_deepl_form() {
        let (url, seen) = fake(200, r#"{"translations":[{"detected_source_language":"ZH","text":"שלום"}]}"#);
        let t = DeepL::new(Duration::from_secs(5), "k".into(), Some(url)).translate(&Request { text: "你好", source: Some("zh-TW"), target: "iw" }).unwrap();
        let request = seen.lock().unwrap().clone();
        let body: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert_eq!((body["source_lang"].as_str(), body["target_lang"].as_str()), (Some("ZH"), Some("HE")));
        assert_eq!(t.source_lang, "zh-TW");
    }

    #[test]
    fn codes_follow_deepl() {
        assert_eq!(target_code("en"), "EN-US");
        assert_eq!(target_code("pt"), "PT-BR");
        assert_eq!(target_code("zh-CN"), "ZH-HANS");
        assert_eq!(target_code("zh-TW"), "ZH-HANT");
        assert_eq!(target_code("no"), "NB");
        assert_eq!(target_code("de"), "DE");
        assert_eq!(source_code("en"), "EN");
        assert_eq!(parse(r#"{"translations":[{"detected_source_language":"NB","text":"x"}]}"#, "y", None, "en").unwrap().source_lang, "no");
        assert_eq!(parse(r#"{"translations":[{"detected_source_language":"HE","text":"x"}]}"#, "y", None, "en").unwrap().source_lang, "iw");
    }

    #[test]
    fn free_keys_go_to_the_free_api() {
        assert_eq!(url_for("1234-abcd:fx"), FREE_URL);
        assert_eq!(url_for("1234-abcd"), PRO_URL);
    }

    #[test]
    fn errors_map_to_engine_errors() {
        assert_eq!(error_for(456, r#"{"message":"Quota exceeded"}"#), EngineError::RateLimited);
        assert_eq!(error_for(429, ""), EngineError::RateLimited);
        assert_eq!(error_for(403, r#"{"message":"Wrong endpoint"}"#), EngineError::Http(403));
        assert!(matches!(error_for(400, r#"{"message":"Value for 'target_lang' not supported."}"#), EngineError::Unsupported(_)));
        assert!(matches!(parse(r#"{"translations":[]}"#, "x", None, "ar"), Err(EngineError::BadResponse(_))));
        assert!(matches!(parse("<html>", "x", None, "ar"), Err(EngineError::BadResponse(_))));
    }

    #[test]
    fn a_failed_request_reports_its_status() {
        let (url, _) = fake(403, r#"{"message":"Authorization failure, check auth_key"}"#);
        let e = DeepL::new(Duration::from_secs(5), "bad".into(), Some(url)).translate(&Request { text: "hi", source: None, target: "ar" }).unwrap_err();
        assert_eq!(e, EngineError::Http(403));
    }
}
