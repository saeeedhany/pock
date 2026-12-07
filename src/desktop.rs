use std::sync::Arc;

use crate::ocr::Region;
use crate::theme::Color;

const DRAG_THRESHOLD: i16 = 4;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct DesktopError(pub String);

pub type Waker = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input {
    Key { sym: u32, text_sym: u32, mods: u16 },
    AnyKey { sym: u32 },
    PopupPress { button: u8, at: (f32, f32), root: (i16, i16) },
    PopupRelease { button: u8, root: (i16, i16) },
    ClickOutside,
    PointerMoved,
    SelectionChanged,
    OverlayPress { root: (i16, i16) },
    OverlayMotion { root: (i16, i16) },
    OverlayRelease { root: (i16, i16) },
    OverlayCancel,
}

pub trait Desktop {
    fn waker(&self) -> Waker;
    fn wait(&mut self) -> Result<(), DesktopError>;
    fn poll(&mut self) -> Result<Option<Input>, DesktopError>;
    fn queued(&mut self) -> Result<Option<Input>, DesktopError>;
    fn resources(&self) -> String;
    fn pointer(&mut self) -> Result<(i16, i16), DesktopError>;
    fn buttons_held(&self) -> Result<bool, DesktopError>;
    fn monitors(&self) -> Result<Vec<Monitor>, DesktopError>;
    fn rounded(&self) -> bool;
    fn focused_classes(&self) -> Vec<String>;
    fn focused_window(&self) -> Result<Option<Region>, DesktopError>;
    fn selection(&mut self) -> Result<Option<String>, DesktopError>;
    fn primary(&mut self) -> Result<Option<String>, DesktopError>;
    fn copy(&mut self, text: String) -> Result<(), DesktopError>;
    fn copied(&self) -> Option<&str>;
    fn show(&mut self, x: i16, y: i16, w: u16, h: u16) -> Result<(), DesktopError>;
    fn move_to(&mut self, x: i16, y: i16) -> Result<(), DesktopError>;
    fn present(&mut self, bgra: Vec<u8>, w: u16, h: u16) -> Result<(), DesktopError>;
    fn hide(&mut self) -> Result<(), DesktopError>;
    fn rect(&self) -> (i16, i16, u16, u16);
    fn visible(&self) -> bool;
    fn grab_keyboard(&mut self) -> Result<bool, DesktopError>;
    fn follow_pointer(&mut self, on: bool) -> Result<(), DesktopError>;
    fn capture(&mut self) -> Result<Capture, DesktopError>;
    fn open_overlay(&mut self, capture: &Capture, accent: Color) -> Result<(), DesktopError>;
    fn overlay_box(&mut self, region: Option<Region>) -> Result<(), DesktopError>;
    fn close_overlay(&mut self) -> Result<(), DesktopError>;
    fn sees_keys(&self) -> bool {
        true
    }
    fn hovered(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Monitor {
    pub x: i16,
    pub y: i16,
    pub w: u16,
    pub h: u16,
}

pub fn place(pointer: (i16, i16), size: (u16, u16), monitor: &Monitor, gap: i16) -> (i16, i16) {
    let (px, py) = (pointer.0 as i32, pointer.1 as i32);
    let (w, h) = (size.0 as i32, size.1 as i32);
    let (mx, my, mw, mh) = (monitor.x as i32, monitor.y as i32, monitor.w as i32, monitor.h as i32);
    let gap = gap as i32;
    let mut x = px + gap;
    if x + w > mx + mw {
        x = px - gap - w;
    }
    let mut y = py + gap;
    if y + h > my + mh {
        y = py - gap - h;
    }
    x = x.min(mx + mw - w).max(mx);
    y = y.min(my + mh - h).max(my);
    (x as i16, y as i16)
}

pub fn clamp(pos: (i16, i16), size: (u16, u16), monitor: &Monitor) -> (i16, i16) {
    let (mx, my) = (monitor.x as i32, monitor.y as i32);
    let x = (pos.0 as i32).min(mx + monitor.w as i32 - size.0 as i32).max(mx);
    let y = (pos.1 as i32).min(my + monitor.h as i32 - size.1 as i32).max(my);
    (x as i16, y as i16)
}

pub fn monitor_at(monitors: &[Monitor], p: (i16, i16)) -> Monitor {
    let inside = |m: &&Monitor| {
        let (x, y) = (p.0 as i32, p.1 as i32);
        x >= m.x as i32 && x < m.x as i32 + m.w as i32 && y >= m.y as i32 && y < m.y as i32 + m.h as i32
    };
    monitors.iter().find(inside).or_else(|| monitors.first()).copied().unwrap_or(Monitor { x: 0, y: 0, w: 1920, h: 1080 })
}

pub struct Capture {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    Line((i16, i16)),
    Box(Region),
}

pub fn gesture(press: (i16, i16), release: (i16, i16)) -> Gesture {
    let (dx, dy) = ((release.0 - press.0).abs(), (release.1 - press.1).abs());
    if dx < DRAG_THRESHOLD && dy < DRAG_THRESHOLD {
        return Gesture::Line(release);
    }
    Gesture::Box(Region { x: press.0.min(release.0) as i32, y: press.1.min(release.1) as i32, w: dx as u32, h: dy as u32 })
}

pub fn dim(data: &mut [u8]) {
    for px in data.as_chunks_mut::<4>().0 {
        for c in &mut px[..3] {
            *c = (*c as u16 * 3 / 4) as u8;
        }
    }
}

pub fn subtract(a: Region, b: Region) -> Vec<Region> {
    let (ax1, ay1) = (a.x + a.w as i32, a.y + a.h as i32);
    let (ix0, iy0) = (a.x.max(b.x), a.y.max(b.y));
    let (ix1, iy1) = (ax1.min(b.x + b.w as i32), ay1.min(b.y + b.h as i32));
    if ix1 <= ix0 || iy1 <= iy0 {
        return vec![a];
    }
    let piece = |x0: i32, y0: i32, x1: i32, y1: i32| (x1 > x0 && y1 > y0).then(|| Region { x: x0, y: y0, w: (x1 - x0) as u32, h: (y1 - y0) as u32 });
    [piece(a.x, a.y, ax1, iy0), piece(a.x, iy1, ax1, ay1), piece(a.x, iy0, ix0, iy1), piece(ix1, iy0, ax1, iy1)].into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn place_below_right() {
        let m = Monitor { x: 0, y: 0, w: 1920, h: 1080 };
        assert_eq!(place((100, 100), (460, 200), &m, 12), (112, 112));
    }

    #[test]
    fn place_flips_at_edges() {
        let m = Monitor { x: 0, y: 0, w: 1920, h: 1080 };
        assert_eq!(place((1900, 1070), (460, 200), &m, 12), (1900 - 12 - 460, 1070 - 12 - 200));
    }

    #[test]
    fn place_clamps_when_neither_side_fits() {
        let m = Monitor { x: 0, y: 0, w: 1920, h: 1080 };
        let (x, y) = place((10, 540), (460, 900), &m, 12);
        assert!(y >= 0 && y + 900 <= 1080, "{y}");
        assert_eq!(x, 22);
    }

    #[test]
    fn place_clamps_huge() {
        let m = Monitor { x: 0, y: 0, w: 800, h: 600 };
        assert_eq!(place((400, 300), (900, 700), &m, 12), (0, 0));
    }

    #[test]
    fn place_second_monitor() {
        let m = Monitor { x: 1920, y: 0, w: 1280, h: 1024 };
        let (x, y) = place((3190, 10), (460, 200), &m, 12);
        assert!(x >= 1920 && x + 460 <= 3200 && y >= 0, "{x} {y}");
    }

    #[test]
    fn clamp_keeps_inside_monitor() {
        let m = Monitor { x: 0, y: 0, w: 1000, h: 800 };
        assert_eq!(clamp((-50, 900), (200, 100), &m), (0, 700));
        assert_eq!(clamp((10, 20), (200, 100), &m), (10, 20));
        let right = Monitor { x: 1000, y: 0, w: 1000, h: 800 };
        assert_eq!(clamp((10, 20), (200, 100), &right), (1000, 20));
    }

    #[test]
    fn monitor_lookup() {
        let ms = vec![Monitor { x: 0, y: 0, w: 1920, h: 1080 }, Monitor { x: 1920, y: 0, w: 1280, h: 1024 }];
        assert_eq!(monitor_at(&ms, (2000, 50)).x, 1920);
        assert_eq!(monitor_at(&ms, (-50, -50)).x, 0);
        assert_eq!(monitor_at(&[], (5, 5)).w, 1920);
    }

    #[test]
    fn small_move_is_a_click() {
        assert_eq!(gesture((10, 10), (13, 12)), Gesture::Line((13, 12)));
        assert_eq!(gesture((10, 10), (10, 10)), Gesture::Line((10, 10)));
    }

    #[test]
    fn drag_makes_a_box_in_any_direction() {
        assert_eq!(gesture((10, 10), (30, 5)), Gesture::Box(Region { x: 10, y: 5, w: 20, h: 5 }));
        assert_eq!(gesture((30, 30), (26, 30)), Gesture::Box(Region { x: 26, y: 30, w: 4, h: 0 }));
        assert_eq!(gesture((30, 30), (30, 34)), Gesture::Box(Region { x: 30, y: 30, w: 0, h: 4 }));
    }

    fn area(rs: &[Region]) -> u32 {
        rs.iter().map(|r| r.w * r.h).sum()
    }

    #[test]
    fn subtract_leaves_only_the_uncovered_parts() {
        let a = Region { x: 10, y: 10, w: 100, h: 50 };
        assert!(subtract(a, a).is_empty());
        assert!(subtract(a, Region { x: 0, y: 0, w: 200, h: 200 }).is_empty());
        assert_eq!(subtract(a, Region { x: 500, y: 500, w: 5, h: 5 }), vec![a]);
        let grown = subtract(a, Region { x: 10, y: 10, w: 120, h: 50 });
        assert_eq!(grown, Vec::<Region>::new());
        let shrunk = subtract(a, Region { x: 10, y: 10, w: 60, h: 30 });
        assert_eq!(area(&shrunk), 100 * 50 - 60 * 30);
        for r in &shrunk {
            assert!(r.x >= 10 && r.y >= 10 && r.x + r.w as i32 <= 110 && r.y + r.h as i32 <= 60);
            assert!(r.x >= 70 || r.y >= 40, "{r:?} overlaps the kept part");
        }
        let inner = subtract(a, Region { x: 40, y: 20, w: 20, h: 10 });
        assert_eq!(area(&inner), 100 * 50 - 20 * 10);
        assert_eq!(inner.len(), 4);
    }

    #[test]
    fn dim_darkens_colour_bytes() {
        let mut d = vec![200, 100, 0, 0, 255, 4, 8, 9];
        dim(&mut d);
        assert_eq!(d, vec![150, 75, 0, 0, 191, 3, 6, 9]);
    }
}
