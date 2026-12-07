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

const RUN: &str = "xvfb-run -a -s \"-screen 0 1280x1024x24\" cargo test --test x11 -- --ignored --test-threads=1";

fn connect() -> (RustConnection, usize) {
    let (conn, screen) = x11rb::connect(None).unwrap_or_else(|e| panic!("no X display ({e}), run: {RUN}"));
    let s = &conn.setup().roots[screen];
    assert!(
        s.width_in_pixels >= 1280 && s.height_in_pixels >= 1024 && s.root_depth == 24,
        "the X11 tests need a 1280x1024 screen at depth 24, this one is {}x{} at depth {}, run: {RUN}",
        s.width_in_pixels,
        s.height_in_pixels,
        s.root_depth
    );
    (conn, screen)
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
    conn.sync().unwrap();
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
    let (conn, win, atoms) = reader();
    clear(false);
    let _o = owner(true, b"from clipboard".to_vec(), Mode::Utf8);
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

struct Daemon {
    dir: tempfile::TempDir,
    child: Option<std::process::Child>,
}

fn env_cmd(dir: &std::path::Path, program: &str) -> std::process::Command {
    let mut c = std::process::Command::new(program);
    c.env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_DATA_HOME", dir.join("data"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("XDG_RUNTIME_DIR", dir)
        .env("HOME", dir);
    c
}

fn bin() -> String {
    assert_cmd::cargo::cargo_bin("pock").display().to_string()
}

const FAKE_GOOGLE_REPLY: &str = r#"{"sentences":[{"trans":"صباح الخير","orig":"good morning"}],"src":"en"}"#;

static FAKE_REQUESTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn handle_fake_google(mut stream: std::net::TcpStream) {
    FAKE_REQUESTS.fetch_add(1, Ordering::SeqCst);
    use std::io::{Read, Write};
    let mut buf = [0u8; 8192];
    let mut got = Vec::new();
    loop {
        let Ok(n) = stream.read(&mut buf) else { return };
        if n == 0 {
            return;
        }
        got.extend_from_slice(&buf[..n]);
        let text = String::from_utf8_lossy(&got);
        if let Some(end) = text.find("\r\n\r\n") {
            let len = text[..end]
                .lines()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()))
                .unwrap_or(0);
            if got.len() >= end + 4 + len {
                break;
            }
        }
    }
    if String::from_utf8_lossy(&got).contains("q=slow") {
        std::thread::sleep(Duration::from_millis(1000));
    }
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        FAKE_GOOGLE_REPLY.len(),
        FAKE_GOOGLE_REPLY
    );
}

fn fake_google() -> &'static str {
    static URL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    URL.get_or_init(|| {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/translate_a/single", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || handle_fake_google(stream));
            }
        });
        url
    })
}

fn prepare() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let conf = dir.path().join("config/pock");
    std::fs::create_dir_all(&conf).unwrap();
    let config = format!(
        "[languages]\nprimary = \"ar\"\nsecondary = \"en\"\n[engines]\norder = [\"google\"]\ngoogle_url = \"{}\"\n[theme]\npywal = false\n",
        fake_google()
    );
    std::fs::write(conf.join("config.toml"), config).unwrap();
    dir
}

fn wait_until(timeout_ms: u64, mut f: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(timeout_ms) {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    f()
}

impl Daemon {
    fn start() -> Daemon {
        Daemon::start_with(|_| {})
    }

    fn start_with(adjust: impl FnOnce(&mut std::process::Command)) -> Daemon {
        let dir = prepare();
        let mut cmd = env_cmd(dir.path(), &bin());
        cmd.arg("daemon");
        adjust(&mut cmd);
        let child = cmd.spawn().unwrap();
        let d = Daemon { dir, child: Some(child) };
        assert!(wait_until(5000, || d.run(&["reload"]).status.success()), "daemon did not start");
        d
    }

    fn run(&self, args: &[&str]) -> std::process::Output {
        env_cmd(self.dir.path(), &bin()).args(args).output().unwrap()
    }

    fn history(&self) -> String {
        String::from_utf8(self.run(&["history"]).stdout).unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.run(&["quit"]);
        if let Some(mut c) = self.child.take() {
            if !wait_until(2000, || c.try_wait().ok().flatten().is_some()) {
                let _ = c.kill();
            }
            let _ = c.wait();
        }
    }
}

fn viewable_pock_windows() -> usize {
    let (conn, screen) = connect();
    let root = conn.setup().roots[screen].root;
    let tree = conn.query_tree(root).unwrap().reply().unwrap();
    tree.children
        .iter()
        .filter(|w| {
            let class = conn.get_property(false, **w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64).unwrap().reply().unwrap();
            let attrs = conn.get_window_attributes(**w).unwrap().reply().unwrap();
            class.value.starts_with(b"pock\0") && attrs.map_state == MapState::VIEWABLE
        })
        .count()
}

fn run_xdotool(args: &[&str]) {
    if !args.is_empty() {
        assert!(std::process::Command::new("xdotool").args(args).status().unwrap().success());
    }
}

fn move_pointer(conn: &RustConnection, screen: usize, x: i16, y: i16) {
    use x11rb::protocol::xtest::ConnectionExt as _;
    let root = conn.setup().roots[screen].root;
    conn.xtest_fake_input(MOTION_NOTIFY_EVENT, 0, x11rb::CURRENT_TIME, root, x, y, 0).unwrap();
    conn.get_input_focus().unwrap().reply().unwrap();
}

fn xdotool(args: &[&str]) {
    let (conn, screen) = connect();
    let mut rest: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "mousemove" && i + 2 < args.len() {
            run_xdotool(&rest);
            rest.clear();
            move_pointer(&conn, screen, args[i + 1].parse().unwrap(), args[i + 2].parse().unwrap());
            i += 3;
        } else {
            rest.push(args[i]);
            i += 1;
        }
    }
    run_xdotool(&rest);
}

fn has_arabic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
}

#[test]
#[ignore]
fn daemon_lifecycle() {
    let mut d = Daemon::start();
    let sock = d.dir.path().join("pock.sock");
    assert!(sock.exists());
    assert!(d.run(&["quit"]).status.success());
    let mut child = d.child.take().unwrap();
    assert!(wait_until(2000, || child.try_wait().ok().flatten().is_some()));
    assert!(child.wait().unwrap().success());
    assert!(!sock.exists());
    assert!(!d.run(&["quit"]).status.success());
}

#[test]
#[ignore]
fn popup_shows_and_escape_closes() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    let out = d.run(&["popup", "--text", "good morning"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(viewable_pock_windows(), 1);
    xdotool(&["key", "Escape"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0));
}

#[test]
#[ignore]
fn copy_puts_translation_on_clipboard() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "good morning"]).status.success());
    assert!(wait_until(8000, || d.history().contains("good morning")), "no translation arrived");
    xdotool(&["key", "y"]);
    let clip = || String::from_utf8(std::process::Command::new("xclip").args(["-o", "-selection", "clipboard"]).output().unwrap().stdout).unwrap();
    assert!(wait_until(1000, || has_arabic(&clip())), "clipboard: {}", clip());
    xdotool(&["key", "Escape"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0));
    assert!(has_arabic(&clip()));
}

