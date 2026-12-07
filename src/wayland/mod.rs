pub mod capture;
mod ipc;
pub mod keyboard;

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure};
use smithay_client_toolkit::shm::slot::{Buffer, SlotPool};
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};
use wayland_client::backend::{ObjectData, WaylandError};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface};
use wayland_client::{Connection, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{self, WpCursorShapeDeviceV1};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1};
use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1;
use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_offer_v1::{self, ZwlrDataControlOfferV1};
use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1};
use wayland_protocols_wlr::screencopy::v1::client::zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1};
use wayland_protocols_wlr::screencopy::v1::client::zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1;

use crate::app::MAX_INPUT_BYTES;
use crate::desktop::{Capture, Desktop, DesktopError, Input, Monitor, Waker};
use crate::keys::XK_ESCAPE;
use crate::ocr::Region;
use crate::theme::Color;
use ipc::Compositor;
use keyboard::{Keyboard, Repeat};

const TEXT_MIMES: [&str; 5] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain", "STRING", "TEXT"];
const SELECTION_TIMEOUT: Duration = Duration::from_millis(300);
const CONFIGURE_TIMEOUT: Duration = Duration::from_secs(1);
const PROBE_TIMEOUT: Duration = Duration::from_millis(200);
const SCROLL_STEP: f64 = 10.0;
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;
const NAMESPACE: &str = "pock";

fn fail(e: impl std::fmt::Display) -> DesktopError {
    DesktopError(e.to_string())
}

pub fn not_yet(what: &str) -> DesktopError {
    DesktopError(format!("{what} is not available on Wayland yet"))
}

struct PopupSurface {
    layer: LayerSurface,
    output: wl_output::WlOutput,
    origin: (i32, i32),
    configured: bool,
    keyboard: bool,
    buffer: Option<Buffer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Probe,
    Catcher,
    Overlay,
}

struct Cover {
    layer: LayerSurface,
    origin: (i32, i32),
    size: Option<(u32, u32)>,
    buffer: Option<Buffer>,
    kind: Kind,
}

struct Shade {
    capture: Capture,
    dimmed: Vec<u8>,
    accent: Color,
    shown: Option<Region>,
}

#[derive(Default)]
struct FrameData {
    info: Mutex<Option<(wl_shm::Format, u32, u32, u32)>>,
    flags: Mutex<u32>,
    done: Mutex<Option<bool>>,
}

pub struct State {
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    pool: SlotPool,
    viewporter: Option<WpViewporter>,
    cursor_shape: Option<WpCursorShapeManagerV1>,
    data_control: Option<ZwlrDataControlManagerV1>,
    device: Option<ZwlrDataControlDeviceV1>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<(wl_pointer::WlPointer, Option<WpCursorShapeDeviceV1>)>,
    xkb: Option<Keyboard>,
    repeat: Repeat,
    inputs: VecDeque<Input>,
    popup: Option<PopupSurface>,
    covers: Vec<Cover>,
    shade: Option<Shade>,
    screencopy: Option<ZwlrScreencopyManagerV1>,
    overlay_from: Option<(i32, i32)>,
    probe_hit: Option<(i16, i16)>,
    rect: (i16, i16, u16, u16),
    visible: bool,
    on: Option<(wl_surface::WlSurface, f64, f64)>,
    dragging: bool,
    drag_from: Option<(i16, i16)>,
    fixed_drag: bool,
    scroll: f64,
    clipboard: Option<ZwlrDataControlOfferV1>,
    primary: Option<ZwlrDataControlOfferV1>,
    source: Option<(ZwlrDataControlSourceV1, String)>,
}

impl State {
    fn is_popup(&self, surface: &wl_surface::WlSurface) -> bool {
        self.popup.as_ref().is_some_and(|p| p.layer.wl_surface() == surface)
    }

    fn on_popup(&self) -> Option<(f64, f64)> {
        let (s, x, y) = self.on.as_ref()?;
        self.is_popup(s).then_some((*x, *y))
    }

    fn overlay_root(&self) -> Option<(i16, i16)> {
        self.shade.as_ref()?;
        let (s, x, y) = self.on.as_ref()?;
        let origin = self.overlay_from.or_else(|| self.cover_of(s).filter(|c| c.kind == Kind::Overlay).map(|c| c.origin))?;
        let at = |o: i32, d: f64| (o as f64 + d).round().clamp(i16::MIN as f64, i16::MAX as f64) as i16;
        Some((at(origin.0, *x), at(origin.1, *y)))
    }

    fn root(&self, x: f64, y: f64) -> (i16, i16) {
        let r = |base: i16, d: f64| (base as f64 + d).round().clamp(i16::MIN as f64, i16::MAX as f64) as i16;
        let (bx, by) = self.drag_from.filter(|_| self.fixed_drag).unwrap_or((self.rect.0, self.rect.1));
        (r(bx, x), r(by, y))
    }

    fn ensure_device(&mut self, qh: &QueueHandle<State>, seat: &wl_seat::WlSeat) {
        if self.device.is_none()
            && let Some(m) = &self.data_control
        {
            self.device = Some(m.get_data_device(seat, qh, DeviceData));
        }
    }

