use x11rb::connection::Connection;
use x11rb::protocol::xkb::ConnectionExt as _;
use x11rb::protocol::xproto::ConnectionExt as _;

use crate::x11::X11Error;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{MOD_SHIFT, keysym_char};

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
}
