use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
pub enum Request {
    Ping,
    Popup {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
    },
    Reload,
    Quit,
    Ocr {
        #[serde(default)]
        print: bool,
    },
    Select {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on: Option<bool>,
    },
    Window {
        #[serde(default)]
        print: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl Response {
    pub fn ok() -> Response {
        Response { ok: true, error: None, text: None }
    }

    pub fn error(message: impl Into<String>) -> Response {
        Response { ok: false, error: Some(message.into()), text: None }
    }

    pub fn text(text: impl Into<String>) -> Response {
        Response { ok: true, error: None, text: Some(text.into()) }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    #[error("pock daemon is not running")]
    NotRunning,
    #[error("pock daemon is already running")]
    AlreadyRunning,
    #[error("daemon connection: {0}")]
    Io(#[from] std::io::Error),
    #[error("daemon sent an invalid reply: {0}")]
    Protocol(String),
    #[error("could not start the daemon, see {0}")]
    StartFailed(String),
}

fn uid() -> u32 {
    std::fs::metadata("/proc/self").map_or(0, |m| m.uid())
}

const MAX_SOCKET_PATH: usize = 100;

pub fn socket_path_in(runtime: Option<PathBuf>, uid: u32) -> PathBuf {
    match runtime {
        Some(dir) if dir.is_absolute() && dir.join("pock.sock").as_os_str().len() <= MAX_SOCKET_PATH => dir.join("pock.sock"),
        _ => PathBuf::from(format!("/tmp/pock-{uid}.sock")),
    }
}

pub fn socket_path() -> PathBuf {
    socket_path_in(std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from), uid())
}

pub fn send(path: &Path, req: &Request, timeout: Option<Duration>) -> Result<Response, IpcError> {
    let mut stream = match UnixStream::connect(path) {
        Ok(s) => s,
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => return Err(IpcError::NotRunning),
        Err(e) => return Err(IpcError::Io(e)),
    };
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(Some(timeout.unwrap_or(Duration::from_secs(5))))?;
    let mut line = serde_json::to_string(req).map_err(|e| IpcError::Protocol(e.to_string()))?;
    line.push('\n');
    stream.write_all(line.as_bytes())?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply)?;
    if reply.trim().is_empty() {
        return Err(IpcError::Protocol("empty reply".to_string()));
    }
    serde_json::from_str(&reply).map_err(|e| IpcError::Protocol(e.to_string()))
}

pub struct Server {
    listener: UnixListener,
    path: PathBuf,
}

pub struct ServerGuard {
    path: PathBuf,
    pub thread: std::thread::JoinHandle<()>,
}

impl Drop for ServerGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Server {
    pub fn bind(path: &Path) -> Result<Server, IpcError> {
        if path.exists() {
            if UnixStream::connect(path).is_ok() {
                return Err(IpcError::AlreadyRunning);
            }
            std::fs::remove_file(path)?;
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let listener = UnixListener::bind(path)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        Ok(Server { listener, path: path.to_path_buf() })
    }

    pub fn spawn(self, handler: impl Fn(Request) -> Response + Send + Sync + 'static) -> ServerGuard {
        let path = self.path.clone();
        let handler = std::sync::Arc::new(handler);
        let thread = std::thread::spawn(move || {
            for stream in self.listener.incoming() {
                let Ok(stream) = stream else { continue };
                let handler = handler.clone();
                std::thread::spawn(move || {
                    let _ = serve_one(stream, handler.as_ref());
                });
            }
        });
        ServerGuard { path, thread }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if self.listener.local_addr().is_ok() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn serve_one(stream: UnixStream, handler: &impl Fn(Request) -> Response) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut line = String::new();
    BufReader::new(stream.try_clone()?).read_line(&mut line)?;
    let reply = match serde_json::from_str::<Request>(&line) {
        Ok(req) => handler(req),
        Err(_) => Response::error("bad request"),
    };
    let mut out = serde_json::to_string(&reply).unwrap_or_else(|_| "{\"ok\":false}".to_string());
    out.push('\n');
    let mut stream = stream;
    stream.write_all(out.as_bytes())
}

pub fn ensure_daemon(path: &Path, exe: &Path, timeout: Duration) -> Result<(), IpcError> {
    if UnixStream::connect(path).is_ok() {
        return Ok(());
    }
    let log = crate::config::log_path();
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let out = std::fs::OpenOptions::new().create(true).append(true).open(&log)?;
    let err = out.try_clone()?;
    Command::new(exe).arg("daemon").stdin(Stdio::null()).stdout(Stdio::from(out)).stderr(Stdio::from(err)).process_group(0).spawn()?;
    let started = Instant::now();
    while started.elapsed() < timeout {
        if UnixStream::connect(path).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err(IpcError::StartFailed(log.display().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixStream;

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn ok() -> Response {
        Response::ok()
    }

    #[test]
    fn ocr_wire_format() {
        assert_eq!(serde_json::to_string(&Request::Ocr { print: true }).unwrap(), r#"{"cmd":"ocr","print":true}"#);
        assert_eq!(serde_json::from_str::<Request>(r#"{"cmd":"ocr"}"#).unwrap(), Request::Ocr { print: false });
        assert_eq!(serde_json::to_string(&Response::ok()).unwrap(), r#"{"ok":true}"#);
        assert_eq!(serde_json::to_string(&Response::text("hi")).unwrap(), r#"{"ok":true,"text":"hi"}"#);
    }

    #[test]
    fn send_without_timeout_waits() {
        let d = dir();
        let p = d.path().join("s.sock");
        let _h = Server::bind(&p).unwrap().spawn(|_| {
            std::thread::sleep(Duration::from_millis(300));
            Response::text("late")
        });
        assert_eq!(send(&p, &Request::Ocr { print: true }, None).unwrap().text.as_deref(), Some("late"));
        assert!(send(&p, &Request::Ocr { print: true }, Some(Duration::from_millis(50))).is_err());
    }

    #[test]
    fn window_wire_format() {
        assert_eq!(serde_json::to_string(&Request::Window { print: true }).unwrap(), r#"{"cmd":"window","print":true}"#);
        assert_eq!(serde_json::from_str::<Request>(r#"{"cmd":"window"}"#).unwrap(), Request::Window { print: false });
    }

    #[test]
    fn select_wire_format() {
        assert_eq!(serde_json::to_string(&Request::Select { on: Some(true) }).unwrap(), r#"{"cmd":"select","on":true}"#);
        assert_eq!(serde_json::from_str::<Request>(r#"{"cmd":"select"}"#).unwrap(), Request::Select { on: None });
    }

    #[test]
    fn request_wire_format() {
        assert_eq!(serde_json::to_string(&Request::Popup { text: Some("hi".into()), target: None }).unwrap(), r#"{"cmd":"popup","text":"hi"}"#);
        assert_eq!(
            serde_json::to_string(&Request::Popup { text: Some("hi".into()), target: Some("fr".into()) }).unwrap(),
            r#"{"cmd":"popup","text":"hi","target":"fr"}"#
        );
        assert_eq!(serde_json::from_str::<Request>(r#"{"cmd":"ping"}"#).unwrap(), Request::Ping);
        assert_eq!(serde_json::from_str::<Request>(r#"{"cmd":"popup"}"#).unwrap(), Request::Popup { text: None, target: None });
    }

    #[test]
    fn round_trip() {
        let d = dir();
        let p = d.path().join("s.sock");
        let _h = Server::bind(&p).unwrap().spawn(|r| Response { ok: r == Request::Ping, error: None, text: None });
        assert!(send(&p, &Request::Ping, Some(Duration::from_secs(1))).unwrap().ok);
        assert!(!send(&p, &Request::Reload, Some(Duration::from_secs(1))).unwrap().ok);
    }

    #[test]
    fn not_running() {
        let d = dir();
        assert!(matches!(send(&d.path().join("none.sock"), &Request::Ping, Some(Duration::from_millis(200))), Err(IpcError::NotRunning)));
    }

    #[test]
    fn stale_socket_is_replaced() {
        let d = dir();
        let p = d.path().join("s.sock");
        drop(std::os::unix::net::UnixListener::bind(&p).unwrap());
        assert!(p.exists());
        let _h = Server::bind(&p).unwrap().spawn(|_| ok());
        assert!(send(&p, &Request::Ping, Some(Duration::from_secs(1))).unwrap().ok);
    }

    #[test]
    fn second_server_refused() {
        let d = dir();
        let p = d.path().join("s.sock");
        let _h = Server::bind(&p).unwrap().spawn(|_| ok());
        assert!(matches!(Server::bind(&p), Err(IpcError::AlreadyRunning)));
    }

    #[test]
    fn bad_request_line() {
        let d = dir();
        let p = d.path().join("s.sock");
        let _h = Server::bind(&p).unwrap().spawn(|_| ok());
        let mut s = UnixStream::connect(&p).unwrap();
        s.write_all(b"nonsense\n").unwrap();
        let mut line = String::new();
        BufReader::new(s).read_line(&mut line).unwrap();
        let reply: Response = serde_json::from_str(&line).unwrap();
        assert_eq!(reply, Response::error("bad request"));
    }

    #[test]
    fn socket_is_private() {
        let d = dir();
        let p = d.path().join("s.sock");
        let _s = Server::bind(&p).unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn drop_removes_socket() {
        let d = dir();
        let p = d.path().join("s.sock");
        drop(Server::bind(&p).unwrap());
        assert!(!p.exists());
    }

    #[test]
    fn long_runtime_dir_falls_back_to_tmp() {
        let long = PathBuf::from(format!("/{}", "d".repeat(120)));
        assert_eq!(socket_path_in(Some(long), 1000), PathBuf::from("/tmp/pock-1000.sock"));
        assert_eq!(socket_path_in(Some(PathBuf::from("/run/user/1000")), 1000), PathBuf::from("/run/user/1000/pock.sock"));
        assert_eq!(socket_path_in(Some(PathBuf::from("relative")), 7), PathBuf::from("/tmp/pock-7.sock"));
        assert_eq!(socket_path_in(None, 7), PathBuf::from("/tmp/pock-7.sock"));
    }

    #[test]
    fn silent_listener_counts_as_running() {
        let d = dir();
        let p = d.path().join("s.sock");
        let _busy = std::os::unix::net::UnixListener::bind(&p).unwrap();
        assert!(matches!(Server::bind(&p), Err(IpcError::AlreadyRunning)));
        assert!(ensure_daemon(&p, Path::new("/nonexistent"), Duration::from_millis(100)).is_ok());
    }

    #[test]
    fn slow_request_does_not_block_others() {
        let d = dir();
        let p = d.path().join("s.sock");
        let _h = Server::bind(&p).unwrap().spawn(|r| {
            if r == Request::Reload {
                std::thread::sleep(Duration::from_millis(800));
            }
            Response::ok()
        });
        let slow = {
            let p = p.clone();
            std::thread::spawn(move || send(&p, &Request::Reload, Some(Duration::from_secs(2))))
        };
        std::thread::sleep(Duration::from_millis(50));
        let start = std::time::Instant::now();
        assert!(send(&p, &Request::Ping, Some(Duration::from_secs(1))).unwrap().ok);
        assert!(start.elapsed() < Duration::from_millis(300));
        assert!(slow.join().unwrap().unwrap().ok);
    }
}