#[test]
#[ignore]
fn click_outside_closes() {
    let d = Daemon::start();
    xdotool(&["mousemove", "400", "400"]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    assert_eq!(viewable_pock_windows(), 1);
    xdotool(&["mousemove", "5", "5", "click", "1"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0));
}

#[test]
#[ignore]
fn second_popup_replaces_first() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "slow"]).status.success());
    assert!(d.run(&["popup", "--text", "two"]).status.success());
    assert_eq!(viewable_pock_windows(), 1);
    assert!(wait_until(8000, || d.history().contains("two")));
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!d.history().contains("\tslow\t"), "late result for the first popup was recorded: {}", d.history());
    xdotool(&["key", "Escape"]);
}

#[test]
#[ignore]
fn popup_from_primary_selection() {
    let d = Daemon::start();
    let mut xclip = std::process::Command::new("xclip").args(["-selection", "primary"]).stdin(std::process::Stdio::piped()).spawn().unwrap();
    {
        use std::io::Write;
        xclip.stdin.take().unwrap().write_all(b"thank you").unwrap();
    }
    xclip.wait().unwrap();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup"]).status.success());
    assert!(wait_until(8000, || d.history().contains("thank you")), "history: {}", d.history());
    xdotool(&["key", "Escape"]);
}

#[test]
#[ignore]
fn popup_starts_daemon() {
    let dir = prepare();
    let out = env_cmd(dir.path(), &bin()).args(["popup", "--text", "hi"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(env_cmd(dir.path(), &bin()).arg("reload").status().unwrap().success());
    xdotool(&["key", "Escape"]);
    assert!(env_cmd(dir.path(), &bin()).arg("quit").status().unwrap().success());
}

fn set_primary(text: &str) {
    let mut xclip = std::process::Command::new("xclip").args(["-selection", "primary"]).stdin(std::process::Stdio::piped()).spawn().unwrap();
    {
        use std::io::Write;
        xclip.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    }
    xclip.wait().unwrap();
}

#[test]
#[ignore]
fn shortcut_again_reopens_with_new_selection() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    set_primary("see you tomorrow");
    xdotool(&["key", "super+t"]);
    assert!(wait_until(8000, || d.history().contains("see you tomorrow")), "history: {}", d.history());
    assert_eq!(viewable_pock_windows(), 1);
    xdotool(&["key", "Escape"]);
}

#[test]
#[ignore]
fn other_window_manager_chords_close_the_popup() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    xdotool(&["key", "super+j"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0));
}

#[test]
#[ignore]
fn own_clipboard_is_read_without_stalling() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "hello from pock"]).status.success());
    assert!(wait_until(8000, || d.history().contains("hello from pock")));
    xdotool(&["key", "shift+y"]);
    xdotool(&["key", "Escape"]);
    clear(false);
    let start = Instant::now();
    assert!(d.run(&["popup"]).status.success());
    assert!(start.elapsed() < Duration::from_millis(200), "took {:?}", start.elapsed());
    let json: serde_json::Value = serde_json::from_slice(&d.run(&["history", "--json"]).stdout).unwrap();
    assert_eq!(json[0]["use_count"], 2, "{json}");
    xdotool(&["key", "Escape"]);
}

#[test]
#[ignore]
fn busy_daemon_still_counts_as_running() {
    let d = Daemon::start();
    let _o = owner(false, b"x".to_vec(), Mode::Silent);
    let _c = owner(true, b"x".to_vec(), Mode::Silent);
    xdotool(&["mousemove", "300", "300"]);
    let dir = d.dir.path().to_path_buf();
    let slow = std::thread::spawn(move || env_cmd(&dir, &bin()).arg("popup").output().unwrap());
    std::thread::sleep(Duration::from_millis(80));
    let mut second = env_cmd(d.dir.path(), &bin()).arg("daemon").stderr(std::process::Stdio::piped()).spawn().unwrap();
    let exited = wait_until(3000, || second.try_wait().ok().flatten().is_some());
    if !exited {
        let _ = second.kill();
        let _ = second.wait();
        panic!("a second daemon started while the first was busy");
    }
    let out = second.wait_with_output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("already running"));
    let other = d.run(&["popup", "--text", "second"]);
    assert!(other.status.success(), "{}", String::from_utf8_lossy(&other.stderr));
    assert!(slow.join().unwrap().status.success());
    xdotool(&["key", "Escape"]);
}

fn pock_geometry() -> Option<(i16, i16)> {
    let (conn, screen) = connect();
    let root = conn.setup().roots[screen].root;
    let tree = conn.query_tree(root).unwrap().reply().unwrap();
    tree.children.iter().find_map(|w| {
        let class = conn.get_property(false, *w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64).unwrap().reply().unwrap();
        let attrs = conn.get_window_attributes(*w).unwrap().reply().unwrap();
        if class.value.starts_with(b"pock\0") && attrs.map_state == MapState::VIEWABLE {
            let g = conn.get_geometry(*w).unwrap().reply().unwrap();
            Some((g.x, g.y))
        } else {
            None
        }
    })
}

#[test]
#[ignore]
fn popup_follows_pointer() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    assert_eq!(pock_geometry(), Some((312, 312)));
    xdotool(&["mousemove", "500", "400"]);
    assert!(wait_until(500, || pock_geometry() == Some((512, 412))), "{:?}", pock_geometry());
}

#[test]
#[ignore]
fn burst_of_moves_ends_at_last_position() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    let mut args: Vec<String> = Vec::new();
    for i in 0..60 {
        args.extend(["mousemove".to_string(), (300 + i * 5).to_string(), (300 + i * 3).to_string()]);
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    xdotool(&args);
    assert!(wait_until(500, || pock_geometry() == Some((607, 489))), "{:?}", pock_geometry());
}

#[test]
#[ignore]
fn space_pins_and_drag_moves_it() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    xdotool(&["key", "space"]);
    xdotool(&["mousemove", "600", "500"]);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(pock_geometry(), Some((312, 312)));
    xdotool(&["mousemove", "330", "322", "mousedown", "1", "mousemove", "430", "422", "mousemove", "530", "522", "mouseup", "1"]);
    assert!(wait_until(500, || pock_geometry() == Some((512, 512))), "{:?}", pock_geometry());
    xdotool(&["key", "space"]);
    xdotool(&["mousemove", "200", "200"]);
    assert!(wait_until(500, || pock_geometry() == Some((212, 212))), "{:?}", pock_geometry());
}

#[test]
#[ignore]
fn reopened_popup_follows_again() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    xdotool(&["key", "space", "Escape"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0));
    xdotool(&["mousemove", "400", "400"]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    xdotool(&["mousemove", "450", "420"]);
    assert!(wait_until(500, || pock_geometry() == Some((462, 432))), "{:?}", pock_geometry());
}

