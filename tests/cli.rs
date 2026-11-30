use assert_cmd::Command;
use predicates::str::contains;

fn bare() -> Command {
    Command::cargo_bin("pock").unwrap()
}

#[test]
fn langs_lists_arabic() {
    bare().arg("langs").assert().success().stdout(contains("ar\tArabic\n"));
}

#[test]
fn version_flag() {
    bare().arg("--version").assert().success();
}

fn pock(d: &tempfile::TempDir) -> Command {
    let mut c = bare();
    c.env("XDG_CONFIG_HOME", d.path().join("config"))
        .env("XDG_DATA_HOME", d.path().join("data"))
        .env("XDG_RUNTIME_DIR", d.path())
        .env("XDG_STATE_HOME", d.path().join("state"))
        .env("LANG", "ar_EG.UTF-8");
    c
}

#[test]
fn unknown_target() {
    let d = tempfile::tempdir().unwrap();
    pock(&d).args(["translate", "-t", "xx", "hi"]).assert().code(1).stderr(contains("unknown language: xx"));
}

#[test]
fn bad_config_reports_path() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("config/pock")).unwrap();
    std::fs::write(d.path().join("config/pock/config.toml"), "[languages]\nprimary = \"xx\"\n").unwrap();
    pock(&d).args(["translate", "hi"]).assert().code(1).stderr(contains("config.toml"));
}

#[test]
fn unknown_engine() {
    let d = tempfile::tempdir().unwrap();
    pock(&d).args(["translate", "--engine", "bing", "hi"]).assert().code(1).stderr(contains("google"));
}

#[test]
fn empty_stdin_is_an_error() {
    let d = tempfile::tempdir().unwrap();
    pock(&d).arg("translate").write_stdin("  \n").assert().code(1).stderr(contains("nothing to translate"));
}

#[test]
fn invalid_utf8_stdin_is_an_error() {
    let d = tempfile::tempdir().unwrap();
    pock(&d).arg("translate").write_stdin(vec![0xff, 0xfe, 0x41]).assert().code(1).stderr(contains("UTF-8"));
}

fn seed(d: &tempfile::TempDir) {
    let store = pock::history::Store::open(&d.path().join("data/pock/history.db")).unwrap();
    let t = pock::model::Translation {
        source_text: "line one\nline two".into(),
        text: "سطر\tواحد".into(),
        source_lang: "en".into(),
        target_lang: "ar".into(),
        engine: "google".into(),
        ..Default::default()
    };
    store.record(&t, pock::history::Origin::Cli, 1_700_000_000).unwrap();
}

fn stdout(c: &mut Command) -> String {
    String::from_utf8(c.assert().success().get_output().stdout.clone()).unwrap()
}

#[test]
fn empty_history_lists_nothing() {
    let d = tempfile::tempdir().unwrap();
    pock(&d).args(["history", "list"]).assert().success().stdout("");
}

#[test]
fn plain_is_single_line() {
    let d = tempfile::tempdir().unwrap();
    seed(&d);
    let out = stdout(pock(&d).arg("history"));
    assert_eq!(out.lines().count(), 1);
    assert_eq!(out, "1\tline one line two\tسطر واحد\n");
}

#[test]
fn tsv_round_trips_whitespace() {
    let d = tempfile::tempdir().unwrap();
    seed(&d);
    let out = stdout(pock(&d).args(["history", "list", "--tsv"]));
    let mut lines = out.lines();
    assert_eq!(lines.next().unwrap(), "id\tlast_used\tfrom\tto\tstarred\tsource\ttranslation");
    let row: Vec<&str> = lines.next().unwrap().split('\t').collect();
    assert_eq!(row.len(), 7);
    assert_eq!(row[5], "line one\\nline two");
    assert_eq!(row[6], "سطر\\tواحد");
    assert!(row[1].starts_with("2023-11-1"));
}

#[test]
fn json_parses() {
    let d = tempfile::tempdir().unwrap();
    seed(&d);
    let v: serde_json::Value = serde_json::from_str(&stdout(pock(&d).args(["history", "list", "--json"]))).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 1);
    assert_eq!(v[0]["use_count"], 1);
    assert_eq!(v[0]["source_text"], "line one\nline two");
}

#[test]
fn csv_has_header() {
    let d = tempfile::tempdir().unwrap();
    seed(&d);
    let out = stdout(pock(&d).args(["history", "list", "--csv"]));
    assert!(out.starts_with("id,last_used,from,to,starred,source,translation\n"));
    assert!(out.contains("\"line one\nline two\""));
}

#[test]
fn export_defaults_to_json() {
    let d = tempfile::tempdir().unwrap();
    seed(&d);
    let v: serde_json::Value = serde_json::from_str(&stdout(pock(&d).args(["history", "export"]))).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 1);
    assert!(stdout(pock(&d).args(["history", "export", "--format", "tsv"])).starts_with("id\t"));
}

