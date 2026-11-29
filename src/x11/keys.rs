use std::collections::HashMap;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::ConnectionExt as _;

use crate::config::KeysConfig;
use crate::popup::Action;
use crate::x11::X11Error;

const NAMED: &[(&str, u32)] = &[
    ("Escape", 0xff1b),
    ("Return", 0xff0d),
    ("Tab", 0xff09),
    ("space", 0x20),
    ("BackSpace", 0xff08),
    ("Up", 0xff52),
    ("Down", 0xff54),
    ("Left", 0xff51),
    ("Right", 0xff53),
    ("Page_Up", 0xff55),
    ("Page_Down", 0xff56),
    ("Home", 0xff50),
    ("End", 0xff57),
    ("Delete", 0xffff),
];

pub fn key_name_to_keysym(name: &str) -> Option<u32> {
    if let Some((_, k)) = NAMED.iter().find(|(n, _)| *n == name) {
        return Some(*k);
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok())
        && (1..=12).contains(&n)
    {
        return Some(0xffbe + n - 1);
    }
    let mut chars = name.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let cp = c as u32;
    Some(if (0x20..=0x7e).contains(&cp) || (0xa0..=0xff).contains(&cp) { cp } else { 0x0100_0000 + cp })
}

pub fn keysym_char(keysym: u32) -> Option<char> {
    match keysym {
        0x20..=0x7e | 0xa0..=0xff => char::from_u32(keysym),
        0x0100_0100..=0x0110_ffff => char::from_u32(keysym - 0x0100_0000),
        _ => None,
    }
}

pub struct Keymap {
    min: u8,
    per: u8,
    syms: Vec<u32>,
}

impl Keymap {
    pub fn from_table(min: u8, per: u8, syms: Vec<u32>) -> Keymap {
        Keymap { min, per: per.max(1), syms }
    }

    pub fn load(conn: &impl Connection) -> Result<Keymap, X11Error> {
        let setup = conn.setup();
        let (min, max) = (setup.min_keycode, setup.max_keycode);
        let r = conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        Ok(Keymap::from_table(min, r.keysyms_per_keycode, r.keysyms))
    }

    pub fn keysym(&self, keycode: u8, shift: bool) -> u32 {
        if keycode < self.min {
            return 0;
        }
        let idx = (keycode - self.min) as usize * self.per as usize;
        let Some(&col0) = self.syms.get(idx) else { return 0 };
        let col1 = if self.per > 1 { self.syms.get(idx + 1).copied().unwrap_or(0) } else { 0 };
        if !shift {
            return col0;
        }
        if col1 != 0 {
            return col1;
        }
        if (0x61..=0x7a).contains(&col0) { col0 - 0x20 } else { col0 }
    }
}

#[derive(Debug)]
pub struct Bindings {
    map: HashMap<u32, Action>,
}

fn action_for(name: &str) -> Action {
    match name {
        "copy" => Action::Copy,
        "copy_source" => Action::CopySource,
        "swap" => Action::Swap,
        "speak" => Action::Speak,
        "speak_source" => Action::SpeakSource,
        "target" => Action::PickTarget,
        "alternatives" => Action::ToggleAlternatives,
        "retry" => Action::Retry,
        _ => Action::Close,
    }
}

impl Bindings {
    pub fn from_config(keys: &KeysConfig) -> Result<Bindings, String> {
        let mut map = HashMap::new();
        let mut owner: HashMap<u32, &str> = HashMap::new();
        for (name, key) in keys.entries() {
            let sym = key_name_to_keysym(key).ok_or_else(|| format!("unknown key \"{key}\" for keys.{name}"))?;
            if let Some(other) = owner.get(&sym) {
                return Err(format!("keys.{other} and keys.{name} both use \"{key}\""));
            }
            owner.insert(sym, name);
            map.insert(sym, action_for(name));
        }
        for (sym, action) in [(0x6a, Action::ScrollDown), (0xff54, Action::ScrollDown), (0x6b, Action::ScrollUp), (0xff52, Action::ScrollUp)] {
            map.entry(sym).or_insert(action);
        }
        Ok(Bindings { map })
    }

    pub fn action(&self, keysym: u32) -> Option<Action> {
        self.map.get(&keysym).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config;
    use crate::popup::Action;

    #[test]
    fn key_names() {
        assert_eq!(key_name_to_keysym("y"), Some(0x79));
        assert_eq!(key_name_to_keysym("Y"), Some(0x59));
        assert_eq!(key_name_to_keysym("Escape"), Some(0xff1b));
        assert_eq!(key_name_to_keysym("F5"), Some(0xffc2));
        assert_eq!(key_name_to_keysym("ض"), Some(0x0100_0636));
        assert_eq!(key_name_to_keysym("Nope"), None);
    }

    #[test]
    fn keysym_chars() {
        assert_eq!(keysym_char(0x61), Some('a'));
        assert_eq!(keysym_char(0xe9), Some('é'));
        assert_eq!(keysym_char(0x0100_0636), Some('ض'));
        assert_eq!(keysym_char(0xff1b), None);
    }

    #[test]
    fn bindings_from_defaults() {
        let b = Bindings::from_config(&config::defaults(None).keys).unwrap();
        assert_eq!(b.action(0x79), Some(Action::Copy));
        assert_eq!(b.action(0x59), Some(Action::CopySource));
        assert_eq!(b.action(0xff1b), Some(Action::Close));
        assert_eq!(b.action(0x6a), Some(Action::ScrollDown));
        assert_eq!(b.action(0xff52), Some(Action::ScrollUp));
        assert_eq!(b.action(0x7a), None);
    }

    #[test]
    fn duplicate_bindings_rejected() {
        let mut k = config::defaults(None).keys;
        k.swap = "y".into();
        assert!(Bindings::from_config(&k).unwrap_err().contains("copy"));
    }

    #[test]
    fn unknown_key_name_rejected() {
        let mut k = config::defaults(None).keys;
        k.close = "Esc".into();
        assert!(Bindings::from_config(&k).unwrap_err().contains("Esc"));
    }

    #[test]
    fn keymap_resolution() {
        let km = Keymap::from_table(8, 2, vec![0x61, 0x41, 0x31, 0x21, 0x62, 0]);
        assert_eq!(km.keysym(8, false), 0x61);
        assert_eq!(km.keysym(8, true), 0x41);
        assert_eq!(km.keysym(9, true), 0x21);
        assert_eq!(km.keysym(10, true), 0x42);
        assert_eq!(km.keysym(99, false), 0);
    }
}