fn pock_size() -> Option<(u16, u16)> {
    let (conn, screen) = connect();
    let root = conn.setup().roots[screen].root;
    let tree = conn.query_tree(root).unwrap().reply().unwrap();
    tree.children.iter().find_map(|w| {
        let class = conn.get_property(false, *w, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 64).unwrap().reply().unwrap();
        let attrs = conn.get_window_attributes(*w).unwrap().reply().unwrap();
        (class.value.starts_with(b"pock\0") && attrs.map_state == MapState::VIEWABLE).then(|| {
            let g = conn.get_geometry(*w).unwrap().reply().unwrap();
            (g.width, g.height)
        })
    })
}

fn load_resources(text: &str) {
    let mut xrdb = std::process::Command::new("xrdb").arg("-load").stdin(std::process::Stdio::piped()).spawn().unwrap();
    {
        use std::io::Write;
        xrdb.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    }
    assert!(xrdb.wait().unwrap().success());
}

fn popup_margin_pixel() -> Option<[u8; 3]> {
    let (x, y) = pock_geometry()?;
    let (_, h) = pock_size()?;
    let (conn, screen) = connect();
    let root = conn.setup().roots[screen].root;
    let c = x11::overlay::capture_root(&conn, root).ok()?;
    Some(pixel(&c, x as u32 + 4, y as u32 + h as u32 / 2))
}

#[test]
#[ignore]
fn reload_recolours_an_open_popup() {
    let d = Daemon::start();
    load_resources("pock.background: #102030\n");
    assert!(d.run(&["reload"]).status.success());
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    assert!(wait_until(2000, || popup_margin_pixel() == Some([0x30, 0x20, 0x10])), "{:?}", popup_margin_pixel());
    load_resources("pock.background: #e0d0c0\n");
    assert!(d.run(&["reload"]).status.success());
    let recoloured = wait_until(1000, || popup_margin_pixel() == Some([0xc0, 0xd0, 0xe0]));
    let seen = popup_margin_pixel();
    load_resources("");
    xdotool(&["key", "Escape"]);
    assert!(recoloured, "popup still shows {seen:?} after reload");
}

#[test]
#[ignore]
fn pressing_a_button_while_pinned_does_not_drag() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    assert!(wait_until(8000, || d.history().contains("hello")));
    std::thread::sleep(Duration::from_millis(100));
    xdotool(&["key", "space"]);
    let (_, h) = pock_size().unwrap();
    let (bx, by) = (312 + 14 + 10, 312 + h as i32 - 14 - 8);
    xdotool(&["mousemove", &bx.to_string(), &by.to_string(), "mousedown", "1", "mousemove", "700", "700", "mouseup", "1"]);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(pock_geometry(), Some((312, 312)));
}

#[test]
#[ignore]
fn escape_during_drag_leaves_next_popup_following() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    xdotool(&["key", "space"]);
    xdotool(&["mousemove", "330", "322", "mousedown", "1", "mousemove", "400", "400"]);
    xdotool(&["key", "Escape"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0));
    xdotool(&["mouseup", "1"]);
    xdotool(&["mousemove", "600", "300"]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    xdotool(&["mousemove", "620", "340"]);
    assert!(wait_until(500, || pock_geometry() == Some((632, 352))), "{:?}", pock_geometry());
}

fn coloured_window(conn: &RustConnection, screen: usize, x: i16, y: i16, w: u16, h: u16, rgb: u32) -> Window {
    let root = conn.setup().roots[screen].root;
    let id = conn.generate_id().unwrap();
    let aux = CreateWindowAux::new().override_redirect(1).background_pixel(rgb);
    conn.create_window(x11rb::COPY_DEPTH_FROM_PARENT, id, root, x, y, w, h, 0, WindowClass::INPUT_OUTPUT, x11rb::COPY_FROM_PARENT, &aux).unwrap();
    conn.map_window(id).unwrap();
    conn.sync().unwrap();
    std::thread::sleep(Duration::from_millis(50));
    id
}

fn pixel(c: &x11::overlay::Capture, x: u32, y: u32) -> [u8; 3] {
    let i = y as usize * c.stride + x as usize * 4;
    [c.data[i], c.data[i + 1], c.data[i + 2]]
}

fn can_grab(conn: &RustConnection, root: Window) -> (bool, bool) {
    let p = conn
        .grab_pointer(false, root, EventMask::BUTTON_PRESS, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, x11rb::CURRENT_TIME)
        .unwrap()
        .reply()
        .unwrap()
        .status
        == GrabStatus::SUCCESS;
    let k = conn.grab_keyboard(false, root, x11rb::CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC).unwrap().reply().unwrap().status == GrabStatus::SUCCESS;
    conn.ungrab_pointer(x11rb::CURRENT_TIME).unwrap();
    conn.ungrab_keyboard(x11rb::CURRENT_TIME).unwrap();
    conn.sync().unwrap();
    (p, k)
}

const ACCENT: pock::theme::Color = pock::theme::Color { r: 0xc2, g: 0xa4, b: 0x6a, a: 255 };

#[test]
#[ignore]
fn capture_reads_drawn_pixels() {
    let (conn, screen) = connect();
    let win = coloured_window(&conn, screen, 50, 50, 100, 100, 0xff0000);
    let root = conn.setup().roots[screen].root;
    let c = x11::overlay::capture_root(&conn, root).unwrap();
    let s = &conn.setup().roots[screen];
    assert_eq!((c.width, c.height), (s.width_in_pixels as u32, s.height_in_pixels as u32));
    assert_eq!(pixel(&c, 100, 100), [0, 0, 255]);
    conn.destroy_window(win).unwrap();
    conn.sync().unwrap();
}

#[test]
#[ignore]
fn overlay_covers_root_and_releases_grabs() {
    let (conn, screen) = connect();
    let (other, _) = connect();
    let root = conn.setup().roots[screen].root;
    let s = conn.setup().roots[screen].clone();
    let capture = x11::overlay::capture_root(&conn, root).unwrap();
    let overlay = x11::overlay::Overlay::open(&conn, screen, &capture, ACCENT).unwrap();
    let geo = conn.get_geometry(overlay.id).unwrap().reply().unwrap();
    let attrs = conn.get_window_attributes(overlay.id).unwrap().reply().unwrap();
    assert_eq!((geo.x, geo.y, geo.width, geo.height), (0, 0, s.width_in_pixels, s.height_in_pixels));
    assert!(attrs.override_redirect);
    assert_eq!(attrs.map_state, MapState::VIEWABLE);
    assert_eq!(can_grab(&other, root), (false, false));
    overlay.close(&conn).unwrap();
    assert_eq!(can_grab(&other, root), (true, true));
    assert_eq!(viewable_override_windows(&conn, root, s.width_in_pixels, s.height_in_pixels), 0);
}

