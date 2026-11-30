use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt as _, EventMask, KeyPressEvent, Window};
use x11rb::rust_connection::RustConnection;

use crate::app::MAX_INPUT_BYTES;
use crate::config::{self, Config, OcrConfig};
use crate::engine::{self, Chain};
use crate::history::Store;
use crate::ipc::{Request, Response, Server};
use crate::model::Translation;
use crate::ocr::{self, Region};
use crate::popup::motion::Motion;
use crate::popup::render::{Frame, Renderer, hit, to_bgra};
use crate::popup::{Action, Controller, Effect, NO_TEXT, PickerInput, SCROLL_STEP};
use crate::route;
use crate::select::{self, Debounce};
use crate::speech::Speaker;
use crate::theme::{self, Theme};
use crate::x11::overlay::{self, Capture, Gesture, Overlay};
use crate::x11::{self, Atoms, Bindings, Clipboard, KeyIntent, Keymap, Monitor, PopupWindow, TypingKey, Which, X11Error};

const SELECTION_TIMEOUT: Duration = Duration::from_millis(300);
const GRAB_ATTEMPTS: u32 = 40;
const GAP: i16 = 12;
const CANCELLED: &str = "cancelled";
const MIN_BOX_HEIGHT: u32 = 10;
const HELD_RECHECK: Duration = Duration::from_millis(100);
const UNCOVER: Duration = Duration::from_millis(120);
const NO_WINDOW: &str = "No window to read here";

