pub mod chain;
pub mod chunk;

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