#[test]
#[ignore]
fn overlay_box_shows_bright_capture_inside() {
    let (conn, screen) = connect();
    let win = coloured_window(&conn, screen, 200, 200, 100, 100, 0xc86428);
    let root = conn.setup().roots[screen].root;
    let capture = x11::overlay::capture_root(&conn, root).unwrap();
    let mut overlay = x11::overlay::Overlay::open(&conn, screen, &capture, ACCENT).unwrap();
    conn.sync().unwrap();
    let dimmed = x11::overlay::capture_root(&conn, root).unwrap();
    assert_eq!(pixel(&dimmed, 250, 250), [30, 75, 150]);
    overlay.show_box(&conn, Some(pock::ocr::Region { x: 220, y: 220, w: 60, h: 60 })).unwrap();
    conn.sync().unwrap();
    let boxed = x11::overlay::capture_root(&conn, root).unwrap();
    assert_eq!(pixel(&boxed, 250, 250), [0x28, 0x64, 0xc8]);
    assert_eq!(pixel(&boxed, 220, 250), [0x6a, 0xa4, 0xc2]);
    assert_eq!(pixel(&boxed, 210, 250), [30, 75, 150]);
    overlay.show_box(&conn, Some(pock::ocr::Region { x: 240, y: 240, w: 20, h: 20 })).unwrap();
    conn.sync().unwrap();
    let moved = x11::overlay::capture_root(&conn, root).unwrap();
    assert_eq!(pixel(&moved, 225, 225), [30, 75, 150]);
    assert_eq!(pixel(&moved, 220, 250), [30, 75, 150]);
    overlay.show_box(&conn, None).unwrap();
    conn.sync().unwrap();
    let cleared = x11::overlay::capture_root(&conn, root).unwrap();
    assert_eq!(pixel(&cleared, 250, 250), [30, 75, 150]);
    overlay.close(&conn).unwrap();
    conn.destroy_window(win).unwrap();
    conn.sync().unwrap();
}

fn viewable_override_windows(conn: &RustConnection, root: Window, w: u16, h: u16) -> usize {
    let tree = conn.query_tree(root).unwrap().reply().unwrap();
    tree.children
        .iter()
        .filter(|&&c| {
            let a = conn.get_window_attributes(c).unwrap().reply().unwrap();
            let g = conn.get_geometry(c).unwrap().reply().unwrap();
            a.override_redirect && a.map_state == MapState::VIEWABLE && (g.width, g.height) == (w, h)
        })
        .count()
}

#[test]
#[ignore]
fn overlay_open_fails_cleanly_when_mouse_is_held() {
    let (conn, screen) = connect();
    let (other, _) = connect();
    let (third, _) = connect();
    let root = conn.setup().roots[screen].root;
    let s = conn.setup().roots[screen].clone();
    let held = other
        .grab_pointer(false, root, EventMask::BUTTON_PRESS, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, x11rb::NONE, x11rb::CURRENT_TIME)
        .unwrap()
        .reply()
        .unwrap();
    assert_eq!(held.status, GrabStatus::SUCCESS);
    let capture = x11::overlay::capture_root(&conn, root).unwrap();
    let err = x11::overlay::Overlay::open(&conn, screen, &capture, ACCENT).err().expect("open must fail");
    assert!(err.to_string().contains("mouse"), "{err}");
    conn.sync().unwrap();
    assert_eq!(viewable_override_windows(&conn, root, s.width_in_pixels, s.height_in_pixels), 0);
    other.ungrab_pointer(x11rb::CURRENT_TIME).unwrap();
    other.sync().unwrap();
    assert_eq!(can_grab(&third, root), (true, true));
}

#[test]
#[ignore]
fn large_image_uploads_in_bands() {
    let (conn, screen) = connect();
    let s = conn.setup().roots[screen].clone();
    let (w, h) = (4480u16, 1440u16);
    let pm = conn.generate_id().unwrap();
    conn.create_pixmap(s.root_depth, pm, s.root, w, h).unwrap();
    let gc = conn.generate_id().unwrap();
    conn.create_gc(gc, pm, &CreateGCAux::new()).unwrap();
    let mut data = vec![0u8; w as usize * h as usize * 4];
    for (i, px) in data.chunks_mut(4).enumerate() {
        let (x, y) = (i % w as usize, i / w as usize);
        px.copy_from_slice(&[(x % 251) as u8, (y % 241) as u8, 7, 0]);
    }
    let start = Instant::now();
    x11::put_image_bands(&conn, pm, gc, s.root_depth, w, h, &data).unwrap();
    conn.sync().unwrap();
    eprintln!("upload {w}x{h}: {:?}", start.elapsed());
    let r = conn.get_image(ImageFormat::Z_PIXMAP, pm, 4000, 1400, 1, 1, !0).unwrap().reply().unwrap();
    assert_eq!(&r.data[..3], &[(4000 % 251) as u8, (1400 % 241) as u8, 7]);
    conn.free_pixmap(pm).unwrap();
    conn.free_gc(gc).unwrap();
    conn.sync().unwrap();
}

struct TextWindow {
    conn: RustConnection,
    id: Window,
    centre: (i16, i16),
    far: (i16, i16),
}

impl Drop for TextWindow {
    fn drop(&mut self) {
        let _ = self.conn.destroy_window(self.id);
        let _ = self.conn.sync();
    }
}

fn show_text(text: &str) -> TextWindow {
    use cosmic_text::{Attrs, Buffer, Color as TextColor, FontSystem, Metrics, Shaping, SwashCache};
    let px = 28.0f32;
    let mut fonts = FontSystem::new();
    let mut cache = SwashCache::new();
    let mut buffer = Buffer::new(&mut fonts, Metrics::new(px, px * 1.4));
    buffer.set_size(None, None);
    buffer.set_text(text, &Attrs::new(), Shaping::Advanced, None);
    buffer.shape_until_scroll(&mut fonts, false);
    let tw = buffer.layout_runs().map(|r| r.line_w).fold(0.0, f32::max).ceil() as i32;
    let (w, h) = (tw + 40, (px * 1.4) as i32 + 40);
    let mut data = vec![255u8; (w * h * 4) as usize];
    buffer.draw(&mut fonts, &mut cache, TextColor::rgb(0, 0, 0), |x, y, gw, gh, c| {
        for dy in 0..gh as i32 {
            for dx in 0..gw as i32 {
                let (px, py) = (x + dx + 20, y + dy + 20);
                if px < 0 || py < 0 || px >= w || py >= h {
                    continue;
                }
                let i = (py * w + px) as usize * 4;
                let a = c.a() as u32;
                for k in 0..3 {
                    data[i + k] = ((data[i + k] as u32 * (255 - a)) / 255) as u8;
                }
            }
        }
    });
    let (conn, screen) = connect();
    let s = conn.setup().roots[screen].clone();
    let pm = conn.generate_id().unwrap();
    conn.create_pixmap(s.root_depth, pm, s.root, w as u16, h as u16).unwrap();
    let gc = conn.generate_id().unwrap();
    conn.create_gc(gc, pm, &CreateGCAux::new()).unwrap();
    x11::put_image_bands(&conn, pm, gc, s.root_depth, w as u16, h as u16, &data).unwrap();
    let id = conn.generate_id().unwrap();
    let aux = CreateWindowAux::new().override_redirect(1).background_pixmap(pm);
    conn.create_window(x11rb::COPY_DEPTH_FROM_PARENT, id, s.root, 100, 100, w as u16, h as u16, 0, WindowClass::INPUT_OUTPUT, x11rb::COPY_FROM_PARENT, &aux)
        .unwrap();
    conn.map_window(id).unwrap();
    conn.free_pixmap(pm).unwrap();
    conn.free_gc(gc).unwrap();
    conn.sync().unwrap();
    std::thread::sleep(Duration::from_millis(50));
    let centre = (100 + 20 + tw as i16 / 2, 100 + 20 + (px * 0.7) as i16);
    TextWindow { conn, id, centre, far: (100 + w as i16 + 10, 100 + h as i16 + 10) }
}