#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
    #[error(transparent)]
    X11(#[from] X11Error),
    #[error(transparent)]
    Ipc(#[from] crate::ipc::IpcError),
    #[error(transparent)]
    Config(#[from] config::ConfigError),
    #[error("{0}")]
    Other(String),
}

impl From<x11rb::errors::ConnectionError> for DaemonError {
    fn from(e: x11rb::errors::ConnectionError) -> DaemonError {
        DaemonError::X11(e.into())
    }
}

enum Msg {
    Ipc(Request, Sender<Response>),
    Translated(u64, Box<Result<Translation, String>>),
    SpeechFailed(String),
    Recognized(u64, Result<String, String>),
    Anki(u64, i64, crate::anki::SyncReport),
    SelectTick,
}

#[derive(Default)]
struct AnkiQueue {
    running: bool,
    next: Option<(u64, i64)>,
}

struct OcrSession {
    overlay: Overlay,
    capture: Capture,
    press: Option<(i16, i16)>,
    drag_to: Option<(i16, i16)>,
    reply: Option<Sender<Response>>,
}

struct Waker {
    conn: Arc<RustConnection>,
    window: Window,
    atom: u32,
}

impl Waker {
    fn wake(&self) {
        let ev = ClientMessageEvent::new(32, self.window, self.atom, [0u32; 5]);
        let _ = self.conn.send_event(false, self.window, EventMask::NO_EVENT, ev);
        let _ = self.conn.flush();
    }
}

struct Settings {
    config: Config,
    theme: Theme,
    bindings: Bindings,
    chain: Arc<Chain>,
    speaker: Speaker,
}

struct Daemon {
    conn: Arc<RustConnection>,
    screen: usize,
    root: Window,
    atoms: Atoms,
    control: Window,
    window: PopupWindow,
    clipboard: Clipboard,
    keymap: Keymap,
    settings: Settings,
    config_path: PathBuf,
    store: Option<Store>,
    renderer: Renderer,
    controller: Controller,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    waker: Arc<Waker>,
    pending: VecDeque<Event>,
    frame: Option<Frame>,
    anchor: (i16, i16),
    monitor: Monitor,
    rounded: bool,
    speaking: Option<u64>,
    anki_queue: Arc<Mutex<AnkiQueue>>,
    motion: Motion,
    monitors: Vec<Monitor>,
    pointer_moved: bool,
    raw_motion: bool,
    ocr: Option<OcrSession>,
    select_on: bool,
    peek: bool,
    debounce: Debounce,
}

fn load_settings(conn: &RustConnection, root: Window, atoms: &Atoms, path: &Path, tx: &Sender<Msg>, waker: &Arc<Waker>) -> Result<Settings, DaemonError> {
    let env_lang = std::env::var("LANG").ok();
    let config = config::load(path, env_lang.as_deref())?;
    let theme = theme::load(&config, &x11::resource_text(conn, root, atoms));
    let bindings = Bindings::from_config(&config.keys).map_err(DaemonError::Other)?;
    for w in bindings.warnings() {
        eprintln!("pock: warning: {w}");
    }
    let chain = Arc::new(engine::build_chain(&config.engines, None)?);
    let mut speaker = Speaker::new(config.speech.provider, Duration::from_millis(config.engines.timeout_ms)).with_url(config.speech.google_url.clone());
    let speech_tx = tx.clone();
    let speech_waker = waker.clone();
    speaker.on_error(move |e| {
        if speech_tx.send(Msg::SpeechFailed(e.to_string())).is_ok() {
            speech_waker.wake();
        }
    });
    Ok(Settings { config, theme, bindings, chain, speaker })
}

pub fn run(config_path: &Path, socket: &Path) -> Result<(), DaemonError> {
    let (conn, screen) = x11rb::connect(None).map_err(X11Error::from)?;
    let conn = Arc::new(conn);
    let root = conn.setup().roots[screen].root;
    let atoms = Atoms::new(conn.as_ref()).map_err(X11Error::from)?.reply().map_err(X11Error::from)?;
    if !x11::use_xkb(conn.as_ref()).unwrap_or(false) {
        eprintln!("pock: warning: no XKB, typing in a second keyboard layout will give first layout letters");
    } else if let Err(e) = x11::watch_keymap(conn.as_ref()) {
        eprintln!("pock: warning: keyboard layout changes will need a restart: {e}");
    }
    let control = x11::create_control_window(conn.as_ref(), screen)?;
    let (tx, rx) = channel();
    let waker = Arc::new(Waker { conn: conn.clone(), window: control, atom: atoms._POCK_WAKE });
    let settings = load_settings(&conn, root, &atoms, config_path, &tx, &waker)?;
    let store = match Store::open(&config::history_path()) {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!("pock: warning: {e}");
            None
        }
    };
    let keymap = Keymap::load(conn.as_ref())?;
    let window = PopupWindow::create(conn.as_ref(), screen, true, &atoms)?;
    if let Err(e) = x11::select_raw_buttons(conn.as_ref(), root) {
        eprintln!("pock: warning: clicks outside the popup will not close it: {e}");
    }
    if let Err(e) = x11::watch_primary(conn.as_ref(), control, &atoms) {
        eprintln!("pock: warning: translate on select needs the XFixes extension: {e}");
    }
    let (tick_tx, tick_waker) = (tx.clone(), waker.clone());
    let debounce = Debounce::spawn(move || {
        if tick_tx.send(Msg::SelectTick).is_ok() {
            tick_waker.wake();
        }
    });
    let renderer = Renderer::new();

    let server = Server::bind(socket)?;
    let ipc_tx = tx.clone();
    let ipc_waker = waker.clone();
    let _guard = server.spawn(move |req| {
        if req == Request::Ping {
            return Response::ok();
        }
        let waits = matches!(req, Request::Ocr { print: true } | Request::Window { print: true });
        let (reply_tx, reply_rx) = channel();
        if ipc_tx.send(Msg::Ipc(req, reply_tx)).is_err() {
            return Response::error("daemon is shutting down");
        }
        ipc_waker.wake();
        let answer = if waits { reply_rx.recv().ok() } else { reply_rx.recv_timeout(Duration::from_secs(10)).ok() };
        answer.unwrap_or_else(|| Response::error("daemon did not answer"))
    });

    let select_on = settings.config.select.enabled;
    let mut daemon = Daemon {
        conn,
        screen,
        root,
        atoms,
        control,
        window,
        clipboard: Clipboard::default(),
        keymap,
        settings,
        config_path: config_path.to_path_buf(),
        store,
        renderer,
        controller: Controller::default(),
        tx,
        rx,
        waker,
        pending: VecDeque::new(),
        frame: None,
        anchor: (0, 0),
        monitor: Monitor { x: 0, y: 0, w: 1920, h: 1080 },
        rounded: false,
        speaking: None,
        anki_queue: Arc::default(),
        motion: Motion::default(),
        monitors: Vec::new(),
        pointer_moved: false,
        raw_motion: false,
        ocr: None,
        select_on,
        peek: false,
        debounce,
    };
    daemon.event_loop()
}

impl Daemon {
    fn event_loop(&mut self) -> Result<(), DaemonError> {
        loop {
            if self.drain_messages()? {
                return Ok(());
            }
            let ev = self.conn.wait_for_event()?;
            self.handle_event(ev)?;
            loop {
                if let Some(ev) = self.pending.pop_front() {
                    self.handle_event(ev)?;
                } else if let Some(ev) = self.conn.poll_for_event()? {
                    self.handle_event(ev)?;
                } else {
                    break;
                }
            }
            if std::mem::take(&mut self.pointer_moved)
                && let Err(e) = self.track()
            {
                eprintln!("pock: {e}");
            }
            self.update_box();
        }
    }

    fn drain_messages(&mut self) -> Result<bool, DaemonError> {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Ipc(Request::Ocr { print }, reply) => self.start_ocr(Some(reply), print),
                Msg::Ipc(Request::Window { print }, reply) => self.read_window(Some(reply), print),
                Msg::Ipc(req, reply) => {
                    let quit = req == Request::Quit;
                    if quit && self.ocr.is_some() {
                        self.cancel_ocr(CANCELLED);
                    }
                    let response = self.handle_request(req);
                    let _ = reply.send(response);
                    if quit {
                        return Ok(true);
                    }
                }
                Msg::Translated(id, result) => {
                    let effects = self.controller.translated(id, *result);
                    self.run(effects);
                }
                Msg::Recognized(id, result) => {
                    let effects = self.controller.recognized(id, result);
                    self.run(effects);
                }
                Msg::Anki(id, row, report) => {
                    if let Some(message) = crate::anki::star_notice(&report, row) {
                        let effects = self.controller.notice(id, &message);
                        self.run(effects);
                    }
                }
                Msg::SpeechFailed(message) => {
                    if let Some(id) = self.speaking {
                        let effects = self.controller.notice(id, &message);
                        self.run(effects);
                    }
                }
                Msg::SelectTick => self.select_tick(),
            }
            while let Some(ev) = self.pending.pop_front() {
                self.handle_event(ev)?;
            }
        }
        Ok(false)
    }

    fn handle_request(&mut self, req: Request) -> Response {
        match req {
            Request::Ping | Request::Quit => Response::ok(),
            Request::Reload => match load_settings(&self.conn, self.root, &self.atoms, &self.config_path, &self.tx, &self.waker) {
                Ok(s) => {
                    self.settings.speaker.stop();
                    if s.config.select.enabled != self.settings.config.select.enabled {
                        self.select_on = s.config.select.enabled;
                    }
                    self.settings = s;
                    match self.redraw() {
                        Ok(()) => Response::ok(),
                        Err(e) => Response::error(e.to_string()),
                    }
                }
                Err(e) => Response::error(e.to_string()),
            },
            Request::Ocr { .. } | Request::Window { .. } => Response::error("bad request"),
            Request::Select { on } => {
                self.select_on = on.unwrap_or(!self.select_on);
                Response::text(if self.select_on { "on" } else { "off" })
            }
            Request::Popup { text, target } => match self.open(text, target) {
                Ok(()) => Response::ok(),
                Err(e) => Response::error(e.to_string()),
            },
        }
    }

    fn open(&mut self, text: Option<String>, target: Option<String>) -> Result<(), DaemonError> {
        if self.ocr.is_some() {
            self.cancel_ocr(CANCELLED);
        }
        let anchor = x11::pointer(self.conn.as_ref(), self.root)?;
        self.place_at(anchor)?;
        let text = match text {
            Some(t) => Some(t),
            None => self.read_selection_text()?,
        };
        let effects = self.controller.open_to(text, target);
        self.show_popup(effects)
    }

    fn place_at(&mut self, anchor: (i16, i16)) -> Result<(), DaemonError> {
        self.anchor = anchor;
        self.monitors = x11::monitors(self.conn.as_ref(), self.root)?;
        self.monitor = x11::monitor_at(&self.monitors, self.anchor);
        self.rounded = self.window.is_argb() && x11::compositor_running(self.conn.as_ref(), self.screen).unwrap_or(false);
        self.motion.reset();
        Ok(())
    }

    fn show_popup(&mut self, effects: Vec<Effect>) -> Result<(), DaemonError> {
        self.run(effects);
        self.take_keyboard()
    }

    fn take_keyboard(&mut self) -> Result<(), DaemonError> {
        self.peek = false;
        if self.window.is_visible() && !x11::grab_keyboard(self.conn.as_ref(), self.window.id, GRAB_ATTEMPTS)? {
            eprintln!("pock: warning: could not grab the keyboard, use the mouse to close the popup");
        }
        Ok(())
    }

    fn select_tick(&mut self) {
        if !self.select_on || self.ocr.is_some() || (self.window.is_visible() && !self.peek) {
            return;
        }
        match x11::buttons_held(self.conn.as_ref(), self.root) {
            Ok(true) => self.debounce.at(Instant::now() + HELD_RECHECK),
            Ok(false) => {
                if let Err(e) = self.peek_selection() {
                    eprintln!("pock: {e}");
                }
            }
            Err(e) => eprintln!("pock: {e}"),
        }
    }

    fn peek_selection(&mut self) -> Result<(), DaemonError> {
        let classes = x11::focused_classes(self.conn.as_ref(), self.root, &self.atoms).unwrap_or_default();
        if select::ignored(&classes, &self.settings.config.select.ignore) {
            return Ok(());
        }
        let mut events = Vec::new();
        let text = x11::read_selection(self.conn.as_ref(), self.control, &self.atoms, Which::Primary, SELECTION_TIMEOUT, MAX_INPUT_BYTES, &mut events);
        self.pending.extend(events);
        let showing = self.controller.popup().filter(|_| self.window.is_visible()).map(|p| p.source_text.as_str());
        let Some(text) = text?.and_then(|t| select::wanted(&t, self.settings.config.select.max_chars, showing)) else { return Ok(()) };
        let anchor = x11::pointer(self.conn.as_ref(), self.root)?;
        self.place_at(anchor)?;
        let effects = self.controller.open(Some(text));
        self.run(effects);
        self.controller.pin();
        self.peek = true;
        Ok(())
    }

    fn start_ocr(&mut self, reply: Option<Sender<Response>>, print: bool) {
        if self.ocr.is_some() {
            if let Some(r) = reply {
                let _ = r.send(if print { Response::error("the screen is already frozen") } else { Response::ok() });
            }
            return;
        }
        let effects = self.controller.dismiss();
        self.run(effects);
        let opened = overlay::capture_root(self.conn.as_ref(), self.root)
            .and_then(|capture| Overlay::open(self.conn.as_ref(), self.screen, &capture, self.settings.theme.accent).map(|o| (o, capture)));
        let reply = match reply {
            Some(r) if !print => {
                let _ = r.send(Response::ok());
                None
            }
            other => other,
        };
        match opened {
            Ok((overlay, capture)) => self.ocr = Some(OcrSession { overlay, capture, press: None, drag_to: None, reply }),
            Err(e) => self.ocr_failed(reply, e.to_string()),
        }
    }

    fn ocr_failed(&mut self, reply: Option<Sender<Response>>, message: String) {
        if let Some(r) = reply {
            let _ = r.send(Response::error(message));
            return;
        }
        if message == CANCELLED {
            return;
        }
        let shown = x11::pointer(self.conn.as_ref(), self.root).map_err(DaemonError::from).and_then(|p| {
            self.place_at(p)?;
            let mut effects = self.controller.reading();
            if let Some(id) = self.controller.current_id() {
                effects.extend(self.controller.recognized(id, Err(message.clone())));
            }
            self.show_popup(effects)
        });
        if let Err(e) = shown {
            eprintln!("pock: {message}: {e}");
        }
    }

    fn cancel_ocr(&mut self, message: &str) {
        let Some(s) = self.ocr.take() else { return };
        if let Err(e) = s.overlay.close(self.conn.as_ref()) {
            eprintln!("pock: {e}");
        }
        self.ocr_failed(s.reply, message.to_string());
    }

    fn update_box(&mut self) {
        let Some(s) = self.ocr.as_mut() else { return };
        let (Some(press), Some(to)) = (s.press, s.drag_to.take()) else { return };
        let region = match overlay::gesture(press, to) {
            Gesture::Box(r) => Some(r),
            Gesture::Line(_) => None,
        };
        if let Err(e) = s.overlay.show_box(self.conn.as_ref(), region) {
            self.cancel_ocr(&e.to_string());
        }
    }

    fn finish_ocr(&mut self, release: (i16, i16)) {
        let Some(s) = self.ocr.take() else { return };
        let OcrSession { overlay, capture, press, reply, .. } = s;
        if let Err(e) = overlay.close(self.conn.as_ref()) {
            eprintln!("pock: {e}");
        }
        let monitors = x11::monitors(self.conn.as_ref(), self.root).unwrap_or_default();
        let (region, click) = match overlay::gesture(press.unwrap_or(release), release) {
            Gesture::Line(p) => {
                let (band, at) = ocr::line_target(p, &monitors);
                (band, Some(at))
            }
            Gesture::Box(r) if r.h < MIN_BOX_HEIGHT => {
                let centre = ((r.x + r.w as i32 / 2) as i16, (r.y + r.h as i32 / 2) as i16);
                let (band, at) = ocr::line_target(centre, &monitors);
                (band, Some(at))
            }
            Gesture::Box(r) => (r, None),
        };
        self.recognise(capture, region, click, reply, release);
    }

    fn read_window(&mut self, reply: Option<Sender<Response>>, print: bool) {
        let reply = match reply {
            Some(r) if !print => {
                let _ = r.send(Response::ok());
                None
            }
            other => other,
        };
        if self.ocr.is_some() {
            return self.ocr_failed(reply, "the screen is already frozen".to_string());
        }
        if self.window.is_visible() {
            let effects = self.controller.dismiss();
            self.run(effects);
            std::thread::sleep(UNCOVER);
        }
        match self.window_capture() {
            Ok((capture, region, pointer)) => self.recognise(capture, region, None, reply, pointer),
            Err(e) => self.ocr_failed(reply, e.to_string()),
        }
    }

    fn window_capture(&mut self) -> Result<(Capture, Region, (i16, i16)), DaemonError> {
        let conn = self.conn.as_ref();
        let window = x11::target_window(conn, self.root, &self.atoms)?.ok_or_else(|| DaemonError::Other(NO_WINDOW.to_string()))?;
        let (x, y, w, h) = x11::window_rect(conn, window, self.root)?;
        let capture = overlay::capture_root(conn, self.root)?;
        let (x0, y0) = (x.max(0), y.max(0));
        let (x1, y1) = ((x + w as i32).min(capture.width as i32), (y + h as i32).min(capture.height as i32));
        if x1 <= x0 || y1 <= y0 {
            return Err(DaemonError::Other(NO_WINDOW.to_string()));
        }
        let pointer = x11::pointer(conn, self.root)?;
        Ok((capture, Region { x: x0, y: y0, w: (x1 - x0) as u32, h: (y1 - y0) as u32 }, pointer))
    }

    fn recognise(&mut self, capture: Capture, region: Region, click: Option<(i32, i32)>, reply: Option<Sender<Response>>, at: (i16, i16)) {
        let cfg = self.settings.config.ocr.clone();
        match reply {
            Some(r) => {
                std::thread::spawn(move || {
                    let answer = match read_region(&capture, region, click, &cfg) {
                        Ok(text) if text.trim().is_empty() => Response::error(NO_TEXT),
                        Ok(text) => Response::text(text.trim()),
                        Err(e) => Response::error(e),
                    };
                    let _ = r.send(answer);
                });
            }
            None => {
                let shown = self.place_at(at).and_then(|()| {
                    let effects = self.controller.reading();
                    self.show_popup(effects)
                });
                if let Err(e) = shown {
                    eprintln!("pock: {e}");
                }
                let Some(id) = self.controller.current_id() else { return };
                let (tx, waker) = (self.tx.clone(), self.waker.clone());
                std::thread::spawn(move || {
                    let result = read_region(&capture, region, click, &cfg);
                    if tx.send(Msg::Recognized(id, result)).is_ok() {
                        waker.wake();
                    }
                });
            }
        }
    }

    fn overlay_event(&mut self, ev: &Event) -> bool {
        let Some(s) = self.ocr.as_mut() else { return false };
        let id = s.overlay.id;
        match ev {
            Event::ButtonPress(b) if b.event == id => {
                match b.detail {
                    1 => s.press = Some((b.root_x, b.root_y)),
                    3 => self.cancel_ocr(CANCELLED),
                    _ => {}
                }
                true
            }
            Event::MotionNotify(m) if m.event == id => {
                if s.press.is_some() {
                    s.drag_to = Some((m.root_x, m.root_y));
                }
                true
            }
            Event::ButtonRelease(b) if b.event == id => {
                if b.detail == 1 && s.press.is_some() {
                    self.finish_ocr((b.root_x, b.root_y));
                }
                true
            }
            Event::KeyPress(k) if k.event == id => {
                if self.keymap.keysym(k.detail, false, 0) == x11::XK_ESCAPE {
                    self.cancel_ocr(CANCELLED);
                }
                true
            }
            Event::KeyRelease(_) | Event::EnterNotify(_) | Event::LeaveNotify(_) => true,
            _ => false,
        }
    }

    fn read_selection_text(&mut self) -> Result<Option<String>, DaemonError> {
        let mut events = Vec::new();
        let text = x11::read_text(self.conn.as_ref(), self.control, &self.atoms, SELECTION_TIMEOUT, MAX_INPUT_BYTES, &mut events);
        self.pending.extend(events);
        let text = text?.filter(|t| !t.trim().is_empty());
        Ok(text.or_else(|| self.clipboard.text().map(str::to_string)))
    }

    fn run(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            if let Err(e) = self.apply(effect) {
                eprintln!("pock: {e}");
            }
        }
    }

    fn apply(&mut self, effect: Effect) -> Result<(), DaemonError> {
        match effect {
            Effect::Translate { id, text, source, target } => {
                if self.settings.config.history.enabled
                    && let Some(store) = &self.store
                    && let Some(t) = route::saved(store, &text, source.as_deref(), target.as_deref(), &self.settings.config.languages)
                {
                    if self.tx.send(Msg::Translated(id, Box::new(Ok(t)))).is_ok() {
                        self.waker.wake();
                    }
                    return Ok(());
                }
                self.apply(Effect::Refresh { id, text, source, target })?;
            }
            Effect::Refresh { id, text, source, target } => {
                let chain = self.settings.chain.clone();
                let langs = self.settings.config.languages.clone();
                let tx = self.tx.clone();
                let waker = self.waker.clone();
                std::thread::spawn(move || {
                    let result = route::translate_routed(&chain, &text, source.as_deref(), target.as_deref(), &langs).map_err(|e| {
                        eprintln!("pock: {e}");
                        e.summary()
                    });
                    if tx.send(Msg::Translated(id, Box::new(result))).is_ok() {
                        waker.wake();
                    }
                });
            }
            Effect::Star { translation, on } => {
                let (starred, notice) = crate::history::star(self.store.as_ref(), self.settings.config.history.enabled, &translation, on);
                let effects = self.controller.set_starred(starred, Some(&notice));
                self.run(effects);
                if on
                    && starred
                    && self.settings.config.anki.enabled
                    && let Some(store) = &self.store
                    && let Ok(Some(entry)) = store.find_exact(&translation.source_text, &translation.source_lang, &translation.target_lang)
                {
                    self.send_to_anki(entry.id);
                }
            }
            Effect::Record(t, origin) => {
                if self.settings.config.history.enabled
                    && let Some(store) = &self.store
                {
                    let id = store.record(&t, origin, crate::history::now()).map_err(|e| DaemonError::Other(e.to_string()))?;
                    let starred = store.get(id).ok().flatten().is_some_and(|e| e.starred);
                    let effects = self.controller.set_starred(starred, None);
                    self.run(effects);
                }
            }
            Effect::Copy(text) => self.clipboard.take(self.conn.as_ref(), self.control, &self.atoms, text)?,
            Effect::Speak { text, lang } => {
                if self.settings.speaker.is_playing() {
                    self.settings.speaker.stop();
                } else {
                    self.speaking = self.controller.current_id();
                    if let Err(e) = self.settings.speaker.speak(&text, &lang)
                        && let Some(id) = self.speaking
                    {
                        let effects = self.controller.notice(id, &e.to_string());
                        self.run(effects);
                    }
                }
            }
            Effect::Close => {
                self.peek = false;
                self.window.hide(self.conn.as_ref())?;
                x11::ungrab_keyboard(self.conn.as_ref())?;
                self.frame = None;
                self.motion.reset();
                self.set_raw_motion(false);
            }
            Effect::Redraw => self.redraw()?,
        }
        Ok(())
    }

    fn send_to_anki(&self, row: i64) {
        let Some(popup) = self.controller.current_id() else { return };
        {
            let mut q = self.anki_queue.lock().unwrap_or_else(|e| e.into_inner());
            q.next = Some((popup, row));
            if q.running {
                return;
            }
            q.running = true;
        }
        let queue = self.anki_queue.clone();
        let config = self.settings.config.clone();
        let tx = self.tx.clone();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            loop {
                let Some((popup, row)) = ({
                    let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                    let next = q.next.take();
                    if next.is_none() {
                        q.running = false;
                    }
                    next
                }) else {
                    return;
                };
                let report = crate::anki::send_starred(&config, row);
                if tx.send(Msg::Anki(popup, row, report)).is_ok() {
                    waker.wake();
                }
            }
        });
    }

    fn redraw(&mut self) -> Result<(), DaemonError> {
        let Some(popup) = self.controller.popup() else { return Ok(()) };
        let cfg = &self.settings.config;
        self.monitor = self.motion.monitor(popup.pinned, self.anchor, self.monitor, &self.monitors);
        let max_h = (self.monitor.h as f32 * cfg.popup.max_height_ratio).max(120.0) as u32;
        let frame = self.renderer.render(popup, &self.settings.theme, &cfg.popup, &cfg.keys, max_h, self.rounded);
        let (w, h) = (frame.pixmap.width() as u16, frame.pixmap.height() as u16);
        let (cx, cy, _, _) = self.window.rect();
        let (x, y) = self.motion.target(popup.pinned, self.anchor, (cx, cy), (w, h), &self.monitor, GAP);
        self.window.show(self.conn.as_ref(), x, y, w, h)?;
        self.window.present(self.conn.as_ref(), &to_bgra(&frame.pixmap), w, h)?;
        self.frame = Some(frame);
        self.set_raw_motion(true);
        Ok(())
    }

    fn set_raw_motion(&mut self, on: bool) {
        if self.raw_motion == on {
            return;
        }
        match x11::set_raw_motion(self.conn.as_ref(), self.root, on) {
            Ok(()) => self.raw_motion = on,
            Err(e) => eprintln!("pock: warning: cannot follow the pointer: {e}"),
        }
    }

    fn track(&mut self) -> Result<(), DaemonError> {
        if !self.window.is_visible() {
            return Ok(());
        }
        let pointer = x11::pointer(self.conn.as_ref(), self.root)?;
        self.track_to(pointer)
    }

    fn track_to(&mut self, pointer: (i16, i16)) -> Result<(), DaemonError> {
        let Some(pinned) = self.controller.popup().map(|p| p.pinned) else { return Ok(()) };
        self.anchor = pointer;
        if self.motion.dragging() {
            self.motion.drag(self.anchor);
        }
        if self.motion.monitor(pinned, self.anchor, self.monitor, &self.monitors) != self.monitor {
            return self.redraw();
        }
        let (x, y, w, h) = self.window.rect();
        let (nx, ny) = self.motion.target(pinned, self.anchor, (x, y), (w, h), &self.monitor, GAP);
        self.window.move_to(self.conn.as_ref(), nx, ny)?;
        Ok(())
    }

    fn max_scroll(&self) -> f32 {
        self.frame.as_ref().map_or(0.0, |f| f.max_scroll)
    }

    fn act(&mut self, action: Action) {
        let effects = match action {
            Action::ScrollUp => self.controller.scroll_by(-SCROLL_STEP, self.max_scroll()),
            Action::ScrollDown => self.controller.scroll_by(SCROLL_STEP, self.max_scroll()),
            other => self.controller.action(other),
        };
        self.run(effects);
    }

    fn type_into(&mut self, editing: bool, input: PickerInput) {
        let effects = if editing { self.controller.edit_input(input) } else { self.controller.picker_input(input) };
        self.run(effects);
    }

    fn key_press(&mut self, k: &KeyPressEvent) {
        let mods = u16::from(k.state);
        let shift = mods & (x11::MOD_SHIFT | x11::MOD_LOCK) != 0;
        let sym = self.keymap.keysym(k.detail, shift, 0);
        let (picking, editing) = self.controller.popup().map_or((false, false), |p| (p.picker.is_some(), p.edit.is_some()));
        if (picking || editing)
            && let Some(chord) = x11::typing_chord(sym, mods)
        {
            if let TypingKey::Input(input) = chord {
                self.type_into(editing, input);
            }
            return;
        }
        match x11::classify(sym, mods, self.settings.bindings.popup_chord(), self.settings.bindings.ocr_chord()) {
            KeyIntent::Popup => {
                if let Err(e) = self.open(None, None) {
                    eprintln!("pock: {e}");
                }
            }
            KeyIntent::Ocr => self.start_ocr(None, false),
            KeyIntent::Foreign => {
                let effects = self.controller.dismiss();
                self.run(effects);
            }
            KeyIntent::Plain if picking || editing => {
                let text_sym = self.keymap.keysym(k.detail, shift, x11::event_group(mods));
                if let Some(input) = x11::typing_input(sym, text_sym) {
                    self.type_into(editing, input);
                }
            }
            KeyIntent::Plain => {
                if let Some(action) = self.settings.bindings.action(sym) {
                    self.act(action);
                }
            }
        }
    }

    fn handle_event(&mut self, ev: Event) -> Result<(), DaemonError> {
        if self.overlay_event(&ev) {
            return Ok(());
        }
        match ev {
            Event::SelectionRequest(r) => self.clipboard.handle_request(self.conn.as_ref(), &self.atoms, &r)?,
            Event::SelectionClear(c) => self.clipboard.handle_clear(&c),
            Event::MappingNotify(_) | Event::XkbNewKeyboardNotify(_) | Event::XkbMapNotify(_) => self.keymap = Keymap::load(self.conn.as_ref())?,
            Event::Expose(e) if e.window == self.window.id && e.count == 0 => {
                if let Some(f) = &self.frame {
                    let (w, h) = (f.pixmap.width() as u16, f.pixmap.height() as u16);
                    self.window.present(self.conn.as_ref(), &to_bgra(&f.pixmap), w, h)?;
                }
            }
            Event::KeyPress(k) if self.window.is_visible() => self.key_press(&k),
            Event::ButtonPress(b) if b.event == self.window.id && self.window.is_visible() => {
                if self.peek {
                    self.take_keyboard()?;
                }
                match b.detail {
                    4 => self.act(Action::ScrollUp),
                    5 => self.act(Action::ScrollDown),
                    1 => {
                        if let Some(action) = self.frame.as_ref().and_then(|f| hit(f, b.event_x as f32, b.event_y as f32)) {
                            self.act(action);
                        } else if let Some(pinned) = self.controller.popup().map(|p| p.pinned) {
                            let (x, y, _, _) = self.window.rect();
                            self.motion.press(pinned, (b.root_x, b.root_y), (x, y));
                        }
                    }
                    _ => {}
                }
            }
            Event::ButtonRelease(b) if b.event == self.window.id && b.detail == 1 => {
                if self.motion.dragging() && self.window.is_visible() {
                    self.track_to((b.root_x, b.root_y))?;
                }
                self.motion.release();
            }
            Event::XinputRawMotion(_) if self.window.is_visible() => self.pointer_moved = true,
            Event::XfixesSelectionNotify(n) if n.selection == self.atoms.PRIMARY && self.select_on => {
                self.debounce.at(Instant::now() + Duration::from_millis(self.settings.config.select.delay_ms));
            }
            Event::XinputRawKeyPress(r) if self.peek && self.window.is_visible() => {
                let sym = u8::try_from(r.detail).map_or(0, |code| self.keymap.keysym(code, false, 0));
                if !x11::is_modifier(sym) {
                    let effects = self.controller.dismiss();
                    self.run(effects);
                }
            }
            Event::XinputRawButtonPress(r) if self.window.is_visible() && (1..=3).contains(&r.detail) => {
                self.conn.get_input_focus()?.reply().map_err(X11Error::from)?;
                while let Some(ev) = self.conn.poll_for_event()? {
                    self.pending.push_back(ev);
                }
                let window = self.window.id;
                let inside = self.pending.iter().any(|e| matches!(e, Event::ButtonPress(b) if b.event == window && u32::from(b.detail) == r.detail));
                if !inside {
                    let effects = self.controller.dismiss();
                    self.run(effects);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn read_region(capture: &Capture, region: Region, click: Option<(i32, i32)>, cfg: &OcrConfig) -> Result<String, String> {
    let installed = ocr::available_languages().map_err(|e| e.to_string())?;
    let langs = ocr::choose_languages(&cfg.languages, &installed).map_err(|e| e.to_string())?;
    let screen = ocr::Screen { data: &capture.data, stride: capture.stride, size: (capture.width, capture.height) };
    let at = click.map(|(dx, dy)| (region.x + dx, region.y + dy));
    ocr::read_screen(&screen, region, at, cfg.scale, |r, psm| {
        let scale = ocr::effective_scale((r.w, r.h), cfg.scale);
        let Some(image) = ocr::crop_scaled(&capture.data, capture.stride, (capture.width, capture.height), r, scale) else {
            return Ok(Vec::new());
        };
        let png = image.encode_png().map_err(|e| e.to_string())?;
        ocr::recognise(&png, &langs, psm).map_err(|e| e.to_string())
    })
}
