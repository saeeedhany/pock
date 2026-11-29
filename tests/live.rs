use std::time::Duration;

use pock::engine::google::Google;
use pock::engine::{Engine, Request};

fn has_arabic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
}

#[test]
#[ignore]
fn live_google_en_ar() {
    let t = Google::new(Duration::from_secs(4), None)
        .translate(&Request { text: "good morning", source: None, target: "ar" })
        .unwrap();
    assert!(has_arabic(&t.text), "{t:?}");
    assert_eq!(t.source_lang, "en");
}

#[test]
#[ignore]
fn live_google_long_text_is_chunked() {
    let text = "This is a sentence about the weather today. ".repeat(150);
    let t = Google::new(Duration::from_secs(8), None)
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

fn has_latin(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_alphabetic())
}

fn pock_cmd(d: &tempfile::TempDir) -> assert_cmd::Command {
    let conf = d.path().join("config/pock");
    std::fs::create_dir_all(&conf).unwrap();
    std::fs::write(conf.join("config.toml"), "[languages]\nprimary = \"ar\"\nsecondary = \"en\"\n").unwrap();
    let mut c = assert_cmd::Command::cargo_bin("pock").unwrap();
    c.env("XDG_CONFIG_HOME", d.path().join("config")).env("XDG_DATA_HOME", d.path().join("data"));
    c
}

fn stdout_of(c: &mut assert_cmd::Command) -> String {
    String::from_utf8(c.assert().success().get_output().stdout.clone()).unwrap()
}

#[test]
#[ignore]
fn live_cli_english_to_arabic() {
    let d = tempfile::tempdir().unwrap();
    let out = stdout_of(pock_cmd(&d).arg("translate").write_stdin("good morning\n"));
    assert!(has_arabic(&out), "{out}");
}

#[test]
#[ignore]
fn live_cli_arabic_to_english() {
    let d = tempfile::tempdir().unwrap();
    let out = stdout_of(pock_cmd(&d).arg("translate").write_stdin("صباح الخير\n"));
    assert!(has_latin(&out) && !has_arabic(&out), "{out}");
}

#[test]
#[ignore]
fn live_cli_mymemory_only() {
    let d = tempfile::tempdir().unwrap();
    let out = stdout_of(pock_cmd(&d).args(["translate", "--engine", "mymemory", "-t", "ar", "thank you"]));
    assert!(has_arabic(&out), "{out}");
}

#[test]
#[ignore]
fn live_google_tts_returns_mp3() {
    let bytes = pock::speech::fetch_google(pock::speech::TTS_URL, "مرحبا بك", "ar", Duration::from_secs(5)).unwrap();
    assert!(bytes.len() > 1000);
    assert!(bytes.starts_with(b"ID3") || (bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0));
}
