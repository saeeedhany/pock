use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt as _, EventMask, Window};
use x11rb::rust_connection::RustConnection;

use crate::app::MAX_INPUT_BYTES;
use crate::desktop::{Capture, Desktop, DesktopError, Input, Monitor, Waker};
use crate::keys::{MOD_LOCK, MOD_SHIFT, XK_ESCAPE};
use crate::ocr::Region;
use crate::theme::Color;
use crate::x11::overlay::{self, Overlay};
use crate::x11::{self, Atoms, Clipboard, Keymap, PopupWindow, Which, X11Error};

const SELECTION_TIMEOUT: Duration = Duration::from_millis(300);
const GRAB_ATTEMPTS: u32 = 40;

impl From<X11Error> for DesktopError {
    fn from(e: X11Error) -> DesktopError {
        DesktopError(e.to_string())
    }
}

impl From<x11rb::errors::ConnectionError> for DesktopError {
    fn from(e: x11rb::errors::ConnectionError) -> DesktopError {
        X11Error::from(e).into()
    }
}

pub struct X11Desktop {
    conn: Arc<RustConnection>,
    screen: usize,
    root: Window,
    atoms: Atoms,
    control: Window,
    window: PopupWindow,
    clipboard: Clipboard,
    keymap: Keymap,
    pending: VecDeque<Event>,
    shown: Option<(Vec<u8>, u16, u16)>,
    overlay: Option<Overlay>,
}

impl X11Desktop {
    pub fn connect() -> Result<X11Desktop, X11Error> {
        let (conn, screen) = x11rb::connect(None)?;
        let conn = Arc::new(conn);
        let root = conn.setup().roots[screen].root;
        let atoms = Atoms::new(conn.as_ref())?.reply()?;
        if !x11::use_xkb(conn.as_ref()).unwrap_or(false) {
            eprintln!("pock: warning: no XKB, typing in a second keyboard layout will give first layout letters");
        } else if let Err(e) = x11::watch_keymap(conn.as_ref()) {
            eprintln!("pock: warning: keyboard layout changes will need a restart: {e}");
        }
        let control = x11::create_control_window(conn.as_ref(), screen)?;
        let keymap = Keymap::load(conn.as_ref())?;
        let window = PopupWindow::create(conn.as_ref(), screen, true, &atoms)?;
        if let Err(e) = x11::select_raw_buttons(conn.as_ref(), root) {
            eprintln!("pock: warning: clicks outside the popup will not close it: {e}");
        }
        if let Err(e) = x11::watch_primary(conn.as_ref(), control, &atoms) {
            eprintln!("pock: warning: translate on select needs the XFixes extension: {e}");
        }
        Ok(X11Desktop {
            conn,
            screen,
            root,
            atoms,
            control,
            window,
            clipboard: Clipboard::default(),
            keymap,
            pending: VecDeque::new(),
            shown: None,
            overlay: None,
        })
    }

    fn read(&mut self, which: Option<Which>) -> Result<Option<String>, DesktopError> {
        let mut events = Vec::new();
        let conn = self.conn.as_ref();
        let text = match which {
            Some(w) => x11::read_selection(conn, self.control, &self.atoms, w, SELECTION_TIMEOUT, MAX_INPUT_BYTES, &mut events),
            None => x11::read_text(conn, self.control, &self.atoms, SELECTION_TIMEOUT, MAX_INPUT_BYTES, &mut events),
        };
        self.pending.extend(events);
        Ok(text?)
    }

    fn overlay_input(&self, ev: &Event) -> Option<Option<Input>> {
        let id = self.overlay.as_ref()?.id;
        Some(match ev {
            Event::ButtonPress(b) if b.event == id => match b.detail {
                1 => Some(Input::OverlayPress { root: (b.root_x, b.root_y) }),
                3 => Some(Input::OverlayCancel),
                _ => None,
            },
            Event::MotionNotify(m) if m.event == id => Some(Input::OverlayMotion { root: (m.root_x, m.root_y) }),
            Event::ButtonRelease(b) if b.event == id => (b.detail == 1).then_some(Input::OverlayRelease { root: (b.root_x, b.root_y) }),
            Event::KeyPress(k) if k.event == id => (self.keymap.keysym(k.detail, false, 0) == XK_ESCAPE).then_some(Input::OverlayCancel),
            Event::KeyRelease(_) | Event::EnterNotify(_) | Event::LeaveNotify(_) => None,
            _ => return None,
        })
    }

