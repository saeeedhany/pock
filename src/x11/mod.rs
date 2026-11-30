pub mod atoms;
pub mod clipboard;
pub mod display;
pub mod keys;
pub mod overlay;
pub mod selection;
pub mod window;

pub use atoms::Atoms;
pub use clipboard::Clipboard;
pub use display::{
    Monitor, buttons_held, clamp, compositor_running, focused_classes, monitor_at, monitors, place, pointer, resource_text, target_window, window_rect,
    wm_class,
};
pub use keys::{
    Bindings, KeyIntent, Keymap, MOD_CONTROL, MOD_LOCK, MOD_SHIFT, TypingKey, XK_ESCAPE, classify, event_group, is_modifier, key_name_to_keysym, keysym_char,
    parse_chord, typing_chord, typing_input, use_xkb, watch_keymap,
};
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
