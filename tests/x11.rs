use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use pock::x11::{self, Atoms, Clipboard, PopupWindow, Which};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Utf8,
    StringOnly,
    Incr,
    Silent,
}

struct Owner {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn connect() -> (RustConnection, usize) {
    x11rb::connect(None).expect("run these tests under xvfb-run")
}

fn owner(clipboard: bool, data: Vec<u8>, mode: Mode) -> Owner {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let handle = std::thread::spawn(move || {
        let (conn, screen) = connect();
        let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
        let win = x11::create_control_window(&conn, screen).unwrap();
        let sel = if clipboard { atoms.CLIPBOARD } else { atoms.PRIMARY };
        conn.set_selection_owner(win, sel, x11rb::CURRENT_TIME).unwrap();
        conn.flush().unwrap();
        tx.send(()).unwrap();
        let mut incr: Option<(Window, Atom, usize)> = None;
        while !flag.load(Ordering::SeqCst) {
            let Some(ev) = conn.poll_for_event().unwrap() else {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            };
            match ev {
                Event::SelectionRequest(req) => {
                    if mode == Mode::Silent {
                        continue;
                    }
                    let mut property = req.property;
                    if mode == Mode::StringOnly && req.target != atoms.STRING {
                        property = x11rb::NONE;
                    } else if mode == Mode::Incr {
                        conn.change_window_attributes(req.requestor, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE)).unwrap();
                        conn.change_property32(PropMode::REPLACE, req.requestor, req.property, atoms.INCR, &[data.len() as u32]).unwrap();
                        incr = Some((req.requestor, req.property, 0));
                    } else {
                        let ty = if mode == Mode::StringOnly { atoms.STRING } else { atoms.UTF8_STRING };
                        conn.change_property8(PropMode::REPLACE, req.requestor, req.property, ty, &data).unwrap();
                    }
                    let notify = SelectionNotifyEvent {
                        response_type: SELECTION_NOTIFY_EVENT,
                        sequence: 0,
                        time: req.time,
                        requestor: req.requestor,
                        selection: req.selection,
                        target: req.target,
                        property,
                    };
                    conn.send_event(false, req.requestor, EventMask::NO_EVENT, notify).unwrap();
                    conn.flush().unwrap();
                }
                Event::PropertyNotify(p) if p.state == Property::DELETE => {
                    if let Some((w, prop, offset)) = incr
                        && p.window == w
                        && p.atom == prop
                    {
                        let end = (offset + 65_536).min(data.len());
                        conn.change_property8(PropMode::REPLACE, w, prop, atoms.UTF8_STRING, &data[offset..end]).unwrap();
                        conn.flush().unwrap();
                        incr = if offset == end { None } else { Some((w, prop, end)) };
                    }
                }
                _ => {}
            }
        }
    });
    rx.recv_timeout(Duration::from_secs(2)).unwrap();
    Owner { stop, handle: Some(handle) }
}

fn reader() -> (RustConnection, Window, Atoms) {
    let (conn, screen) = connect();
    let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
    let win = x11::create_control_window(&conn, screen).unwrap();
    (conn, win, atoms)
}

fn read(which: Which, timeout_ms: u64, max: usize) -> Option<String> {
    let (conn, win, atoms) = reader();
    let mut pending = Vec::new();
    x11::read_selection(&conn, win, &atoms, which, Duration::from_millis(timeout_ms), max, &mut pending).unwrap()
}

fn clear(clipboard: bool) {
    let (conn, _, atoms) = reader();
    let sel = if clipboard { atoms.CLIPBOARD } else { atoms.PRIMARY };
    conn.set_selection_owner(x11rb::NONE, sel, x11rb::CURRENT_TIME).unwrap();
    conn.flush().unwrap();
}

#[test]
#[ignore]
fn reads_primary_utf8() {
    let _o = owner(false, "مرحبا hello".as_bytes().to_vec(), Mode::Utf8);
    let (conn, win, atoms) = reader();
    let mut pending = Vec::new();
    let got = x11::read_text(&conn, win, &atoms, Duration::from_millis(300), 100_000, &mut pending).unwrap();
    assert_eq!(got.as_deref(), Some("مرحبا hello"));
}

#[test]
#[ignore]
fn reads_latin1_string() {
    let _o = owner(false, vec![b'c', b'a', b'f', 0xe9], Mode::StringOnly);
    assert_eq!(read(Which::Primary, 300, 100_000).as_deref(), Some("café"));
}

#[test]
#[ignore]
fn reads_incr() {
    let _o = owner(false, vec![b'x'; 300_000], Mode::Incr);
    assert_eq!(read(Which::Primary, 2000, 400_000).unwrap().len(), 300_000);
}

#[test]
#[ignore]
fn incr_over_limit_is_cut() {
    let _o = owner(false, vec![b'x'; 300_000], Mode::Incr);
    assert_eq!(read(Which::Primary, 2000, 100_000).unwrap().len(), 100_001);
}

#[test]
#[ignore]
fn silent_owner_times_out() {
    let _o = owner(false, b"x".to_vec(), Mode::Silent);
    let t = Instant::now();
    assert_eq!(read(Which::Primary, 300, 100_000), None);
    assert!(t.elapsed() < Duration::from_millis(600));
}

#[test]
#[ignore]
fn falls_back_to_clipboard() {
    clear(false);
    let _o = owner(true, b"from clipboard".to_vec(), Mode::Utf8);
    let (conn, win, atoms) = reader();
    let mut pending = Vec::new();
    let got = x11::read_text(&conn, win, &atoms, Duration::from_millis(300), 100_000, &mut pending).unwrap();
    assert_eq!(got.as_deref(), Some("from clipboard"));
}

#[test]
#[ignore]
fn clipboard_owner_serves_text() {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        let (conn, win, atoms) = reader();
        let mut clip = Clipboard::default();
        clip.take(&conn, win, &atoms, "سلام".into()).unwrap();
        tx.send(()).unwrap();
        while !flag.load(Ordering::SeqCst) {
            match conn.poll_for_event().unwrap() {
                Some(Event::SelectionRequest(r)) => clip.handle_request(&conn, &atoms, &r).unwrap(),
                Some(_) => {}
                None => std::thread::sleep(Duration::from_millis(2)),
            }
        }
    });
    rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let got = read(Which::Clipboard, 500, 100_000);
    stop.store(true, Ordering::SeqCst);
    server.join().unwrap();
    assert_eq!(got.as_deref(), Some("سلام"));
}

#[test]
#[ignore]
fn popup_window_maps_where_placed() {
    let (conn, screen) = connect();
    let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
    let mut w = PopupWindow::create(&conn, screen, false, &atoms).unwrap();
    w.show(&conn, 10, 20, 460, 200).unwrap();
    w.present(&conn, &vec![128u8; 460 * 200 * 4], 460, 200).unwrap();
    conn.sync().unwrap();
    let geo = conn.get_geometry(w.id).unwrap().reply().unwrap();
    let attrs = conn.get_window_attributes(w.id).unwrap().reply().unwrap();
    assert_eq!((geo.x, geo.y, geo.width, geo.height), (10, 20, 460, 200));
    assert!(attrs.override_redirect);
    assert_eq!(attrs.map_state, MapState::VIEWABLE);
    w.hide(&conn).unwrap();
    conn.sync().unwrap();
    assert_eq!(conn.get_window_attributes(w.id).unwrap().reply().unwrap().map_state, MapState::UNMAPPED);
}
