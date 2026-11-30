use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;
use pock::app::{self, AppError, Ctx, TranslateOpts};
use pock::cli::{AnkiCommand, Cli, Command, ExportFormat, HistoryArgs, HistoryCommand, ListArgs, ProviderArg, SelectState, SpeakArgs, TranslateArgs};
use pock::config::{self, Config};
use pock::engine;
use pock::history::{Query, Store, now};
use pock::ipc::{self, IpcError, Request, Response};
use pock::lang;
use pock::output::HistoryFormat;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let result = match cli.command {
        Command::Langs { json } => write_langs(json, &mut out).map_err(AppError::from),
        Command::Translate(args) => run_translate(args, &mut out),
        Command::History(args) => run_history(args, &mut out),
        Command::Anki { command } => run_anki(command, &mut out),
        Command::Archive => run_archive(false),
        Command::Review => run_archive(true),
        Command::Daemon => run_daemon(),
        Command::Popup { text, to } => run_popup(text, to),
        Command::Ocr { print } => run_ocr(Request::Ocr { print }, print, &mut out),
        Command::Window { print } => run_ocr(Request::Window { print }, print, &mut out),
        Command::Select { state } => run_select(state, &mut out),
        Command::Speak(args) => run_speak(args),
        Command::Reload => run_client(&Request::Reload),
        Command::Quit => run_client(&Request::Quit),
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

fn reply(r: Response) -> Result<(), AppError> {
    if r.ok { Ok(()) } else { Err(AppError::Input(r.error.unwrap_or_else(|| "daemon refused the request".to_string()))) }
}

fn ipc_error(e: IpcError) -> AppError {
    AppError::Input(e.to_string())
}

fn run_client(req: &Request) -> Result<(), AppError> {
    let r = ipc::send(&ipc::socket_path(), req, Some(Duration::from_secs(5))).map_err(ipc_error)?;
    reply(r)
}

fn send_starting_daemon(req: &Request, timeout: Option<Duration>) -> Result<Response, AppError> {
    let socket = ipc::socket_path();
    ipc::ensure_daemon(&socket, &std::env::current_exe()?, Duration::from_secs(3)).map_err(ipc_error)?;
    ipc::send(&socket, req, timeout).map_err(ipc_error)
}

fn run_popup(text: Option<String>, to: Option<String>) -> Result<(), AppError> {
    let target = to.as_deref().map(app::language_flag).transpose()?;
    reply(send_starting_daemon(&Request::Popup { text, target }, Some(Duration::from_secs(5)))?)
}

fn run_ocr(req: Request, print: bool, out: &mut impl Write) -> Result<(), AppError> {
    let timeout = if print { None } else { Some(Duration::from_secs(5)) };
    let mut r = send_starting_daemon(&req, timeout)?;
    let text = r.text.take();
    reply(r)?;
    if let Some(text) = text {
        writeln!(out, "{text}")?;
    }
    Ok(())
}

fn run_select(state: SelectState, out: &mut impl Write) -> Result<(), AppError> {
    let on = match state {
        SelectState::On => Some(true),
        SelectState::Off => Some(false),
        SelectState::Toggle => None,
    };
    let mut r = send_starting_daemon(&Request::Select { on }, Some(Duration::from_secs(5)))?;
    let now = r.text.take();
    reply(r)?;
    writeln!(out, "translate on select is {}", now.as_deref().unwrap_or("unknown"))?;
    Ok(())
}

fn run_archive(review: bool) -> Result<(), AppError> {
    let config = load_config()?;
    if !config.history.enabled {
        return Err(AppError::Input("the history is off; set enabled = true under [history] in ~/.config/pock/config.toml".to_string()));
    }
    pock::archive::run(config, review).map_err(AppError::Input)
}

fn run_daemon() -> Result<(), AppError> {
    pock::daemon::run(&config::config_path(), &ipc::socket_path()).map_err(|e| AppError::Input(e.to_string()))
}

fn load_config() -> Result<Config, AppError> {
    let env_lang = std::env::var("LANG").ok();
    Ok(config::load(&config::config_path(), env_lang.as_deref())?)
}

fn words(n: usize) -> String {
    format!("{n} starred {}", if n == 1 { "word" } else { "words" })
}

fn run_anki(command: AnkiCommand, out: &mut dyn Write) -> Result<(), AppError> {
    let config = load_config()?;
    if let AnkiCommand::Export { path, no_sound } = &command {
        return export_anki(&config, path, *no_sound, out);
    }
    if !config.anki.enabled {
        return Err(AppError::Input("Anki support is off; set enabled = true under [anki] in ~/.config/pock/config.toml".to_string()));
    }
    let store = Store::open(&config::history_path())?;
    let timeout = Duration::from_millis(config.engines.timeout_ms);
    let anki = pock::anki::Anki::new(&config.anki, timeout);
    let waiting = store.pending_anki()?.len();
    match command {
        AnkiCommand::Export { .. } => {}
        AnkiCommand::Status => match anki.check() {
            Ok(()) => writeln!(out, "Anki is open; {} waiting", words(waiting))?,
            Err(pock::anki::AnkiError::Unreachable(_)) => writeln!(out, "Anki is not reachable at {}; {} waiting", anki.url(), words(waiting))?,
            Err(e) => writeln!(out, "Anki answered with an error: {e}; {} waiting", words(waiting))?,
        },
        AnkiCommand::Sync => {
            if waiting == 0 {
                writeln!(out, "nothing to send")?;
                return Ok(());
            }
            let sound = pock::anki::pronunciation(&config.speech, timeout);
            let report = pock::anki::sync(&anki, &store, &sound, now(), None, None);
            if report.unreachable && report.sent + report.already == 0 {
                return Err(AppError::Input(format!("Anki is not reachable at {}; {} waiting", anki.url(), words(store.pending_anki()?.len()))));
            }
            writeln!(out, "sent {}, already in Anki {}, failed {}", report.sent, report.already, report.failed.len())?;
            for (word, why) in &report.failed {
                writeln!(out, "{word}: {why}")?;
            }
            if report.unreachable {
                writeln!(out, "Anki stopped answering; {} still waiting", words(store.pending_anki()?.len()))?;
            }
        }
    }
    Ok(())
}

fn export_anki(config: &Config, path: &std::path::Path, no_sound: bool, out: &mut dyn Write) -> Result<(), AppError> {
    let store = Store::open(&config::history_path())?;
    let timeout = Duration::from_millis(config.engines.timeout_ms);
    let speech = pock::anki::pronunciation(&config.speech, timeout);
    let silent = |_: &pock::model::Translation| None;
    let sound: &(dyn Fn(&pock::model::Translation) -> Option<Vec<u8>> + Sync) = if no_sound { &silent } else { &speech };
    let done = pock::anki::export(&store, path, &config.anki, sound, now()).map_err(AppError::Input)?;
    let sounds = if no_sound { String::new() } else { format!(", {} with sound", done.with_sound) };
    writeln!(out, "wrote {} with {}{sounds}; open it in Anki or AnkiDroid to import", path.display(), words(done.words))?;
    Ok(())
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

fn read_words(words: &[String]) -> Result<String, AppError> {
    if !words.is_empty() {
        return Ok(words.join(" "));
    }
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Err(AppError::Input("nothing to translate".to_string()));
    }
    let mut buf = Vec::new();
    stdin.lock().take(app::MAX_INPUT_BYTES as u64 + 1).read_to_end(&mut buf)?;
    String::from_utf8(buf).map_err(|_| AppError::Input("input is not valid UTF-8".to_string()))
}

fn run_speak(args: SpeakArgs) -> Result<(), AppError> {
    let config = load_config()?;
    let text = read_words(&args.text)?;
    let text = text.trim();
    if text.is_empty() {
        return Err(AppError::Input("nothing to speak".to_string()));
    }
    let lang = match args.lang.as_deref() {
        Some(l) => app::language_flag(l)?,
        None => lang::detect(text).unwrap_or_else(|| "en".to_string()),
    };
    let provider = match args.provider {
        Some(ProviderArg::Google) => pock::config::SpeechProvider::Google,
        Some(ProviderArg::Espeak) => pock::config::SpeechProvider::Espeak,
        None => config.speech.provider,
    };
    let speaker = pock::speech::Speaker::new(provider, Duration::from_millis(config.engines.timeout_ms)).with_url(config.speech.google_url.clone());
    speaker.speak_blocking(text, &lang).map_err(|e| AppError::Input(e.to_string()))
}

fn run_translate(args: TranslateArgs, out: &mut dyn Write) -> Result<(), AppError> {
    let config = load_config()?;
    let source = match args.from.as_deref() {
        None | Some("auto") => None,
        Some(s) => Some(app::language_flag(s)?),
    };
    let target = args.to.as_deref().map(app::language_flag).transpose()?;
    let chain = engine::build_chain(&config.engines, args.engine.as_deref())?;
    let input = read_words(&args.text)?;
    let record = !args.no_history;
    let fresh = args.fresh || args.engine.is_some();
    let store = if record || !fresh { open_store(&config) } else { None };
    let opts = TranslateOpts { source, target, json: args.json, lines: args.lines, record, fresh };
    let ctx = Ctx { config: &config, chain: &chain, store: store.as_ref(), now: now() };
    let stderr = std::io::stderr();
    app::translate(&input, &opts, &ctx, out, &mut stderr.lock())
}

fn list_query(args: &ListArgs) -> Result<Query, AppError> {
    Ok(Query {
        text: args.search.clone(),
        from: args.from.as_deref().map(app::language_flag).transpose()?,
        to: args.to.as_deref().map(app::language_flag).transpose()?,
        starred_only: args.starred,
        since: args.since.as_deref().map(|d| app::parse_day(d, false)).transpose()?,
        until: args.until.as_deref().map(|d| app::parse_day(d, true)).transpose()?,
        limit: (args.limit > 0).then_some(args.limit),
    })
}

fn list_format(args: &ListArgs) -> HistoryFormat {
    if args.json {
        HistoryFormat::Json
    } else if args.tsv {
        HistoryFormat::Tsv
    } else if args.csv {
        HistoryFormat::Csv
    } else {
        HistoryFormat::Plain
    }
}

fn run_history(args: HistoryArgs, out: &mut dyn Write) -> Result<(), AppError> {
    let store = Store::open(&config::history_path())?;
    match args.command {
        None => app::history_list(&list_query(&args.list)?, list_format(&args.list), &store, out),
        Some(HistoryCommand::List(list)) => app::history_list(&list_query(&list)?, list_format(&list), &store, out),
        Some(HistoryCommand::Star { id, off }) => app::history_star(id, !off, &store),
        Some(HistoryCommand::Delete { id }) => app::history_delete(id, &store),
        Some(HistoryCommand::Clear { yes }) => app::history_clear(yes, &store, out),
        Some(HistoryCommand::Export { format }) => {
            let format = match format {
                ExportFormat::Json => HistoryFormat::Json,
                ExportFormat::Tsv => HistoryFormat::Tsv,
                ExportFormat::Csv => HistoryFormat::Csv,
            };
            app::history_list(&Query::default(), format, &store, out)
        }
    }
}

fn write_langs(json: bool, out: &mut dyn Write) -> std::io::Result<()> {
    if json {
        let list: Vec<serde_json::Value> = lang::all().iter().map(|l| serde_json::json!({ "code": l.code, "name": l.name, "rtl": l.rtl })).collect();
        writeln!(out, "{}", serde_json::Value::Array(list))
    } else {
        for l in lang::all() {
            writeln!(out, "{}\t{}", l.code, l.name)?;
        }
        Ok(())
    }
}