    fn translate(&mut self, ev: Event) -> Result<Option<Input>, X11Error> {
        if let Some(input) = self.overlay_input(&ev) {
            return Ok(input);
        }
        let visible = self.window.is_visible();
        let popup = self.window.id;
        Ok(match ev {
            Event::SelectionRequest(r) => {
                self.clipboard.handle_request(self.conn.as_ref(), &self.atoms, &r)?;
                None
            }
            Event::SelectionClear(c) => {
                self.clipboard.handle_clear(&c);
                None
            }
            Event::MappingNotify(_) | Event::XkbNewKeyboardNotify(_) | Event::XkbMapNotify(_) => {
                self.keymap = Keymap::load(self.conn.as_ref())?;
                None
            }
            Event::Expose(e) if e.window == popup && e.count == 0 => {
                if let Some((bgra, w, h)) = &self.shown {
                    self.window.present(self.conn.as_ref(), bgra, *w, *h)?;
                }
                None
            }
            Event::KeyPress(k) if visible => {
                let mods = u16::from(k.state);
                let shift = mods & (MOD_SHIFT | MOD_LOCK) != 0;
                let sym = self.keymap.keysym(k.detail, shift, 0);
                let text_sym = self.keymap.keysym(k.detail, shift, x11::event_group(mods));
                Some(Input::Key { sym, text_sym, mods })
            }
            Event::ButtonPress(b) if b.event == popup && visible => {
                Some(Input::PopupPress { button: b.detail, at: (b.event_x as f32, b.event_y as f32), root: (b.root_x, b.root_y) })
            }
            Event::ButtonRelease(b) if b.event == popup && b.detail == 1 => Some(Input::PopupRelease { button: b.detail, root: (b.root_x, b.root_y) }),
            Event::XinputRawMotion(_) if visible => Some(Input::PointerMoved),
            Event::XfixesSelectionNotify(n) if n.selection == self.atoms.PRIMARY => Some(Input::SelectionChanged),
            Event::XinputRawKeyPress(r) if visible => Some(Input::AnyKey { sym: u8::try_from(r.detail).map_or(0, |code| self.keymap.keysym(code, false, 0)) }),
            Event::XinputRawButtonPress(r) if visible && (1..=3).contains(&r.detail) => {
                self.conn.get_input_focus()?.reply()?;
                while let Some(ev) = self.conn.poll_for_event()? {
                    self.pending.push_back(ev);
                }
                let inside = self.pending.iter().any(|e| matches!(e, Event::ButtonPress(b) if b.event == popup && u32::from(b.detail) == r.detail));
                (!inside).then_some(Input::ClickOutside)
            }
            _ => None,
        })
    }
}

impl Desktop for X11Desktop {
    fn waker(&self) -> Waker {
        let (conn, window, atom) = (self.conn.clone(), self.control, self.atoms._POCK_WAKE);
        Arc::new(move || {
            let ev = ClientMessageEvent::new(32, window, atom, [0u32; 5]);
            let _ = conn.send_event(false, window, EventMask::NO_EVENT, ev);
            let _ = conn.flush();
        })
    }

