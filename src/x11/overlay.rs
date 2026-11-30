use std::time::Duration;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, GrabMode, GrabStatus, ImageFormat, Rectangle, StackMode, Window,
    WindowClass,
};

use crate::ocr::Region;
use crate::theme::Color;
use crate::x11::X11Error;
use crate::x11::window::put_image_bands;

const DRAG_THRESHOLD: i16 = 4;
const XC_CROSSHAIR: u16 = 34;
const GRAB_ATTEMPTS: u32 = 200;

pub struct Capture {
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gesture {
    Line((i16, i16)),
    Box(Region),
}

pub fn gesture(press: (i16, i16), release: (i16, i16)) -> Gesture {
    let (dx, dy) = ((release.0 - press.0).abs(), (release.1 - press.1).abs());
    if dx < DRAG_THRESHOLD && dy < DRAG_THRESHOLD {
        return Gesture::Line(release);
    }
    Gesture::Box(Region { x: press.0.min(release.0) as i32, y: press.1.min(release.1) as i32, w: dx as u32, h: dy as u32 })
}

pub fn dim(data: &mut [u8]) {
    for px in data.as_chunks_mut::<4>().0 {
        for c in &mut px[..3] {
            *c = (*c as u16 * 3 / 4) as u8;
        }
    }
}

pub fn subtract(a: Region, b: Region) -> Vec<Region> {
    let (ax1, ay1) = (a.x + a.w as i32, a.y + a.h as i32);
    let (ix0, iy0) = (a.x.max(b.x), a.y.max(b.y));
    let (ix1, iy1) = (ax1.min(b.x + b.w as i32), ay1.min(b.y + b.h as i32));
    if ix1 <= ix0 || iy1 <= iy0 {
        return vec![a];
    }
    let piece = |x0: i32, y0: i32, x1: i32, y1: i32| (x1 > x0 && y1 > y0).then(|| Region { x: x0, y: y0, w: (x1 - x0) as u32, h: (y1 - y0) as u32 });
    [piece(a.x, a.y, ax1, iy0), piece(a.x, iy1, ax1, ay1), piece(a.x, iy0, ix0, iy1), piece(ix1, iy0, ax1, iy1)].into_iter().flatten().collect()
}

pub fn capture_root(conn: &impl Connection, root: Window) -> Result<Capture, X11Error> {
    let geo = conn.get_geometry(root)?.reply()?;
    let (w, h) = (geo.width, geo.height);
    let r = conn.get_image(ImageFormat::Z_PIXMAP, root, 0, 0, w, h, !0)?.reply()?;
    let stride = w as usize * 4;
    if !matches!(r.depth, 24 | 32) || r.data.len() < stride * h as usize {
        return Err(X11Error::Other(format!("cannot read the screen at depth {}", r.depth)));
    }
    Ok(Capture { width: w as u32, height: h as u32, stride, data: r.data })
}

pub struct Overlay {
    pub id: Window,
    bright: u32,
    dimmed: u32,
    gc: u32,
    outline: u32,
    cursor: u32,
    shown: Option<Region>,
}

fn pixel_value(c: Color) -> u32 {
    (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32
}

fn grab_pointer(conn: &impl Connection, window: Window, cursor: u32) -> Result<bool, X11Error> {
    let mask = EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION;
    for _ in 0..GRAB_ATTEMPTS {
        let r = conn.grab_pointer(false, window, mask, GrabMode::ASYNC, GrabMode::ASYNC, x11rb::NONE, cursor, x11rb::CURRENT_TIME)?.reply()?;
        if r.status == GrabStatus::SUCCESS {
            return Ok(true);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(false)
}

fn rect(r: Region) -> Rectangle {
    Rectangle { x: r.x as i16, y: r.y as i16, width: r.w.min(u16::MAX as u32) as u16, height: r.h.min(u16::MAX as u32) as u16 }
}

impl Overlay {
    pub fn open(conn: &impl Connection, screen: usize, capture: &Capture, accent: Color) -> Result<Overlay, X11Error> {
        let s = &conn.setup().roots[screen];
        let (root, depth) = (s.root, s.root_depth);
        let (w, h) = (capture.width as u16, capture.height as u16);
        let bright = conn.generate_id()?;
        let dimmed = conn.generate_id()?;
        let gc = conn.generate_id()?;
        let outline = conn.generate_id()?;
        let cursor = conn.generate_id()?;
        let id = conn.generate_id()?;
        let overlay = Overlay { id, bright, dimmed, gc, outline, cursor, shown: None };
        let built = (|| -> Result<(), X11Error> {
            conn.create_pixmap(depth, bright, root, w, h)?;
            conn.create_pixmap(depth, dimmed, root, w, h)?;
            conn.create_gc(gc, root, &CreateGCAux::new().graphics_exposures(0))?;
            conn.create_gc(outline, root, &CreateGCAux::new().graphics_exposures(0).foreground(pixel_value(accent)))?;
            put_image_bands(conn, bright, gc, depth, w, h, &capture.data)?;
            let mut dark = capture.data.clone();
            dim(&mut dark);
            put_image_bands(conn, dimmed, gc, depth, w, h, &dark)?;
            let font = conn.generate_id()?;
            conn.open_font(font, b"cursor")?;
            conn.create_glyph_cursor(cursor, font, font, XC_CROSSHAIR, XC_CROSSHAIR + 1, 0xffff, 0xffff, 0xffff, 0, 0, 0)?;
            conn.close_font(font)?;
            let aux = CreateWindowAux::new()
                .override_redirect(1)
                .background_pixmap(dimmed)
                .border_pixel(0)
                .cursor(cursor)
                .event_mask(EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION);
            conn.create_window(depth, id, root, 0, 0, w, h, 0, WindowClass::INPUT_OUTPUT, s.root_visual, &aux)?;
            conn.map_window(id)?;
            conn.configure_window(id, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE))?;
            conn.flush()?;
            if !grab_pointer(conn, id, cursor)? {
                return Err(X11Error::Other("another program is holding the mouse".to_string()));
            }
            if !crate::x11::grab_keyboard(conn, id, GRAB_ATTEMPTS)? {
                return Err(X11Error::Other("another program is holding the keyboard".to_string()));
            }
            Ok(())
        })();
        match built {
            Ok(()) => Ok(overlay),
            Err(e) => {
                let _ = overlay.close(conn);
                Err(e)
            }
        }
    }

    pub fn show_box(&mut self, conn: &impl Connection, region: Option<Region>) -> Result<(), X11Error> {
        if region == self.shown {
            return Ok(());
        }
        if let Some(new) = region {
            let r = rect(new);
            conn.copy_area(self.bright, self.id, self.gc, r.x, r.y, r.x, r.y, r.width, r.height)?;
        }
        if let Some(old) = self.shown.take() {
            let gone = match region {
                Some(new) => subtract(old, new),
                None => vec![old],
            };
            for piece in gone {
                let r = rect(piece);
                conn.clear_area(false, self.id, r.x, r.y, r.width, r.height)?;
            }
        }
        if let Some(new) = region {
            let r = rect(new);
            if r.width > 1 && r.height > 1 {
                let edge = Rectangle { width: r.width - 1, height: r.height - 1, ..r };
                conn.poly_rectangle(self.id, self.outline, &[edge])?;
            }
            self.shown = Some(new);
        }
        conn.flush()?;
        Ok(())
    }

    pub fn close(self, conn: &impl Connection) -> Result<(), X11Error> {
        let _ = conn.ungrab_pointer(x11rb::CURRENT_TIME);
        let _ = conn.ungrab_keyboard(x11rb::CURRENT_TIME);
        let _ = conn.destroy_window(self.id);
        let _ = conn.free_pixmap(self.bright);
        let _ = conn.free_pixmap(self.dimmed);
        let _ = conn.free_gc(self.gc);
        let _ = conn.free_gc(self.outline);
        let _ = conn.free_cursor(self.cursor);
        conn.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_move_is_a_click() {
        assert_eq!(gesture((10, 10), (13, 12)), Gesture::Line((13, 12)));
        assert_eq!(gesture((10, 10), (10, 10)), Gesture::Line((10, 10)));
    }

    #[test]
    fn drag_makes_a_box_in_any_direction() {
        assert_eq!(gesture((10, 10), (30, 5)), Gesture::Box(Region { x: 10, y: 5, w: 20, h: 5 }));
        assert_eq!(gesture((30, 30), (26, 30)), Gesture::Box(Region { x: 26, y: 30, w: 4, h: 0 }));
        assert_eq!(gesture((30, 30), (30, 34)), Gesture::Box(Region { x: 30, y: 30, w: 0, h: 4 }));
    }

    fn area(rs: &[Region]) -> u32 {
        rs.iter().map(|r| r.w * r.h).sum()
    }

    #[test]
    fn subtract_leaves_only_the_uncovered_parts() {
        let a = Region { x: 10, y: 10, w: 100, h: 50 };
        assert!(subtract(a, a).is_empty());
        assert!(subtract(a, Region { x: 0, y: 0, w: 200, h: 200 }).is_empty());
        assert_eq!(subtract(a, Region { x: 500, y: 500, w: 5, h: 5 }), vec![a]);
        let grown = subtract(a, Region { x: 10, y: 10, w: 120, h: 50 });
        assert_eq!(grown, Vec::<Region>::new());
        let shrunk = subtract(a, Region { x: 10, y: 10, w: 60, h: 30 });
        assert_eq!(area(&shrunk), 100 * 50 - 60 * 30);
        for r in &shrunk {
            assert!(r.x >= 10 && r.y >= 10 && r.x + r.w as i32 <= 110 && r.y + r.h as i32 <= 60);
            assert!(r.x >= 70 || r.y >= 40, "{r:?} overlaps the kept part");
        }
        let inner = subtract(a, Region { x: 40, y: 20, w: 20, h: 10 });
        assert_eq!(area(&inner), 100 * 50 - 20 * 10);
        assert_eq!(inner.len(), 4);
    }

    #[test]
    fn dim_darkens_colour_bytes() {
        let mut d = vec![200, 100, 0, 0, 255, 4, 8, 9];
        dim(&mut d);
        assert_eq!(d, vec![150, 75, 0, 0, 191, 3, 6, 9]);
    }
}
