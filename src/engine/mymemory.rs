use std::time::Duration;

use serde_json::Value;

use crate::engine::{Engine, EngineError, Request, agent, chunk, status_error, transport_error};
use crate::lang;
use crate::model::Translation;

pub const MYMEMORY_MAX_BYTES: usize = 480;

const URL: &str = "https://api.mymemory.translated.net/get";
pub const AUTODETECT: &str = "Autodetect";

fn source_param(source: Option<&str>, detected: Option<String>) -> String {
    source.map(str::to_string).or(detected).unwrap_or_else(|| AUTODETECT.to_string())
}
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
        let from = if source == AUTODETECT { AUTODETECT.to_string() } else { lang::mymemory_code(source) };
        let pair = format!("{from}|{}", lang::mymemory_code(target));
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
        let detected = if req.source.is_none() { lang::detect(req.text) } else { None };
        let mut source = source_param(req.source, detected);
        let chunks = chunk::split(req.text, MYMEMORY_MAX_BYTES);
        let mut texts = Vec::with_capacity(chunks.len());
        for c in &chunks {
            if c.trim().is_empty() {
                texts.push(c.to_string());
            } else {
                let t = self.call(c, &source, req.target)?;
                if source == AUTODETECT {
                    source = t.source_lang.clone();
                }
                texts.push(t.text);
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
    let query = source_text.trim().to_lowercase();
    let same_segment = |m: &&Value| {
        m.get("segment").and_then(Value::as_str).is_some_and(|s| s.trim().to_lowercase() == query)
            || m.get("match").and_then(Value::as_f64).is_some_and(|score| score >= 0.95)
    };
    let matches = root.get("matches").and_then(Value::as_array).into_iter().flatten().filter(same_segment);
    let candidates = std::iter::once(raw).chain(matches.filter_map(|m| m.get("translation").and_then(Value::as_str)));
    let answers: Vec<String> = candidates.map(strip_markup).filter(|t| !t.trim().is_empty()).collect();
    let real = |t: &&String| translated(t, source_text, source, target);
    let best = answers.iter().filter(real).find(|t| !adds_marks(t, source_text));
    let Some(text) = best.or_else(|| answers.iter().find(real)).or(answers.first()).cloned() else {
        return Err(EngineError::BadResponse("empty translation".to_string()));
    };
    let source_lang = if source == AUTODETECT {
        let found = root.get("responseData").and_then(|d| d.get("detectedLanguage")).and_then(Value::as_str);
        found
            .and_then(lang::normalize)
            .map(str::to_string)
            .or_else(|| lang::detect(source_text))
            .unwrap_or_else(|| "en".to_string())
    } else {
        source.to_string()
    };
    Ok(Translation {
        source_text: source_text.to_string(),
        text,
        source_lang,
        target_lang: target.to_string(),
        engine: "mymemory".to_string(),
        ..Default::default()
    })
}

fn translated(answer: &str, source_text: &str, source: &str, target: &str) -> bool {
    !answer.trim().is_empty() && (source == target || answer.trim().to_lowercase() != source_text.trim().to_lowercase())
}

fn western_digit(c: char) -> char {
    match c {
        '\u{0660}'..='\u{0669}' => char::from(b'0' + (c as u32 - 0x0660) as u8),
        '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (c as u32 - 0x06F0) as u8),
        _ => c,
    }
}

fn adds_marks(answer: &str, source_text: &str) -> bool {
    let source: Vec<char> = source_text.chars().map(western_digit).collect();
    answer.chars().map(western_digit).any(|c| (c.is_numeric() || "#@%$&*_|~^".contains(c)) && !source.contains(&c))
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

    #[test]
    fn empty_top_answer_falls_to_the_next_match() {
        let t = parse(include_str!("../../tests/fixtures/mymemory_empty_top.json"), "good night", "en", "de").unwrap();
        assert_eq!(t.text, "gute Nacht");
    }

    #[test]
    fn answers_adding_digits_or_symbols_are_skipped() {
        let t = parse(include_str!("../../tests/fixtures/mymemory_short_word.json"), "one", "en", "ar").unwrap();
        assert_eq!(t.text, "واحد");
        let body = r#"{"responseData":{"translatedText":"2"},"responseStatus":200,"matches":[{"segment":"two","translation":"2"},{"segment":"two","translation":"اثنان"}]}"#;
        assert_eq!(parse(body, "two", "en", "ar").unwrap().text, "اثنان");
    }

    #[test]
    fn digits_from_the_source_are_kept() {
        let body = r#"{"responseData":{"translatedText":"الغرفة 101"},"responseStatus":200,"matches":[]}"#;
        assert_eq!(parse(body, "room 101", "en", "ar").unwrap().text, "الغرفة 101");
    }

    #[test]
    fn a_lone_answer_with_a_new_symbol_is_still_used() {
        let body = r#"{"responseData":{"translatedText":"50%"},"responseStatus":200,"matches":[{"translation":"50%"}]}"#;
        assert_eq!(parse(body, "50 percent", "en", "de").unwrap().text, "50%");
    }

    #[test]
    fn arabic_digits_match_western_ones() {
        let body = r#"{"responseData":{"translatedText":"الغرفة ١٠١"},"responseStatus":200,"matches":[{"translation":"غرفة"}]}"#;
        assert_eq!(parse(body, "room 101", "en", "ar").unwrap().text, "الغرفة ١٠١");
    }

    #[test]
    fn unknown_source_is_left_for_mymemory_to_detect() {
        assert_eq!(source_param(None, None), AUTODETECT);
        assert_eq!(source_param(None, Some("fr".into())), "fr");
        assert_eq!(source_param(Some("de"), None), "de");
    }

    #[test]
    fn detected_language_becomes_the_source() {
        let body = r#"{"responseData":{"translatedText":"Good night","detectedLanguage":"fr"},"responseStatus":200,"matches":[]}"#;
        assert_eq!(parse(body, "bonne nuit", AUTODETECT, "en").unwrap().source_lang, "fr");
    }

    #[test]
    fn fuzzy_matches_for_other_sentences_are_ignored() {
        let body = r#"{"responseData":{"translatedText":"Paris"},"responseStatus":200,"matches":[{"segment":"Paris","translation":"Paris","match":1},{"segment":"Paris is the capital","translation":"Paris ist die Hauptstadt","match":0.85}]}"#;
        assert_eq!(parse(body, "Paris", "en", "de").unwrap().text, "Paris");
        let body = r#"{"responseData":{"translatedText":"Kapitel 3"},"responseStatus":200,"matches":[{"segment":"chapter three","translation":"Kapitel 3","match":1},{"segment":"chapter","translation":"Kapitel","match":0.8}]}"#;
        assert_eq!(parse(body, "chapter three", "en", "de").unwrap().text, "Kapitel 3");
    }

    #[test]
    fn a_word_spelled_the_same_is_a_fine_answer() {
        let body = r#"{"responseData":{"translatedText":"Hotel"},"responseStatus":200,"matches":[{"segment":"hotel","translation":"Hotel","match":1}]}"#;
        assert_eq!(parse(body, "hotel", "en", "de").unwrap().text, "Hotel");
    }

    #[test]
    fn missing_detection_never_reports_auto() {
        let body = r#"{"responseData":{"translatedText":"Good night"},"responseStatus":200,"matches":[]}"#;
        let t = parse(body, "bonne nuit", AUTODETECT, "en").unwrap();
        assert_ne!(t.source_lang, "auto");
        assert_ne!(t.source_lang, AUTODETECT);
    }

    #[test]
    fn untranslated_echo_is_skipped() {
        let body = r#"{"responseData":{"translatedText":"good night"},"responseStatus":200,"matches":[{"segment":"good night","translation":"good night"},{"segment":"good night","translation":"gute Nacht"}]}"#;
        assert_eq!(parse(body, "good night", "en", "de").unwrap().text, "gute Nacht");
    }

    #[test]
    fn only_bad_answers_is_an_empty_translation() {
        let body = r#"{"responseData":{"translatedText":""},"responseStatus":200,"matches":[{"translation":""}]}"#;
        assert!(matches!(parse(body, "x", "en", "de"), Err(EngineError::BadResponse(_))));
    }
}