    fn cover_of(&self, surface: &wl_surface::WlSurface) -> Option<&Cover> {
        self.covers.iter().find(|c| c.layer.wl_surface() == surface)
    }

    fn key(&mut self, key: u32) {
        if let Some(xkb) = &self.xkb {
            let p = xkb.press(key);
            if self.shade.is_some() {
                if p.sym == XK_ESCAPE {
                    self.inputs.push_back(Input::OverlayCancel);
                }
                return;
            }
            self.inputs.push_back(Input::Key { sym: p.sym, text_sym: p.text_sym, mods: p.mods });
        }
    }

    fn monitors(&self) -> Vec<(wl_output::WlOutput, Monitor)> {
        let clamp16 = |v: i32| v.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        let clampu = |v: i32| v.clamp(1, u16::MAX as i32) as u16;
        self.outputs
            .outputs()
            .filter_map(|o| {
                let info = self.outputs.info(&o)?;
                let (x, y) = info.logical_position.unwrap_or(info.location);
                let (w, h) = info.logical_size.or_else(|| info.modes.iter().find(|m| m.current).map(|m| m.dimensions))?;
                Some((o, Monitor { x: clamp16(x), y: clamp16(y), w: clampu(w), h: clampu(h) }))
            })
            .collect()
    }
}

pub struct WaylandDesktop {
    conn: Connection,
    queue: EventQueue<State>,
    qh: QueueHandle<State>,
    state: State,
    ipc: Compositor,
    shown: Option<(Vec<u8>, u16, u16)>,
}

impl WaylandDesktop {
    pub fn connect() -> Result<WaylandDesktop, DesktopError> {
        let conn = Connection::connect_to_env().map_err(fail)?;
        let (globals, queue) = registry_queue_init::<State>(&conn).map_err(fail)?;
        let qh = queue.handle();
        let compositor = CompositorState::bind(&globals, &qh).map_err(fail)?;
        let layer_shell = LayerShell::bind(&globals, &qh).map_err(|_| DesktopError("the compositor has no layer shell".to_string()))?;
        let shm = Shm::bind(&globals, &qh).map_err(fail)?;
        let pool = SlotPool::new(256 * 256 * 4, &shm).map_err(fail)?;
        let data_control: Option<ZwlrDataControlManagerV1> = globals.bind(&qh, 1..=2, Ignore).ok();
        if data_control.is_none() {
            eprintln!("pock: warning: the compositor has no data control, so pock cannot read the selection or copy");
        }
        let state = State {
            registry: RegistryState::new(&globals),
            outputs: OutputState::new(&globals, &qh),
            seats: SeatState::new(&globals, &qh),
            compositor,
            layer_shell,
            shm,
            pool,
            viewporter: globals.bind(&qh, 1..=1, Ignore).ok(),
            cursor_shape: globals.bind(&qh, 1..=1, Ignore).ok(),
            data_control,
            device: None,
            keyboard: None,
            pointer: None,
            xkb: None,
            repeat: Repeat::default(),
            inputs: VecDeque::new(),
            popup: None,
            covers: Vec::new(),
            shade: None,
            screencopy: globals.bind(&qh, 1..=2, Ignore).ok(),
            overlay_from: None,
            probe_hit: None,
            rect: (0, 0, 1, 1),
            visible: false,
            on: None,
            dragging: false,
            drag_from: None,
            fixed_drag: false,
            scroll: 0.0,
            clipboard: None,
            primary: None,
            source: None,
        };
        let ipc = Compositor::detect();
        let mut d = WaylandDesktop { conn, queue, qh, state, ipc, shown: None };
        d.state.fixed_drag = matches!(d.ipc, Compositor::Sway(_));
        d.queue.roundtrip(&mut d.state).map_err(fail)?;
        let seats: Vec<_> = d.state.seats.seats().collect();
        for seat in seats {
            d.state.ensure_device(&d.qh, &seat);
        }
        d.queue.roundtrip(&mut d.state).map_err(fail)?;
        Ok(d)
    }

    fn pump(&mut self, deadline: Option<Instant>) -> Result<(), DesktopError> {
        if self.queue.dispatch_pending(&mut self.state).map_err(fail)? > 0 {
            return Ok(());
        }
        match self.conn.flush() {
            Ok(()) | Err(WaylandError::Io(_)) => {}
            Err(e) => return Err(fail(e)),
        }
        let Some(guard) = self.queue.prepare_read() else {
            self.queue.dispatch_pending(&mut self.state).map_err(fail)?;
            return Ok(());
        };
        let ready = loop {
            let timeout = deadline.map(|d| {
                let left = d.saturating_duration_since(Instant::now());
                Timespec { tv_sec: left.as_secs() as _, tv_nsec: left.subsec_nanos() as _ }
            });
            let fd = guard.connection_fd();
            let mut fds = [PollFd::new(&fd, PollFlags::IN | PollFlags::ERR)];
            match rustix::event::poll(&mut fds, timeout.as_ref()) {
                Ok(n) => break n > 0,
                Err(rustix::io::Errno::INTR) => continue,
                Err(e) => return Err(fail(e)),
            }
        };
        if ready {
            match guard.read() {
                Ok(_) => {}
                Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(fail(e)),
            }
        }
        self.queue.dispatch_pending(&mut self.state).map_err(fail)?;
        Ok(())
    }

