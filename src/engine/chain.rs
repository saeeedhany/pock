use std::fmt;

use crate::engine::cooldown::{self, Cooldowns};
use crate::engine::{Engine, EngineError, Request};
use crate::model::Translation;

pub struct Chain {
    engines: Vec<Box<dyn Engine>>,
    cooldowns: Option<Cooldowns>,
}

impl Chain {
    pub fn new(engines: Vec<Box<dyn Engine>>) -> Chain {
        Chain { engines, cooldowns: None }
    }

    pub fn with_cooldowns(mut self, cooldowns: Cooldowns) -> Chain {
        self.cooldowns = Some(cooldowns);
        self
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.engines.iter().map(|e| e.name()).collect()
    }

    pub fn translate(&self, req: &Request) -> Result<Translation, ChainError> {
        let now = cooldown::now();
        let cooling: Vec<bool> = self.engines.iter().map(|e| self.cooldowns.as_ref().is_some_and(|c| c.cooling(e.name(), now))).collect();
        let all_cooling = cooling.iter().all(|c| *c);
        let mut attempts = Vec::new();
        for (engine, cool) in self.engines.iter().zip(cooling) {
            if cool && !all_cooling {
                attempts.push((engine.name().to_string(), EngineError::RateLimited));
                continue;
            }
            match engine.translate(req) {
                Ok(t) => {
                    if let Some(c) = &self.cooldowns {
                        c.clear(engine.name());
                    }
                    return Ok(t);
                }
                Err(e) => {
                    if let (EngineError::RateLimited, Some(c)) = (&e, &self.cooldowns) {
                        c.mark(engine.name(), now);
                    }
                    attempts.push((engine.name().to_string(), e));
                }
            }
        }
        Err(ChainError { attempts })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChainError {
    pub attempts: Vec<(String, EngineError)>,
}

impl fmt::Display for ChainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.attempts.is_empty() {
            return write!(f, "no engines configured");
        }
        let parts: Vec<String> = self.attempts.iter().map(|(n, e)| format!("{n}: {e}")).collect();
        write!(f, "all engines failed: {}", parts.join("; "))
    }
}

impl ChainError {
    pub fn summary(&self) -> String {
        if self.attempts.is_empty() {
            return "No translation engines are set up.".to_string();
        }
        let parts: Vec<String> = self
            .attempts
            .iter()
            .map(|(name, e)| {
                let who = display_name(name);
                match e {
                    EngineError::Network(_) => format!("{who} can't be reached"),
                    EngineError::Timeout => format!("{who} took too long"),
                    EngineError::RateLimited => format!("{who} is limiting requests from this network"),
                    EngineError::Http(code) => format!("{who} answered with error {code}"),
                    EngineError::BadResponse(_) => format!("{who} gave no usable answer"),
                    EngineError::Unsupported(_) => format!("{who} doesn't support these languages"),
                }
            })
            .collect();
        let joined = match parts.as_slice() {
            [one] => one.clone(),
            [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
            [] => String::new(),
        };
        let offline = self.attempts.iter().all(|(_, e)| matches!(e, EngineError::Network(_)));
        if offline { format!("{joined}. Check your connection.") } else { format!("{joined}.") }
    }
}

fn display_name(name: &str) -> String {
    match name {
        "google" => "Google".to_string(),
        "mymemory" => "MyMemory".to_string(),
        "libretranslate" => "LibreTranslate".to_string(),
        "deepl" => "DeepL".to_string(),
        other => other.to_string(),
    }
}

impl std::error::Error for ChainError {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fake {
        name: &'static str,
        result: Result<(), EngineError>,
        calls: Arc<AtomicUsize>,
    }

