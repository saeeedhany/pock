use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Parser;
use pock::app::{self, AppError, Ctx, TranslateOpts};
use pock::cli::{Cli, Command, TranslateArgs};
use pock::config::{self, Config};
use pock::engine;
use pock::history::Store;
use pock::lang;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let result = match cli.command {
        Command::Langs { json } => write_langs(json, &mut out).map_err(AppError::from),
        Command::Translate(args) => run_translate(args, &mut out),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(AppError::Io(e)) if e.kind() == std::io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("pock: {e}");
            ExitCode::FAILURE
        }
    }
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn load_config() -> Result<Config, AppError> {
    let env_lang = std::env::var("LANG").ok();
    Ok(config::load(&config::config_path(), env_lang.as_deref())?)
}

fn open_store(config: &Config) -> Option<Store> {
    if !config.history.enabled {
        return None;
    }
    match Store::open(&config::history_path()) {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!("pock: warning: {e}");
            None
        }
    }
}

fn read_input(args: &TranslateArgs) -> Result<String, AppError> {
    if !args.text.is_empty() {
        return Ok(args.text.join(" "));
    }
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Err(AppError::Input("nothing to translate".to_string()));
    }
    let mut buf = Vec::new();
    stdin.lock().take(app::MAX_INPUT_BYTES as u64 + 1).read_to_end(&mut buf)?;
    String::from_utf8(buf).map_err(|_| AppError::Input("input is not valid UTF-8".to_string()))
}

fn run_translate(args: TranslateArgs, out: &mut dyn Write) -> Result<(), AppError> {
    let config = load_config()?;
    let source = match args.from.as_deref() {
        None | Some("auto") => None,
        Some(s) => Some(app::language_flag(s)?),
    };
    let target = args.to.as_deref().map(app::language_flag).transpose()?;
    let chain = engine::build_chain(&config.engines, args.engine.as_deref())?;
    let input = read_input(&args)?;
    let record = !args.no_history;
    let store = if record { open_store(&config) } else { None };
    let opts = TranslateOpts { source, target, json: args.json, lines: args.lines, record };
    let ctx = Ctx { config: &config, chain: &chain, store: store.as_ref(), now: now() };
    let stderr = std::io::stderr();
    app::translate(&input, &opts, &ctx, out, &mut stderr.lock())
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
