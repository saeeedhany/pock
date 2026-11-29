use std::io::Write;
use std::process::ExitCode;

use clap::Parser;
use pock::cli::{Cli, Command};
use pock::lang;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let result = match cli.command {
        Command::Langs { json } => write_langs(json, &mut out),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("pock: {e}");
            ExitCode::FAILURE
        }
    }
}

fn write_langs(json: bool, out: &mut dyn Write) -> std::io::Result<()> {
    if json {
        let list: Vec<serde_json::Value> = lang::all()
            .iter()
            .map(|l| serde_json::json!({ "code": l.code, "name": l.name, "rtl": l.rtl }))
            .collect();
        writeln!(out, "{}", serde_json::Value::Array(list))
    } else {
        for l in lang::all() {
            writeln!(out, "{}\t{}", l.code, l.name)?;
        }
        Ok(())
    }
}
