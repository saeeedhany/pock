use std::io::Write;

use crate::config::{Config, ConfigError};
use crate::engine::{Chain, ChainError};
use crate::history::{HistoryError, Origin, Store};
use crate::lang;
use crate::output;
use crate::route;

pub const MAX_INPUT_BYTES: usize = 100_000;

#[derive(Debug, Clone, Default)]
pub struct TranslateOpts {
    pub source: Option<String>,
    pub target: Option<String>,
    pub json: bool,
    pub lines: bool,
    pub record: bool,
}

pub struct Ctx<'a> {
    pub config: &'a Config,
    pub chain: &'a Chain,
    pub store: Option<&'a Store>,
    pub now: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    Input(String),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Translate(#[from] ChainError),
    #[error(transparent)]
    History(#[from] HistoryError),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

pub fn language_flag(value: &str) -> Result<String, AppError> {
    lang::normalize(value)
        .map(str::to_string)
        .ok_or_else(|| AppError::Input(format!("unknown language: {value} (see pock langs)")))
}

fn nothing() -> AppError {
    AppError::Input("nothing to translate".to_string())
}

fn translate_one(text: &str, opts: &TranslateOpts, ctx: &Ctx, err: &mut dyn Write) -> Result<crate::model::Translation, AppError> {
    let t = route::translate_routed(ctx.chain, text, opts.source.as_deref(), opts.target.as_deref(), &ctx.config.languages)?;
    if opts.record
        && ctx.config.history.enabled
        && let Some(store) = ctx.store
        && let Err(e) = store.record(&t, Origin::Cli, ctx.now)
    {
        writeln!(err, "pock: warning: {e}")?;
    }
    Ok(t)
}

pub fn translate(input: &str, opts: &TranslateOpts, ctx: &Ctx, out: &mut dyn Write, err: &mut dyn Write) -> Result<(), AppError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(AppError::Input(format!("input too long ({} bytes, limit {MAX_INPUT_BYTES})", input.len())));
    }
    if !opts.lines {
        let text = input.trim();
        if text.is_empty() {
            return Err(nothing());
        }
        let t = translate_one(text, opts, ctx, err)?;
        output::write_translation(out, &t, opts.json)?;
        return Ok(());
    }
    if input.trim().is_empty() {
        return Err(nothing());
    }
    for line in input.lines() {
        let text = line.trim();
        if text.is_empty() {
            output::write_blank(out, opts.json)?;
            continue;
        }
        let t = translate_one(text, opts, ctx, err)?;
        output::write_translation(out, &t, opts.json)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{self, Config};
    use crate::engine::{Chain, Engine, EngineError, Request};
    use crate::history::Store;
    use crate::model::Translation;
    use std::sync::{Arc, Mutex};

    struct Fake {
        inputs: Arc<Mutex<Vec<String>>>,
        fail: bool,
    }

    impl Engine for Fake {
        fn name(&self) -> &'static str {
            "fake"
        }
        fn translate(&self, req: &Request) -> Result<Translation, EngineError> {
            self.inputs.lock().unwrap().push(req.text.to_string());
            if self.fail {
                return Err(EngineError::Timeout);
            }
            let text = if req.text == "hello" { "مرحبا".to_string() } else { req.text.to_uppercase() };
            Ok(Translation {
                source_text: req.text.to_string(),
                text,
                source_lang: "en".into(),
                target_lang: req.target.to_string(),
                engine: "fake".into(),
                ..Default::default()
            })
        }
    }

    struct Setup {
        config: Config,
        chain: Chain,
        store: Store,
        inputs: Arc<Mutex<Vec<String>>>,
    }

    fn setup(fail: bool) -> Setup {
        let inputs = Arc::new(Mutex::new(Vec::new()));
        Setup {
            config: config::defaults(Some("ar")),
            chain: Chain::new(vec![Box::new(Fake { inputs: inputs.clone(), fail })]),
            store: Store::open_in_memory().unwrap(),
            inputs,
        }
    }

    fn opts() -> TranslateOpts {
        TranslateOpts { source: None, target: None, json: false, lines: false, record: true }
    }

    fn run(s: &Setup, input: &str, o: &TranslateOpts) -> (Result<(), AppError>, String, String) {
        let ctx = Ctx { config: &s.config, chain: &s.chain, store: Some(&s.store), now: 10 };
        let mut out = Vec::new();
        let mut err = Vec::new();
        let r = translate(input, o, &ctx, &mut out, &mut err);
        (r, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    #[test]
    fn plain_output() {
        let s = setup(false);
        let (r, out, _) = run(&s, "hello\n", &opts());
        r.unwrap();
        assert_eq!(out, "مرحبا\n");
        assert_eq!(*s.inputs.lock().unwrap(), vec!["hello"]);
    }

    #[test]
    fn json_output() {
        let s = setup(false);
        let (r, out, _) = run(&s, "hello", &TranslateOpts { json: true, ..opts() });
        r.unwrap();
        assert_eq!(out.lines().count(), 1);
        let t: Translation = serde_json::from_str(out.trim()).unwrap();
        assert_eq!(t.text, "مرحبا");
    }

    #[test]
    fn lines_mode() {
        let s = setup(false);
        let (r, out, _) = run(&s, "a\n\nb\n", &TranslateOpts { lines: true, ..opts() });
        r.unwrap();
        assert_eq!(out, "A\n\nB\n");
        assert_eq!(s.inputs.lock().unwrap().len(), 2);
    }

    #[test]
    fn lines_mode_json_prints_null_for_blank() {
        let s = setup(false);
        let (r, out, _) = run(&s, "a\n \nb", &TranslateOpts { lines: true, json: true, ..opts() });
        r.unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1], "null");
    }

    #[test]
    fn records_unless_disabled() {
        let s = setup(false);
        run(&s, "hello", &opts()).0.unwrap();
        run(&s, "other", &TranslateOpts { record: false, ..opts() }).0.unwrap();
        assert_eq!(s.store.count().unwrap(), 1);
        let e = s.store.find_exact("hello", "en", "ar").unwrap().unwrap();
        assert_eq!(e.origin, crate::history::Origin::Cli);
        assert_eq!(e.last_used, 10);
    }

    #[test]
    fn history_disabled_in_config() {
        let mut s = setup(false);
        s.config.history.enabled = false;
        run(&s, "hello", &opts()).0.unwrap();
        assert_eq!(s.store.count().unwrap(), 0);
    }

    #[test]
    fn explicit_target_used() {
        let s = setup(false);
        let (r, out, _) = run(&s, "hello", &TranslateOpts { target: Some("fr".into()), json: true, ..opts() });
        r.unwrap();
        let t: Translation = serde_json::from_str(out.trim()).unwrap();
        assert_eq!(t.target_lang, "fr");
    }

    #[test]
    fn failure_writes_nothing() {
        let s = setup(true);
        let (r, out, _) = run(&s, "hello", &opts());
        assert!(r.unwrap_err().to_string().contains("all engines failed"));
        assert!(out.is_empty());
    }

    #[test]
    fn empty_and_huge_input() {
        let s = setup(false);
        assert_eq!(run(&s, "  \n", &opts()).0.unwrap_err().to_string(), "nothing to translate");
        assert_eq!(run(&s, "\n\n", &TranslateOpts { lines: true, ..opts() }).0.unwrap_err().to_string(), "nothing to translate");
        assert!(run(&s, &"a".repeat(100_001), &opts()).0.unwrap_err().to_string().starts_with("input too long"));
    }
}
