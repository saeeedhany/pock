use std::os::fd::OwnedFd;
use std::time::{Duration, Instant};

use xkbcommon::xkb;

use crate::keys::{MOD_ALT, MOD_CONTROL, MOD_LOCK, MOD_NUMLOCK, MOD_SHIFT, MOD_SUPER};

const MODS: [(&str, u16); 6] = [
    (xkb::MOD_NAME_SHIFT, MOD_SHIFT),
    (xkb::MOD_NAME_CAPS, MOD_LOCK),
    (xkb::MOD_NAME_CTRL, MOD_CONTROL),
    (xkb::MOD_NAME_ALT, MOD_ALT),
    (xkb::MOD_NAME_NUM, MOD_NUMLOCK),
    (xkb::MOD_NAME_LOGO, MOD_SUPER),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Press {
    pub sym: u32,
    pub text_sym: u32,
    pub mods: u16,
}

pub struct Keyboard {
    keymap: xkb::Keymap,
    state: xkb::State,
}

impl Keyboard {
    pub fn from_fd(fd: OwnedFd, size: u32) -> Option<Keyboard> {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let keymap = unsafe { xkb::Keymap::new_from_fd(&context, fd, size as usize, xkb::KEYMAP_FORMAT_TEXT_V1, xkb::COMPILE_NO_FLAGS) }.ok()??;
        Some(Keyboard::new(keymap))
    }

    pub fn from_names(layout: &str) -> Option<Keyboard> {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let keymap = xkb::Keymap::new_from_names(&context, "", "", layout, "", None, xkb::COMPILE_NO_FLAGS)?;
        Some(Keyboard::new(keymap))
    }

    fn new(keymap: xkb::Keymap) -> Keyboard {
        let state = xkb::State::new(&keymap);
        Keyboard { keymap, state }
    }

    pub fn modifiers(&mut self, depressed: u32, latched: u32, locked: u32, group: u32) {
        self.state.update_mask(depressed, latched, locked, 0, 0, group);
    }

    pub fn mods(&self) -> u16 {
        MODS.iter().filter(|(name, _)| self.state.mod_name_is_active(*name, xkb::STATE_MODS_EFFECTIVE)).fold(0, |m, (_, bit)| m | bit)
    }

    fn level_sym(&self, code: xkb::Keycode, layout: u32, shift: bool) -> u32 {
        let at = |level: u32| self.keymap.key_get_syms_by_level(code, layout, level).first().map_or(0, |s| s.raw());
        let base = at(0);
        if !shift {
            return base;
        }
        match at(1) {
            0 if (0x61..=0x7a).contains(&base) => base - 0x20,
            0 => base,
            shifted => shifted,
        }
    }

    pub fn press(&self, key: u32) -> Press {
        let code = xkb::Keycode::new(key + 8);
        let mods = self.mods();
        let shift = mods & (MOD_SHIFT | MOD_LOCK) != 0;
        let layout = self.state.serialize_layout(xkb::STATE_LAYOUT_EFFECTIVE);
        Press { sym: self.level_sym(code, 0, shift), text_sym: self.level_sym(code, layout, shift), mods }
    }

    pub fn repeats(&self, key: u32) -> bool {
        self.keymap.key_repeats(xkb::Keycode::new(key + 8))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Repeat {
    rate: u32,
    delay: Duration,
    held: Option<(u32, Instant)>,
}

impl Default for Repeat {
    fn default() -> Repeat {
        Repeat { rate: 25, delay: Duration::from_millis(600), held: None }
    }
}

impl Repeat {
    pub fn set_info(&mut self, rate: i32, delay: i32) {
        self.rate = rate.max(0) as u32;
        self.delay = Duration::from_millis(delay.max(0) as u64);
        if self.rate == 0 {
            self.held = None;
        }
    }

    pub fn press(&mut self, key: u32, now: Instant) {
        self.held = (self.rate > 0).then_some((key, now + self.delay));
    }

    pub fn release(&mut self, key: u32) {
        if self.held.is_some_and(|(k, _)| k == key) {
            self.held = None;
        }
    }

    pub fn stop(&mut self) {
        self.held = None;
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.held.map(|(_, at)| at)
    }

    pub fn due(&mut self, now: Instant) -> Option<u32> {
        let (key, at) = self.held?;
        if now < at {
            return None;
        }
        let step = Duration::from_secs(1) / self.rate.max(1);
        self.held = Some((key, at.max(now - step) + step));
        Some(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_Y: u32 = 21;
    const KEY_A: u32 = 30;
    const KEY_1: u32 = 2;

    fn kb(layout: &str) -> Keyboard {
        Keyboard::from_names(layout).expect("xkb keymap")
    }

    #[test]
    fn plain_and_shifted_letters() {
        let mut k = kb("us");
        assert_eq!(k.press(KEY_Y), Press { sym: 'y' as u32, text_sym: 'y' as u32, mods: 0 });
        let shift = 1 << k.keymap.mod_get_index(xkb::MOD_NAME_SHIFT);
        k.modifiers(shift, 0, 0, 0);
        assert_eq!(k.press(KEY_Y), Press { sym: 'Y' as u32, text_sym: 'Y' as u32, mods: MOD_SHIFT });
        assert_eq!(k.press(KEY_1).sym, '!' as u32);
    }

    #[test]
    fn control_and_super_bits() {
        let mut k = kb("us");
        let ctrl = 1 << k.keymap.mod_get_index(xkb::MOD_NAME_CTRL);
        let logo = 1 << k.keymap.mod_get_index(xkb::MOD_NAME_LOGO);
        k.modifiers(ctrl | logo, 0, 0, 0);
        assert_eq!(k.mods(), MOD_CONTROL | MOD_SUPER);
    }

    #[test]
    fn second_layout_keeps_first_layout_bindings() {
        let mut k = kb("us,ara");
        k.modifiers(0, 0, 0, 1);
        let p = k.press(KEY_A);
        assert_eq!(p.sym, 'a' as u32);
        assert_eq!(crate::keys::keysym_char(p.text_sym), Some('ش'));
    }

    #[test]
    fn repeat_waits_then_ticks_at_rate() {
        let t = Instant::now();
        let mut r = Repeat::default();
        r.set_info(10, 300);
        r.press(KEY_Y, t);
        assert_eq!(r.due(t + Duration::from_millis(299)), None);
        assert_eq!(r.due(t + Duration::from_millis(300)), Some(KEY_Y));
        assert_eq!(r.deadline(), Some(t + Duration::from_millis(400)));
        r.release(KEY_A);
        assert!(r.deadline().is_some());
        r.release(KEY_Y);
        assert_eq!(r.deadline(), None);
    }

    #[test]
    fn zero_rate_never_repeats() {
        let mut r = Repeat::default();
        r.set_info(0, 300);
        r.press(KEY_Y, Instant::now());
        assert_eq!(r.deadline(), None);
    }
}
