mod common;

use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::FileExt;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use common::*;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_buffer, wl_compositor, wl_keyboard, wl_output, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop, event_created_child};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1;
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;
use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1};
use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_manager_v1::ZwlrDataControlManagerV1;
use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_offer_v1::ZwlrDataControlOfferV1;
use wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1};
use wayland_protocols_wlr::screencopy::v1::client::zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1};
use wayland_protocols_wlr::screencopy::v1::client::zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;
use xkbcommon::xkb;

const RUN: &str = "tests/sway-run.sh cargo test --test wayland -- --ignored --test-threads=1";
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 1024;
static BG: Mutex<[u8; 3]> = Mutex::new([0, 0, 0]);
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const KEYMAP_XKB_V1: u32 = 1;

#[derive(Default)]
struct Shared {
    frame: Option<(wl_shm::Format, u32, u32, u32)>,
    done: Option<bool>,
    clipboard: Option<ZwlrDataControlOfferV1>,
    serving: String,
    configured: bool,
    toplevel_size: (i32, i32),
}

struct Client {
    shared: Arc<Mutex<Shared>>,
}

struct Seat {
    conn: Connection,
    qh: QueueHandle<Client>,
    shared: Arc<Mutex<Shared>>,
    output: wl_output::WlOutput,
    shm: wl_shm::WlShm,
    screencopy: ZwlrScreencopyManagerV1,
    pointer: ZwlrVirtualPointerV1,
    keyboard: ZwpVirtualKeyboardV1,
    data: ZwlrDataControlManagerV1,
    device: ZwlrDataControlDeviceV1,
    compositor: wl_compositor::WlCompositor,
    wm: xdg_wm_base::XdgWmBase,
    keymap: Mutex<(String, u32)>,
    _keymap_file: Mutex<Option<std::fs::File>>,
    time: Mutex<u32>,
    at: Mutex<(u32, u32)>,
}

fn seat() -> &'static Seat {
    static SEAT: OnceLock<Seat> = OnceLock::new();
    SEAT.get_or_init(|| {
        assert!(std::env::var_os("POCK_TEST_SWAY").is_some(), "run these under headless sway: {RUN}");
        let conn = Connection::connect_to_env().expect("connect to sway");
        let (globals, mut queue) = registry_queue_init::<Client>(&conn).unwrap();
        let qh = queue.handle();
        let shared = Arc::new(Mutex::new(Shared::default()));
        let mut client = Client { shared: shared.clone() };
        let wl_seat: wl_seat::WlSeat = globals.bind(&qh, 1..=7, ()).unwrap();
        let output: wl_output::WlOutput = globals.bind(&qh, 1..=4, ()).unwrap();
        let shm: wl_shm::WlShm = globals.bind(&qh, 1..=1, ()).unwrap();
        let screencopy: ZwlrScreencopyManagerV1 = globals.bind(&qh, 1..=2, ()).unwrap();
        let vp: ZwlrVirtualPointerManagerV1 = globals.bind(&qh, 1..=2, ()).unwrap();
        let vk: ZwpVirtualKeyboardManagerV1 = globals.bind(&qh, 1..=1, ()).unwrap();
        let data: ZwlrDataControlManagerV1 = globals.bind(&qh, 2..=2, ()).unwrap();
        let pointer = vp.create_virtual_pointer(Some(&wl_seat), &qh, ());
        let keyboard = vk.create_virtual_keyboard(&wl_seat, &qh, ());
        let device = data.get_data_device(&wl_seat, &qh, ());
        let compositor: wl_compositor::WlCompositor = globals.bind(&qh, 1..=4, ()).unwrap();
        let wm: xdg_wm_base::XdgWmBase = globals.bind(&qh, 1..=2, ()).unwrap();
        let seat = Seat {
            conn: conn.clone(),
            qh,
            shared,
            output,
            shm,
            screencopy,
            pointer,
            keyboard,
            data,
            device,
            compositor,
            wm,
            keymap: Mutex::new(("us".to_string(), 0)),
            _keymap_file: Mutex::new(None),
            time: Mutex::new(1),
            at: Mutex::new((0, 0)),
        };
        seat.layout("us", 0);
        queue.roundtrip(&mut client).unwrap();
        std::thread::spawn(move || {
            loop {
                if queue.blocking_dispatch(&mut client).is_err() {
                    return;
                }
            }
        });
        seat
    })
}