fn overlay_count() -> usize {
    let (conn, screen) = connect();
    let s = conn.setup().roots[screen].clone();
    viewable_override_windows(&conn, s.root, s.width_in_pixels, s.height_in_pixels)
}

fn spawn_ocr(d: &Daemon, print: bool) -> std::process::Child {
    let mut cmd = env_cmd(d.dir.path(), &bin());
    cmd.arg("ocr");
    if print {
        cmd.arg("--print");
    }
    let child = cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
    assert!(wait_until(3000, || overlay_count() == 1), "overlay did not appear");
    child
}

fn finish(child: std::process::Child) -> (bool, String, String) {
    let out = child.wait_with_output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn click_at(p: (i16, i16)) {
    xdotool(&["mousemove", &p.0.to_string(), &p.1.to_string()]);
    xdotool(&["click", "1"]);
}

#[test]
#[ignore]
fn ocr_print_reads_clicked_line() {
    let text = show_text("Good morning");
    let d = Daemon::start();
    let child = spawn_ocr(&d, true);
    click_at(text.centre);
    let (ok, out, err) = finish(child);
    assert!(ok, "{err}");
    assert_eq!(out, "Good morning\n");
    assert!(wait_until(500, || overlay_count() == 0));
}

#[test]
#[ignore]
fn ocr_box_reads_dragged_region() {
    let text = show_text("Good morning");
    let d = Daemon::start();
    let child = spawn_ocr(&d, true);
    xdotool(&["mousemove", "90", "90"]);
    xdotool(&["mousedown", "1"]);
    xdotool(&["mousemove", "200", "120"]);
    xdotool(&["mousemove", &text.far.0.to_string(), &text.far.1.to_string()]);
    xdotool(&["mouseup", "1"]);
    let (ok, out, err) = finish(child);
    assert!(ok, "{err}");
    assert!(out.contains("Good morning"), "{out}");
}

#[test]
#[ignore]
fn ocr_escape_cancels() {
    let d = Daemon::start();
    let child = spawn_ocr(&d, true);
    xdotool(&["key", "Escape"]);
    let (ok, out, err) = finish(child);
    assert!(!ok);
    assert_eq!(out, "");
    assert_eq!(err.trim(), "pock: cancelled");
    assert!(wait_until(500, || overlay_count() == 0));
    let (conn, screen) = connect();
    assert_eq!(can_grab(&conn, conn.setup().roots[screen].root), (true, true));
}

#[test]
#[ignore]
fn ocr_right_click_cancels() {
    let d = Daemon::start();
    let child = spawn_ocr(&d, true);
    xdotool(&["click", "3"]);
    let (ok, _, err) = finish(child);
    assert!(!ok);
    assert_eq!(err.trim(), "pock: cancelled");
    assert!(wait_until(500, || overlay_count() == 0));
}

#[test]
#[ignore]
fn ocr_blank_area_says_no_text() {
    let d = Daemon::start();
    let child = spawn_ocr(&d, true);
    click_at((1000, 900));
    let (ok, _, err) = finish(child);
    assert!(!ok);
    assert!(err.contains("No text found here"), "{err}");
}

#[test]
#[ignore]
fn ocr_popup_translates_and_records_ocr_origin() {
    let text = show_text("Good morning");
    let d = Daemon::start();
    let child = spawn_ocr(&d, false);
    let (ok, _, err) = finish(child);
    assert!(ok, "{err}");
    click_at(text.centre);
    assert!(wait_until(500, || overlay_count() == 0));
    assert!(wait_until(3000, || viewable_pock_windows() == 1));
    let json = || String::from_utf8(d.run(&["history", "--json"]).stdout).unwrap();
    assert!(wait_until(8000, || json().contains("Good morning")), "{}", json());
    let h = json();
    assert!(h.contains("\"origin\":\"ocr\"") && has_arabic(&h), "{h}");
    xdotool(&["key", "Escape"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0));
}

#[test]
#[ignore]
fn ocr_chord_in_popup_starts_ocr() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "good morning"]).status.success());
    assert_eq!(viewable_pock_windows(), 1);
    xdotool(&["key", "super+shift+t"]);
    assert!(wait_until(3000, || overlay_count() == 1), "overlay did not appear");
    assert_eq!(viewable_pock_windows(), 0);
    xdotool(&["key", "Escape"]);
    assert!(wait_until(500, || overlay_count() == 0));
}

#[test]
#[ignore]
fn ocr_twice_keeps_one_overlay() {
    let d = Daemon::start();
    let child = spawn_ocr(&d, false);
    assert!(finish(child).0);
    assert!(d.run(&["ocr"]).status.success());
    assert_eq!(overlay_count(), 1);
    xdotool(&["key", "Escape"]);
    assert!(wait_until(500, || overlay_count() == 0));
}

#[test]
#[ignore]
fn ocr_without_tesseract_explains() {
    let text = show_text("Good morning");
    let d = Daemon::start_with(|c| {
        c.env("PATH", "/nonexistent");
    });
    let child = spawn_ocr(&d, true);
    click_at(text.centre);
    let (ok, _, err) = finish(child);
    assert!(!ok);
    assert_eq!(err.trim(), "pock: OCR needs tesseract: sudo pacman -S tesseract tesseract-data-eng tesseract-data-ara");
    assert!(wait_until(500, || overlay_count() == 0));
}

#[test]
#[ignore]
fn edit_key_retranslates() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "helo"]).status.success());
    assert!(wait_until(8000, || d.history().contains("helo")));
    xdotool(&["key", "e", "BackSpace", "BackSpace", "BackSpace", "BackSpace"]);
    xdotool(&["type", "hello"]);
    xdotool(&["key", "Return"]);
    assert!(wait_until(8000, || d.history().contains("hello")), "{}", d.history());
    xdotool(&["key", "Escape"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0));
}