#[test]
fn search_filter() {
    let d = tempfile::tempdir().unwrap();
    seed(&d);
    pock(&d).args(["history", "list", "--search", "line"]).assert().success().stdout(contains("line one"));
    pock(&d).args(["history", "--search", "nothing"]).assert().success().stdout("");
    pock(&d).args(["history", "--from", "ar"]).assert().success().stdout("");
    pock(&d).args(["history", "--to", "Arabic"]).assert().success().stdout(contains("line one"));
}

#[test]
fn date_filters() {
    let d = tempfile::tempdir().unwrap();
    seed(&d);
    pock(&d).args(["history", "--since", "2030-01-01"]).assert().success().stdout("");
    pock(&d).args(["history", "--until", "2030-01-01"]).assert().success().stdout(contains("line one"));
    pock(&d).args(["history", "--since", "yesterday"]).assert().code(1).stderr(contains("YYYY-MM-DD"));
}

#[test]
fn star_and_filter() {
    let d = tempfile::tempdir().unwrap();
    seed(&d);
    pock(&d).args(["history", "--starred"]).assert().success().stdout("");
    pock(&d).args(["history", "star", "1"]).assert().success();
    assert_eq!(stdout(pock(&d).args(["history", "--starred"])).lines().count(), 1);
    pock(&d).args(["history", "star", "1", "--off"]).assert().success();
    pock(&d).args(["history", "--starred"]).assert().success().stdout("");
}

#[test]
fn missing_id() {
    let d = tempfile::tempdir().unwrap();
    pock(&d).args(["history", "delete", "42"]).assert().code(1).stderr(contains("no entry with id 42"));
    pock(&d).args(["history", "star", "42"]).assert().code(1).stderr(contains("no entry with id 42"));
}

#[test]
fn delete_removes() {
    let d = tempfile::tempdir().unwrap();
    seed(&d);
    pock(&d).args(["history", "delete", "1"]).assert().success();
    pock(&d).arg("history").assert().success().stdout("");
}

#[test]
fn clear_needs_yes() {
    let d = tempfile::tempdir().unwrap();
    seed(&d);
    pock(&d).args(["history", "clear"]).assert().code(1).stderr(contains("--yes"));
    pock(&d).args(["history", "clear", "--yes"]).assert().success().stdout(contains("deleted 1 entry"));
    pock(&d).args(["history", "clear"]).assert().success().stdout(contains("history is empty"));
}

#[test]
fn quit_without_daemon() {
    let d = tempfile::tempdir().unwrap();
    pock(&d).arg("quit").assert().code(1).stderr(contains("not running"));
    pock(&d).arg("reload").assert().code(1).stderr(contains("not running"));
}

#[test]
fn rate_limited_google_is_remembered_in_the_state_folder() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let _ = s.write_all(b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
    });
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("config/pock")).unwrap();
    std::fs::write(d.path().join("config/pock/config.toml"), format!("[engines]\norder = [\"google\"]\ngoogle_url = \"http://{addr}/translate_a/single\"\n"))
        .unwrap();
    pock(&d).args(["translate", "--no-history", "hello"]).assert().failure();
    let state = std::fs::read_to_string(d.path().join("state/pock/cooldown")).unwrap_or_default();
    assert!(state.starts_with("google "), "cooldown file: {state:?}");
}

fn anki_server(reply: fn(&str) -> &'static str) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut got = Vec::new();
            let mut buf = [0u8; 65536];
            while let Ok(n) = s.read(&mut buf) {
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let len = text[..end]
                        .lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()))
                        .unwrap_or(0);
                    if got.len() >= end + 4 + len {
                        break;
                    }
                }
            }
            let body = reply(&String::from_utf8_lossy(&got));
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
        }
    });
    url
}

fn fake_anki() -> String {
    anki_server(|request| {
        if request.contains("\"deckNames\"") || request.contains("\"modelNames\"") || request.contains("\"findNotes\"") {
            r#"{"result":[],"error":null}"#
        } else if request.contains("\"addNote\"") {
            r#"{"result":1,"error":null}"#
        } else {
            r#"{"result":6,"error":null}"#
        }
    })
}

fn closed_url() -> String {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    format!("http://127.0.0.1:{port}")
}

fn anki_config(d: &tempfile::TempDir, url: &str) {
    std::fs::create_dir_all(d.path().join("config/pock")).unwrap();
    std::fs::write(
        d.path().join("config/pock/config.toml"),
        format!("[anki]\nenabled = true\nurl = \"{url}\"\n[speech]\ngoogle_url = \"{}/tts\"\n", closed_url()),
    )
    .unwrap();
}

fn seed_starred(d: &tempfile::TempDir) {
    seed(d);
    pock(d).args(["history", "star", "1"]).assert().success();
}

#[test]
fn anki_sync_sends_starred_words() {
    let d = tempfile::tempdir().unwrap();
    anki_config(&d, &fake_anki());
    seed_starred(&d);
    assert_eq!(stdout(pock(&d).args(["anki", "sync"])), "sent 1, already in Anki 0, failed 0\n");
    assert_eq!(stdout(pock(&d).args(["anki", "sync"])), "nothing to send\n");
}

#[test]
fn anki_status_when_closed() {
    let d = tempfile::tempdir().unwrap();
    let url = closed_url();
    anki_config(&d, &url);
    seed_starred(&d);
    assert_eq!(stdout(pock(&d).args(["anki", "status"])), format!("Anki is not reachable at {url}; 1 starred word waiting\n"));
}

