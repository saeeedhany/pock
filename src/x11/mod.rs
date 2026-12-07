pub mod atoms;
pub mod clipboard;
pub mod desktop;
pub mod display;
pub mod keymap;
pub mod overlay;
pub mod selection;
pub mod window;

pub use crate::desktop::{Monitor, clamp, monitor_at, place};
pub use crate::keys::{
    Bindings, KeyIntent, MOD_CONTROL, MOD_LOCK, MOD_SHIFT, TypingKey, XK_ESCAPE, classify, is_modifier, key_name_to_keysym, keysym_char, parse_chord,
    typing_chord, typing_input,
};
pub use atoms::Atoms;
pub use clipboard::Clipboard;
pub use desktop::X11Desktop;
pub use display::{buttons_held, compositor_running, focused_classes, monitors, pointer, resource_text, target_window, window_rect, wm_class};
pub use keymap::{Keymap, event_group, use_xkb, watch_keymap};
pub use selection::{Which, read_selection, read_text, watch_primary};
pub use window::{PopupWindow, create_control_window, grab_keyboard, put_image_bands, select_raw_buttons, set_raw_motion, ungrab_keyboard};

#[derive(Debug, thiserror::Error)]
pub enum X11Error {
    #[error("cannot open display: {0}")]
    Connect(#[from] x11rb::errors::ConnectError),
    #[error("X connection: {0}")]
    Connection(#[from] x11rb::errors::ConnectionError),
    #[error("X request failed: {0}")]
    Reply(#[from] x11rb::errors::ReplyError),
    #[error("X request failed: {0}")]
    ReplyOrId(#[from] x11rb::errors::ReplyOrIdError),
    #[error("{0}")]
    Other(String),
}
