use crate::desktop::{Monitor, clamp, monitor_at, place};

#[derive(Debug, Clone, Copy, PartialEq)]
struct Drag {
    grab: (i16, i16),
}

#[derive(Debug, Default)]
pub struct Motion {
    pinned_at: Option<(i16, i16)>,
    drag: Option<Drag>,
}

impl Motion {
    pub fn reset(&mut self) {
        self.pinned_at = None;
        self.drag = None;
    }

    pub fn target(&mut self, pinned: bool, pointer: (i16, i16), current: (i16, i16), size: (u16, u16), monitor: &Monitor, gap: i16) -> (i16, i16) {
        if !pinned {
            self.reset();
            return place(pointer, size, monitor, gap);
        }
        clamp(*self.pinned_at.get_or_insert(current), size, monitor)
    }

    pub fn press(&mut self, pinned: bool, pointer: (i16, i16), current: (i16, i16)) {
        if pinned {
            self.pinned_at.get_or_insert(current);
            self.drag = Some(Drag { grab: (pointer.0.saturating_sub(current.0), pointer.1.saturating_sub(current.1)) });
        }
    }

    pub fn monitor(&self, pinned: bool, pointer: (i16, i16), current: Monitor, monitors: &[Monitor]) -> Monitor {
        if pinned && !self.dragging() { current } else { monitor_at(monitors, pointer) }
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn drag(&mut self, pointer: (i16, i16)) {
        if let Some(d) = self.drag {
            self.pinned_at = Some((pointer.0.saturating_sub(d.grab.0), pointer.1.saturating_sub(d.grab.1)));
        }
    }

    pub fn release(&mut self) {
        self.drag = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Monitor = Monitor { x: 0, y: 0, w: 1000, h: 800 };
    const SIZE: (u16, u16) = (200, 100);

    #[test]
    fn follows_pointer_when_not_pinned() {
        let mut mo = Motion::default();
        assert_eq!(mo.target(false, (100, 100), (0, 0), SIZE, &M, 12), (112, 112));
        assert_eq!(mo.target(false, (300, 200), (112, 112), SIZE, &M, 12), (312, 212));
    }

    #[test]
    fn pinned_stays_where_it_was() {
        let mut mo = Motion::default();
        assert_eq!(mo.target(true, (100, 100), (112, 112), SIZE, &M, 12), (112, 112));
        assert_eq!(mo.target(true, (700, 600), (112, 112), SIZE, &M, 12), (112, 112));
    }

    #[test]
    fn unpinning_jumps_back_to_pointer() {
        let mut mo = Motion::default();
        mo.target(true, (100, 100), (112, 112), SIZE, &M, 12);
        assert_eq!(mo.target(false, (500, 300), (112, 112), SIZE, &M, 12), (512, 312));
        assert_eq!(mo.target(true, (500, 300), (512, 312), SIZE, &M, 12), (512, 312));
    }

    #[test]
    fn drag_keeps_grab_point_and_clamps() {
        let mut mo = Motion::default();
        mo.target(true, (0, 0), (100, 100), SIZE, &M, 12);
        mo.press(true, (130, 120), (100, 100));
        assert!(mo.dragging());
        mo.drag((430, 320));
        assert_eq!(mo.target(true, (430, 320), (100, 100), SIZE, &M, 12), (400, 300));
        mo.drag((5000, 5000));
        assert_eq!(mo.target(true, (5000, 5000), (400, 300), SIZE, &M, 12), (800, 700));
        mo.release();
        assert!(!mo.dragging());
    }

    #[test]
    fn monitor_follows_pointer_unless_pinned() {
        let a = Monitor { x: 0, y: 0, w: 1000, h: 800 };
        let b = Monitor { x: 1000, y: 0, w: 1280, h: 1024 };
        let all = [a, b];
        let mut mo = Motion::default();
        assert_eq!(mo.monitor(false, (1500, 100), a, &all), b);
        assert_eq!(mo.monitor(true, (1500, 100), a, &all), a);
        mo.target(true, (0, 0), (100, 100), SIZE, &a, 12);
        mo.press(true, (130, 120), (100, 100));
        assert_eq!(mo.monitor(true, (1500, 100), a, &all), b);
    }

    #[test]
    fn press_while_following_does_not_drag() {
        let mut mo = Motion::default();
        mo.press(false, (130, 120), (100, 100));
        assert!(!mo.dragging());
    }

    #[test]
    fn reset_clears_pin_and_drag() {
        let mut mo = Motion::default();
        mo.target(true, (0, 0), (100, 100), SIZE, &M, 12);
        mo.press(true, (130, 120), (100, 100));
        mo.reset();
        assert!(!mo.dragging());
        assert_eq!(mo.target(true, (0, 0), (300, 300), SIZE, &M, 12), (300, 300));
    }
}
