use std::collections::HashMap;

use x11rb::connection::Connection;
use x11rb::protocol::xkb::ConnectionExt as _;
use x11rb::protocol::xproto::ConnectionExt as _;

use crate::config::KeysConfig;
use crate::popup::{Action, PickerInput};
use crate::x11::X11Error;

pub const XK_ESCAPE: u32 = 0xff1b;
const XK_RETURN: u32 = 0xff0d;
const XK_KP_ENTER: u32 = 0xff8d;
const XK_BACKSPACE: u32 = 0xff08;
const XK_UP: u32 = 0xff52;
const XK_DOWN: u32 = 0xff54;

const NAMED: &[(&str, u32)] = &[
    ("Escape", XK_ESCAPE),
    ("Return", XK_RETURN),
    ("Tab", 0xff09),
    ("space", 0x20),
    ("BackSpace", XK_BACKSPACE),
    ("Up", XK_UP),
    ("Down", XK_DOWN),
    ("Left", 0xff51),
    ("Right", 0xff53),
    ("Page_Up", 0xff55),
    ("Page_Down", 0xff56),
    ("Home", 0xff50),
    ("End", 0xff57),
    ("Delete", 0xffff),
];

pub const MOD_SHIFT: u16 = 1;
pub const MOD_LOCK: u16 = 2;
pub const MOD_CONTROL: u16 = 4;
pub const MOD_ALT: u16 = 8;
pub const MOD_NUMLOCK: u16 = 16;
pub const MOD_SUPER: u16 = 64;

const CHORD_MODS: u16 = MOD_SHIFT | MOD_CONTROL | MOD_ALT | MOD_SUPER;
const FOREIGN_MODS: u16 = MOD_CONTROL | MOD_ALT | MOD_SUPER;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyIntent {
    Popup,
    Ocr,
    Foreign,
    Plain,
}

pub fn parse_chord(s: &str) -> Option<(u32, u16)> {
    let parts: Vec<&str> = s.split('+').map(str::trim).collect();
    let (key, mods) = parts.split_last()?;
    let mut mask = 0;
    for m in mods {
        mask |= match m.to_lowercase().as_str() {
            "shift" => MOD_SHIFT,
            "ctrl" | "control" => MOD_CONTROL,
            "alt" | "mod1" => MOD_ALT,
            "super" | "mod4" | "win" => MOD_SUPER,
            _ => return None,
        };
    }
    let sym = key_name_to_keysym(key)?;
    Some((lower(sym), mask))
}

fn lower(sym: u32) -> u32 {
    if (0x41..=0x5a).contains(&sym) { sym + 0x20 } else { sym }
}

pub fn is_modifier(keysym: u32) -> bool {
    matches!(keysym, 0xffe1..=0xffee | 0xfe01..=0xfe13 | 0xff7e)
}

pub fn classify(keysym: u32, mods: u16, popup: Option<(u32, u16)>, ocr: Option<(u32, u16)>) -> KeyIntent {
    if is_modifier(keysym) {
        return KeyIntent::Plain;
    }
    let relevant = mods & CHORD_MODS;
    let hit = |chord: Option<(u32, u16)>| chord.is_some_and(|(key, mask)| lower(keysym) == key && relevant == mask);
    if hit(popup) {
        return KeyIntent::Popup;
    }
    if hit(ocr) {
        return KeyIntent::Ocr;
    }
    if relevant & FOREIGN_MODS != 0 { KeyIntent::Foreign } else { KeyIntent::Plain }
}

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
        0x5ac | 0x5bb | 0x5bf | 0x5c1..=0x5da | 0x5e0..=0x5f2 => char::from_u32(keysym + 0x60),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypingKey {
    Input(PickerInput),
    Ignore,
}

pub fn typing_chord(keysym: u32, mods: u16) -> Option<TypingKey> {
    if mods & MOD_CONTROL == 0 || mods & (MOD_ALT | MOD_SUPER) != 0 {
        return None;
    }
    Some(match lower(keysym) {
        0x75 => TypingKey::Input(PickerInput::Clear),
        0x77 | XK_BACKSPACE => TypingKey::Input(PickerInput::DeleteWord),
        _ => TypingKey::Ignore,
    })
}

pub fn typing_input(keysym: u32, text_keysym: u32) -> Option<PickerInput> {
    match keysym {
        XK_ESCAPE => Some(PickerInput::Cancel),
        XK_RETURN | XK_KP_ENTER => Some(PickerInput::Enter),
        XK_BACKSPACE => Some(PickerInput::Backspace),
        XK_UP => Some(PickerInput::Up),
        XK_DOWN => Some(PickerInput::Down),
        _ => keysym_char(text_keysym).map(PickerInput::Char),
    }
}

