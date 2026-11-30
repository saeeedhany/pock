use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::Value;

use crate::config::{ColorConfig, Config};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub background: Color,
    pub foreground: Color,
    pub dim: Color,
    pub accent: Color,
    pub border: Color,
}

pub fn parse_color(s: &str) -> Option<Color> {
    let hex = s.trim().strip_prefix('#')?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let nibble = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok().map(|v| v * 17);
    match hex.len() {
        3 => Some(Color { r: nibble(0)?, g: nibble(1)?, b: nibble(2)?, a: 255 }),
        6 => Some(Color { r: byte(0)?, g: byte(2)?, b: byte(4)?, a: 255 }),
        8 => Some(Color { r: byte(0)?, g: byte(2)?, b: byte(4)?, a: byte(6)? }),
        _ => None,
    }
}

pub fn xresources(text: &str) -> HashMap<String, String> {
    text.lines().filter_map(|line| line.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).filter(|(k, _)| !k.is_empty()).collect()
}

pub fn pywal(json: &str) -> Option<HashMap<&'static str, String>> {
    let root: Value = serde_json::from_str(json).ok()?;
    let get = |section: &str, key: &str| root.get(section)?.get(key)?.as_str().map(str::to_string);
    let mut out = HashMap::new();
    for (role, section, key) in [
        ("background", "special", "background"),
        ("foreground", "special", "foreground"),
        ("accent", "colors", "color4"),
        ("dim", "colors", "color8"),
        ("border", "colors", "color8"),
    ] {
        if let Some(v) = get(section, key) {
            out.insert(role, v);
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

pub fn pywal_path() -> PathBuf {
    crate::config::xdg_dir("XDG_CACHE_HOME", ".cache").join("wal").join("colors.json")
}

const DEFAULTS: [(&str, &str); 5] = [("background", "#1e1f22"), ("foreground", "#e6e6e6"), ("dim", "#9a9a9a"), ("accent", "#7aa2f7"), ("border", "#3a3c40")];

fn generic_key(role: &str) -> &'static str {
    match role {
        "background" => "*.background",
        "foreground" => "*.foreground",
        "accent" => "*.color4",
        _ => "*.color8",
    }
}

pub fn load(config: &Config, resources: &str) -> Theme {
    let wal = if config.theme.pywal { std::fs::read_to_string(pywal_path()).ok().and_then(|j| pywal(&j)) } else { None };
    resolve(&config.colors, &xresources(resources), wal.as_ref())
}

pub fn resolve(colors: &ColorConfig, xres: &HashMap<String, String>, wal: Option<&HashMap<&'static str, String>>) -> Theme {
    let configured = |role: &str| match role {
        "background" => colors.background.clone(),
        "foreground" => colors.foreground.clone(),
        "dim" => colors.dim.clone(),
        "accent" => colors.accent.clone(),
        _ => colors.border.clone(),
    };
    let pick = |role: &str, fallback: &str| -> Color {
        [configured(role), xres.get(&format!("pock.{role}")).cloned(), wal.and_then(|w| w.get(role).cloned()), xres.get(generic_key(role)).cloned()]
            .into_iter()
            .flatten()
            .find_map(|v| parse_color(&v))
            .or_else(|| parse_color(fallback))
            .unwrap_or(Color { r: 0, g: 0, b: 0, a: 255 })
    };
    let [bg, fg, dim, accent, border] = DEFAULTS.map(|(role, fallback)| pick(role, fallback));
    Theme { background: bg, foreground: fg, dim, accent, border }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ColorConfig;
    use std::collections::HashMap;

    const WAL: &str = r##"{"special":{"background":"#0A0A0F","foreground":"#e3e4e7"},"colors":{"color4":"#9D9AA3","color8":"#5c5c66"}}"##;

    #[test]
    fn colors_parse() {
        assert_eq!(parse_color("#fff"), Some(Color { r: 255, g: 255, b: 255, a: 255 }));
        assert_eq!(parse_color("#0A0A0F"), Some(Color { r: 10, g: 10, b: 15, a: 255 }));
        assert_eq!(parse_color("#11223344").unwrap().a, 0x44);
        assert_eq!(parse_color("red"), None);
        assert_eq!(parse_color("#12345"), None);
    }

    #[test]
    fn xresources_lines() {
        let x = xresources("dmenu.background:\t#161717\n*.foreground: #c8c5bf\nbroken line\n");
        assert_eq!(x["dmenu.background"], "#161717");
        assert_eq!(x["*.foreground"], "#c8c5bf");
        assert_eq!(x.len(), 2);
    }

    #[test]
    fn pywal_roles() {
        let w = pywal(WAL).unwrap();
        assert_eq!(w["background"], "#0A0A0F");
        assert_eq!(w["accent"], "#9D9AA3");
        assert_eq!(w["dim"], "#5c5c66");
        assert!(pywal("nope").is_none());
    }

    #[test]
    fn precedence() {
        let xres = xresources("pock.accent: #010101\n*.background: #020202\n*.foreground: #030303\n");
        let wal = pywal(WAL).unwrap();
        let cfg = ColorConfig { foreground: Some("#ffffff".into()), ..Default::default() };
        let t = resolve(&cfg, &xres, Some(&wal));
        assert_eq!(t.foreground, parse_color("#ffffff").unwrap());
        assert_eq!(t.accent, parse_color("#010101").unwrap());
        assert_eq!(t.background, parse_color("#0A0A0F").unwrap());
        let t2 = resolve(&ColorConfig::default(), &xres, None);
        assert_eq!(t2.background, parse_color("#020202").unwrap());
        assert_eq!(resolve(&ColorConfig::default(), &HashMap::new(), None).border, parse_color("#3a3c40").unwrap());
    }
}