#[test]
#[ignore]
fn ocr_drag_along_a_line_reads_it() {
    let text = show_text("Good morning");
    let d = Daemon::start();
    let child = spawn_ocr(&d, true);
    let (x, y) = text.centre;
    xdotool(&["mousemove", &(x - 60).to_string(), &y.to_string()]);
    xdotool(&["mousedown", "1"]);
    xdotool(&["mousemove", &x.to_string(), &(y + 1).to_string()]);
    xdotool(&["mousemove", &(x + 60).to_string(), &(y + 2).to_string()]);
    xdotool(&["mouseup", "1"]);
    let (ok, out, err) = finish(child);
    assert!(ok, "{err}");
    assert_eq!(out, "Good morning\n");
}

fn hold_keyboard(conn: &RustConnection) {
    let root = conn.setup().roots[0].root;
    let r = conn.grab_keyboard(false, root, x11rb::CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC).unwrap().reply().unwrap();
    assert_eq!(r.status, GrabStatus::SUCCESS);
}

#[test]
#[ignore]
fn ocr_waits_for_a_held_hotkey() {
    let text = show_text("Good morning");
    let d = Daemon::start();
    let (holder, _) = connect();
    hold_keyboard(&holder);
    let child =
        env_cmd(d.dir.path(), &bin()).args(["ocr", "--print"]).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    holder.ungrab_keyboard(x11rb::CURRENT_TIME).unwrap();
    holder.sync().unwrap();
    assert!(wait_until(2000, || overlay_count() == 1), "overlay did not stay open");
    std::thread::sleep(Duration::from_millis(100));
    click_at(text.centre);
    let (ok, out, err) = finish(child);
    assert!(ok, "{err}");
    assert_eq!(out, "Good morning\n");
}

#[test]
#[ignore]
fn ocr_from_hotkey_shows_failure_in_popup() {
    let d = Daemon::start();
    let (holder, _) = connect();
    hold_keyboard(&holder);
    let out = d.run(&["ocr"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(wait_until(3000, || viewable_pock_windows() == 1), "no popup");
    assert_eq!(overlay_count(), 0);
    holder.ungrab_keyboard(x11rb::CURRENT_TIME).unwrap();
    holder.sync().unwrap();
}

#[test]
#[ignore]
fn xkb_can_be_enabled() {
    let (conn, _) = connect();
    assert!(x11::use_xkb(&conn).unwrap());
}

#[test]
#[ignore]
fn ctrl_keys_while_editing_keep_the_popup() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "good night"]).status.success());
    assert!(wait_until(8000, || d.history().contains("good night")));
    xdotool(&["key", "e", "ctrl+BackSpace", "ctrl+a"]);
    xdotool(&["type", "morning"]);
    assert_eq!(viewable_pock_windows(), 1);
    xdotool(&["key", "Return"]);
    assert!(wait_until(8000, || d.history().contains("good morning")), "{}", d.history());
    xdotool(&["key", "Escape"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0));
}

fn press_raw(conn: &RustConnection, keycode: u8) {
    use x11rb::protocol::xtest::ConnectionExt as _;
    let root = conn.setup().roots[0].root;
    conn.xtest_fake_input(KEY_PRESS_EVENT, keycode, x11rb::CURRENT_TIME, root, 0, 0, 0).unwrap();
    conn.xtest_fake_input(KEY_RELEASE_EVENT, keycode, x11rb::CURRENT_TIME, root, 0, 0, 0).unwrap();
    conn.sync().unwrap();
}

fn lock_group(conn: &RustConnection, group: x11rb::protocol::xkb::Group) {
    use x11rb::protocol::xkb::{ConnectionExt as _, ID};
    x11::use_xkb(conn).unwrap();
    conn.xkb_latch_lock_state(ID::USE_CORE_KBD.into(), 0u8.into(), 0u8.into(), true, group, 0u8.into(), false, 0).unwrap();
    conn.sync().unwrap();
}

fn keycode_of(conn: &RustConnection, keysym: u32) -> u8 {
    let setup = conn.setup();
    let (min, max) = (setup.min_keycode, setup.max_keycode);
    let map = conn.get_keyboard_mapping(min, max - min + 1).unwrap().reply().unwrap();
    let per = map.keysyms_per_keycode as usize;
    let i = map.keysyms.chunks(per).position(|k| k[0] == keysym).unwrap();
    min + i as u8
}

#[test]
#[ignore]
fn typing_in_the_second_layout_gives_its_letters() {
    let d = Daemon::start();
    let (conn, _) = connect();
    assert!(std::process::Command::new("setxkbmap").args(["-layout", "us,ara"]).status().unwrap().success());
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    assert!(wait_until(8000, || d.history().contains("hello")));
    xdotool(&["key", "e", "ctrl+w"]);
    lock_group(&conn, x11rb::protocol::xkb::Group::M2);
    press_raw(&conn, keycode_of(&conn, 0x68));
    lock_group(&conn, x11rb::protocol::xkb::Group::M1);
    xdotool(&["key", "Return"]);
    let typed = wait_until(8000, || d.history().lines().any(|l| l.split('\t').nth(1) == Some("\u{0627}")));
    let seen = d.history();
    xdotool(&["key", "Escape"]);
    assert!(std::process::Command::new("setxkbmap").args(["-layout", "us"]).status().unwrap().success());
    assert!(typed, "history: {seen}");
}

#[test]
#[ignore]
fn popup_answers_from_history_then_r_refreshes() {
    let d = Daemon::start();
    assert!(d.run(&["translate", "good evening"]).status.success());
    let requests = || FAKE_REQUESTS.load(Ordering::SeqCst);
    let before = requests();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "good evening"]).status.success());
    let json = || String::from_utf8(d.run(&["history", "--json"]).stdout).unwrap();
    assert!(wait_until(3000, || json().contains("\"use_count\":2")), "{}", json());
    assert_eq!(requests(), before, "a saved answer must not ask the engine");
    xdotool(&["key", "r"]);
    assert!(wait_until(3000, || requests() == before + 1), "r did not ask the engine: {} {}", before, requests());
    xdotool(&["key", "Escape"]);
}

#[test]
#[ignore]
fn f_stars_the_shown_translation() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "good morning"]).status.success());
    assert!(wait_until(8000, || d.history().contains("good morning")));
    let starred = || String::from_utf8(d.run(&["history", "--starred"]).stdout).unwrap();
    xdotool(&["key", "f"]);
    assert!(wait_until(2000, || starred().contains("good morning")), "{}", starred());
    xdotool(&["key", "f"]);
    assert!(wait_until(2000, || starred().is_empty()), "{}", starred());
    assert_eq!(viewable_pock_windows(), 1);
    xdotool(&["key", "Escape"]);
}

