pub mod chain;
pub mod chunk;
pub mod cooldown;
pub mod deepl;
pub mod google;
pub mod libretranslate;
pub mod mymemory;

use crate::model::Translation;

pub use chain::{Chain, ChainError};

#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    pub text: &'a str,
    pub source: Option<&'a str>,
    pub target: &'a str,
}

pub trait Engine: Send + Sync {
    fn name(&self) -> &'static str;
    fn translate(&self, req: &Request) -> Result<Translation, EngineError>;
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum EngineError {
    #[error("network error: {0}")]
    Network(String),
    #[error("timed out")]
    Timeout,
    #[error("rate limited")]
    RateLimited,
    #[error("HTTP {0}")]
    Http(u16),
    #[error("unexpected response: {0}")]
    BadResponse(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
}

pub fn agent(timeout: std::time::Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .user_agent("Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0")
        .build()
        .into()
}

pub fn transport_error(e: ureq::Error) -> EngineError {
    match e {
        ureq::Error::Timeout(_) => EngineError::Timeout,
        other => EngineError::Network(other.to_string()),
    }
}

pub fn status_error(code: u16) -> EngineError {
    match code {
        429 => EngineError::RateLimited,
        other => EngineError::Http(other),
    }
}

pub const ENGINE_NAMES: &[&str] = &["google", "mymemory", "libretranslate", "deepl"];
pub const DEEPL_NEEDS_KEY: &str = "deepl needs an API key: set deepl_key under [engines]";
pub const DEFAULT_ORDER: &[&str] = &["google", "mymemory"];

pub fn build_chain(engines: &crate::config::Engines, only: Option<&str>) -> Result<Chain, crate::config::ConfigError> {
    let timeout = std::time::Duration::from_millis(engines.timeout_ms);
    let names: Vec<&str> = match only {
        Some(name) => vec![name],
        None => engines.order.iter().map(String::as_str).collect(),
    };
    let mut list: Vec<Box<dyn Engine>> = Vec::new();
    for name in names {
        match name {
            "google" => list.push(Box::new(google::Google::new(timeout, engines.google_url.clone()))),
            "mymemory" => list.push(Box::new(mymemory::MyMemory::new(timeout, engines.mymemory_email.clone()))),
            "deepl" => match &engines.deepl_key {
                Some(key) => list.push(Box::new(deepl::DeepL::new(timeout, key.clone(), engines.deepl_url.clone()))),
                None => return Err(crate::config::ConfigError::Invalid(DEEPL_NEEDS_KEY.to_string())),
            },
            "libretranslate" => {
                list.push(Box::new(libretranslate::LibreTranslate::new(timeout, engines.libretranslate_url.clone(), engines.libretranslate_key.clone())))
            }
            other => {
                return Err(crate::config::ConfigError::Invalid(format!("unknown engine \"{other}\" (available: {})", ENGINE_NAMES.join(", "))));
            }
        }
    }
    Ok(Chain::new(list).with_cooldowns(cooldown::Cooldowns::at(crate::config::cooldown_path())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_follows_order_and_only() {
        let engines = crate::config::defaults(None).engines;
        assert_eq!(build_chain(&engines, None).unwrap().names(), vec!["google", "mymemory"]);
        assert_eq!(build_chain(&engines, Some("mymemory")).unwrap().names(), vec!["mymemory"]);
        assert_eq!(build_chain(&engines, Some("libretranslate")).unwrap().names(), vec!["libretranslate"]);
        let e = build_chain(&engines, Some("bing")).err().unwrap().to_string();
        assert!(e.contains("bing") && e.contains("google, mymemory, libretranslate, deepl"));
        assert_eq!(build_chain(&engines, Some("deepl")).err().unwrap().to_string(), DEEPL_NEEDS_KEY);
        let keyed = crate::config::Engines { deepl_key: Some("k:fx".into()), ..engines };
        assert_eq!(build_chain(&keyed, Some("deepl")).unwrap().names(), vec!["deepl"]);
    }
}
