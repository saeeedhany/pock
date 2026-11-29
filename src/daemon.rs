use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt as _, EventMask, Window};
use x11rb::rust_connection::RustConnection;

use crate::app::MAX_INPUT_BYTES;
use crate::config::{self, Config};
use crate::engine::{self, Chain};
use crate::history::{Origin, Store};
use crate::ipc::{Request, Response, Server};
use crate::model::Translation;
use crate::popup::render::{Frame, Renderer, hit, to_bgra};
use crate::popup::motion::Motion;
use crate::popup::{Action, Controller, Effect, PickerInput, SCROLL_STEP};
use crate::route;
use crate::speech::Speaker;
use crate::theme::{self, Theme};
use crate::x11::{self, Atoms, Bindings, Clipboard, KeyIntent, Keymap, Monitor, PopupWindow, Which, X11Error};

const SELECTION_TIMEOUT: Duration = Duration::from_millis(300);
const GRAB_ATTEMPTS: u32 = 40;
const GAP: i16 = 12;
const KEY_ESCAPE: u32 = 0xff1b;
const KEY_RETURN: u32 = 0xff0d;
const KEY_KP_ENTER: u32 = 0xff8d;
const KEY_BACKSPACE: u32 = 0xff08;
const KEY_UP: u32 = 0xff52;
const KEY_DOWN: u32 = 0xff54;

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
    motion: Motion,
    monitors: Vec<Monitor>,
    pointer_moved: bool,
    raw_motion: bool,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn load_settings(conn: &RustConnection, root: Window, atoms: &Atoms, path: &Path, tx: &Sender<Msg>, waker: &Arc<Waker>) -> Result<Settings, DaemonError> {
    let env_lang = std::env::var("LANG").ok();
    let config = config::load(path, env_lang.as_deref())?;
    let xres = theme::xresources(&x11::resource_text(conn, root, atoms));
    let wal = if config.theme.pywal {
        std::fs::read_to_string(theme::pywal_path()).ok().and_then(|j| theme::pywal(&j))
    } else {
        None
    };
    let theme = theme::resolve(&config.colors, &xres, wal.as_ref());
    let bindings = Bindings::from_config(&config.keys).map_err(DaemonError::Other)?;
    let chain = Arc::new(engine::build_chain(&config.engines, None)?);
    let mut speaker = Speaker::new(config.speech.provider, Duration::from_millis(config.engines.timeout_ms));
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
    let renderer = Renderer::new();

    let server = Server::bind(socket)?;
    let ipc_tx = tx.clone();
    let ipc_waker = waker.clone();
    let _guard = server.spawn(move |req| {
        if req == Request::Ping {
            return Response::ok();
        }
        let (reply_tx, reply_rx) = channel();
        if ipc_tx.send(Msg::Ipc(req, reply_tx)).is_err() {
            return Response::error("daemon is shutting down");
        }
        ipc_waker.wake();
        reply_rx.recv_timeout(Duration::from_secs(10)).unwrap_or_else(|_| Response::error("daemon did not answer"))
    });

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
        motion: Motion::default(),
        monitors: Vec::new(),
        pointer_moved: false,
        raw_motion: false,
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
        }
    }

    fn drain_messages(&mut self) -> Result<bool, DaemonError> {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Ipc(req, reply) => {
                    let quit = req == Request::Quit;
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
                Msg::SpeechFailed(message) => {
                    if let Some(id) = self.speaking {
                        let effects = self.controller.notice(id, &message);
                        self.run(effects);
                    }
                }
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
                    self.settings = s;
                    Response::ok()
                }
                Err(e) => Response::error(e.to_string()),
            },
            Request::Popup { text } => match self.open(text) {
                Ok(()) => Response::ok(),
                Err(e) => Response::error(e.to_string()),
            },
        }
    }

    fn open(&mut self, text: Option<String>) -> Result<(), DaemonError> {
        self.anchor = x11::pointer(self.conn.as_ref(), self.root)?;
        self.monitors = x11::monitors(self.conn.as_ref(), self.root)?;
        self.monitor = x11::monitor_at(&self.monitors, self.anchor);
        self.rounded = self.window.is_argb() && x11::compositor_running(self.conn.as_ref(), self.screen).unwrap_or(false);
        let text = match text {
            Some(t) => Some(t),
            None => self.read_selection_text()?,
        };
        self.motion.reset();
        let effects = self.controller.open(text);
        self.run(effects);
        if self.window.is_visible() && !x11::grab_keyboard(self.conn.as_ref(), self.window.id, GRAB_ATTEMPTS)? {
            eprintln!("pock: warning: could not grab the keyboard, use the mouse to close the popup");
        }
        Ok(())
    }

    fn read_selection_text(&mut self) -> Result<Option<String>, DaemonError> {
        let mut events = Vec::new();
        let primary = x11::read_selection(self.conn.as_ref(), self.control, &self.atoms, Which::Primary, SELECTION_TIMEOUT, MAX_INPUT_BYTES, &mut events);
        self.pending.extend(events.drain(..));
        let primary = primary?;
        if primary.as_deref().is_some_and(|t| !t.trim().is_empty()) {
            return Ok(primary);
        }
        let owner = self.conn.get_selection_owner(self.atoms.CLIPBOARD)?.reply().map_err(X11Error::from)?.owner;
        if owner == self.control {
            return Ok(self.clipboard.text().map(str::to_string));
        }
        let clipboard = x11::read_selection(self.conn.as_ref(), self.control, &self.atoms, Which::Clipboard, SELECTION_TIMEOUT, MAX_INPUT_BYTES, &mut events);
        self.pending.extend(events);
        Ok(clipboard?)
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
                let chain = self.settings.chain.clone();
                let langs = self.settings.config.languages.clone();
                let tx = self.tx.clone();
                let waker = self.waker.clone();
                std::thread::spawn(move || {
                    let result = route::translate_routed(&chain, &text, source.as_deref(), target.as_deref(), &langs).map_err(|e| e.to_string());
                    if tx.send(Msg::Translated(id, Box::new(result))).is_ok() {
                        waker.wake();
                    }
                });
            }
            Effect::Record(t) => {
                if self.settings.config.history.enabled
                    && let Some(store) = &self.store
                {
                    store.record(&t, Origin::Popup, now()).map_err(|e| DaemonError::Other(e.to_string()))?;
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

    fn handle_event(&mut self, ev: Event) -> Result<(), DaemonError> {
        match ev {
            Event::SelectionRequest(r) => self.clipboard.handle_request(self.conn.as_ref(), &self.atoms, &r)?,
            Event::SelectionClear(c) => self.clipboard.handle_clear(&c),
            Event::MappingNotify(_) => self.keymap = Keymap::load(self.conn.as_ref())?,
            Event::Expose(e) if e.window == self.window.id && e.count == 0 => {
                if let Some(f) = &self.frame {
                    let (w, h) = (f.pixmap.width() as u16, f.pixmap.height() as u16);
                    self.window.present(self.conn.as_ref(), &to_bgra(&f.pixmap), w, h)?;
                }
            }
            Event::KeyPress(k) if self.window.is_visible() => {
                let mods = u16::from(k.state);
                let shift = mods & (x11::MOD_SHIFT | x11::MOD_LOCK) != 0;
                let sym = self.keymap.keysym(k.detail, shift, 0);
                match x11::classify(sym, mods, self.settings.bindings.popup_chord(), self.settings.bindings.ocr_chord()) {
                    KeyIntent::Popup => {
                        if let Err(e) = self.open(None) {
                            eprintln!("pock: {e}");
                        }
                        return Ok(());
                    }
                    KeyIntent::Foreign | KeyIntent::Ocr => {
                        let effects = self.controller.dismiss();
                        self.run(effects);
                        return Ok(());
                    }
                    KeyIntent::Plain => {}
                }
                if self.controller.popup().is_some_and(|p| p.picker.is_some()) {
                    let input = match sym {
                        KEY_ESCAPE => Some(PickerInput::Cancel),
                        KEY_RETURN | KEY_KP_ENTER => Some(PickerInput::Enter),
                        KEY_BACKSPACE => Some(PickerInput::Backspace),
                        KEY_UP => Some(PickerInput::Up),
                        KEY_DOWN => Some(PickerInput::Down),
                        other => x11::keysym_char(other).map(PickerInput::Char),
                    };
                    if let Some(input) = input {
                        let effects = self.controller.picker_input(input);
                        self.run(effects);
                    }
                } else if let Some(action) = self.settings.bindings.action(sym) {
                    self.act(action);
                }
            }
            Event::ButtonPress(b) if b.event == self.window.id && self.window.is_visible() => match b.detail {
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
            },
            Event::ButtonRelease(b) if b.event == self.window.id && b.detail == 1 => {
                if self.motion.dragging() && self.window.is_visible() {
                    self.track_to((b.root_x, b.root_y))?;
                }
                self.motion.release();
            }
            Event::XinputRawMotion(_) if self.window.is_visible() => self.pointer_moved = true,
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
