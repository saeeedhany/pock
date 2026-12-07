use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use crate::ocr::Region;

const TIMEOUT: Duration = Duration::from_millis(500);
const SWAY_MAGIC: &[u8] = b"i3-ipc";
const SWAY_RUN_COMMAND: u32 = 0;
const SWAY_GET_TREE: u32 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Compositor {
    Hyprland(PathBuf),
    Sway(PathBuf),
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focused {
    pub classes: Vec<String>,
    pub rect: Option<Region>,
}

impl Compositor {
    pub fn detect() -> Compositor {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
        if let Some(sig) = var("HYPRLAND_INSTANCE_SIGNATURE") {
            let runtime = var("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
            let socket = [runtime.join("hypr"), PathBuf::from("/tmp/hypr")]
                .into_iter()
                .map(|d| d.join(&sig).join(".socket.sock"))
                .find(|p| p.exists())
                .unwrap_or_else(|| runtime.join("hypr").join(&sig).join(".socket.sock"));
            return Compositor::Hyprland(socket);
        }
        match var("SWAYSOCK") {
            Some(s) => Compositor::Sway(PathBuf::from(s)),
            None => Compositor::Other,
        }
    }

    pub fn pointer(&self) -> Option<(i16, i16)> {
        match self {
            Compositor::Hyprland(socket) => parse_cursorpos(&hyprland(socket, "cursorpos").ok()?),
            _ => None,
        }
    }

    pub fn nudge(&self) {
        if let Compositor::Sway(socket) = self {
            let _ = sway(socket, SWAY_RUN_COMMAND, b"seat - cursor move 0 0");
        }
    }

    pub fn focused(&self) -> Option<Focused> {
        match self {
            Compositor::Hyprland(socket) => hyprland_window(&serde_json::from_str(&hyprland(socket, "j/activewindow").ok()?).ok()?),
            Compositor::Sway(socket) => sway_focused(&serde_json::from_slice(&sway(socket, SWAY_GET_TREE, b"").ok()?).ok()?),
            Compositor::Other => None,
        }
    }
}

fn connect(socket: &PathBuf) -> std::io::Result<UnixStream> {
    let stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    Ok(stream)
}

fn hyprland(socket: &PathBuf, command: &str) -> std::io::Result<String> {
    let mut stream = connect(socket)?;
    stream.write_all(command.as_bytes())?;
    let mut out = String::new();
    stream.read_to_string(&mut out)?;
    Ok(out)
}

fn sway(socket: &PathBuf, kind: u32, payload: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut stream = connect(socket)?;
    let mut msg = SWAY_MAGIC.to_vec();
    msg.extend_from_slice(&(payload.len() as u32).to_ne_bytes());
    msg.extend_from_slice(&kind.to_ne_bytes());
    msg.extend_from_slice(payload);
    stream.write_all(&msg)?;
    let mut head = [0u8; 14];
    stream.read_exact(&mut head)?;
    if &head[..6] != SWAY_MAGIC {
        return Err(std::io::Error::other("not a sway reply"));
    }
    let len = u32::from_ne_bytes([head[6], head[7], head[8], head[9]]) as usize;
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body)?;
    Ok(body)
}

pub fn parse_cursorpos(text: &str) -> Option<(i16, i16)> {
    let (x, y) = text.trim().split_once(',')?;
    let num = |s: &str| s.trim().parse::<f64>().ok().map(|v| v.round().clamp(i16::MIN as f64, i16::MAX as f64) as i16);
    Some((num(x)?, num(y)?))
}

fn region(x: &Value, y: &Value, w: &Value, h: &Value) -> Option<Region> {
    let w = u32::try_from(w.as_i64()?).ok().filter(|w| *w > 0)?;
    let h = u32::try_from(h.as_i64()?).ok().filter(|h| *h > 0)?;
    Some(Region { x: i32::try_from(x.as_i64()?).ok()?, y: i32::try_from(y.as_i64()?).ok()?, w, h })
}

fn classes(values: &[Option<&Value>]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in values.iter().filter_map(|v| v.and_then(Value::as_str)).filter(|s| !s.is_empty()) {
        if !out.iter().any(|c| c == s) {
            out.push(s.to_string());
        }
    }
    out
}

pub fn hyprland_window(v: &Value) -> Option<Focused> {
    let (at, size) = (v.get("at")?, v.get("size")?);
    let rect = region(at.get(0)?, at.get(1)?, size.get(0)?, size.get(1)?);
    Some(Focused { classes: classes(&[v.get("class"), v.get("initialClass")]), rect })
}

pub fn sway_focused(tree: &Value) -> Option<Focused> {
    if tree.get("focused").and_then(Value::as_bool) == Some(true) && tree.get("type").and_then(Value::as_str) != Some("workspace") {
        let r = tree.get("rect")?;
        let props = tree.get("window_properties");
        return Some(Focused {
            classes: classes(&[tree.get("app_id"), props.and_then(|p| p.get("class")), props.and_then(|p| p.get("instance"))]),
            rect: region(r.get("x")?, r.get("y")?, r.get("width")?, r.get("height")?),
        });
    }
    ["nodes", "floating_nodes"].iter().filter_map(|k| tree.get(*k).and_then(Value::as_array)).flatten().find_map(sway_focused)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cursorpos_reply() {
        assert_eq!(parse_cursorpos("812, 344\n"), Some((812, 344)));
        assert_eq!(parse_cursorpos("-20, 1500"), Some((-20, 1500)));
        assert_eq!(parse_cursorpos("12.6,3.2"), Some((13, 3)));
        assert_eq!(parse_cursorpos("unknown request"), None);
    }

    #[test]
    fn hyprland_active_window() {
        let v = json!({"at": [40, 60], "size": [800, 600], "class": "firefox", "initialClass": "firefox"});
        assert_eq!(hyprland_window(&v), Some(Focused { classes: vec!["firefox".into()], rect: Some(Region { x: 40, y: 60, w: 800, h: 600 }) }));
        assert_eq!(hyprland_window(&json!({})), None);
    }

    #[test]
    fn sway_tree_finds_the_focused_window() {
        let tree = json!({"type": "root", "focused": false, "nodes": [
            {"type": "output", "focused": false, "nodes": [
                {"type": "workspace", "focused": false, "nodes": [
                    {"type": "con", "focused": false, "app_id": "foot", "rect": {"x": 0, "y": 0, "width": 640, "height": 1024}},
                ], "floating_nodes": [
                    {"type": "floating_con", "focused": true, "app_id": null, "window_properties": {"class": "KeePassXC", "instance": "keepassxc"},
                     "rect": {"x": 700, "y": 100, "width": 400, "height": 300}},
                ]},
            ]},
        ]});
        let f = sway_focused(&tree).unwrap();
        assert_eq!(f.classes, vec!["KeePassXC".to_string(), "keepassxc".to_string()]);
        assert_eq!(f.rect, Some(Region { x: 700, y: 100, w: 400, h: 300 }));
    }

    #[test]
    fn sway_focused_workspace_is_no_window() {
        let tree = json!({"type": "root", "focused": false, "nodes": [{"type": "workspace", "focused": true, "rect": {"x": 0, "y": 0, "width": 9, "height": 9}, "nodes": []}]});
        assert_eq!(sway_focused(&tree), None);
    }
}