#[test]
fn anki_status_when_open() {
    let d = tempfile::tempdir().unwrap();
    anki_config(&d, &fake_anki());
    seed_starred(&d);
    assert_eq!(stdout(pock(&d).args(["anki", "status"])), "Anki is open; 1 starred word waiting\n");
}

#[test]
fn anki_off_says_how_to_turn_it_on() {
    let d = tempfile::tempdir().unwrap();
    pock(&d).args(["anki", "sync"]).assert().failure().stderr("pock: Anki support is off; set enabled = true under [anki] in ~/.config/pock/config.toml\n");
}

fn refusing_anki() -> String {
    anki_server(|_| r#"{"result":null,"error":"valid api key must be provided"}"#)
}

#[test]
fn anki_status_tells_an_error_from_a_closed_anki() {
    let d = tempfile::tempdir().unwrap();
    anki_config(&d, &refusing_anki());
    seed_starred(&d);
    assert_eq!(stdout(pock(&d).args(["anki", "status"])), "Anki answered with an error: valid api key must be provided; 1 starred word waiting\n");
}

#[test]
fn anki_sync_when_closed_fails_and_keeps_the_word() {
    let d = tempfile::tempdir().unwrap();
    let url = closed_url();
    anki_config(&d, &url);
    seed_starred(&d);
    pock(&d).args(["anki", "sync"]).assert().failure().stderr(format!("pock: Anki is not reachable at {url}; 1 starred word waiting\n"));
}

fn libretranslate_server(reply: &'static str) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut got = Vec::new();
            let mut buf = [0u8; 8192];
            while let Ok(n) = s.read(&mut buf) {
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got);
                if let Some(end) = text.find("\r\n\r\n") {
                    let len = text[..end]
                        .lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()))
                        .unwrap_or(0);
                    if got.len() >= end + 4 + len {
                        break;
                    }
                }
            }
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len());
        }
    });
    format!("http://{addr}")
}

#[test]
fn libretranslate_from_the_config_translates() {
    let url = libretranslate_server(r#"{"translatedText":"صباح الخير","detectedLanguage":{"confidence":90,"language":"en"}}"#);
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("config/pock")).unwrap();
    std::fs::write(d.path().join("config/pock/config.toml"), format!("[engines]\norder = [\"libretranslate\"]\nlibretranslate_url = \"{url}\"\n")).unwrap();
    pock(&d).args(["translate", "--json", "good morning"]).assert().success().stdout(contains("صباح الخير")).stdout(contains("\"engine\":\"libretranslate\""));
}

#[test]
fn libretranslate_that_is_not_running_says_so() {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("config/pock")).unwrap();
    std::fs::write(d.path().join("config/pock/config.toml"), format!("[engines]\nlibretranslate_url = \"http://127.0.0.1:{port}\"\n")).unwrap();
    pock(&d).args(["translate", "--engine", "libretranslate", "hello"]).assert().failure().stderr(contains("libretranslate: network error"));
}

#[test]
fn anki_export_writes_a_deck_without_anki_turned_on() {
    let d = tempfile::tempdir().unwrap();
    let store = pock::history::Store::open(&d.path().join("data/pock/history.db")).unwrap();
    let t =
        pock::model::Translation {
            source_text: "run".into(), text: "يجري".into(), source_lang: "en".into(), target_lang: "ar".into(), ..Default::default()
        };
    let id = store.record(&t, pock::history::Origin::Cli, 10).unwrap();
    pock(&d).current_dir(d.path()).args(["anki", "export", "--no-sound"]).assert().code(1).stderr(contains("no starred words yet"));
    store.set_starred(id, true).unwrap();
    pock(&d)
        .current_dir(d.path())
        .args(["anki", "export", "--no-sound"])
        .assert()
        .success()
        .stdout("wrote pock.apkg with 1 starred word; open it in Anki or AnkiDroid to import\n");
    let bytes = std::fs::read(d.path().join("pock.apkg")).unwrap();
    assert!(bytes.starts_with(b"PK"));
    assert!(store.pending_anki().unwrap().len() == 1, "exporting must not mark words as sent");
}

#[test]
fn deepl_from_the_config_translates() {
    let url = libretranslate_server(r#"{"translations":[{"detected_source_language":"EN","text":"صباح الخير"}]}"#);
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("config/pock")).unwrap();
    std::fs::write(
        d.path().join("config/pock/config.toml"),
        format!("[engines]\norder = [\"deepl\"]\ndeepl_key = \"k:fx\"\ndeepl_url = \"{url}/v2/translate\"\n"),
    )
    .unwrap();
    pock(&d).args(["translate", "--json", "good morning"]).assert().success().stdout(contains("صباح الخير")).stdout(contains("\"engine\":\"deepl\""));
}

#[test]
fn deepl_without_a_key_says_so() {
    let d = tempfile::tempdir().unwrap();
    pock(&d).args(["translate", "--engine", "deepl", "hello"]).assert().code(1).stderr(contains("deepl needs an API key"));
}