fn accent_pixels(header_only: bool) -> usize {
    let Some((x, y)) = pock_geometry() else { return 0 };
    let Some((w, h)) = pock_size() else { return 0 };
    let (conn, screen) = connect();
    let Ok(c) = x11::overlay::capture_root(&conn, conn.setup().roots[screen].root) else { return 0 };
    let rows = if header_only { 40.min(h as u32) } else { h as u32 };
    let near = |a: u8, b: u8| a.abs_diff(b) <= 24;
    let mut n = 0;
    for yy in 0..rows {
        for xx in 0..w as u32 {
            let [b, g, r] = pixel(&c, x as u32 + xx, y as u32 + yy);
            if near(r, 0x7a) && near(g, 0xa2) && near(b, 0xf7) {
                n += 1;
            }
        }
    }
    n
}

#[test]
#[ignore]
fn a_starred_translation_shows_its_star_when_opened_again() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "good morning"]).status.success());
    assert!(wait_until(8000, || d.history().contains("good morning")));
    assert!(accent_pixels(true) < 10, "no star yet: {}", accent_pixels(true));
    xdotool(&["key", "f"]);
    assert!(wait_until(2000, || !String::from_utf8(d.run(&["history", "--starred"]).stdout).unwrap().is_empty()));
    xdotool(&["key", "Escape"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0));
    assert!(d.run(&["popup", "--text", "good morning"]).status.success());
    assert!(wait_until(2000, || accent_pixels(true) >= 20), "star mark: {}", accent_pixels(true));
    xdotool(&["key", "Escape"]);
}

#[test]
#[ignore]
fn f_with_history_off_keeps_the_popup_and_stars_nothing() {
    let d = Daemon::start();
    let conf = d.dir.path().join("config/pock/config.toml");
    let text = std::fs::read_to_string(&conf).unwrap() + "[history]\nenabled = false\n";
    std::fs::write(&conf, text).unwrap();
    assert!(d.run(&["reload"]).status.success());
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "good night"]).status.success());
    std::thread::sleep(Duration::from_millis(800));
    let before = accent_pixels(false);
    xdotool(&["key", "f"]);
    assert!(wait_until(1000, || accent_pixels(false) > before + 30), "no notice: {before} {}", accent_pixels(false));
    assert_eq!(viewable_pock_windows(), 1);
    assert!(String::from_utf8(d.run(&["history", "--starred"]).stdout).unwrap().is_empty());
    xdotool(&["key", "Escape"]);
}

fn recording_anki() -> (String, Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let bodies: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
    let seen = bodies.clone();
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut got = Vec::new();
            let mut buf = [0u8; 65536];
            while let Ok(n) = s.read(&mut buf) {
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).to_string();
                if let Some(end) = text.find("\r\n\r\n") {
                    let len = text[..end]
                        .lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()))
                        .unwrap_or(0);
                    if got.len() >= end + 4 + len {
                        break;
                    }
                }
            }
            let text = String::from_utf8_lossy(&got).to_string();
            let reply = if text.contains("\"deckNames\"") || text.contains("\"modelNames\"") {
                r#"{"result":[],"error":null}"#
            } else {
                r#"{"result":1,"error":null}"#
            };
            seen.lock().unwrap().push(text);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", reply.len(), reply);
        }
    });
    (url, bodies)
}

fn closed_port_url() -> String {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    format!("http://127.0.0.1:{port}")
}

fn with_anki(d: &Daemon, url: &str) {
    let conf = d.dir.path().join("config/pock/config.toml");
    let text =
        std::fs::read_to_string(&conf).unwrap() + &format!("[anki]\nenabled = true\nurl = \"{url}\"\n[speech]\ngoogle_url = \"{}/tts\"\n", closed_port_url());
    std::fs::write(&conf, text).unwrap();
    assert!(d.run(&["reload"]).status.success());
}

#[test]
#[ignore]
fn star_sends_to_anki_when_open() {
    let d = Daemon::start();
    let (url, bodies) = recording_anki();
    with_anki(&d, &url);
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "good morning"]).status.success());
    assert!(wait_until(8000, || d.history().contains("good morning")));
    xdotool(&["key", "f"]);
    let added = || bodies.lock().unwrap().iter().any(|b| b.contains("\"addNote\"") && b.contains("good morning"));
    assert!(wait_until(5000, added), "{:?}", bodies.lock().unwrap());
    let status = || String::from_utf8(d.run(&["anki", "status"]).stdout).unwrap();
    assert!(wait_until(2000, || status().contains("0 starred words waiting")), "{}", status());
    xdotool(&["key", "Escape"]);
}

#[test]
#[ignore]
fn star_waits_when_anki_is_closed() {
    let d = Daemon::start();
    with_anki(&d, &closed_port_url());
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "good night"]).status.success());
    assert!(wait_until(8000, || d.history().contains("good night")));
    xdotool(&["key", "f"]);
    let status = || String::from_utf8(d.run(&["anki", "status"]).stdout).unwrap();
    assert!(wait_until(3000, || status().contains("1 starred word waiting")), "{}", status());
    assert_eq!(viewable_pock_windows(), 1);
    xdotool(&["key", "Escape"]);
}

#[test]
#[ignore]
fn a_waiting_word_goes_with_the_next_star() {
    let d = Daemon::start();
    with_anki(&d, &closed_port_url());
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "good night"]).status.success());
    assert!(wait_until(8000, || d.history().contains("good night")));
    xdotool(&["key", "f"]);
    let status = || String::from_utf8(d.run(&["anki", "status"]).stdout).unwrap();
    assert!(wait_until(3000, || status().contains("1 starred word waiting")), "{}", status());
    xdotool(&["key", "Escape"]);
    let (url, bodies) = recording_anki();
    let conf = d.dir.path().join("config/pock/config.toml");
    let text = std::fs::read_to_string(&conf).unwrap();
    let start = text.find("[anki]").unwrap();
    std::fs::write(&conf, format!("{}[anki]\nenabled = true\nurl = \"{url}\"\n[speech]\ngoogle_url = \"{}/tts\"\n", &text[..start], closed_port_url()))
        .unwrap();
    assert!(d.run(&["reload"]).status.success());
    assert!(d.run(&["popup", "--text", "good evening"]).status.success());
    assert!(wait_until(8000, || d.history().contains("good evening")));
    xdotool(&["key", "f"]);
    let added = |w: &str| bodies.lock().unwrap().iter().any(|b| b.contains("\"addNote\"") && b.contains(w));
    assert!(wait_until(5000, || added("good night") && added("good evening")), "{:?}", bodies.lock().unwrap());
    xdotool(&["key", "Escape"]);
}

fn select_daemon() -> Daemon {
    let d = Daemon::start();
    let path = d.dir.path().join("config/pock/config.toml");
    let mut config = std::fs::read_to_string(&path).unwrap();
    config.push_str("[select]\nenabled = true\ndelay_ms = 50\n");
    std::fs::write(&path, config).unwrap();
    assert!(d.run(&["reload"]).status.success());
    d
}

fn keyboard_free() -> bool {
    let (conn, screen) = connect();
    let root = conn.setup().roots[screen].root;
    can_grab(&conn, root).1
}

