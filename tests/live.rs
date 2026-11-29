use std::time::Duration;

use pock::engine::google::Google;
use pock::engine::{Engine, Request};

fn has_arabic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
}

#[test]
#[ignore]
fn live_google_en_ar() {
    let t = Google::new(Duration::from_secs(4))
        .translate(&Request { text: "good morning", source: None, target: "ar" })
        .unwrap();
    assert!(has_arabic(&t.text), "{t:?}");
    assert_eq!(t.source_lang, "en");
}

#[test]
#[ignore]
fn live_google_long_text_is_chunked() {
    let text = "This is a sentence about the weather today. ".repeat(150);
    let t = Google::new(Duration::from_secs(8))
        .translate(&Request { text: &text, source: None, target: "ar" })
        .unwrap();
    assert!(has_arabic(&t.text));
    assert!(t.text.len() > 4000);
}

#[test]
#[ignore]
fn live_mymemory_en_ar() {
    let t = pock::engine::mymemory::MyMemory::new(Duration::from_secs(6), None)
        .translate(&Request { text: "thank you very much", source: None, target: "ar" })
        .unwrap();
    assert!(has_arabic(&t.text), "{t:?}");
    assert_eq!(t.source_lang, "en");
}