    fn pump_until(&mut self, timeout: Duration, done: impl Fn(&State) -> bool) -> Result<bool, DesktopError> {
        let deadline = Instant::now() + timeout;
        while !done(&self.state) {
            if Instant::now() >= deadline {
                return Ok(false);
            }
            self.pump(Some(deadline))?;
        }
        Ok(true)
    }

    fn repeat_tick(&mut self) {
        if let Some(key) = self.state.repeat.due(Instant::now())
            && self.state.visible
        {
            self.state.key(key);
        }
    }

    fn output_at(&self, x: i16, y: i16) -> Option<(wl_output::WlOutput, Monitor)> {
        let monitors = self.state.monitors();
        let inside = |m: &Monitor| (m.x as i32..m.x as i32 + m.w as i32).contains(&(x as i32)) && (m.y as i32..m.y as i32 + m.h as i32).contains(&(y as i32));
        monitors.iter().find(|(_, m)| inside(m)).or(monitors.first()).cloned()
    }

    fn cover(&mut self, layer: Layer, kind: Kind) -> Result<bool, DesktopError> {
        let start = self.state.covers.len();
        for (output, m) in self.state.monitors() {
            let surface = self.state.compositor.create_surface(&self.qh);
            let l = self.state.layer_shell.create_layer_surface(&self.qh, surface, layer, Some(NAMESPACE), Some(&output));
            l.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            l.set_exclusive_zone(-1);
            let keyboard =
                if kind == Kind::Overlay && self.state.covers.len() == start { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::None };
            l.set_keyboard_interactivity(keyboard);
            l.set_size(0, 0);
            l.commit();
            self.state.covers.push(Cover { layer: l, origin: (m.x as i32, m.y as i32), size: None, buffer: None, kind });
        }
        if !self.pump_until(CONFIGURE_TIMEOUT, move |s| s.covers.iter().skip(start).all(|c| c.size.is_some()))? {
            self.state.covers.truncate(start);
            return Ok(false);
        }
        if kind == Kind::Overlay {
            return self.paint_overlay().map(|()| true);
        }
        let viewporter = self.state.viewporter.clone();
        for i in start..self.state.covers.len() {
            let Some((w, h)) = self.state.covers[i].size else { continue };
            let (bw, bh) = if viewporter.is_some() { (1, 1) } else { (w.max(1), h.max(1)) };
            let (buffer, canvas) = self.state.pool.create_buffer(bw as i32, bh as i32, bw as i32 * 4, wl_shm::Format::Argb8888).map_err(fail)?;
            canvas.fill(0);
            let surface = self.state.covers[i].layer.wl_surface().clone();
            if let Some(v) = &viewporter {
                v.get_viewport(&surface, &self.qh, Ignore).set_destination(w as i32, h as i32);
            }
            buffer.attach_to(&surface).map_err(fail)?;
            surface.damage_buffer(0, 0, bw as i32, bh as i32);
            surface.commit();
            self.state.covers[i].buffer = Some(buffer);
        }
        self.conn.flush().map_err(fail)?;
        Ok(true)
    }

    fn uncover(&mut self, kind: Kind) {
        self.state.covers.retain(|c| c.kind != kind);
        let _ = self.conn.flush();
    }

    fn paint_overlay(&mut self) -> Result<(), DesktopError> {
        let Some(shade) = &self.state.shade else { return Ok(()) };
        for c in self.state.covers.iter_mut().filter(|c| c.kind == Kind::Overlay) {
            let Some((w, h)) = c.size.filter(|(w, h)| *w > 0 && *h > 0) else { continue };
            let image = capture::overlay_image(&shade.capture, &shade.dimmed, c.origin, (w, h), shade.shown, shade.accent);
            let (buffer, canvas) = self.state.pool.create_buffer(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Argb8888).map_err(fail)?;
            canvas[..image.len()].copy_from_slice(&image);
            let surface = c.layer.wl_surface();
            buffer.attach_to(surface).map_err(fail)?;
            surface.damage_buffer(0, 0, w as i32, h as i32);
            surface.commit();
            c.buffer = Some(buffer);
        }
        self.conn.flush().map_err(fail)
    }