pub fn use_xkb(conn: &impl Connection) -> Result<bool, X11Error> {
    Ok(conn.xkb_use_extension(1, 0)?.reply()?.supported)
}

pub fn watch_keymap(conn: &impl Connection) -> Result<(), X11Error> {
    use x11rb::protocol::xkb::{EventType, ID, MapPart, SelectEventsAux};
    let events = EventType::NEW_KEYBOARD_NOTIFY | EventType::MAP_NOTIFY;
    let parts = MapPart::KEY_TYPES | MapPart::KEY_SYMS | MapPart::MODIFIER_MAP;
    conn.xkb_select_events(ID::USE_CORE_KBD.into(), EventType::from(0u16), events, parts, parts, &SelectEventsAux::new())?;
    Ok(())
}

pub fn event_group(state: u16) -> u8 {
    match (state >> 13) & 3 {
        1 => 1,
        _ => 0,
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

    pub fn keysym(&self, keycode: u8, shift: bool, group: u8) -> u32 {
        if keycode < self.min {
            return 0;
        }
        let base = (keycode - self.min) as usize * self.per as usize;
        let col = |i: usize| if i < self.per as usize { self.syms.get(base + i).copied().unwrap_or(0) } else { 0 };
        let first = if group == 1 && col(2) != 0 { 2 } else { 0 };
        let col0 = col(first);
        let col1 = col(first + 1);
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
    popup: Option<(u32, u16)>,
    ocr: Option<(u32, u16)>,
    warnings: Vec<String>,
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
        "pin" => Action::TogglePin,
        "edit" => Action::Edit,
        "star" => Action::Star,
        _ => Action::Close,
    }
}

impl Bindings {
    pub fn from_config(keys: &KeysConfig) -> Result<Bindings, String> {
        let mut map = HashMap::new();
        let mut owner: HashMap<u32, &str> = HashMap::new();
        let mut warnings = Vec::new();
        let defaults = KeysConfig::default();
        for (name, key) in keys.entries() {
            let sym = key_name_to_keysym(key).ok_or_else(|| format!("unknown key \"{key}\" for keys.{name}"))?;
            if let Some(other) = owner.get(&sym) {
                let yields = match name {
                    "edit" => keys.edit == defaults.edit,
                    "star" => keys.star == defaults.star,
                    _ => false,
                };
                if yields {
                    warnings.push(format!("keys.{name} is off because keys.{other} uses \"{key}\"; set keys.{name} to another key"));
                    continue;
                }
                return Err(format!("keys.{other} and keys.{name} both use \"{key}\""));
            }
            owner.insert(sym, name);
            map.insert(sym, action_for(name));
        }
        for (sym, action) in [(0x6a, Action::ScrollDown), (XK_DOWN, Action::ScrollDown), (0x6b, Action::ScrollUp), (XK_UP, Action::ScrollUp)] {
            map.entry(sym).or_insert(action);
        }
        let popup = parse_chord(&keys.popup).ok_or_else(|| format!("unknown key \"{}\" for keys.popup (use something like super+t)", keys.popup))?;
        let ocr = parse_chord(&keys.ocr).ok_or_else(|| format!("unknown key \"{}\" for keys.ocr (use something like super+shift+t)", keys.ocr))?;
        let mut ocr = Some(ocr);
        if ocr == Some(popup) {
            if keys.ocr != defaults.ocr {
                return Err(format!("keys.ocr and keys.popup both use \"{}\"", keys.ocr));
            }
            warnings.push(format!("keys.ocr is off because keys.popup uses \"{}\"; set keys.ocr to another shortcut", keys.ocr));
            ocr = None;
        }
        Ok(Bindings { map, popup: Some(popup), ocr, warnings })
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn popup_chord(&self) -> Option<(u32, u16)> {
        self.popup
    }

    pub fn ocr_chord(&self) -> Option<(u32, u16)> {
        self.ocr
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
    fn typing_keys() {
        assert_eq!(typing_input(XK_RETURN, XK_RETURN), Some(PickerInput::Enter));
        assert_eq!(typing_input(XK_KP_ENTER, XK_KP_ENTER), Some(PickerInput::Enter));
        assert_eq!(typing_input(XK_ESCAPE, XK_ESCAPE), Some(PickerInput::Cancel));
        assert_eq!(typing_input(0x61, 0x0100_0634), Some(PickerInput::Char('\u{0634}')));
        assert_eq!(typing_input(0xffe1, 0xffe1), None);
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
    fn space_pins_by_default() {
        let b = Bindings::from_config(&config::defaults(None).keys).unwrap();
        assert_eq!(b.action(0x20), Some(Action::TogglePin));
    }

    #[test]
    fn pin_key_clash_names_both() {
        let mut k = config::defaults(None).keys;
        k.pin = "y".into();
        let e = Bindings::from_config(&k).unwrap_err();
        assert!(e.contains("keys.copy") && e.contains("keys.pin"), "{e}");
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
        assert_eq!(km.keysym(8, false, 0), 0x61);
        assert_eq!(km.keysym(8, true, 0), 0x41);
        assert_eq!(km.keysym(9, true, 0), 0x21);
        assert_eq!(km.keysym(10, true, 0), 0x42);
        assert_eq!(km.keysym(99, false, 0), 0);
    }

    #[test]
    fn chords_parse() {
        assert_eq!(parse_chord("super+t"), Some((0x74, MOD_SUPER)));
        assert_eq!(parse_chord("Alt+Shift+t"), Some((0x74, MOD_ALT | MOD_SHIFT)));
        assert_eq!(parse_chord("ctrl+F5"), Some((0xffc2, MOD_CONTROL)));
        assert_eq!(parse_chord("t"), Some((0x74, 0)));
        assert_eq!(parse_chord("hyper+t"), None);
        assert_eq!(parse_chord("super+"), None);
    }

    #[test]
    fn key_intents() {
        let chord = Some((0x74, MOD_SUPER));
        assert_eq!(classify(0x74, MOD_SUPER, chord, None), KeyIntent::Popup);
        assert_eq!(classify(0x74, MOD_SUPER | MOD_NUMLOCK, chord, None), KeyIntent::Popup);
        assert_eq!(classify(0x78, MOD_SUPER, chord, None), KeyIntent::Foreign);
        assert_eq!(classify(0x74, MOD_ALT, chord, None), KeyIntent::Foreign);
        assert_eq!(classify(0x63, MOD_CONTROL, chord, None), KeyIntent::Foreign);
        assert_eq!(classify(0x74, 0, chord, None), KeyIntent::Plain);
        assert_eq!(classify(0x59, MOD_SHIFT, chord, None), KeyIntent::Plain);
        assert_eq!(classify(0x74, MOD_SUPER, None, None), KeyIntent::Foreign);
    }

    #[test]
    fn ocr_chord_classifies() {
        let popup = Some((0x74, MOD_SUPER));
        let ocr = Some((0x74, MOD_SUPER | MOD_SHIFT));
        assert_eq!(classify(0x74, MOD_SUPER | MOD_SHIFT, popup, ocr), KeyIntent::Ocr);
        assert_eq!(classify(0x54, MOD_SUPER | MOD_SHIFT, popup, ocr), KeyIntent::Ocr);
        assert_eq!(classify(0x74, MOD_SUPER, popup, ocr), KeyIntent::Popup);
        assert_eq!(classify(0x74, MOD_SUPER | MOD_SHIFT, popup, None), KeyIntent::Foreign);
    }

    #[test]
    fn modifier_keys_alone_are_plain() {
        let popup = Some((0x74, MOD_SUPER));
        let ocr = Some((0x74, MOD_SUPER | MOD_SHIFT));
        for sym in [0xffe1, 0xffe2, 0xffe3, 0xffe9, 0xffeb, 0xffec, 0xfe03, 0xff7e] {
            assert_eq!(classify(sym, MOD_SUPER, popup, ocr), KeyIntent::Plain, "{sym:#x}");
            assert_eq!(classify(sym, MOD_CONTROL | MOD_ALT, popup, ocr), KeyIntent::Plain, "{sym:#x}");
        }
    }

    #[test]
    fn ctrl_chords_while_typing() {
        use crate::popup::PickerInput;
        assert_eq!(typing_chord(0x75, MOD_CONTROL), Some(TypingKey::Input(PickerInput::Clear)));
        assert_eq!(typing_chord(0x55, MOD_CONTROL | MOD_SHIFT), Some(TypingKey::Input(PickerInput::Clear)));
        assert_eq!(typing_chord(0x77, MOD_CONTROL), Some(TypingKey::Input(PickerInput::DeleteWord)));
        assert_eq!(typing_chord(0xff08, MOD_CONTROL), Some(TypingKey::Input(PickerInput::DeleteWord)));
        assert_eq!(typing_chord(0x61, MOD_CONTROL), Some(TypingKey::Ignore));
        assert_eq!(typing_chord(0x61, MOD_CONTROL | MOD_NUMLOCK | MOD_LOCK), Some(TypingKey::Ignore));
        assert_eq!(typing_chord(0x61, MOD_CONTROL | MOD_ALT), None);
        assert_eq!(typing_chord(0x61, MOD_CONTROL | MOD_SUPER), None);
        assert_eq!(typing_chord(0x61, 0), None);
        assert_eq!(typing_chord(0x61, MOD_SHIFT), None);
    }

    #[test]
    fn ocr_chord_from_config() {
        let b = Bindings::from_config(&config::defaults(None).keys).unwrap();
        assert_eq!(b.ocr_chord(), Some((0x74, MOD_SUPER | MOD_SHIFT)));
        let mut k = config::defaults(None).keys;
        k.ocr = "hyper+t".into();
        assert!(Bindings::from_config(&k).unwrap_err().contains("keys.ocr"));
        k.ocr = "super+t".into();
        let e = Bindings::from_config(&k).unwrap_err();
        assert!(e.contains("keys.ocr") && e.contains("keys.popup"), "{e}");
    }

    #[test]
    fn default_ocr_chord_yields_to_popup() {
        let mut k = config::defaults(None).keys;
        k.popup = "super+shift+t".into();
        let b = Bindings::from_config(&k).unwrap();
        assert_eq!(b.popup_chord(), Some((0x74, MOD_SUPER | MOD_SHIFT)));
        assert_eq!(b.ocr_chord(), None);
    }

    #[test]
    fn default_star_key_yields_with_a_warning() {
        let mut k = config::defaults(None).keys;
        k.copy = "f".into();
        let b = Bindings::from_config(&k).unwrap();
        assert_eq!(b.action(0x66), Some(Action::Copy));
        assert!(b.warnings().iter().any(|w| w.contains("keys.star") && w.contains("keys.copy")), "{:?}", b.warnings());
        let mut k = config::defaults(None).keys;
        k.copy = "f".into();
        k.star = "F".into();
        let b = Bindings::from_config(&k).unwrap();
        assert_eq!((b.action(0x66), b.action(0x46)), (Some(Action::Copy), Some(Action::Star)));
    }

    #[test]
    fn default_edit_key_yields_with_a_warning() {
        let mut k = config::defaults(None).keys;
        k.copy = "e".into();
        let b = Bindings::from_config(&k).unwrap();
        assert_eq!(b.action(0x65), Some(Action::Copy));
        assert_eq!(b.warnings().len(), 1);
        assert!(b.warnings()[0].contains("keys.edit") && b.warnings()[0].contains("keys.copy"), "{:?}", b.warnings());
        let mut k = config::defaults(None).keys;
        k.copy = "e".into();
        k.edit = "E".into();
        let b = Bindings::from_config(&k).unwrap();
        assert_eq!((b.action(0x65), b.action(0x45)), (Some(Action::Copy), Some(Action::Edit)));
        assert!(b.warnings().is_empty());
        let mut k = config::defaults(None).keys;
        k.edit = "y".into();
        assert!(Bindings::from_config(&k).is_err());
    }

    #[test]
    fn default_ocr_chord_clash_warns() {
        let mut k = config::defaults(None).keys;
        k.popup = "super+shift+t".into();
        let b = Bindings::from_config(&k).unwrap();
        assert!(b.warnings().iter().any(|w| w.contains("keys.ocr")), "{:?}", b.warnings());
        assert!(Bindings::from_config(&config::defaults(None).keys).unwrap().warnings().is_empty());
    }

    #[test]
    fn edit_key_binds() {
        let b = Bindings::from_config(&config::defaults(None).keys).unwrap();
        assert_eq!(b.action(0x65), Some(Action::Edit));
    }

    #[test]
    fn arabic_group_keysyms() {
        let km = Keymap::from_table(10, 4, vec![0x68, 0x48, 0x5c7, 0x5e5]);
        assert_eq!(km.keysym(10, false, 0), 0x68);
        assert_eq!(km.keysym(10, true, 0), 0x48);
        assert_eq!(km.keysym(10, false, 1), 0x5c7);
        assert_eq!(km.keysym(10, true, 1), 0x5e5);
        let single = Keymap::from_table(10, 2, vec![0x61, 0x41]);
        assert_eq!(single.keysym(10, false, 1), 0x61);
        let empty_group = Keymap::from_table(10, 4, vec![0x31, 0x21, 0, 0]);
        assert_eq!(empty_group.keysym(10, true, 1), 0x21);
        assert_eq!(keysym_char(0x5c7), Some('ا'));
        assert_eq!(keysym_char(0x5bf), Some('؟'));
        assert_eq!(keysym_char(0x5ac), Some('،'));
        assert_eq!(keysym_char(0x5f2), Some('ْ'));
        assert_eq!(keysym_char(0x5db), None);
        assert_eq!(event_group(1 << 13), 1);
        assert_eq!(event_group(MOD_SHIFT), 0);
        assert_eq!(event_group(3 << 13), 0);
    }

    #[test]
    fn popup_chord_must_parse() {
        let mut k = config::defaults(None).keys;
        assert_eq!(k.popup, "super+t");
        k.popup = "hyper+t".into();
        assert!(Bindings::from_config(&k).unwrap_err().contains("keys.popup"));
    }
}
