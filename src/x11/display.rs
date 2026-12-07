use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, KeyButMask, Window};

use crate::desktop::Monitor;
use crate::x11::{Atoms, X11Error};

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
