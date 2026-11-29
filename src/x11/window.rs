use std::time::Duration;

use x11rb::connection::Connection;
use x11rb::protocol::xinput::{self, ConnectionExt as _, XIEventMask};
use x11rb::protocol::xproto::{
    AtomEnum, ColormapAlloc, ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask, GrabMode, GrabStatus, ImageFormat, PropMode, StackMode, VisualClass, Window, WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;

use crate::x11::{Atoms, X11Error};

pub fn create_control_window(conn: &impl Connection, screen: usize) -> Result<Window, X11Error> {
    let root = conn.setup().roots[screen].root;
    let id = conn.generate_id()?;
    conn.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        id,
        root,
        -10,
        -10,
        1,
        1,
        0,
        WindowClass::INPUT_OUTPUT,
        x11rb::COPY_FROM_PARENT,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY),
    )?;
    conn.flush()?;
    Ok(id)
}

pub struct PopupWindow {
    pub id: Window,
    gc: u32,
    depth: u8,
    x: i16,
    y: i16,
    w: u16,
    h: u16,
    visible: bool,
}

impl PopupWindow {
    pub fn create(conn: &impl Connection, screen: usize, argb: bool, atoms: &Atoms) -> Result<PopupWindow, X11Error> {
        let s = &conn.setup().roots[screen];
        let root = s.root;
        let argb_visual = if argb {
            s.allowed_depths
                .iter()
                .filter(|d| d.depth == 32)
                .flat_map(|d| d.visuals.iter())
                .find(|v| v.class == VisualClass::TRUE_COLOR)
                .map(|v| v.visual_id)
        } else {
            None
        };
        let id = conn.generate_id()?;
        let mut aux = CreateWindowAux::new()
            .override_redirect(1)
            .background_pixel(0)
            .border_pixel(0)
            .event_mask(EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE);
        let (depth, visual) = match argb_visual {
            Some(v) => {
                let cmap = conn.generate_id()?;
                conn.create_colormap(ColormapAlloc::NONE, cmap, root, v)?;
                aux = aux.colormap(cmap);
                (32, v)
            }
            None => (s.root_depth, s.root_visual),
        };
        conn.create_window(depth, id, root, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, visual, &aux)?;
        conn.change_property8(PropMode::REPLACE, id, AtomEnum::WM_CLASS, AtomEnum::STRING, b"pock\0pock\0")?;
        conn.change_property8(PropMode::REPLACE, id, atoms._NET_WM_NAME, atoms.UTF8_STRING, b"pock")?;
        conn.change_property32(PropMode::REPLACE, id, atoms._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, &[atoms._NET_WM_WINDOW_TYPE_POPUP_MENU])?;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, id, &CreateGCAux::new().graphics_exposures(0))?;
        conn.flush()?;
        Ok(PopupWindow { id, gc, depth, x: 0, y: 0, w: 1, h: 1, visible: false })
    }

    pub fn is_argb(&self) -> bool {
        self.depth == 32
    }

    pub fn show(&mut self, conn: &impl Connection, x: i16, y: i16, w: u16, h: u16) -> Result<(), X11Error> {
        conn.configure_window(
            self.id,
            &ConfigureWindowAux::new().x(x as i32).y(y as i32).width(w as u32).height(h as u32).stack_mode(StackMode::ABOVE),
        )?;
        if !self.visible {
            conn.map_window(self.id)?;
        }
        conn.flush()?;
        (self.x, self.y, self.w, self.h, self.visible) = (x, y, w, h, true);
        Ok(())
    }

    pub fn move_to(&mut self, conn: &impl Connection, x: i16, y: i16) -> Result<(), X11Error> {
        if (x, y) == (self.x, self.y) {
            return Ok(());
        }
        conn.configure_window(self.id, &ConfigureWindowAux::new().x(x as i32).y(y as i32))?;
        conn.flush()?;
        (self.x, self.y) = (x, y);
        Ok(())
    }

    pub fn present(&self, conn: &impl Connection, bgra: &[u8], w: u16, h: u16) -> Result<(), X11Error> {
        put_image_bands(conn, self.id, self.gc, self.depth, w, h, bgra)?;
        conn.flush()?;
        Ok(())
    }

    pub fn hide(&mut self, conn: &impl Connection) -> Result<(), X11Error> {
        if self.visible {
            conn.unmap_window(self.id)?;
            conn.flush()?;
        }
        self.visible = false;
        Ok(())
    }

    pub fn rect(&self) -> (i16, i16, u16, u16) {
        (self.x, self.y, self.w, self.h)
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }
}

pub fn put_image_bands(conn: &impl Connection, drawable: u32, gc: u32, depth: u8, w: u16, h: u16, data: &[u8]) -> Result<(), X11Error> {
    let row = w as usize * 4;
    if row == 0 || data.len() < row * h as usize {
        return Err(X11Error::Other("image size does not match the window".to_string()));
    }
    let budget = conn.maximum_request_bytes().saturating_sub(64).max(row);
    let rows_per = (budget / row).max(1);
    let mut y = 0usize;
    while y < h as usize {
        let n = rows_per.min(h as usize - y);
        conn.put_image(ImageFormat::Z_PIXMAP, drawable, gc, w, n as u16, 0, y as i16, 0, depth, &data[y * row..(y + n) * row])?;
        y += n;
    }
    Ok(())
}

pub fn grab_keyboard(conn: &impl Connection, window: Window, attempts: u32) -> Result<bool, X11Error> {
    for _ in 0..attempts.max(1) {
        let r = conn.grab_keyboard(true, window, x11rb::CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC)?.reply()?;
        if r.status == GrabStatus::SUCCESS {
            return Ok(true);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(false)
}

pub fn ungrab_keyboard(conn: &impl Connection) -> Result<(), X11Error> {
    conn.ungrab_keyboard(x11rb::CURRENT_TIME)?;
    conn.flush()?;
    Ok(())
}

pub fn select_raw_buttons(conn: &impl Connection, root: Window) -> Result<(), X11Error> {
    conn.xinput_xi_query_version(2, 2)?.reply()?;
    set_raw_motion(conn, root, false)
}

pub fn set_raw_motion(conn: &impl Connection, root: Window, on: bool) -> Result<(), X11Error> {
    let mask = if on { XIEventMask::RAW_BUTTON_PRESS | XIEventMask::RAW_MOTION } else { XIEventMask::RAW_BUTTON_PRESS };
    conn.xinput_xi_select_events(root, &[xinput::EventMask { deviceid: xinput::Device::ALL_MASTER.into(), mask: vec![mask] }])?;
    conn.flush()?;
    Ok(())
}
