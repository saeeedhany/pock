pub mod chain;
pub mod chunk;
pub mod google;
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
