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
