use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, KeyButMask, Window};

use crate::x11::{Atoms, X11Error};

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

pub fn monitors(conn: &impl Connection, root: Window) -> Result<Vec<Monitor>, X11Error> {
    let from_randr = conn
        .randr_get_monitors(root, true)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.monitors.iter().map(|m| Monitor { x: m.x, y: m.y, w: m.width, h: m.height }).collect::<Vec<_>>())
        .unwrap_or_default();
    if !from_randr.is_empty() {
        return Ok(from_randr);
    }
    let geo = conn.get_geometry(root)?.reply()?;
    Ok(vec![Monitor { x: 0, y: 0, w: geo.width, h: geo.height }])
}

pub fn pointer(conn: &impl Connection, root: Window) -> Result<(i16, i16), X11Error> {
    let r = conn.query_pointer(root)?.reply()?;
    Ok((r.root_x, r.root_y))
}

pub fn buttons_held(conn: &impl Connection, root: Window) -> Result<bool, X11Error> {
    let mask = conn.query_pointer(root)?.reply()?.mask;
    Ok(mask.intersects(KeyButMask::BUTTON1 | KeyButMask::BUTTON2 | KeyButMask::BUTTON3))
}

pub fn wm_class(value: &[u8]) -> Vec<String> {
    value.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).collect()
}

pub fn focused_classes(conn: &impl Connection, root: Window, atoms: &Atoms) -> Result<Vec<String>, X11Error> {
    let active = conn.get_property(false, root, atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW, 0, 1)?.reply()?.value32().and_then(|mut v| v.next());
    let mut window = match active {
        Some(w) if w != x11rb::NONE => w,
        _ => conn.get_input_focus()?.reply()?.focus,
    };
    while window > 1 && window != root {
        let class = wm_class(&conn.get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)?.reply()?.value);
        if !class.is_empty() {
            return Ok(class);
        }
        window = conn.query_tree(window)?.reply()?.parent;
    }
    Ok(Vec::new())
}

pub fn target_window(conn: &impl Connection, root: Window, atoms: &Atoms) -> Result<Option<Window>, X11Error> {
    let active = conn.get_property(false, root, atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW, 0, 1)?.reply()?.value32().and_then(|mut v| v.next());
    let start = match active {
        Some(w) if w != x11rb::NONE => w,
        _ => match conn.get_input_focus()?.reply()?.focus {
            f if f > 1 && f != root => f,
            _ => conn.query_pointer(root)?.reply()?.child,
        },
    };
    if start == x11rb::NONE {
        return Ok(None);
    }
    let mut window = start;
    loop {
        let parent = conn.query_tree(window)?.reply()?.parent;
        if parent == root || parent == x11rb::NONE {
            return Ok(Some(window));
        }
        window = parent;
    }
}

pub fn window_rect(conn: &impl Connection, window: Window, root: Window) -> Result<(i32, i32, u32, u32), X11Error> {
    let geo = conn.get_geometry(window)?.reply()?;
    let at = conn.translate_coordinates(window, root, 0, 0)?.reply()?;
    Ok((i32::from(at.dst_x), i32::from(at.dst_y), u32::from(geo.width), u32::from(geo.height)))
}

pub fn compositor_running(conn: &impl Connection, screen: usize) -> Result<bool, X11Error> {
    let name = format!("_NET_WM_CM_S{screen}");
    let atom = conn.intern_atom(false, name.as_bytes())?.reply()?.atom;
    Ok(conn.get_selection_owner(atom)?.reply()?.owner != x11rb::NONE)
}

pub fn resource_text(conn: &impl Connection, root: Window, atoms: &Atoms) -> String {
    conn.get_property(false, root, atoms.RESOURCE_MANAGER, AtomEnum::ANY, 0, u32::MAX / 4)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| String::from_utf8_lossy(&r.value).into_owned())
        .unwrap_or_default()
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
}