    fn shoot(&mut self, output: &wl_output::WlOutput) -> Result<(capture::Shot, Vec<u8>), DesktopError> {
        let manager = self.state.screencopy.clone().ok_or_else(|| DesktopError("the compositor cannot share the screen (no wlr screencopy)".to_string()))?;
        let frame = manager.capture_output(0, output, &self.qh, FrameData::default());
        let data = |f: &ZwlrScreencopyFrameV1| {
            f.data::<FrameData>().map(|d| (*d.info.lock().unwrap_or_else(|e| e.into_inner()), *d.done.lock().unwrap_or_else(|e| e.into_inner())))
        };
        let f = frame.clone();
        let got = self.pump_until(CONFIGURE_TIMEOUT, move |_| data(&f).is_some_and(|(info, done)| info.is_some() || done.is_some()))?;
        let Some((Some((format, width, height, stride)), None)) = data(&frame).filter(|_| got) else {
            frame.destroy();
            return Err(DesktopError("the compositor would not share the screen".to_string()));
        };
        let size = stride as usize * height as usize;
        let fd = rustix::fs::memfd_create("pock-shot", rustix::fs::MemfdFlags::CLOEXEC).map_err(fail)?;
        let file = std::fs::File::from(fd);
        file.set_len(size as u64).map_err(fail)?;
        let pool = self.state.shm.wl_shm().create_pool(file.as_fd(), size as i32, &self.qh, Ignore);
        let buffer = pool.create_buffer(0, width as i32, height as i32, stride as i32, format, &self.qh, Ignore);
        frame.copy(&buffer);
        let f = frame.clone();
        let finished = self.pump_until(CONFIGURE_TIMEOUT, move |_| data(&f).is_some_and(|(_, done)| done.is_some()));
        let ok = matches!(data(&frame), Some((_, Some(true))));
        let flags = frame.data::<FrameData>().map_or(0, |d| *d.flags.lock().unwrap_or_else(|e| e.into_inner()));
        buffer.destroy();
        pool.destroy();
        frame.destroy();
        finished?;
        if !ok {
            return Err(DesktopError("the compositor could not copy the screen".to_string()));
        }
        let mut bytes = vec![0u8; size];
        std::os::unix::fs::FileExt::read_exact_at(&file, &mut bytes, 0).map_err(fail)?;
        let rgb_order = matches!(format, wl_shm::Format::Xbgr8888 | wl_shm::Format::Abgr8888);
        if !rgb_order && !matches!(format, wl_shm::Format::Xrgb8888 | wl_shm::Format::Argb8888) {
            return Err(DesktopError(format!("cannot read a screen in {format:?}")));
        }
        Ok((capture::Shot { width, height, stride, rgb_order, y_invert: flags & 1 != 0 }, bytes))
    }

    fn probe(&mut self) -> Result<Option<(i16, i16)>, DesktopError> {
        self.state.probe_hit = None;
        let covered = self.cover(Layer::Overlay, Kind::Probe);
        if matches!(covered, Ok(true)) {
            if self.queue.roundtrip(&mut self.state).is_ok() && self.state.probe_hit.is_none() {
                self.ipc.nudge();
            }
            let _ = self.pump_until(PROBE_TIMEOUT, |s| s.probe_hit.is_some());
        }
        self.uncover(Kind::Probe);
        covered?;
        Ok(self.state.probe_hit.take())
    }

    fn read_offer(&mut self, offer: Option<ZwlrDataControlOfferV1>) -> Result<Option<String>, DesktopError> {
        let Some(offer) = offer else { return Ok(None) };
        let mimes = offer.data::<OfferData>().map(|d| d.mimes.lock().unwrap_or_else(|e| e.into_inner()).clone()).unwrap_or_default();
        let Some(mime) = TEXT_MIMES.iter().find(|m| mimes.iter().any(|x| x == *m)) else { return Ok(None) };
        let (mut reader, writer) = std::io::pipe().map_err(fail)?;
        offer.receive(mime.to_string(), writer.as_fd());
        drop(writer);
        self.conn.flush().map_err(fail)?;
        let deadline = Instant::now() + SELECTION_TIMEOUT;
        let mut data = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let timeout = Timespec { tv_sec: left.as_secs() as _, tv_nsec: left.subsec_nanos() as _ };
            let mut fds = [PollFd::new(&reader, PollFlags::IN | PollFlags::HUP)];
            match rustix::event::poll(&mut fds, Some(&timeout)) {
                Ok(0) => break,
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => continue,
                Err(e) => return Err(fail(e)),
            }
            match reader.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    data.extend_from_slice(&chunk[..n]);
                    if data.len() > MAX_INPUT_BYTES {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(fail(e)),
            }
        }
        let mut text = String::from_utf8_lossy(&data).into_owned();
        if text.len() > MAX_INPUT_BYTES + 1 {
            text.truncate(text.ceil_char_boundary(MAX_INPUT_BYTES + 1));
        }
        Ok(Some(text))
    }

    fn present_again(&mut self) -> Result<(), DesktopError> {
        match self.shown.take() {
            Some((bgra, w, h)) => self.present(bgra, w, h),
            None => Ok(()),
        }
    }
}

pub fn wanted() -> bool {
    let backend = std::env::var("POCK_BACKEND").ok();
    let display = std::env::var("WAYLAND_DISPLAY").ok();
    matches!(crate::daemon::backend(backend.as_deref(), display.as_deref()), Ok(None | Some(crate::daemon::Backend::Wayland)))
}

pub fn active_monitor() -> Option<Monitor> {
    let d = WaylandDesktop::connect().ok()?;
    let monitors: Vec<Monitor> = d.state.monitors().into_iter().map(|(_, m)| m).collect();
    let at = d.ipc.pointer().or_else(|| d.ipc.focused().and_then(|f| f.rect).map(|r| ((r.x + r.w as i32 / 2) as i16, (r.y + r.h as i32 / 2) as i16)));
    match at {
        Some(p) => Some(crate::desktop::monitor_at(&monitors, p)),
        None => monitors.first().copied(),
    }
}

impl Desktop for WaylandDesktop {
    fn waker(&self) -> Waker {
        let (conn, qh) = (self.conn.clone(), self.qh.clone());
        Arc::new(move || {
            conn.display().sync(&qh, Ignore);
            let _ = conn.flush();
        })
    }