#[test]
#[ignore]
fn selecting_text_shows_a_peek_that_leaves_the_keyboard_alone() {
    let d = select_daemon();
    xdotool(&["mousemove", "300", "300"]);
    set_primary("good morning");
    assert!(wait_until(3000, || viewable_pock_windows() == 1), "no peek appeared");
    assert!(wait_until(8000, || d.history().contains("good morning")), "history: {}", d.history());
    assert!(keyboard_free(), "the peek took the keyboard");
    xdotool(&["key", "a"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0), "a key press did not close the peek");
}

#[test]
#[ignore]
fn select_is_off_until_turned_on() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    set_primary("hello there");
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(viewable_pock_windows(), 0);
    let out = d.run(&["select"]);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "translate on select is on\n");
    set_primary("good evening");
    assert!(wait_until(3000, || viewable_pock_windows() == 1), "no peek after pock select");
    xdotool(&["key", "Escape"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0));
    assert_eq!(String::from_utf8_lossy(&d.run(&["select", "off"]).stdout), "translate on select is off\n");
    set_primary("see you later");
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(viewable_pock_windows(), 0);
}

#[test]
#[ignore]
fn clicking_a_peek_makes_it_a_full_popup() {
    let _d = select_daemon();
    xdotool(&["mousemove", "300", "300"]);
    set_primary("good morning");
    assert!(wait_until(3000, || viewable_pock_windows() == 1));
    let (x, y) = pock_geometry().unwrap();
    let (cx, cy) = ((x + 40).to_string(), (y + 14).to_string());
    xdotool(&["mousemove", &cx, &cy, "click", "1"]);
    assert!(wait_until(500, || !keyboard_free()), "the clicked peek did not take the keyboard");
    assert_eq!(viewable_pock_windows(), 1);
    xdotool(&["key", "Escape"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0));
}

#[test]
#[ignore]
fn a_held_button_waits_for_the_selection_to_settle() {
    let _d = select_daemon();
    xdotool(&["mousemove", "300", "300", "mousedown", "1"]);
    set_primary("good night");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(viewable_pock_windows(), 0, "the peek opened while the button was held");
    xdotool(&["mouseup", "1"]);
    assert!(wait_until(3000, || viewable_pock_windows() == 1), "no peek after the button came up");
    xdotool(&["key", "Escape"]);
}

#[test]
#[ignore]
fn selecting_in_a_terminal_shows_nothing() {
    let _d = select_daemon();
    let (conn, screen) = connect();
    let root = conn.setup().roots[screen].root;
    let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
    let term = conn.generate_id().unwrap();
    conn.create_window(x11rb::COPY_DEPTH_FROM_PARENT, term, root, 0, 0, 10, 10, 0, WindowClass::INPUT_OUTPUT, x11rb::COPY_FROM_PARENT, &CreateWindowAux::new())
        .unwrap();
    conn.change_property8(PropMode::REPLACE, term, AtomEnum::WM_CLASS, AtomEnum::STRING, b"xterm\0XTerm\0").unwrap();
    conn.change_property32(PropMode::REPLACE, root, atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW, &[term]).unwrap();
    conn.sync().unwrap();
    xdotool(&["mousemove", "300", "300"]);
    set_primary("good morning");
    std::thread::sleep(Duration::from_millis(700));
    let shown = viewable_pock_windows();
    conn.delete_property(root, atoms._NET_ACTIVE_WINDOW).unwrap();
    conn.sync().unwrap();
    assert_eq!(shown, 0, "a peek opened over a terminal");
    set_primary("good day");
    assert!(wait_until(3000, || viewable_pock_windows() == 1), "no peek once the terminal lost focus");
    xdotool(&["key", "Escape"]);
}

#[test]
#[ignore]
fn a_full_popup_is_not_replaced_by_a_selection() {
    let d = select_daemon();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    set_primary("good morning");
    std::thread::sleep(Duration::from_millis(700));
    assert!(!d.history().contains("good morning"), "history: {}", d.history());
    assert!(!keyboard_free());
    xdotool(&["key", "Escape"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0));
}

#[test]
#[ignore]
fn popup_to_translates_into_that_language() {
    let d = Daemon::start();
    xdotool(&["mousemove", "300", "300"]);
    assert!(d.run(&["popup", "--text", "good morning", "--to", "fr"]).status.success());
    assert!(wait_until(8000, || String::from_utf8_lossy(&d.run(&["history", "--to", "fr"]).stdout).contains("good morning")), "history: {}", d.history());
    xdotool(&["key", "Escape"]);
    assert!(!d.run(&["popup", "--text", "hi", "--to", "xx"]).status.success());
}

fn window_cmd(d: &Daemon, print: bool) -> (bool, String, String) {
    let mut args = vec!["window"];
    if print {
        args.push("--print");
    }
    let out = d.run(&args);
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
#[ignore]
fn window_print_reads_the_window_under_the_pointer() {
    let text = show_text("Good morning");
    let d = Daemon::start();
    xdotool(&["mousemove", &text.centre.0.to_string(), &text.centre.1.to_string()]);
    let (ok, out, err) = window_cmd(&d, true);
    assert!(ok, "{err}");
    assert_eq!(out.trim(), "Good morning");
}

#[test]
#[ignore]
fn window_translates_into_the_popup_after_closing_one_already_open() {
    let text = show_text("Good morning");
    let d = Daemon::start();
    xdotool(&["mousemove", &text.centre.0.to_string(), &text.centre.1.to_string()]);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    let (ok, _, err) = window_cmd(&d, false);
    assert!(ok, "{err}");
    let json = || String::from_utf8(d.run(&["history", "--json"]).stdout).unwrap();
    assert!(wait_until(8000, || json().contains("Good morning")), "{}", json());
    assert!(json().contains("\"origin\":\"ocr\""));
    assert_eq!(viewable_pock_windows(), 1);
    xdotool(&["key", "Escape"]);
    assert!(wait_until(500, || viewable_pock_windows() == 0));
}

#[test]
#[ignore]
fn window_with_nothing_under_the_pointer_says_so() {
    let d = Daemon::start();
    xdotool(&["mousemove", "1500", "900"]);
    let (ok, _, err) = window_cmd(&d, true);
    assert!(!ok);
    assert!(err.contains("No window to read here"), "{err}");
}

#[test]
#[ignore]
fn window_reads_the_active_window_even_with_the_pointer_elsewhere() {
    let text = show_text("Good evening");
    let d = Daemon::start();
    let atoms = Atoms::new(&text.conn).unwrap().reply().unwrap();
    let root = text.conn.setup().roots[0].root;
    text.conn.change_property32(PropMode::REPLACE, root, atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW, &[text.id]).unwrap();
    text.conn.sync().unwrap();
    xdotool(&["mousemove", "1500", "900"]);
    let (ok, out, err) = window_cmd(&d, true);
    text.conn.delete_property(root, atoms._NET_ACTIVE_WINDOW).unwrap();
    text.conn.sync().unwrap();
    assert!(ok, "{err}");
    assert_eq!(out.trim(), "Good evening");
}
