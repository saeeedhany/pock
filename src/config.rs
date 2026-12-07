use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::engine::{DEEPL_NEEDS_KEY, DEFAULT_ORDER, ENGINE_NAMES};
use crate::lang;

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub languages: Languages,
    pub engines: Engines,
    pub history: HistoryConfig,
    pub popup: PopupConfig,
    pub colors: ColorConfig,
    pub theme: ThemeConfig,
    pub speech: SpeechConfig,
    pub keys: KeysConfig,
    pub ocr: OcrConfig,
    pub anki: AnkiConfig,
    pub select: SelectConfig,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SelectConfig {
    pub enabled: bool,
    pub delay_ms: u64,
    pub max_chars: usize,
    pub ignore: Vec<String>,
    pub close_after_ms: u64,
}

pub const TERMINALS: &[&str] = &[
    "st-256color",
    "St",
    "Alacritty",
    "kitty",
    "XTerm",
    "UXTerm",
    "URxvt",
    "foot",
    "org.wezfurlong.wezterm",
    "com.mitchellh.ghostty",
    "Gnome-terminal",
    "konsole",
    "xfce4-terminal",
    "Tilix",
];

#[derive(Debug, Clone, PartialEq)]
pub struct AnkiConfig {
    pub enabled: bool,
    pub url: String,
    pub deck: String,
    pub key: Option<String>,
    pub reverse: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OcrConfig {
    pub languages: Vec<String>,
    pub scale: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PopupConfig {
    pub font: String,
    pub font_size: f32,
    pub width: u32,
    pub max_height_ratio: f32,
    pub corner_radius: f32,
    pub border_width: f32,
    pub padding: f32,
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColorConfig {
    pub background: Option<String>,
    pub foreground: Option<String>,
    pub dim: Option<String>,
    pub accent: Option<String>,
    pub border: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThemeConfig {
    pub pywal: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechProvider {
    Google,
    Espeak,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpeechConfig {
    pub provider: SpeechProvider,
    pub google_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct KeysConfig {
    pub copy: String,
    pub copy_source: String,
    pub swap: String,
    pub speak: String,
    pub speak_source: String,
    pub target: String,
    pub alternatives: String,
    pub retry: String,
    pub close: String,
    pub popup: String,
    pub pin: String,
    pub ocr: String,
    pub edit: String,
    pub star: String,
}

impl Default for KeysConfig {
    fn default() -> KeysConfig {
        KeysConfig {
            copy: "y".into(),
            copy_source: "Y".into(),
            swap: "s".into(),
            speak: "p".into(),
            speak_source: "P".into(),
            target: "t".into(),
            alternatives: "a".into(),
            retry: "r".into(),
            close: "Escape".into(),
            popup: "super+t".into(),
            pin: "space".into(),
            ocr: "super+shift+t".into(),
            edit: "e".into(),
            star: "f".into(),
        }
    }
}

impl KeysConfig {
    pub fn entries(&self) -> [(&'static str, &str); 12] {
        [
            ("copy", &self.copy),
            ("copy_source", &self.copy_source),
            ("swap", &self.swap),
            ("speak", &self.speak),
            ("speak_source", &self.speak_source),
            ("target", &self.target),
            ("alternatives", &self.alternatives),
            ("retry", &self.retry),
            ("close", &self.close),
            ("pin", &self.pin),
            ("edit", &self.edit),
            ("star", &self.star),
        ]
    }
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
    pub google_url: Option<String>,
    pub libretranslate_url: Option<String>,
    pub libretranslate_key: Option<String>,
    pub deepl_key: Option<String>,
    pub deepl_url: Option<String>,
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
    popup: Option<RawPopup>,
    colors: Option<ColorConfig>,
    theme: Option<RawTheme>,
    speech: Option<RawSpeech>,
    keys: Option<KeysConfig>,
    ocr: Option<RawOcr>,
    anki: Option<RawAnki>,
    select: Option<RawSelect>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSelect {
    enabled: Option<bool>,
    delay_ms: Option<u64>,
    max_chars: Option<usize>,
    ignore: Option<Vec<String>>,
    close_after_ms: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAnki {
    enabled: Option<bool>,
    reverse: Option<bool>,
    url: Option<String>,
    deck: Option<String>,
    key: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawOcr {
    languages: Option<Vec<String>>,
    scale: Option<u32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPopup {
    font: Option<String>,
    font_size: Option<f32>,
    width: Option<u32>,
    max_height_ratio: Option<f32>,
    corner_radius: Option<f32>,
    border_width: Option<f32>,
    padding: Option<f32>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTheme {
    pywal: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSpeech {
    provider: Option<String>,
    google_url: Option<String>,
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
    google_url: Option<String>,
    libretranslate_url: Option<String>,
    libretranslate_key: Option<String>,
    deepl_key: Option<String>,
    deepl_url: Option<String>,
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
            order: DEFAULT_ORDER.iter().map(|s| s.to_string()).collect(),
            timeout_ms: 4000,
            mymemory_email: None,
            google_url: None,
            libretranslate_url: None,
            libretranslate_key: None,
            deepl_key: None,
            deepl_url: None,
        },
        history: HistoryConfig { enabled: true },
        popup: PopupConfig {
            font: "Noto Sans".into(),
            font_size: 15.0,
            width: 460,
            max_height_ratio: 0.7,
            corner_radius: 10.0,
            border_width: 1.0,
            padding: 14.0,
        },
        colors: ColorConfig::default(),
        theme: ThemeConfig { pywal: true },
        speech: SpeechConfig { provider: SpeechProvider::Google, google_url: None },
        keys: KeysConfig::default(),
        ocr: OcrConfig { languages: vec!["eng".into(), "ara".into()], scale: 2 },
        anki: AnkiConfig { enabled: false, url: "http://127.0.0.1:8765".into(), deck: "pock".into(), key: None, reverse: false },
        select: SelectConfig { enabled: false, delay_ms: 350, max_chars: 400, ignore: TERMINALS.iter().map(|t| t.to_string()).collect(), close_after_ms: 8000 },
    }
}

fn language(value: &str, key: &str) -> Result<String, ConfigError> {
    lang::normalize(value).map(str::to_string).ok_or_else(|| ConfigError::Invalid(format!("unknown language \"{value}\" in {key}")))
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
            config.languages.secondary = if s.trim().is_empty() { None } else { Some(language(&s, "languages.secondary")?) };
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
                    return Err(ConfigError::Invalid(format!("unknown engine \"{name}\" in engines.order (available: {})", ENGINE_NAMES.join(", "))));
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
        config.engines.google_url = optional_url(e.google_url, "engines.google_url")?;
        config.engines.libretranslate_url = optional_url(e.libretranslate_url, "engines.libretranslate_url")?;
        config.engines.libretranslate_key = e.libretranslate_key.filter(|k| !k.trim().is_empty());
        config.engines.deepl_key = e.deepl_key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty());
        config.engines.deepl_url = optional_url(e.deepl_url, "engines.deepl_url")?;
        if config.engines.order.iter().any(|n| n == "deepl") && config.engines.deepl_key.is_none() {
            return Err(invalid(DEEPL_NEEDS_KEY));
        }
    }

    if let Some(a) = raw.anki {
        if let Some(enabled) = a.enabled {
            config.anki.enabled = enabled;
        }
        if let Some(reverse) = a.reverse {
            config.anki.reverse = reverse;
        }
        if let Some(url) = a.url {
            config.anki.url = http_url(url, "anki.url")?;
        }
        config.anki.key = a.key.filter(|k| !k.is_empty());
        if let Some(deck) = a.deck {
            if deck.trim().is_empty() {
                return Err(invalid("anki.deck must not be empty"));
            }
            config.anki.deck = deck;
        }
    }

    if let Some(o) = raw.ocr {
        if let Some(langs) = o.languages {
            let langs: Vec<String> = langs.into_iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
            if langs.is_empty() {
                return Err(invalid("ocr.languages must list at least one language"));
            }
            config.ocr.languages = langs;
        }
        if let Some(scale) = o.scale {
            if !(1..=4).contains(&scale) {
                return Err(invalid("ocr.scale must be between 1 and 4"));
            }
            config.ocr.scale = scale;
        }
    }

    if let Some(s) = raw.select {
        let select = &mut config.select;
        if let Some(enabled) = s.enabled {
            select.enabled = enabled;
        }
        if let Some(delay) = s.delay_ms {
            if delay > 5000 {
                return Err(invalid("select.delay_ms must be between 0 and 5000"));
            }
            select.delay_ms = delay;
        }
        if let Some(max) = s.max_chars {
            if !(1..=crate::app::MAX_INPUT_BYTES).contains(&max) {
                return Err(ConfigError::Invalid(format!("select.max_chars must be between 1 and {}", crate::app::MAX_INPUT_BYTES)));
            }
            select.max_chars = max;
        }
        if let Some(close) = s.close_after_ms {
            if close > 600_000 {
                return Err(invalid("select.close_after_ms must be between 0 and 600000"));
            }
            select.close_after_ms = close;
        }
        if let Some(ignore) = s.ignore {
            select.ignore = ignore.into_iter().map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).collect();
        }
    }

    if let Some(h) = raw.history
        && let Some(enabled) = h.enabled
    {
        config.history.enabled = enabled;
    }

    if let Some(p) = raw.popup {
        let popup = &mut config.popup;
        if let Some(font) = p.font {
            if font.trim().is_empty() {
                return Err(invalid("popup.font must not be empty"));
            }
            popup.font = font;
        }
        popup.font_size = in_range(p.font_size, popup.font_size, 6.0, 72.0, "popup.font_size")?;
        if let Some(w) = p.width {
            if !(200..=1600).contains(&w) {
                return Err(invalid("popup.width must be between 200 and 1600"));
            }
            popup.width = w;
        }
        popup.max_height_ratio = in_range(p.max_height_ratio, popup.max_height_ratio, 0.2, 1.0, "popup.max_height_ratio")?;
        popup.corner_radius = in_range(p.corner_radius, popup.corner_radius, 0.0, 40.0, "popup.corner_radius")?;
        popup.border_width = in_range(p.border_width, popup.border_width, 0.0, 8.0, "popup.border_width")?;
        popup.padding = in_range(p.padding, popup.padding, 0.0, 64.0, "popup.padding")?;
    }

    if let Some(c) = raw.colors {
        for (name, value) in [("background", &c.background), ("foreground", &c.foreground), ("dim", &c.dim), ("accent", &c.accent), ("border", &c.border)] {
            if let Some(v) = value
                && crate::theme::parse_color(v).is_none()
            {
                return Err(ConfigError::Invalid(format!("invalid colour \"{v}\" in colors.{name} (use #rrggbb)")));
            }
        }
        config.colors = c;
    }

    if let Some(t) = raw.theme
        && let Some(pywal) = t.pywal
    {
        config.theme.pywal = pywal;
    }

    if let Some(sp) = raw.speech {
        if let Some(p) = sp.provider {
            config.speech.provider = match p.as_str() {
                "google" => SpeechProvider::Google,
                "espeak" => SpeechProvider::Espeak,
                other => return Err(ConfigError::Invalid(format!("unknown speech provider \"{other}\" (available: google, espeak)"))),
            };
        }
        config.speech.google_url = optional_url(sp.google_url, "speech.google_url")?;
    }

    if let Some(k) = raw.keys {
        let chords = [("popup", k.popup.as_str()), ("ocr", k.ocr.as_str())];
        if let Some((name, _)) = k.entries().into_iter().chain(chords).find(|(_, value)| value.trim().is_empty()) {
            return Err(ConfigError::Invalid(format!("keys.{name} must not be empty")));
        }
        config.keys = k;
    }
    Ok(config)
}

fn invalid(message: &str) -> ConfigError {
    ConfigError::Invalid(message.to_string())
}

fn http_url(url: String, key: &str) -> Result<String, ConfigError> {
    if url.starts_with("http://") || url.starts_with("https://") {
        Ok(url)
    } else {
        Err(ConfigError::Invalid(format!("{key} must start with http:// or https:// (got \"{url}\")")))
    }
}

fn optional_url(url: Option<String>, key: &str) -> Result<Option<String>, ConfigError> {
    url.filter(|u| !u.trim().is_empty()).map(|u| http_url(u, key)).transpose()
}

fn in_range(value: Option<f32>, current: f32, min: f32, max: f32, key: &str) -> Result<f32, ConfigError> {
    match value {
        None => Ok(current),
        Some(v) if v.is_finite() && (min..=max).contains(&v) => Ok(v),
        Some(_) => Err(ConfigError::Invalid(format!("{key} must be between {min} and {max}"))),
    }
}

pub fn load(path: &Path, env_lang: Option<&str>) -> Result<Config, ConfigError> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(defaults(env_lang)),
        Err(e) => return Err(ConfigError::InFile { path: path.display().to_string(), message: e.to_string() }),
    };
    parse(&text, env_lang).map_err(|e| ConfigError::InFile { path: path.display().to_string(), message: e.to_string() })
}

pub fn xdg_dir(var: &str, fallback: &str) -> PathBuf {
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

pub fn cooldown_path() -> PathBuf {
    xdg_dir("XDG_STATE_HOME", ".local/state").join("pock").join("cooldown")
}

pub fn log_path() -> PathBuf {
    xdg_dir("XDG_STATE_HOME", ".local/state").join("pock").join("daemon.log")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anki_defaults_and_parse() {
        let d = defaults(None).anki;
        assert_eq!(d, AnkiConfig { enabled: false, url: "http://127.0.0.1:8765".into(), deck: "pock".into(), key: None, reverse: false });
        assert!(parse("[anki]\nreverse = true\n", None).unwrap().anki.reverse);
        assert_eq!(parse("[anki]\nkey = \"secret\"\n", None).unwrap().anki.key.as_deref(), Some("secret"));
        let c = parse("[anki]\nenabled = true\ndeck = \"Words\"\n", None).unwrap().anki;
        assert!(c.enabled);
        assert_eq!(c.deck, "Words");
        assert!(parse("[anki]\nurl = \"localhost:8765\"\n", None).is_err());
    }

    #[test]
    fn select_defaults_and_parse() {
        let d = defaults(None).select;
        assert!(!d.enabled);
        assert_eq!((d.delay_ms, d.max_chars), (350, 400));
        assert!(d.ignore.iter().any(|c| c == "Alacritty"));
        let c = parse("[select]\nenabled = true\ndelay_ms = 0\nmax_chars = 80\nignore = [\" Emacs \", \"\"]\n", None).unwrap().select;
        assert_eq!(c, SelectConfig { enabled: true, delay_ms: 0, max_chars: 80, ignore: vec!["Emacs".into()], close_after_ms: 8000 });
        assert_eq!(parse("[select]\nclose_after_ms = 0\n", None).unwrap().select.close_after_ms, 0);
        assert!(parse("[select]\nclose_after_ms = 700000\n", None).unwrap_err().to_string().contains("select.close_after_ms"));
        assert!(parse("[select]\ndelay_ms = 9000\n", None).unwrap_err().to_string().contains("select.delay_ms"));
        assert!(parse("[select]\nmax_chars = 0\n", None).unwrap_err().to_string().contains("select.max_chars"));
        assert!(parse("[select]\nauto = true\n", None).is_err());
    }

    #[test]
    fn speech_url_is_optional() {
        assert_eq!(defaults(None).speech.google_url, None);
        let c = parse("[speech]\ngoogle_url = \"http://127.0.0.1:9/tts\"\n", None).unwrap();
        assert_eq!(c.speech.google_url.as_deref(), Some("http://127.0.0.1:9/tts"));
        assert_eq!(parse("[speech]\ngoogle_url = \"\"\n", None).unwrap().speech.google_url, None);
        assert!(parse("[speech]\ngoogle_url = \"translate.google.com\"\n", None).unwrap_err().to_string().contains("speech.google_url"));
    }

    #[test]
    fn star_key_defaults_to_f() {
        assert_eq!(defaults(None).keys.star, "f");
        assert_eq!(parse("[keys]\nstar = \"x\"\n", None).unwrap().keys.star, "x");
    }

    #[test]
    fn pin_key_parses_and_defaults_to_space() {
        assert_eq!(defaults(None).keys.pin, "space");
        let c = parse("[keys]\npin = \"p\"\n", None).unwrap();
        assert_eq!(c.keys.pin, "p");
    }

    #[test]
    fn ocr_config_defaults_and_parse() {
        let d = defaults(None);
        assert_eq!(d.ocr, OcrConfig { languages: vec!["eng".into(), "ara".into()], scale: 2 });
        assert_eq!(d.keys.ocr, "super+shift+t");
        assert_eq!(d.keys.edit, "e");
        let c = parse("[ocr]\nlanguages = [\"eng\"]\nscale = 3\n", None).unwrap();
        assert_eq!(c.ocr, OcrConfig { languages: vec!["eng".into()], scale: 3 });
        assert!(parse("[ocr]\nscale = 0\n", None).unwrap_err().to_string().contains("ocr.scale"));
        assert!(parse("[ocr]\nscale = 5\n", None).is_err());
        assert!(parse("[ocr]\nlanguages = []\n", None).unwrap_err().to_string().contains("ocr.languages"));
        assert!(parse("[ocr]\nfoo = 1\n", None).is_err());
        let k = parse("[keys]\nocr = \"super+shift+a\"\nedit = \"E\"\n", None).unwrap().keys;
        assert_eq!((k.ocr.as_str(), k.edit.as_str()), ("super+shift+a", "E"));
    }

    #[test]
    fn deepl_needs_a_key_when_listed() {
        assert_eq!(parse("[engines]\norder = [\"deepl\"]\n", None).unwrap_err().to_string(), DEEPL_NEEDS_KEY);
        let c = parse("[engines]\norder = [\"deepl\", \"google\"]\ndeepl_key = \" abc:fx \"\n", None).unwrap().engines;
        assert_eq!((c.order, c.deepl_key.as_deref(), c.deepl_url), (vec!["deepl".to_string(), "google".to_string()], Some("abc:fx"), None));
        assert_eq!(parse("[engines]\ndeepl_key = \"abc\"\n", None).unwrap().engines.order, vec!["google", "mymemory"]);
    }

    #[test]
    fn libretranslate_parses() {
        let d = defaults(None).engines;
        assert_eq!((d.libretranslate_url, d.libretranslate_key), (None, None));
        let c =
            parse("[engines]\norder = [\"libretranslate\", \"google\"]\nlibretranslate_url = \"http://127.0.0.1:5000\"\nlibretranslate_key = \"abc\"\n", None)
                .unwrap();
        assert_eq!(c.engines.order, vec!["libretranslate", "google"]);
        assert_eq!(c.engines.libretranslate_url.as_deref(), Some("http://127.0.0.1:5000"));
        assert_eq!(c.engines.libretranslate_key.as_deref(), Some("abc"));
        assert!(parse("[engines]\nlibretranslate_url = \"localhost:5000\"\n", None).unwrap_err().to_string().contains("engines.libretranslate_url"));
    }

    #[test]
    fn google_url_parses_and_defaults_to_none() {
        assert_eq!(defaults(None).engines.google_url, None);
        let c = parse("[engines]\ngoogle_url = \"http://127.0.0.1:8080/translate_a/single\"\n", None).unwrap();
        assert_eq!(c.engines.google_url.as_deref(), Some("http://127.0.0.1:8080/translate_a/single"));
        assert!(parse("[engines]\ngoogle_url = \"ftp://x\"\n", None).is_err());
    }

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

    #[test]
    fn popup_defaults() {
        let c = defaults(None);
        assert_eq!(c.popup.font, "Noto Sans");
        assert_eq!(c.popup.width, 460);
        assert_eq!(c.keys.copy, "y");
        assert_eq!(c.keys.close, "Escape");
        assert_eq!(c.speech.provider, SpeechProvider::Google);
        assert!(c.theme.pywal);
    }

    #[test]
    fn popup_overrides() {
        let c = parse("[popup]\nfont_size = 18\n[keys]\ncopy = \"c\"\n[speech]\nprovider = \"espeak\"\n[colors]\naccent = \"#ff0000\"\n", None).unwrap();
        assert_eq!(c.popup.font_size, 18.0);
        assert_eq!(c.keys.copy, "c");
        assert_eq!(c.speech.provider, SpeechProvider::Espeak);
        assert_eq!(c.colors.accent.as_deref(), Some("#ff0000"));
    }

    #[test]
    fn popup_rejects() {
        for bad in [
            "[popup]\nfont_size = 2\n",
            "[popup]\nwidth = 50\n",
            "[colors]\naccent = \"blue\"\n",
            "[keys]\ncopy = \"\"\n",
            "[keys]\nocr = \" \"\n",
            "[keys]\npopup = \"\"\n",
            "[speech]\nprovider = \"say\"\n",
            "[popup]\nmax_height_ratio = 1.5\n",
        ] {
            assert!(parse(bad, None).is_err(), "{bad}");
        }
    }
}
