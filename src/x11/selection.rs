use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, Property, Window};

use crate::x11::{Atoms, X11Error};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    Primary,
    Clipboard,
}

fn next_event(conn: &impl Connection, deadline: Instant) -> Result<Option<Event>, X11Error> {
    loop {
        if let Some(ev) = conn.poll_for_event()? {
            return Ok(Some(ev));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn wait_notify(conn: &impl Connection, window: Window, selection: Atom, deadline: Instant, pending: &mut Vec<Event>) -> Result<Option<Atom>, X11Error> {
    while let Some(ev) = next_event(conn, deadline)? {
        match ev {
            Event::SelectionNotify(n) if n.requestor == window && n.selection == selection => return Ok(Some(n.property)),
            other => pending.push(other),
        }
    }
    Ok(None)
}

fn wait_new_value(conn: &impl Connection, window: Window, property: Atom, deadline: Instant, pending: &mut Vec<Event>) -> Result<bool, X11Error> {
    while let Some(ev) = next_event(conn, deadline)? {
        match ev {
            Event::PropertyNotify(p) if p.window == window && p.atom == property => {
                if p.state == Property::NEW_VALUE {
                    return Ok(true);
                }
            }
            other => pending.push(other),
        }
    }
    Ok(false)
}

pub fn watch_primary(conn: &impl Connection, window: Window, atoms: &Atoms) -> Result<(), X11Error> {
    use x11rb::protocol::xfixes::{ConnectionExt as _, SelectionEventMask};
    conn.xfixes_query_version(5, 0)?.reply()?;
    conn.xfixes_select_selection_input(window, atoms.PRIMARY, SelectionEventMask::SET_SELECTION_OWNER)?;
    conn.flush()?;
    Ok(())
}

fn decode(bytes: &[u8], latin1: bool) -> String {
    if latin1 { bytes.iter().map(|&b| b as char).collect() } else { String::from_utf8_lossy(bytes).into_owned() }
}

fn cut(mut text: String, max_bytes: usize) -> String {
    if text.len() > max_bytes + 1 {
        let end = text.ceil_char_boundary(max_bytes + 1);
        text.truncate(end);
    }
    text
}

pub fn read_selection(
    conn: &impl Connection,
    window: Window,
    atoms: &Atoms,
    which: Which,
    timeout: Duration,
    max_bytes: usize,
    pending: &mut Vec<Event>,
) -> Result<Option<String>, X11Error> {
    let selection = match which {
        Which::Primary => atoms.PRIMARY,
        Which::Clipboard => atoms.CLIPBOARD,
    };
    let owner = conn.get_selection_owner(selection)?.reply()?.owner;
    if owner == x11rb::NONE || owner == window {
        return Ok(None);
    }
    let deadline = Instant::now() + timeout;
    let property = atoms._POCK_SELECTION;
    for target in [atoms.UTF8_STRING, atoms.STRING] {
        conn.delete_property(window, property)?;
        conn.convert_selection(window, selection, target, property, x11rb::CURRENT_TIME)?;
        conn.flush()?;
        let Some(got) = wait_notify(conn, window, selection, deadline, pending)? else {
            return Ok(None);
        };
        if got == x11rb::NONE {
            continue;
        }
        let latin1 = target == atoms.STRING;
        let reply = conn.get_property(true, window, got, AtomEnum::ANY, 0, u32::MAX / 4)?.reply()?;
        conn.flush()?;
        if reply.type_ != atoms.INCR {
            return Ok(Some(cut(decode(&reply.value, latin1), max_bytes)));
        }
        let mut data: Vec<u8> = Vec::new();
        loop {
            let chunk_deadline = Instant::now() + timeout;
            if !wait_new_value(conn, window, got, chunk_deadline, pending)? {
                break;
            }
            let part = conn.get_property(true, window, got, AtomEnum::ANY, 0, u32::MAX / 4)?.reply()?;
            conn.flush()?;
            if part.value.is_empty() {
                break;
            }
            data.extend_from_slice(&part.value);
            if data.len() > max_bytes {
                break;
            }
        }
        return Ok(Some(cut(decode(&data, latin1), max_bytes)));
    }
    Ok(None)
}

pub fn read_text(
    conn: &impl Connection,
    window: Window,
    atoms: &Atoms,
    timeout: Duration,
    max_bytes: usize,
    pending: &mut Vec<Event>,
) -> Result<Option<String>, X11Error> {
    let primary = read_selection(conn, window, atoms, Which::Primary, timeout, max_bytes, pending)?;
    if primary.as_deref().is_some_and(|t| !t.trim().is_empty()) {
        return Ok(primary);
    }
    read_selection(conn, window, atoms, Which::Clipboard, timeout, max_bytes, pending)
}