    fn wait(&mut self) -> Result<(), DesktopError> {
        if self.state.inputs.is_empty() {
            let deadline = self.state.repeat.deadline();
            self.pump(deadline)?;
            self.repeat_tick();
        }
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<Input>, DesktopError> {
        if self.state.inputs.is_empty() {
            self.pump(Some(Instant::now()))?;
            self.repeat_tick();
        }
        Ok(self.state.inputs.pop_front())
    }

    fn queued(&mut self) -> Result<Option<Input>, DesktopError> {
        Ok(self.state.inputs.pop_front())
    }

    fn resources(&self) -> String {
        String::new()
    }

    fn pointer(&mut self) -> Result<(i16, i16), DesktopError> {
        if let Some((x, y)) = self.state.on_popup() {
            return Ok(self.state.root(x, y));
        }
        if let Some(p) = self.ipc.pointer() {
            return Ok(p);
        }
        if let Some(p) = self.probe()? {
            return Ok(p);
        }
        let m = self.state.monitors().first().map(|(_, m)| *m).unwrap_or(Monitor { x: 0, y: 0, w: 1920, h: 1080 });
        Ok((m.x + (m.w / 2) as i16, m.y + (m.h / 3) as i16))
    }

    fn buttons_held(&self) -> Result<bool, DesktopError> {
        Ok(self.state.dragging)
    }

    fn monitors(&self) -> Result<Vec<Monitor>, DesktopError> {
        Ok(self.state.monitors().into_iter().map(|(_, m)| m).collect())
    }

    fn rounded(&self) -> bool {
        true
    }

    fn focused_classes(&self) -> Vec<String> {
        self.ipc.focused().map(|f| f.classes).unwrap_or_default()
    }

    fn focused_window(&self) -> Result<Option<Region>, DesktopError> {
        Ok(self.ipc.focused().and_then(|f| f.rect))
    }

    fn selection(&mut self) -> Result<Option<String>, DesktopError> {
        let primary = self.primary()?;
        if primary.as_deref().is_some_and(|t| !t.trim().is_empty()) {
            return Ok(primary);
        }
        if let Some((_, text)) = &self.state.source {
            return Ok(Some(text.clone()));
        }
        let offer = self.state.clipboard.clone();
        self.read_offer(offer)
    }

    fn primary(&mut self) -> Result<Option<String>, DesktopError> {
        let offer = self.state.primary.clone();
        self.read_offer(offer)
    }

    fn copy(&mut self, text: String) -> Result<(), DesktopError> {
        let (Some(manager), Some(device)) = (&self.state.data_control, &self.state.device) else {
            return Err(DesktopError("copying needs the data control protocol".to_string()));
        };
        let source = manager.create_data_source(&self.qh, SourceData { text: text.clone() });
        for mime in TEXT_MIMES {
            source.offer(mime.to_string());
        }
        device.set_selection(Some(&source));
        if let Some((old, _)) = self.state.source.replace((source, text)) {
            old.destroy();
        }
        self.conn.flush().map_err(fail)
    }

    fn copied(&self) -> Option<&str> {
        self.state.source.as_ref().map(|(_, t)| t.as_str())
    }

    fn show(&mut self, x: i16, y: i16, w: u16, h: u16) -> Result<(), DesktopError> {
        let (output, m) = self.output_at(x, y).ok_or_else(|| DesktopError("no output to show the popup on".to_string()))?;
        if self.state.popup.as_ref().is_some_and(|p| p.output != output) {
            self.state.popup = None;
        }
        let (ox, oy) = (m.x as i32, m.y as i32);
        match &mut self.state.popup {
            Some(p) => {
                p.origin = (ox, oy);
                p.layer.set_size(w as u32, h as u32);
                p.layer.set_margin(y as i32 - oy, 0, 0, x as i32 - ox);
            }
            None => {
                let surface = self.state.compositor.create_surface(&self.qh);
                let layer = self.state.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some(NAMESPACE), Some(&output));
                layer.set_anchor(Anchor::TOP | Anchor::LEFT);
                layer.set_exclusive_zone(-1);
                layer.set_keyboard_interactivity(KeyboardInteractivity::None);
                layer.set_size(w as u32, h as u32);
                layer.set_margin(y as i32 - oy, 0, 0, x as i32 - ox);
                layer.commit();
                self.state.popup = Some(PopupSurface { layer, output, origin: (ox, oy), configured: false, keyboard: false, buffer: None });
                if !self.pump_until(CONFIGURE_TIMEOUT, |s| s.popup.as_ref().is_none_or(|p| p.configured))? || self.state.popup.is_none() {
                    self.state.popup = None;
                    return Err(DesktopError("the compositor did not show the popup".to_string()));
                }
            }
        }
        self.state.rect = (x, y, w, h);
        self.state.visible = true;
        Ok(())
    }