impl Seat {
    fn tick(&self) -> u32 {
        let mut t = self.time.lock().unwrap();
        *t += 10;
        *t
    }

    fn flush(&self) {
        self.conn.flush().unwrap();
    }

    fn compiled(names: &str) -> xkb::Keymap {
        xkb::Keymap::new_from_names(&xkb::Context::new(0), "", "", names, "", None, 0).unwrap()
    }

    fn current(&self) -> (xkb::Keymap, u32) {
        let (names, group) = self.keymap.lock().unwrap().clone();
        (Seat::compiled(&names), group)
    }

    fn layout(&self, names: &str, group: u32) {
        let keymap = Seat::compiled(names);
        let mut text = keymap.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1).into_bytes();
        text.push(0);
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(&text).unwrap();
        self.keyboard.keymap(KEYMAP_XKB_V1, file.as_fd(), text.len() as u32);
        self.keyboard.modifiers(0, 0, 0, group);
        *self._keymap_file.lock().unwrap() = Some(file);
        *self.keymap.lock().unwrap() = (names.to_string(), group);
        self.flush();
    }

    fn find(&self, sym: u32) -> (u32, bool) {
        let (keymap, group) = self.current();
        for level in 0..2 {
            for code in keymap.min_keycode().raw()..=keymap.max_keycode().raw() {
                let syms = keymap.key_get_syms_by_level(xkb::Keycode::new(code), group, level);
                if syms.iter().any(|s| s.raw() == sym) {
                    return (code - 8, level == 1);
                }
            }
        }
        panic!("no key for keysym {sym:#x}");
    }

    fn shift_mask(&self) -> u32 {
        1 << self.current().0.mod_get_index(xkb::MOD_NAME_SHIFT)
    }

    fn group(&self, group: u32) {
        self.keymap.lock().unwrap().1 = group;
        self.mods(0);
        self.flush();
    }

    fn mods(&self, depressed: u32) {
        let group = self.keymap.lock().unwrap().1;
        self.keyboard.modifiers(depressed, 0, 0, group);
    }

    fn tap(&self, key: u32) {
        self.keyboard.key(self.tick(), key, wl_keyboard::KeyState::Pressed.into());
        self.keyboard.key(self.tick(), key, wl_keyboard::KeyState::Released.into());
        self.flush();
        std::thread::sleep(Duration::from_millis(40));
    }

    fn key(&self, name: &str) {
        let sym = xkb::keysym_from_name(name, xkb::KEYSYM_NO_FLAGS).raw();
        assert_ne!(sym, 0, "unknown key {name}");
        let (code, shift) = self.find(sym);
        if shift {
            self.mods(self.shift_mask());
        }
        self.tap(code);
        if shift {
            self.mods(0);
        }
    }

    fn chord(&self, mods: &[&str], name: &str) {
        let keymap = self.current().0;
        let mask = mods.iter().fold(0, |m, n| m | 1 << keymap.mod_get_index(n));
        self.mods(mask);
        self.key(name);
        self.mods(0);
    }

    fn move_to(&self, x: u32, y: u32) {
        *self.at.lock().unwrap() = (x, y);
        self.pointer.motion_absolute(self.tick(), x, y, WIDTH, HEIGHT);
        self.pointer.frame();
        self.flush();
        std::thread::sleep(Duration::from_millis(30));
    }

    fn button(&self, button: u32, pressed: bool) {
        let state = if pressed { wl_pointer::ButtonState::Pressed } else { wl_pointer::ButtonState::Released };
        self.pointer.button(self.tick(), button, state);
        self.pointer.frame();
        self.flush();
        std::thread::sleep(Duration::from_millis(30));
    }

    fn click(&self, x: u32, y: u32, button: u32) {
        self.move_to(x, y);
        self.button(button, true);
        self.button(button, false);
    }

    fn scroll(&self, steps: i32) {
        self.pointer.axis(self.tick(), wl_pointer::Axis::VerticalScroll, 15.0 * steps as f64);
        self.pointer.frame();
        self.flush();
        std::thread::sleep(Duration::from_millis(30));
    }

    fn set_primary(&self, text: &str) {
        self.shared.lock().unwrap().serving = text.to_string();
        let source = self.data.create_data_source(&self.qh, ());
        source.offer("text/plain;charset=utf-8".to_string());
        self.device.set_primary_selection(Some(&source));
        self.flush();
        std::thread::sleep(Duration::from_millis(50));
    }

    fn clipboard(&self) -> Option<String> {
        let offer = self.shared.lock().unwrap().clipboard.clone()?;
        let (mut reader, writer) = std::io::pipe().unwrap();
        offer.receive("text/plain;charset=utf-8".to_string(), writer.as_fd());
        drop(writer);
        self.flush();
        let mut out = String::new();
        reader.read_to_string(&mut out).ok()?;
        Some(out)
    }

    fn capture(&self) -> Vec<u8> {
        {
            let mut s = self.shared.lock().unwrap();
            s.frame = None;
            s.done = None;
        }
        let frame = self.screencopy.capture_output(0, &self.output, &self.qh, ());
        self.flush();
        assert!(wait_until(2000, || self.shared.lock().unwrap().frame.is_some()), "no screencopy buffer info");
        let (format, w, h, stride) = self.shared.lock().unwrap().frame.unwrap();
        assert_eq!((w, h), (WIDTH, HEIGHT));
        let size = (stride * h) as u64;
        let file = tempfile::tempfile().unwrap();
        file.set_len(size).unwrap();
        let pool = self.shm.create_pool(file.as_fd(), size as i32, &self.qh, ());
        let buffer = pool.create_buffer(0, w as i32, h as i32, stride as i32, format, &self.qh, ());
        frame.copy(&buffer);
        self.flush();
        assert!(wait_until(2000, || self.shared.lock().unwrap().done.is_some()), "screencopy did not finish");
        assert_eq!(self.shared.lock().unwrap().done, Some(true), "screencopy failed");
        let mut raw = vec![0u8; size as usize];
        file.read_exact_at(&mut raw, 0).unwrap();
        buffer.destroy();
        pool.destroy();
        frame.destroy();
        self.flush();
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h {
            for x in 0..w {
                let i = (y * stride + x * 4) as usize;
                rgb.extend_from_slice(&[raw[i + 2], raw[i + 1], raw[i]]);
            }
        }
        rgb
    }
}

