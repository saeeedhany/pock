use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, EventMask, PropMode, SELECTION_NOTIFY_EVENT, SelectionClearEvent, SelectionNotifyEvent, SelectionRequestEvent, Window,
};
use x11rb::wrapper::ConnectionExt as _;

use crate::x11::{Atoms, X11Error};

#[derive(Debug, Default)]
pub struct Clipboard {
    text: Option<String>,
}

impl Clipboard {
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    pub fn take(&mut self, conn: &impl Connection, window: Window, atoms: &Atoms, text: String) -> Result<(), X11Error> {
        self.text = Some(text);
        conn.set_selection_owner(window, atoms.CLIPBOARD, x11rb::CURRENT_TIME)?;
        conn.flush()?;
        Ok(())
    }

    pub fn handle_request(&self, conn: &impl Connection, atoms: &Atoms, ev: &SelectionRequestEvent) -> Result<(), X11Error> {
        let property = if ev.property == x11rb::NONE { ev.target } else { ev.property };
        let served = match &self.text {
            Some(_) if ev.selection != atoms.CLIPBOARD => false,
            Some(_) if ev.target == atoms.TARGETS => {
                conn.change_property32(
                    PropMode::REPLACE,
                    ev.requestor,
                    property,
                    AtomEnum::ATOM,
                    &[atoms.TARGETS, atoms.UTF8_STRING, atoms.STRING, atoms.TEXT],
                )?;
                true
            }
            Some(text) if ev.target == atoms.UTF8_STRING || ev.target == atoms.TEXT => {
                conn.change_property8(PropMode::REPLACE, ev.requestor, property, atoms.UTF8_STRING, text.as_bytes())?;
                true
            }
            Some(text) if ev.target == atoms.STRING => {
                let latin1: Vec<u8> = text.chars().map(|c| if (c as u32) < 0x100 { c as u8 } else { b'?' }).collect();
                conn.change_property8(PropMode::REPLACE, ev.requestor, property, atoms.STRING, &latin1)?;
                true
            }
            _ => false,
        };
        let notify = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: ev.time,
            requestor: ev.requestor,
            selection: ev.selection,
            target: ev.target,
            property: if served { property } else { x11rb::NONE },
        };
        conn.send_event(false, ev.requestor, EventMask::NO_EVENT, notify)?;
        conn.flush()?;
        Ok(())
    }

    pub fn handle_clear(&mut self, _ev: &SelectionClearEvent) {
        self.text = None;
    }
}