    fn move_to(&mut self, x: i16, y: i16) -> Result<(), DesktopError> {
        let (cx, cy, w, h) = self.state.rect;
        if (x, y) == (cx, cy) || !self.state.visible {
            return Ok(());
        }
        let Some((output, m)) = self.output_at(x, y) else { return Ok(()) };
        let Some(p) = &mut self.state.popup else { return Ok(()) };
        if p.output != output {
            let keyboard = p.keyboard;
            self.state.popup = None;
            self.show(x, y, w, h)?;
            if keyboard {
                self.grab_keyboard()?;
            }
            return self.present_again();
        }
        p.layer.set_margin(y as i32 - m.y as i32, 0, 0, x as i32 - m.x as i32);
        p.layer.commit();
        self.state.rect = (x, y, w, h);
        self.conn.flush().map_err(fail)
    }

    fn present(&mut self, bgra: Vec<u8>, w: u16, h: u16) -> Result<(), DesktopError> {
        let stride = w as i32 * 4;
        if bgra.len() < stride as usize * h as usize || w == 0 || h == 0 {
            return Err(DesktopError("image size does not match the popup".to_string()));
        }
        let Some(p) = &mut self.state.popup else { return Ok(()) };
        let (buffer, canvas) = self.state.pool.create_buffer(w as i32, h as i32, stride, wl_shm::Format::Argb8888).map_err(fail)?;
        let n = bgra.len().min(canvas.len());
        canvas[..n].copy_from_slice(&bgra[..n]);
        let surface = p.layer.wl_surface();
        buffer.attach_to(surface).map_err(fail)?;
        surface.damage_buffer(0, 0, w as i32, h as i32);
        p.layer.commit();
        p.buffer = Some(buffer);
        self.shown = Some((bgra, w, h));
        self.conn.flush().map_err(fail)
    }

    fn hide(&mut self) -> Result<(), DesktopError> {
        self.uncover(Kind::Catcher);
        self.state.popup = None;
        self.state.visible = false;
        self.state.dragging = false;
        self.state.drag_from = None;
        self.state.repeat.stop();
        self.shown = None;
        self.conn.flush().map_err(fail)
    }

    fn rect(&self) -> (i16, i16, u16, u16) {
        self.state.rect
    }

    fn visible(&self) -> bool {
        self.state.visible
    }

    fn grab_keyboard(&mut self) -> Result<bool, DesktopError> {
        let Some(p) = &mut self.state.popup else { return Ok(false) };
        if !p.keyboard {
            p.layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            p.layer.commit();
            p.keyboard = true;
            self.conn.flush().map_err(fail)?;
        }
        if !self.state.covers.iter().any(|c| c.kind == Kind::Catcher) && !self.cover(Layer::Top, Kind::Catcher)? {
            eprintln!("pock: warning: clicks outside the popup will not close it");
        }
        Ok(true)
    }

    fn sees_keys(&self) -> bool {
        false
    }

    fn hovered(&self) -> bool {
        self.state.on_popup().is_some()
    }

    fn follow_pointer(&mut self, _on: bool) -> Result<(), DesktopError> {
        Ok(())
    }

    fn capture(&mut self) -> Result<Capture, DesktopError> {
        let monitors = self.state.monitors();
        let mut canvas = capture::canvas(&monitors.iter().map(|(_, m)| *m).collect::<Vec<_>>());
        for (output, m) in monitors {
            let (shot, bytes) = self.shoot(&output)?;
            capture::blit(&mut canvas, &m, &shot, &bytes);
        }
        Ok(canvas)
    }

    fn open_overlay(&mut self, capture: &Capture, accent: Color) -> Result<(), DesktopError> {
        let mut dimmed = capture.data.clone();
        crate::desktop::dim(&mut dimmed);
        self.state.shade = Some(Shade { capture: Capture { data: capture.data.clone(), ..*capture }, dimmed, accent, shown: None });
        self.state.overlay_from = None;
        match self.cover(Layer::Overlay, Kind::Overlay) {
            Ok(true) => Ok(()),
            other => {
                self.close_overlay()?;
                other?;
                Err(DesktopError("the compositor did not show the screen overlay".to_string()))
            }
        }
    }

    fn overlay_box(&mut self, region: Option<Region>) -> Result<(), DesktopError> {
        let Some(shade) = &mut self.state.shade else { return Ok(()) };
        if shade.shown == region {
            return Ok(());
        }
        shade.shown = region;
        self.paint_overlay()
    }

    fn close_overlay(&mut self) -> Result<(), DesktopError> {
        self.state.shade = None;
        self.state.overlay_from = None;
        self.uncover(Kind::Overlay);
        Ok(())
    }
}

struct Ignore;

impl<I: Proxy> Dispatch2<I, State> for Ignore {
    fn event(&self, _: &mut State, _: &I, _: I::Event, _: &Connection, _: &QueueHandle<State>) {}
}

impl Dispatch2<ZwlrScreencopyFrameV1, State> for FrameData {
    fn event(&self, _: &mut State, _: &ZwlrScreencopyFrameV1, event: zwlr_screencopy_frame_v1::Event, _: &Connection, _: &QueueHandle<State>) {
        fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
            m.lock().unwrap_or_else(|e| e.into_inner())
        }
        match event {
            zwlr_screencopy_frame_v1::Event::Buffer { format: WEnum::Value(format), width, height, stride } => {
                *lock(&self.info) = Some((format, width, height, stride));
            }
            zwlr_screencopy_frame_v1::Event::Flags { flags: WEnum::Value(flags) } => *lock(&self.flags) = flags.bits(),
            zwlr_screencopy_frame_v1::Event::Ready { .. } => *lock(&self.done) = Some(true),
            zwlr_screencopy_frame_v1::Event::Failed => *lock(&self.done) = Some(false),
            _ => {}
        }
    }
}