fn pixel(img: &[u8], x: u32, y: u32) -> [u8; 3] {
    let i = ((y * WIDTH + x) * 3) as usize;
    [img[i], img[i + 1], img[i + 2]]
}

fn popup_box(img: &[u8]) -> Option<(u32, u32, u32, u32)> {
    let bg = *BG.lock().unwrap();
    let (cx, cy) = *seat().at.lock().unwrap();
    let cursor = |x: u32, y: u32| x + 4 >= cx && x < cx + 32 && y + 4 >= cy && y < cy + 40;
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            if pixel(img, x, y) != bg && !cursor(x, y) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    (x0 <= x1).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

fn dump() -> Option<(u32, u32, u32, u32)> {
    let img = seat().capture();
    if let Some(path) = std::env::var_os("POCK_TEST_DUMP") {
        let mut ppm = format!("P6 {WIDTH} {HEIGHT} 255\n").into_bytes();
        ppm.extend_from_slice(&img);
        std::fs::write(path, ppm).unwrap();
    }
    popup_box(&img)
}

fn shown() -> Option<(u32, u32, u32, u32)> {
    popup_box(&seat().capture())
}

fn settle() -> Option<(u32, u32, u32, u32)> {
    let mut last = None;
    let mut same = 0;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        let now = shown();
        if now == last && now.is_some() {
            same += 1;
            if same >= 2 {
                return now;
            }
        } else {
            same = 0;
        }
        last = now;
        std::thread::sleep(Duration::from_millis(60));
    }
    last
}