    fn wait(&mut self) -> Result<(), DesktopError> {
        if self.pending.is_empty() {
            let ev = self.conn.wait_for_event()?;
            self.pending.push_back(ev);
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Input>, DesktopError> {
        loop {
            let ev = match self.pending.pop_front() {
                Some(ev) => ev,
                None => match self.conn.poll_for_event()? {
                    Some(ev) => ev,
                    None => return Ok(None),
                },
            };
            if let Some(input) = self.translate(ev)? {
                return Ok(Some(input));
            }
        }
    }

    fn queued(&mut self) -> Result<Option<Input>, DesktopError> {
        while let Some(ev) = self.pending.pop_front() {
            if let Some(input) = self.translate(ev)? {
                return Ok(Some(input));
            }
        }
        Ok(None)
    }

    fn resources(&self) -> String {
        x11::resource_text(self.conn.as_ref(), self.root, &self.atoms)
    }

    fn pointer(&mut self) -> Result<(i16, i16), DesktopError> {
        Ok(x11::pointer(self.conn.as_ref(), self.root)?)
    }

    fn buttons_held(&self) -> Result<bool, DesktopError> {
        Ok(x11::buttons_held(self.conn.as_ref(), self.root)?)
    }

    fn monitors(&self) -> Result<Vec<Monitor>, DesktopError> {
        Ok(x11::monitors(self.conn.as_ref(), self.root)?)
    }

    fn rounded(&self) -> bool {
        self.window.is_argb() && x11::compositor_running(self.conn.as_ref(), self.screen).unwrap_or(false)
    }

    fn focused_classes(&self) -> Vec<String> {
        x11::focused_classes(self.conn.as_ref(), self.root, &self.atoms).unwrap_or_default()
    }

    fn focused_window(&self) -> Result<Option<Region>, DesktopError> {
        let conn = self.conn.as_ref();
        let Some(window) = x11::target_window(conn, self.root, &self.atoms)? else { return Ok(None) };
        let (x, y, w, h) = x11::window_rect(conn, window, self.root)?;
        Ok(Some(Region { x, y, w, h }))
    }

    fn selection(&mut self) -> Result<Option<String>, DesktopError> {
        self.read(None)
    }

    fn primary(&mut self) -> Result<Option<String>, DesktopError> {
        self.read(Some(Which::Primary))
    }

    fn copy(&mut self, text: String) -> Result<(), DesktopError> {
        Ok(self.clipboard.take(self.conn.as_ref(), self.control, &self.atoms, text)?)
    }

    fn copied(&self) -> Option<&str> {
        self.clipboard.text()
    }

    fn show(&mut self, x: i16, y: i16, w: u16, h: u16) -> Result<(), DesktopError> {
        Ok(self.window.show(self.conn.as_ref(), x, y, w, h)?)
    }

    fn move_to(&mut self, x: i16, y: i16) -> Result<(), DesktopError> {
        Ok(self.window.move_to(self.conn.as_ref(), x, y)?)
    }

    fn present(&mut self, bgra: Vec<u8>, w: u16, h: u16) -> Result<(), DesktopError> {
        self.window.present(self.conn.as_ref(), &bgra, w, h)?;
        self.shown = Some((bgra, w, h));
        Ok(())
    }

    fn hide(&mut self) -> Result<(), DesktopError> {
        self.window.hide(self.conn.as_ref())?;
        x11::ungrab_keyboard(self.conn.as_ref())?;
        self.shown = None;
        Ok(())
    }

    fn rect(&self) -> (i16, i16, u16, u16) {
        self.window.rect()
    }

    fn visible(&self) -> bool {
        self.window.is_visible()
    }

    fn grab_keyboard(&mut self) -> Result<bool, DesktopError> {
        Ok(x11::grab_keyboard(self.conn.as_ref(), self.window.id, GRAB_ATTEMPTS)?)
    }

    fn follow_pointer(&mut self, on: bool) -> Result<(), DesktopError> {
        Ok(x11::set_raw_motion(self.conn.as_ref(), self.root, on)?)
    }

    fn capture(&mut self) -> Result<Capture, DesktopError> {
        Ok(overlay::capture_root(self.conn.as_ref(), self.root)?)
    }

    fn open_overlay(&mut self, capture: &Capture, accent: Color) -> Result<(), DesktopError> {
        self.overlay = Some(Overlay::open(self.conn.as_ref(), self.screen, capture, accent)?);
        Ok(())
    }

    fn overlay_box(&mut self, region: Option<Region>) -> Result<(), DesktopError> {
        match self.overlay.as_mut() {
            Some(o) => Ok(o.show_box(self.conn.as_ref(), region)?),
            None => Ok(()),
        }
    }

    fn close_overlay(&mut self) -> Result<(), DesktopError> {
        match self.overlay.take() {
            Some(o) => Ok(o.close(self.conn.as_ref())?),
            None => Ok(()),
        }
    }
}
