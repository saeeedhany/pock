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
    std::fs::write(
        d.path().join("config/pock/config.toml"),
        format!("[engines]\norder = [\"google\"]\ngoogle_url = \"http://{addr}/translate_a/single\"\n"),
    )
    .unwrap();
    pock(&d).args(["translate", "--no-history", "hello"]).assert().failure();
    let state = std::fs::read_to_string(d.path().join("state/pock/cooldown")).unwrap_or_default();
    assert!(state.starts_with("google "), "cooldown file: {state:?}");
}
