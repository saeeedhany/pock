use std::fmt;

use crate::engine::{Engine, EngineError, Request};
use crate::model::Translation;

pub struct Chain {
    engines: Vec<Box<dyn Engine>>,
}

impl Chain {
    pub fn new(engines: Vec<Box<dyn Engine>>) -> Chain {
        Chain { engines }
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.engines.iter().map(|e| e.name()).collect()
    }

    pub fn translate(&self, req: &Request) -> Result<Translation, ChainError> {
        let mut attempts = Vec::new();
        for engine in &self.engines {
            match engine.translate(req) {
                Ok(t) => return Ok(t),
                Err(e) => attempts.push((engine.name().to_string(), e)),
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
            self.result.clone().map(|_| Translation {
                text: req.text.to_uppercase(),
                engine: self.name.to_string(),
                ..Default::default()
            })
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
}
