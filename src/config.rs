use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::engine::ENGINE_NAMES;
use crate::lang;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub languages: Languages,
    pub engines: Engines,
    pub history: HistoryConfig,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Languages {
    pub primary: String,
    pub secondary: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Engines {
    pub order: Vec<String>,
    pub timeout_ms: u64,
    pub mymemory_email: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HistoryConfig {
    pub enabled: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{0}")]
    Invalid(String),
    #[error("{path}: {message}")]
    InFile { path: String, message: String },
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    languages: Option<RawLanguages>,
    engines: Option<RawEngines>,
    history: Option<RawHistory>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLanguages {
    primary: Option<String>,
    secondary: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEngines {
    order: Option<Vec<String>>,
    timeout_ms: Option<u64>,
    mymemory_email: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHistory {
    enabled: Option<bool>,
}

fn default_secondary(primary: &str) -> Option<String> {
    (primary != "en").then(|| "en".to_string())
}

pub fn defaults(env_lang: Option<&str>) -> Config {
    let primary = env_lang.and_then(lang::normalize).unwrap_or("en").to_string();
    Config {
        languages: Languages { secondary: default_secondary(&primary), primary },
        engines: Engines {
            order: ENGINE_NAMES.iter().map(|s| s.to_string()).collect(),
            timeout_ms: 4000,
            mymemory_email: None,
        },
        history: HistoryConfig { enabled: true },
    }
}

fn language(value: &str, key: &str) -> Result<String, ConfigError> {
    lang::normalize(value)
        .map(str::to_string)
        .ok_or_else(|| ConfigError::Invalid(format!("unknown language \"{value}\" in {key}")))
}

pub fn parse(text: &str, env_lang: Option<&str>) -> Result<Config, ConfigError> {
    let raw: RawConfig = toml::from_str(text).map_err(|e| ConfigError::Invalid(e.message().to_string()))?;
    let mut config = defaults(env_lang);

    if let Some(l) = raw.languages {
        if let Some(p) = l.primary {
            config.languages.primary = language(&p, "languages.primary")?;
            config.languages.secondary = default_secondary(&config.languages.primary);
        }
        if let Some(s) = l.secondary {
            config.languages.secondary =
                if s.trim().is_empty() { None } else { Some(language(&s, "languages.secondary")?) };
        }
        if config.languages.secondary.as_deref() == Some(config.languages.primary.as_str()) {
            config.languages.secondary = None;
        }
    }

    if let Some(e) = raw.engines {
        if let Some(order) = e.order {
            if order.is_empty() {
                return Err(ConfigError::Invalid("engines.order must list at least one engine".to_string()));
            }
            for name in &order {
                if !ENGINE_NAMES.contains(&name.as_str()) {
                    return Err(ConfigError::Invalid(format!(
                        "unknown engine \"{name}\" in engines.order (available: {})",
                        ENGINE_NAMES.join(", ")
                    )));
                }
            }
            config.engines.order = order;
        }
        if let Some(t) = e.timeout_ms {
            if t == 0 {
                return Err(ConfigError::Invalid("engines.timeout_ms must be greater than 0".to_string()));
            }
            config.engines.timeout_ms = t;
        }
        config.engines.mymemory_email = e.mymemory_email.filter(|s| !s.trim().is_empty());
    }

    if let Some(h) = raw.history
        && let Some(enabled) = h.enabled
    {
        config.history.enabled = enabled;
    }
    Ok(config)
}

pub fn load(path: &Path, env_lang: Option<&str>) -> Result<Config, ConfigError> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(defaults(env_lang)),
        Err(e) => return Err(ConfigError::InFile { path: path.display().to_string(), message: e.to_string() }),
    };
    parse(&text, env_lang).map_err(|e| ConfigError::InFile { path: path.display().to_string(), message: e.to_string() })
}

fn xdg_dir(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var).map(PathBuf::from) {
        Some(p) if p.is_absolute() => p,
        _ => std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/")).join(fallback),
    }
}

pub fn config_path() -> PathBuf {
    xdg_dir("XDG_CONFIG_HOME", ".config").join("pock").join("config.toml")
}

pub fn history_path() -> PathBuf {
    xdg_dir("XDG_DATA_HOME", ".local/share").join("pock").join("history.db")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_from_env() {
        let c = defaults(Some("ar_EG.UTF-8"));
        assert_eq!(c.languages.primary, "ar");
        assert_eq!(c.languages.secondary.as_deref(), Some("en"));
        assert_eq!(c.engines.order, vec!["google", "mymemory"]);
        assert_eq!(c.engines.timeout_ms, 4000);
        assert!(c.history.enabled);
    }

    #[test]
    fn defaults_english_env() {
        let c = defaults(Some("en_US.UTF-8"));
        assert_eq!(c.languages.primary, "en");
        assert_eq!(c.languages.secondary, None);
    }

    #[test]
    fn defaults_no_env() {
        assert_eq!(defaults(None).languages.primary, "en");
        assert_eq!(defaults(Some("C")).languages.primary, "en");
    }

    #[test]
    fn parses_user_file() {
        let c = parse("[languages]\nprimary = \"Arabic\"\nsecondary = \"en\"\n", None).unwrap();
        assert_eq!(c.languages.primary, "ar");
        assert_eq!(c.languages.secondary.as_deref(), Some("en"));
        assert_eq!(c.engines.order, vec!["google", "mymemory"]);
    }

    #[test]
    fn empty_secondary_means_none() {
        let c = parse("[languages]\nprimary = \"ar\"\nsecondary = \"\"\n", None).unwrap();
        assert_eq!(c.languages.secondary, None);
    }

    #[test]
    fn rejects_bad_values() {
        assert!(parse("[languages]\nprimary = \"xx\"\n", None).unwrap_err().to_string().contains("unknown language \"xx\""));
        assert!(parse("[engines]\norder = [\"bing\"]\n", None).is_err());
        assert!(parse("[engines]\norder = []\n", None).is_err());
        assert!(parse("[engines]\ntimeout_ms = 0\n", None).is_err());
        assert!(parse("[langauges]\n", None).is_err());
        assert!(parse("not toml at all [", None).is_err());
    }

    #[test]
    fn missing_file_is_defaults() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(load(&d.path().join("nope.toml"), Some("ar")).unwrap(), defaults(Some("ar")));
    }

    #[test]
    fn load_error_names_path() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("config.toml");
        std::fs::write(&p, "[languages]\nprimary = \"xx\"\n").unwrap();
        assert!(load(&p, None).unwrap_err().to_string().contains("config.toml"));
    }
}
