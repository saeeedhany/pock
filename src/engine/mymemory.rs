use std::time::Duration;

use serde_json::Value;

use crate::engine::{Engine, EngineError, Request, agent, chunk, status_error, transport_error};
use crate::lang;
use crate::model::Translation;

pub const MYMEMORY_MAX_BYTES: usize = 480;

const URL: &str = "https://api.mymemory.translated.net/get";
const INLINE_TAGS: &[&str] = &["g", "x", "bx", "ex"];

pub struct MyMemory {
    agent: ureq::Agent,
    email: Option<String>,
}

impl MyMemory {
    pub fn new(timeout: Duration, email: Option<String>) -> MyMemory {
        MyMemory { agent: agent(timeout), email }
    }

    fn call(&self, text: &str, source: &str, target: &str) -> Result<Translation, EngineError> {
        let pair = format!("{}|{}", lang::mymemory_code(source), lang::mymemory_code(target));
        let mut req = self.agent.get(URL).query("q", text).query("langpair", &pair);
        if let Some(email) = &self.email {
            req = req.query("de", email);
        }
        let mut resp = req.call().map_err(transport_error)?;
        let status = resp.status().as_u16();
        let body = resp.body_mut().read_to_string().map_err(transport_error)?;
        if status != 200 && serde_json::from_str::<Value>(&body).is_err() {
            return Err(status_error(status));
        }
        parse(&body, text, source, target)
    }
}

impl Engine for MyMemory {
    fn name(&self) -> &'static str {
        "mymemory"
    }

    fn translate(&self, req: &Request) -> Result<Translation, EngineError> {
        let source = match req.source {
            Some(s) => s.to_string(),
            None => lang::detect(req.text).unwrap_or_else(|| "en".to_string()),
        };
        let chunks = chunk::split(req.text, MYMEMORY_MAX_BYTES);
        let mut texts = Vec::with_capacity(chunks.len());
        for c in &chunks {
            if c.trim().is_empty() {
                texts.push(c.to_string());
            } else {
                texts.push(self.call(c, &source, req.target)?.text);
            }
        }
        Ok(Translation {
            source_text: req.text.to_string(),
            text: chunk::join(&chunks, &texts),
            source_lang: source,
            target_lang: req.target.to_string(),
            engine: "mymemory".to_string(),
            ..Default::default()
        })
    }
}

fn status_of(root: &Value) -> Option<u16> {
    match root.get("responseStatus")? {
        Value::Number(n) => n.as_u64().map(|n| n as u16),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

pub fn parse(body: &str, source_text: &str, source: &str, target: &str) -> Result<Translation, EngineError> {
    let root: Value = serde_json::from_str(body).map_err(|_| EngineError::BadResponse("not JSON".to_string()))?;
    let raw = root
        .get("responseData")
        .and_then(|d| d.get("translatedText"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let status = status_of(&root);
    if root.get("quotaFinished").and_then(Value::as_bool) == Some(true)
        || status == Some(429)
        || raw.starts_with("MYMEMORY WARNING")
    {
        return Err(EngineError::RateLimited);
    }
    match status {
        Some(200) => {}
        Some(403) if raw.contains("INVALID") || raw.contains("DISTINCT") => return Err(EngineError::Unsupported(raw.to_lowercase())),
        Some(code) => return Err(EngineError::Http(code)),
        None => return Err(EngineError::BadResponse("missing status".to_string())),
    }
    let text = strip_markup(raw);
    if text.trim().is_empty() {
        return Err(EngineError::BadResponse("empty translation".to_string()));
    }
    Ok(Translation {
        source_text: source_text.to_string(),
        text,
        source_lang: source.to_string(),
        target_lang: target.to_string(),
        engine: "mymemory".to_string(),
        ..Default::default()
    })
}

fn inline_tag_len(s: &str) -> Option<usize> {
    let rest = s.strip_prefix('<')?;
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let name_len = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
    if !INLINE_TAGS.contains(&&rest[..name_len]) {
        return None;
    }
    let after = rest[name_len..].chars().next()?;
    if !(after == '>' || after == '/' || after.is_whitespace()) {
        return None;
    }
    s.find('>').map(|i| i + 1)
}

pub fn strip_markup(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        if let Some(len) = inline_tag_len(rest) {
            i += len;
            continue;
        }
        let c = rest.chars().next().unwrap_or_default();
        out.push(c);
        i += c.len_utf8();
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const AR_EN: &str = include_str!("../../tests/fixtures/mymemory_ar_en.json");
    const QUOTA: &str = include_str!("../../tests/fixtures/mymemory_quota.json");
    const BAD_PAIR: &str = include_str!("../../tests/fixtures/mymemory_bad_pair.json");

    #[test]
    fn parses_and_strips() {
        let t = parse(AR_EN, "كيف حالك اليوم؟", "ar", "en").unwrap();
        assert!(t.text.to_lowercase().contains("how"));
        assert!(!t.text.contains('<'));
        assert_eq!(t.engine, "mymemory");
        assert_eq!(t.source_lang, "ar");
        assert_eq!(t.target_lang, "en");
    }

    #[test]
    fn quota_is_rate_limited() {
        assert_eq!(parse(QUOTA, "x", "en", "ar"), Err(EngineError::RateLimited));
    }

    #[test]
    fn warning_text_with_ok_status_is_rate_limited() {
        let body = r#"{"responseData":{"translatedText":"MYMEMORY WARNING: YOU USED ALL AVAILABLE FREE TRANSLATIONS FOR TODAY."},"quotaFinished":false,"responseStatus":200}"#;
        assert_eq!(parse(body, "x", "en", "ar"), Err(EngineError::RateLimited));
    }

    #[test]
    fn bad_pair_is_unsupported() {
        assert!(matches!(parse(BAD_PAIR, "hello", "en", "xx"), Err(EngineError::Unsupported(_))));
    }

    #[test]
    fn not_json_is_bad_response() {
        assert!(matches!(parse("<html>", "x", "en", "ar"), Err(EngineError::BadResponse(_))));
    }

    #[test]
    fn markup_removed() {
        assert_eq!(strip_markup("How are you?<g id=\"25\"/>"), "How are you?");
        assert_eq!(strip_markup("a &amp; <x id=\"1\"/>b"), "a & b");
        assert_eq!(strip_markup("<g id=\"1\">bold</g> &lt;3 &quot;q&quot; it&#39;s"), "bold <3 \"q\" it's");
        assert_eq!(strip_markup("1 < 2 and 3 > 2"), "1 < 2 and 3 > 2");
    }
    #[test]
    fn same_language_pair_is_unsupported() {
        let body = r#"{"responseData":{"translatedText":"PLEASE SELECT TWO DISTINCT LANGUAGES"},"responseStatus":"403"}"#;
        assert!(matches!(parse(body, "x", "ar", "ar"), Err(EngineError::Unsupported(_))));
    }

}
