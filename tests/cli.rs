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