    impl Engine for Fake {
        fn name(&self) -> &'static str {
            self.name
        }
        fn translate(&self, req: &Request) -> Result<Translation, EngineError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.result.clone().map(|_| Translation { text: req.text.to_uppercase(), engine: self.name.to_string(), ..Default::default() })
        }
    }

    fn fake(name: &'static str, result: Result<(), EngineError>) -> (Box<dyn Engine>, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        (Box::new(Fake { name, result, calls: calls.clone() }), calls)
    }

    const REQ: Request = Request { text: "hi", source: None, target: "ar" };

    #[test]
    fn first_success_wins() {
        let (g, _) = fake("google", Ok(()));
        let (m, m_calls) = fake("mymemory", Ok(()));
        let t = Chain::new(vec![g, m]).translate(&REQ).unwrap();
        assert_eq!(t.engine, "google");
        assert_eq!(m_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn falls_back_on_error() {
        let (g, _) = fake("google", Err(EngineError::RateLimited));
        let (m, _) = fake("mymemory", Ok(()));
        let t = Chain::new(vec![g, m]).translate(&REQ).unwrap();
        assert_eq!(t.engine, "mymemory");
    }

    #[test]
    fn reports_every_failure() {
        let (g, _) = fake("google", Err(EngineError::RateLimited));
        let (m, _) = fake("mymemory", Err(EngineError::Timeout));
        let e = Chain::new(vec![g, m]).translate(&REQ).unwrap_err();
        assert_eq!(e.to_string(), "all engines failed: google: rate limited; mymemory: timed out");
    }

    use crate::engine::cooldown::{COOLDOWN_SECS, Cooldowns, now};

    fn cooldowns() -> (tempfile::TempDir, Cooldowns) {
        let dir = tempfile::tempdir().unwrap();
        let c = Cooldowns::at(dir.path().join("state/cooldown"));
        (dir, c)
    }

    #[test]
    fn rate_limited_engine_is_skipped_while_it_cools_down() {
        let (_dir, cool) = cooldowns();
        let (g, g_calls) = fake("google", Err(EngineError::RateLimited));
        let (m, m_calls) = fake("mymemory", Ok(()));
        let chain = Chain::new(vec![g, m]).with_cooldowns(cool);
        chain.translate(&REQ).unwrap();
        chain.translate(&REQ).unwrap();
        assert_eq!((g_calls.load(Ordering::SeqCst), m_calls.load(Ordering::SeqCst)), (1, 2));
    }

    #[test]
    fn cooldown_is_shared_through_its_file() {
        let (_dir, cool) = cooldowns();
        let (g, _) = fake("google", Err(EngineError::RateLimited));
        let (m, _) = fake("mymemory", Ok(()));
        Chain::new(vec![g, m]).with_cooldowns(cool.clone()).translate(&REQ).unwrap();
        let (g2, g2_calls) = fake("google", Ok(()));
        let (m2, _) = fake("mymemory", Ok(()));
        let t = Chain::new(vec![g2, m2]).with_cooldowns(cool).translate(&REQ).unwrap();
        assert_eq!(t.engine, "mymemory");
        assert_eq!(g2_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn cooldown_ends_after_ten_minutes() {
        let (_dir, cool) = cooldowns();
        assert_eq!(COOLDOWN_SECS, 600);
        cool.mark("google", 1000);
        assert!(cool.cooling("google", 1599));
        assert!(!cool.cooling("google", 1600));
        assert!(!cool.cooling("mymemory", 1000));
    }

    #[test]
    fn every_engine_cooling_is_still_tried() {
        let (_dir, cool) = cooldowns();
        let (g, g_calls) = fake("google", Err(EngineError::RateLimited));
        let chain = Chain::new(vec![g]).with_cooldowns(cool);
        assert!(chain.translate(&REQ).is_err());
        assert!(chain.translate(&REQ).is_err());
        assert_eq!(g_calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn success_clears_the_cooldown() {
        let (_dir, cool) = cooldowns();
        cool.mark("google", now());
        let (g, _) = fake("google", Ok(()));
        Chain::new(vec![g]).with_cooldowns(cool.clone()).translate(&REQ).unwrap();
        assert!(!cool.cooling("google", now()));
    }

    fn failed(attempts: &[(&str, EngineError)]) -> ChainError {
        ChainError { attempts: attempts.iter().map(|(n, e)| (n.to_string(), e.clone())).collect() }
    }

    #[test]
    fn summary_names_each_engine_in_plain_words() {
        let e = failed(&[("google", EngineError::RateLimited), ("mymemory", EngineError::Timeout)]);
        assert_eq!(e.summary(), "Google is limiting requests from this network, and MyMemory took too long.");
    }

    #[test]
    fn summary_when_nothing_is_reachable_suggests_the_connection() {
        let e = failed(&[("google", EngineError::Network("io: Connection refused (os error 111)".into()))]);
        assert_eq!(e.summary(), "Google can't be reached. Check your connection.");
    }

    #[test]
    fn summary_covers_every_kind_of_failure() {
        let e = failed(&[
            ("google", EngineError::Http(500)),
            ("mymemory", EngineError::BadResponse("empty translation".into())),
            ("other", EngineError::Unsupported("x".into())),
        ]);
        assert_eq!(e.summary(), "Google answered with error 500, MyMemory gave no usable answer, and other doesn't support these languages.");
        assert_eq!(failed(&[]).summary(), "No translation engines are set up.");
    }
}