struct KeyboardData;

impl Dispatch2<wl_keyboard::WlKeyboard, State> for KeyboardData {
    fn event(&self, state: &mut State, _: &wl_keyboard::WlKeyboard, event: wl_keyboard::Event, _: &Connection, _: &QueueHandle<State>) {
        match event {
            wl_keyboard::Event::Keymap { format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1), fd, size } => {
                state.xkb = Keyboard::from_fd(fd, size);
            }
            wl_keyboard::Event::Leave { surface, .. } => {
                state.repeat.stop();
                if state.visible && state.is_popup(&surface) && state.popup.as_ref().is_some_and(|p| p.keyboard) {
                    state.inputs.push_back(Input::ClickOutside);
                }
            }
            wl_keyboard::Event::Key { key, state: WEnum::Value(pressed), .. } => match pressed {
                wl_keyboard::KeyState::Pressed => {
                    state.key(key);
                    if state.xkb.as_ref().is_some_and(|x| x.repeats(key)) {
                        state.repeat.press(key, Instant::now());
                    }
                }
                _ => state.repeat.release(key),
            },
            wl_keyboard::Event::Modifiers { mods_depressed, mods_latched, mods_locked, group, .. } => {
                if let Some(x) = &mut state.xkb {
                    x.modifiers(mods_depressed, mods_latched, mods_locked, group);
                }
            }
            wl_keyboard::Event::RepeatInfo { rate, delay } => state.repeat.set_info(rate, delay),
            _ => {}
        }
    }
}

struct PointerData;

fn button_number(code: u32) -> Option<u8> {
    match code {
        BTN_LEFT => Some(1),
        BTN_MIDDLE => Some(2),
        BTN_RIGHT => Some(3),
        _ => None,
    }
}

impl Dispatch2<wl_pointer::WlPointer, State> for PointerData {
    fn event(&self, state: &mut State, _: &wl_pointer::WlPointer, event: wl_pointer::Event, _: &Connection, _: &QueueHandle<State>) {
        match event {
            wl_pointer::Event::Enter { serial, surface, surface_x, surface_y } => {
                if let Some((_, Some(shape))) = &state.pointer {
                    shape.set_shape(serial, wp_cursor_shape_device_v1::Shape::Default);
                }
                if let Some((_, Some(shape))) = &state.pointer
                    && state.cover_of(&surface).is_some_and(|c| c.kind == Kind::Overlay)
                {
                    shape.set_shape(serial, wp_cursor_shape_device_v1::Shape::Crosshair);
                }
                if let Some(p) = state.cover_of(&surface).filter(|c| c.kind == Kind::Probe) {
                    let at = |o: i32, d: f64| (o as f64 + d).round().clamp(i16::MIN as f64, i16::MAX as f64) as i16;
                    state.probe_hit = Some((at(p.origin.0, surface_x), at(p.origin.1, surface_y)));
                }
                state.on = Some((surface, surface_x, surface_y));
            }
            wl_pointer::Event::Leave { .. } => state.on = None,
            wl_pointer::Event::Motion { surface_x, surface_y, .. } => {
                if let Some(on) = &mut state.on {
                    (on.1, on.2) = (surface_x, surface_y);
                }
                if let Some(root) = state.overlay_root() {
                    state.inputs.push_back(Input::OverlayMotion { root });
                } else if state.dragging && state.visible {
                    state.inputs.push_back(Input::PointerMoved);
                }
            }
            wl_pointer::Event::Button { button, state: WEnum::Value(pressed), .. } => {
                let Some(n) = button_number(button) else { return };
                if state.shade.is_some() {
                    let Some(root) = state.overlay_root() else { return };
                    let pressed = pressed == wl_pointer::ButtonState::Pressed;
                    match (n, pressed) {
                        (1, true) => {
                            state.overlay_from = state.on.as_ref().and_then(|(s, _, _)| state.cover_of(s)).map(|c| c.origin);
                            state.inputs.push_back(Input::OverlayPress { root });
                        }
                        (1, false) => {
                            state.inputs.push_back(Input::OverlayRelease { root });
                            state.overlay_from = None;
                        }
                        (3, true) => state.inputs.push_back(Input::OverlayCancel),
                        _ => {}
                    }
                    return;
                }
                if pressed == wl_pointer::ButtonState::Pressed
                    && state.visible
                    && let Some((on, _, _)) = &state.on
                    && state.cover_of(on).is_some_and(|c| c.kind == Kind::Catcher)
                {
                    state.inputs.push_back(Input::ClickOutside);
                    return;
                }
                let at = state.on_popup();
                match pressed {
                    wl_pointer::ButtonState::Pressed => {
                        let Some((x, y)) = at else { return };
                        let root = state.root(x, y);
                        if n == 1 {
                            state.dragging = true;
                            state.drag_from = Some((state.rect.0, state.rect.1));
                        }
                        state.inputs.push_back(Input::PopupPress { button: n, at: (x as f32, y as f32), root });
                    }
                    _ => {
                        let (x, y) = at.or_else(|| state.on.as_ref().map(|o| (o.1, o.2))).unwrap_or_default();
                        let root = state.root(x, y);
                        if n == 1 {
                            state.dragging = false;
                            state.drag_from = None;
                        }
                        state.inputs.push_back(Input::PopupRelease { button: n, root });
                    }
                }
            }
            wl_pointer::Event::Axis { axis: WEnum::Value(wl_pointer::Axis::VerticalScroll), value, .. } => {
                let Some((x, y)) = state.on_popup() else { return };
                state.scroll += value;
                let root = state.root(x, y);
                while state.scroll.abs() >= SCROLL_STEP {
                    let button = if state.scroll > 0.0 { 5 } else { 4 };
                    state.scroll -= SCROLL_STEP.copysign(state.scroll);
                    state.inputs.push_back(Input::PopupPress { button, at: (x as f32, y as f32), root });
                }
            }
            _ => {}
        }
    }
}

