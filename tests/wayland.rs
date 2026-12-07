mod common;

use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::FileExt;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use common::*;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_buffer, wl_keyboard, wl_output, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop, event_created_child};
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
const BG: [u8; 3] = [0, 0, 0];
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const KEYMAP_XKB_V1: u32 = 1;

#[derive(Default)]
struct Shared {
    frame: Option<(wl_shm::Format, u32, u32, u32)>,
    done: Option<bool>,
    clipboard: Option<ZwlrDataControlOfferV1>,
    serving: String,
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
    keymap: Mutex<(String, u32)>,
    _keymap_file: Mutex<Option<std::fs::File>>,
    time: Mutex<u32>,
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
            keymap: Mutex::new(("us".to_string(), 0)),
            _keymap_file: Mutex::new(None),
            time: Mutex::new(1),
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
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            if pixel(img, x, y) != BG {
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
    s.move_to(5, 5);
    let d = Daemon::start();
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