fn gone() -> bool {
    wait_until(2000, || shown().is_none())
}

fn start() -> Daemon {
    let s = seat();
    s.layout("us", 0);
    s.move_to(WIDTH - 1, HEIGHT - 1);
    let d = Daemon::start();
    *BG.lock().unwrap() = pixel(&s.capture(), WIDTH / 2, HEIGHT - 1);
    assert!(gone(), "screen should be empty before the test, found {:?}", dump());
    d
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Client {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwlrScreencopyFrameV1, ()> for Client {
    fn event(state: &mut Self, _: &ZwlrScreencopyFrameV1, event: zwlr_screencopy_frame_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        let mut s = state.shared.lock().unwrap();
        match event {
            zwlr_screencopy_frame_v1::Event::Buffer { format: wayland_client::WEnum::Value(f), width, height, stride } => {
                s.frame = Some((f, width, height, stride));
            }
            zwlr_screencopy_frame_v1::Event::Ready { .. } => s.done = Some(true),
            zwlr_screencopy_frame_v1::Event::Failed => s.done = Some(false),
            _ => {}
        }
    }
}

impl Dispatch<ZwlrDataControlDeviceV1, ()> for Client {
    fn event(state: &mut Self, _: &ZwlrDataControlDeviceV1, event: zwlr_data_control_device_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let zwlr_data_control_device_v1::Event::Selection { id } = event {
            state.shared.lock().unwrap().clipboard = id;
        }
    }

    event_created_child!(Client, ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ZwlrDataControlSourceV1, ()> for Client {
    fn event(state: &mut Self, source: &ZwlrDataControlSourceV1, event: zwlr_data_control_source_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            zwlr_data_control_source_v1::Event::Send { fd, .. } => {
                let text = state.shared.lock().unwrap().serving.clone();
                let _ = std::fs::File::from(fd).write_all(text.as_bytes());
            }
            zwlr_data_control_source_v1::Event::Cancelled => source.destroy(),
            _ => {}
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Client {
    fn event(_: &mut Self, wm: &xdg_wm_base::XdgWmBase, event: xdg_wm_base::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for Client {
    fn event(state: &mut Self, surface: &xdg_surface::XdgSurface, event: xdg_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_surface::Event::Configure { serial } = event {
            surface.ack_configure(serial);
            state.shared.lock().unwrap().configured = true;
        }
    }
}

delegate_noop!(Client: ignore wl_surface::WlSurface);
impl Dispatch<xdg_toplevel::XdgToplevel, ()> for Client {
    fn event(state: &mut Self, _: &xdg_toplevel::XdgToplevel, event: xdg_toplevel::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_toplevel::Event::Configure { width, height, .. } = event {
            state.shared.lock().unwrap().toplevel_size = (width, height);
        }
    }
}
delegate_noop!(Client: wl_compositor::WlCompositor);
delegate_noop!(Client: ignore wl_seat::WlSeat);
delegate_noop!(Client: ignore wl_output::WlOutput);
delegate_noop!(Client: ignore wl_shm::WlShm);
delegate_noop!(Client: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Client: ignore wl_buffer::WlBuffer);
delegate_noop!(Client: ignore ZwlrDataControlOfferV1);
delegate_noop!(Client: ZwlrDataControlManagerV1);
delegate_noop!(Client: ZwlrScreencopyManagerV1);
delegate_noop!(Client: ZwlrVirtualPointerManagerV1);
delegate_noop!(Client: ZwlrVirtualPointerV1);
delegate_noop!(Client: ZwpVirtualKeyboardManagerV1);
delegate_noop!(Client: ZwpVirtualKeyboardV1);

fn has_arabic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
}

#[test]
#[ignore]
fn popup_opens_at_the_pointer_and_escape_closes() {
    let d = start();
    let s = seat();
    s.move_to(300, 300);
    assert!(d.run(&["popup", "--text", "good morning"]).status.success());
    let (x, y, w, h) = settle().expect("popup did not show");
    assert!((300..=330).contains(&x) && (300..=330).contains(&y), "popup at {x},{y} {:?}", dump());
    assert!(w > 100 && h > 40, "popup is {w}x{h}");
    s.key("Escape");
    assert!(gone(), "escape should close the popup");
}

#[test]
#[ignore]
fn popup_reads_the_primary_selection() {
    let d = start();
    let s = seat();
    s.set_primary("good morning");
    s.move_to(400, 200);
    assert!(d.run(&["popup"]).status.success());
    assert!(settle().is_some(), "popup did not show");
    assert!(wait_until(3000, || d.history().contains("good morning")), "history: {}", d.history());
    s.key("Escape");
    assert!(gone());
}

#[test]
#[ignore]
fn y_copies_the_translation() {
    let d = start();
    let s = seat();
    s.move_to(200, 200);
    assert!(d.run(&["popup", "--text", "good morning"]).status.success());
    assert!(settle().is_some());
    assert!(wait_until(3000, || d.history().contains("good morning")));
    s.key("y");
    assert!(wait_until(2000, || s.clipboard().is_some_and(|c| has_arabic(&c))), "clipboard: {:?}", s.clipboard());
    s.key("Escape");
    assert!(gone());
}

#[test]
#[ignore]
fn popup_near_the_right_edge_stays_on_screen() {
    let d = start();
    let s = seat();
    s.move_to(WIDTH - 10, HEIGHT - 10);
    assert!(d.run(&["popup", "--text", "good morning"]).status.success());
    let (x, y, w, h) = settle().expect("popup did not show");
    assert!(x + w <= WIDTH && y + h <= HEIGHT, "popup {x},{y} {w}x{h} runs off screen");
    assert!(x + w < WIDTH - 10 && y + h < HEIGHT - 10, "popup should sit above and left of the pointer");
    s.key("Escape");
    assert!(gone());
}

#[test]
#[ignore]
fn space_pins_and_dragging_moves_it() {
    let d = start();
    let s = seat();
    s.move_to(300, 300);
    assert!(d.run(&["popup", "--text", "good morning"]).status.success());
    let (x, y, w, _) = settle().expect("popup did not show");
    s.key("space");
    let before = settle().unwrap();
    let (gx, gy) = (x + w / 2, y + 6);
    s.move_to(gx, gy);
    s.button(BTN_LEFT, true);
    for i in 1..=10 {
        s.move_to(gx + 20 * i, gy + 15 * i);
    }
    s.button(BTN_LEFT, false);
    let after = settle().unwrap();
    assert_eq!((after.0, after.1), (before.0 + 200, before.1 + 150), "before {before:?} after {after:?}");
    s.key("Escape");
    assert!(gone());
}

#[test]
#[ignore]
fn right_click_on_the_popup_does_not_close_it() {
    let d = start();
    let s = seat();
    s.move_to(300, 300);
    assert!(d.run(&["popup", "--text", "good morning"]).status.success());
    let (x, y, w, h) = settle().expect("popup did not show");
    s.click(x + w / 2, y + h / 2, BTN_RIGHT);
    assert!(settle().is_some());
    s.key("Escape");
    assert!(gone());
}

#[test]
#[ignore]
fn scrolling_does_not_close_the_popup() {
    let d = start();
    let s = seat();
    s.move_to(300, 300);
    assert!(d.run(&["popup", "--text", "good morning"]).status.success());
    let (x, y, w, h) = settle().expect("popup did not show");
    s.move_to(x + w / 2, y + h / 2);
    s.scroll(3);
    s.scroll(-3);
    assert!(settle().is_some());
    s.key("Escape");
    assert!(gone());
}

#[test]
#[ignore]
fn typing_in_the_second_layout_gives_its_letters() {
    let d = start();
    let s = seat();
    s.layout("us,ara", 0);
    s.move_to(300, 300);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    assert!(wait_until(8000, || d.history().contains("hello")));
    s.key("e");
    s.chord(&[xkb::MOD_NAME_CTRL], "w");
    let (h, _) = s.find('h' as u32);
    s.group(1);
    s.tap(h);
    s.group(0);
    s.key("Return");
    let typed = wait_until(8000, || d.history().lines().any(|l| l.split('\t').nth(1) == Some("\u{0627}")));
    let seen = d.history();
    s.key("Escape");
    assert!(typed, "history: {seen}");
    assert!(gone());
}

#[test]
#[ignore]
fn window_manager_chords_close_the_popup() {
    let d = start();
    let s = seat();
    s.move_to(300, 300);
    assert!(d.run(&["popup", "--text", "hello"]).status.success());
    assert!(settle().is_some());
    s.chord(&[xkb::MOD_NAME_LOGO], "j");
    assert!(gone(), "super j should close the popup");
}

#[test]
#[ignore]
fn click_outside_closes() {
    let d = start();
    let s = seat();
    s.move_to(300, 300);
    assert!(d.run(&["popup", "--text", "good morning"]).status.success());
    assert!(settle().is_some());
    s.click(1100, 900, BTN_LEFT);
    assert!(gone(), "a click elsewhere should close the popup");
}

struct TextWindow {
    surface: wl_surface::WlSurface,
    xdg: xdg_surface::XdgSurface,
    toplevel: xdg_toplevel::XdgToplevel,
    centre: (u32, u32),
    far: (u32, u32),
}

impl Drop for TextWindow {
    fn drop(&mut self) {
        self.toplevel.destroy();
        self.xdg.destroy();
        self.surface.destroy();
        seat().flush();
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn draw_text(text: &str, w: i32, h: i32) -> (Vec<u8>, i32) {
    use cosmic_text::{Attrs, Buffer, Color as TextColor, FontSystem, Metrics, Shaping, SwashCache};
    let px = 28.0f32;
    let mut fonts = FontSystem::new();
    let mut cache = SwashCache::new();
    let mut buffer = Buffer::new(&mut fonts, Metrics::new(px, px * 1.4));
    buffer.set_size(None, None);
    buffer.set_text(text, &Attrs::new(), Shaping::Advanced, None);
    buffer.shape_until_scroll(&mut fonts, false);
    let tw = buffer.layout_runs().map(|r| r.line_w).fold(0.0, f32::max).ceil() as i32;
    let (w, h) = (w.max(tw + 40), h.max((px * 1.4) as i32 + 40));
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
    (data, tw)
}

fn attach(surface: &wl_surface::WlSurface, data: &[u8], w: i32, h: i32) {
    let s = seat();
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(data).unwrap();
    let pool = s.shm.create_pool(file.as_fd(), data.len() as i32, &s.qh, ());
    let wl_buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Xrgb8888, &s.qh, ());
    surface.attach(Some(&wl_buffer), 0, 0);
    surface.damage_buffer(0, 0, w, h);
    surface.commit();
    pool.destroy();
    s.flush();
}

fn show_text(text: &str) -> TextWindow {
    let s = seat();
    {
        let mut sh = s.shared.lock().unwrap();
        sh.configured = false;
        sh.toplevel_size = (0, 0);
    }
    let surface = s.compositor.create_surface(&s.qh, ());
    let xdg = s.wm.get_xdg_surface(&surface, &s.qh, ());
    let toplevel = xdg.get_toplevel(&s.qh, ());
    toplevel.set_title("text".to_string());
    surface.commit();
    s.flush();
    assert!(wait_until(2000, || s.shared.lock().unwrap().configured), "text window was not configured");
    let (data, tw) = draw_text(text, 0, 0);
    let small = (tw + 40, (data.len() / 4) as i32 / (tw + 40));
    attach(&surface, &data, small.0, small.1);
    if wait_until(2000, || s.shared.lock().unwrap().toplevel_size.0 > 0) {
        let (w, h) = s.shared.lock().unwrap().toplevel_size;
        let (data, _) = draw_text(text, w, h);
        attach(&surface, &data, w.max(small.0), h.max(small.1));
    }
    assert!(wait_until(2000, || pixel(&s.capture(), 5, 5) == [255, 255, 255]), "text window did not show");
    let px = 28.0f32;
    let centre = (20 + tw as u32 / 2, 20 + (px * 0.7) as u32);
    TextWindow { surface, xdg, toplevel, centre, far: (tw as u32 + 50, (px * 1.4) as u32 + 50) }
}

fn overlay_up() -> bool {
    wait_until(3000, || pixel(&seat().capture(), 5, 5) == [191, 191, 191])
}

fn spawn_ocr(d: &Daemon, print: bool) -> std::process::Child {
    let mut cmd = env_cmd(d.dir.path(), &bin());
    cmd.arg("ocr");
    if print {
        cmd.arg("--print");
    }
    let child = cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
    assert!(overlay_up(), "overlay did not appear");
    child
}

fn finish(child: std::process::Child) -> (bool, String, String) {
    let out = child.wait_with_output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn overlay_gone() -> bool {
    wait_until(2000, || pixel(&seat().capture(), 5, 5) == [255, 255, 255])
}

#[test]
#[ignore]
fn ocr_print_reads_clicked_line() {
    let d = start();
    let text = show_text("Good morning");
    let child = spawn_ocr(&d, true);
    seat().click(text.centre.0, text.centre.1, BTN_LEFT);
    let (ok, out, err) = finish(child);
    assert!(ok, "{err}");
    assert_eq!(out, "Good morning\n");
    assert!(overlay_gone());
}

#[test]
#[ignore]
fn ocr_box_reads_dragged_region() {
    let d = start();
    let text = show_text("Good morning");
    let child = spawn_ocr(&d, true);
    let s = seat();
    s.move_to(8, 8);
    s.button(BTN_LEFT, true);
    s.move_to(120, 30);
    s.move_to(text.far.0, text.far.1);
    s.button(BTN_LEFT, false);
    let (ok, out, err) = finish(child);
    assert!(ok, "{err}");
    assert!(out.contains("Good morning"), "{out}");
}

#[test]
#[ignore]
fn ocr_box_is_drawn_while_dragging() {
    let d = start();
    let _text = show_text("Good morning");
    let child = spawn_ocr(&d, true);
    let s = seat();
    s.move_to(300, 300);
    s.button(BTN_LEFT, true);
    s.move_to(400, 380);
    assert!(wait_until(2000, || pixel(&s.capture(), 350, 340) == [255, 255, 255]), "inside the box should show the screen undimmed");
    let img = s.capture();
    assert_eq!(pixel(&img, 290, 340), [191, 191, 191], "outside the box stays dimmed");
    let edge = pixel(&img, 300, 340);
    assert!(edge != [255, 255, 255] && edge != [191, 191, 191], "the box edge should be drawn in the accent, got {edge:?}");
    s.key("Escape");
    let (ok, _, _) = finish(child);
    assert!(!ok);
    s.button(BTN_LEFT, false);
}

#[test]
#[ignore]
fn ocr_escape_cancels() {
    let d = start();
    let _text = show_text("Good morning");
    let child = spawn_ocr(&d, true);
    seat().key("Escape");
    let (ok, out, err) = finish(child);
    assert!(!ok);
    assert_eq!(out, "");
    assert_eq!(err.trim(), "pock: cancelled");
    assert!(overlay_gone());
}

#[test]
#[ignore]
fn ocr_right_click_cancels() {
    let d = start();
    let _text = show_text("Good morning");
    let child = spawn_ocr(&d, true);
    seat().click(600, 600, BTN_RIGHT);
    let (ok, _, err) = finish(child);
    assert!(!ok);
    assert_eq!(err.trim(), "pock: cancelled");
    assert!(overlay_gone());
}

#[test]
#[ignore]
fn ocr_popup_translates_and_records_ocr_origin() {
    let d = start();
    let text = show_text("Good morning");
    let child = spawn_ocr(&d, false);
    let (ok, _, err) = finish(child);
    assert!(ok, "{err}");
    seat().click(text.centre.0, text.centre.1, BTN_LEFT);
    let json = || String::from_utf8(d.run(&["history", "--json"]).stdout).unwrap();
    assert!(wait_until(8000, || json().contains("Good morning")), "{}", json());
    let h = json();
    assert!(h.contains("\"origin\":\"ocr\"") && has_arabic(&h), "{h}");
    seat().key("Escape");
}

#[test]
#[ignore]
fn window_reads_the_focused_window() {
    let d = start();
    let _text = show_text("Good morning");
    let out = d.run(&["window", "--print"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Good morning"), "{}", String::from_utf8_lossy(&out.stdout));
}

fn sway_tree() -> String {
    let sock = std::env::var("SWAYSOCK").unwrap();
    String::from_utf8(std::process::Command::new("swaymsg").args(["-s", &sock, "-t", "get_tree"]).output().unwrap().stdout).unwrap()
}

#[test]
#[ignore]
fn archive_opens_as_a_wayland_window() {
    let d = start();
    let mut child = env_cmd(d.dir.path(), &bin()).arg("archive").stderr(std::process::Stdio::piped()).spawn().unwrap();
    let shown = wait_until(8000, || sway_tree().contains("\"app_id\": \"pock\""));
    if shown && std::env::var_os("POCK_TEST_DUMP").is_some() {
        std::thread::sleep(Duration::from_millis(800));
        dump();
    }
    let _ = child.kill();
    let out = child.wait_with_output().unwrap();
    assert!(shown, "no pock window in sway: {}", String::from_utf8_lossy(&out.stderr));
}

fn with_config(d: &Daemon, extra: &str) {
    let path = d.dir.path().join("config/pock/config.toml");
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str(extra);
    std::fs::write(&path, text).unwrap();
    assert!(d.run(&["reload"]).status.success());
}

#[test]
#[ignore]
fn select_popup_closes_by_itself() {
    let d = start();
    with_config(&d, "[select]\nenabled = true\ndelay_ms = 0\nclose_after_ms = 1500\n");
    let s = seat();
    s.move_to(300, 300);
    s.set_primary("good morning");
    assert!(wait_until(3000, || shown().is_some()), "the select popup did not show");
    let start = Instant::now();
    assert!(gone(), "the select popup should close by itself");
    assert!(start.elapsed() > Duration::from_millis(700), "closed too soon");
}

#[test]
#[ignore]
fn select_popup_stays_while_the_mouse_is_on_it() {
    let d = start();
    with_config(&d, "[select]\nenabled = true\ndelay_ms = 0\nclose_after_ms = 800\n");
    let s = seat();
    s.move_to(300, 300);
    s.set_primary("good morning");
    let (x, y, w, h) = settle().expect("the select popup did not show");
    s.move_to(x + w / 2, y + h / 2);
    std::thread::sleep(Duration::from_millis(2000));
    assert!(shown().is_some(), "the popup should stay while the mouse is on it");
    s.move_to(WIDTH - 1, HEIGHT - 1);
    assert!(wait_until(3000, || shown().is_none()), "the popup should close once the mouse leaves");
}