struct DeviceData;

impl Dispatch2<ZwlrDataControlDeviceV1, State> for DeviceData {
    fn event(&self, state: &mut State, device: &ZwlrDataControlDeviceV1, event: zwlr_data_control_device_v1::Event, _: &Connection, _: &QueueHandle<State>) {
        let swap = |slot: &mut Option<ZwlrDataControlOfferV1>, id: Option<ZwlrDataControlOfferV1>| {
            if let Some(old) = slot.take()
                && Some(&old) != id.as_ref()
            {
                old.destroy();
            }
            *slot = id;
        };
        match event {
            zwlr_data_control_device_v1::Event::Selection { id } => swap(&mut state.clipboard, id),
            zwlr_data_control_device_v1::Event::PrimarySelection { id } => {
                let some = id.is_some();
                swap(&mut state.primary, id);
                if some {
                    state.inputs.push_back(Input::SelectionChanged);
                }
            }
            zwlr_data_control_device_v1::Event::Finished => {
                device.destroy();
                state.device = None;
            }
            _ => {}
        }
    }

    fn event_created_child(opcode: u16, qh: &QueueHandle<State>) -> Arc<dyn ObjectData> {
        match opcode {
            zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => qh.make_data::<ZwlrDataControlOfferV1, _>(OfferData::default()),
            _ => panic!("unexpected child object for data control opcode {opcode}"),
        }
    }
}

#[derive(Default)]
struct OfferData {
    mimes: Mutex<Vec<String>>,
}

impl Dispatch2<ZwlrDataControlOfferV1, State> for OfferData {
    fn event(&self, _: &mut State, _: &ZwlrDataControlOfferV1, event: zwlr_data_control_offer_v1::Event, _: &Connection, _: &QueueHandle<State>) {
        if let zwlr_data_control_offer_v1::Event::Offer { mime_type } = event {
            self.mimes.lock().unwrap_or_else(|e| e.into_inner()).push(mime_type);
        }
    }
}

struct SourceData {
    text: String,
}

impl Dispatch2<ZwlrDataControlSourceV1, State> for SourceData {
    fn event(&self, state: &mut State, source: &ZwlrDataControlSourceV1, event: zwlr_data_control_source_v1::Event, _: &Connection, _: &QueueHandle<State>) {
        match event {
            zwlr_data_control_source_v1::Event::Send { fd, .. } => write_all(fd, self.text.as_bytes()),
            zwlr_data_control_source_v1::Event::Cancelled => {
                if state.source.as_ref().is_some_and(|(s, _)| s == source) {
                    state.source = None;
                }
                source.destroy();
            }
            _ => {}
        }
    }
}

fn write_all(fd: OwnedFd, bytes: &[u8]) {
    let mut f = std::fs::File::from(fd);
    let _ = f.write_all(bytes);
}

impl CompositorHandler for State {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: i32) {}
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if self.popup.as_ref().is_some_and(|p| p.output == output) {
            self.popup = None;
            self.visible = false;
        }
    }
}

impl LayerShellHandler for State {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if self.popup.as_ref().is_some_and(|p| &p.layer == layer) {
            self.popup = None;
            self.visible = false;
        }
        self.covers.retain(|c| &c.layer != layer);
    }

    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface, configure: LayerSurfaceConfigure, _: u32) {
        if let Some(p) = self.popup.as_mut().filter(|p| &p.layer == layer) {
            p.configured = true;
        }
        if let Some(p) = self.covers.iter_mut().find(|c| &c.layer == layer) {
            p.size = Some(configure.new_size);
        }
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        self.ensure_device(qh, &seat);
    }

    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = Some(seat.get_keyboard(qh, KeyboardData));
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            let pointer = seat.get_pointer(qh, PointerData);
            let shape = self.cursor_shape.as_ref().map(|m| m.get_pointer(&pointer, qh, Ignore));
            self.pointer = Some((pointer, shape));
        }
    }

    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Keyboard
            && let Some(k) = self.keyboard.take()
        {
            k.release();
            self.xkb = None;
            self.repeat.stop();
        }
        if capability == Capability::Pointer
            && let Some((p, shape)) = self.pointer.take()
        {
            if let Some(s) = shape {
                s.destroy();
            }
            p.release();
            self.on = None;
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_registry!(State);
delegate_dispatch2!(State);
