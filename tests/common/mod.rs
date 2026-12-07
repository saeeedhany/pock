#![allow(dead_code)]

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

pub struct Daemon {
    pub dir: tempfile::TempDir,
    pub child: Option<std::process::Child>,
}

pub fn env_cmd(dir: &std::path::Path, program: &str) -> std::process::Command {
    let mut c = std::process::Command::new(program);
    c.env("XDG_CONFIG_HOME", dir.join("config"))
        .env("XDG_DATA_HOME", dir.join("data"))
        .env("XDG_STATE_HOME", dir.join("state"))
        .env("XDG_RUNTIME_DIR", dir)
        .env("HOME", dir);
    if std::env::var_os("POCK_TEST_SWAY").is_none() {
        c.env_remove("WAYLAND_DISPLAY");
    }
    c
}

pub fn bin() -> String {
    assert_cmd::cargo::cargo_bin("pock").display().to_string()
}

pub const FAKE_GOOGLE_REPLY: &str = r#"{"sentences":[{"trans":"صباح الخير","orig":"good morning"}],"src":"en"}"#;

pub static FAKE_REQUESTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn handle_fake_google(mut stream: std::net::TcpStream) {
    FAKE_REQUESTS.fetch_add(1, Ordering::SeqCst);
    use std::io::{Read, Write};
    let mut buf = [0u8; 8192];
    let mut got = Vec::new();
    loop {
        let Ok(n) = stream.read(&mut buf) else { return };
        if n == 0 {
            return;
        }
        got.extend_from_slice(&buf[..n]);
        let text = String::from_utf8_lossy(&got);
        if let Some(end) = text.find("\r\n\r\n") {
            let len = text[..end]
                .lines()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok()))
                .unwrap_or(0);
            if got.len() >= end + 4 + len {
                break;
            }
        }
    }
    if String::from_utf8_lossy(&got).contains("q=slow") {
        std::thread::sleep(Duration::from_millis(1000));
    }
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        FAKE_GOOGLE_REPLY.len(),
        FAKE_GOOGLE_REPLY
    );
}

pub fn fake_google() -> &'static str {
    static URL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    URL.get_or_init(|| {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/translate_a/single", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || handle_fake_google(stream));
            }
        });
        url
    })
}

pub fn prepare() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let conf = dir.path().join("config/pock");
    std::fs::create_dir_all(&conf).unwrap();
    let config = format!(
        "[languages]\nprimary = \"ar\"\nsecondary = \"en\"\n[engines]\norder = [\"google\"]\ngoogle_url = \"{}\"\n[theme]\npywal = false\n",
        fake_google()
    );
    std::fs::write(conf.join("config.toml"), config).unwrap();
    dir
}

pub fn wait_until(timeout_ms: u64, mut f: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(timeout_ms) {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    f()
}

impl Daemon {
    pub fn start() -> Daemon {
        Daemon::start_with(|_| {})
    }

    pub fn start_with(adjust: impl FnOnce(&mut std::process::Command)) -> Daemon {
        let dir = prepare();
        let mut cmd = env_cmd(dir.path(), &bin());
        cmd.arg("daemon");
        adjust(&mut cmd);
        let child = cmd.spawn().unwrap();
        let d = Daemon { dir, child: Some(child) };
        assert!(wait_until(15000, || d.run(&["reload"]).status.success()), "daemon did not start");
        d
    }

    pub fn run(&self, args: &[&str]) -> std::process::Output {
        env_cmd(self.dir.path(), &bin()).args(args).output().unwrap()
    }

    pub fn history(&self) -> String {
        String::from_utf8(self.run(&["history"]).stdout).unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.run(&["quit"]);
        if let Some(mut c) = self.child.take() {
            if !wait_until(2000, || c.try_wait().ok().flatten().is_some()) {
                let _ = c.kill();
            }
            let _ = c.wait();
        }
    }
}
