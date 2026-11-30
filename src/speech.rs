use std::io::Cursor;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub use crate::config::SpeechProvider;
use crate::engine::{agent, chunk};

pub const TTS_MAX_BYTES: usize = 200;

pub const TTS_URL: &str = "https://translate.googleapis.com/translate_tts";

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SpeechError {
    #[error("pronunciation download failed: {0}")]
    Network(String),
    #[error("audio playback failed: {0}")]
    Audio(String),
    #[error("{0}")]
    Espeak(String),
    #[error("nothing to speak")]
    Empty,
}

pub fn tts_chunks(text: &str) -> Vec<String> {
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    chunk::split(text, TTS_MAX_BYTES).into_iter().map(str::trim).filter(|c| !c.is_empty()).map(str::to_string).collect()
}

pub fn google_tts_query(chunk: &str, lang: &str) -> Vec<(&'static str, String)> {
    vec![("ie", "UTF-8".to_string()), ("client", "gtx".to_string()), ("tl", lang.to_string()), ("q", chunk.to_string())]
}

pub fn espeak_voice(lang: &str) -> String {
    match lang {
        "iw" => "he".to_string(),
        "zh-CN" => "cmn".to_string(),
        "zh-TW" => "yue".to_string(),
        other => other.to_string(),
    }
}

pub fn espeak_args(text: &str, lang: &str) -> Vec<String> {
    vec!["-v".to_string(), espeak_voice(lang), "--".to_string(), text.to_string()]
}

pub fn fetch_google(url: &str, chunk: &str, lang: &str, timeout: Duration) -> Result<Vec<u8>, SpeechError> {
    let mut req = agent(timeout).get(url);
    for (k, v) in google_tts_query(chunk, lang) {
        req = req.query(k, &v);
    }
    let mut resp = req.call().map_err(|e| SpeechError::Network(e.to_string()))?;
    let status = resp.status().as_u16();
    if status != 200 {
        return Err(SpeechError::Network(format!("HTTP {status}")));
    }
    resp.body_mut()
        .with_config()
        .limit(16 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| SpeechError::Network(e.to_string()))
}

#[derive(Default)]
struct State {
    generation: u64,
    playing: bool,
    player: Option<Arc<rodio::Player>>,
    child: Option<Child>,
}

type ErrorHandler = Arc<dyn Fn(SpeechError) + Send + Sync>;

pub struct Speaker {
    provider: SpeechProvider,
    url: String,
    timeout: Duration,
    state: Arc<Mutex<State>>,
    on_error: Option<ErrorHandler>,
}

impl Speaker {
    pub fn new(provider: SpeechProvider, timeout: Duration) -> Speaker {
        Speaker { provider, url: TTS_URL.to_string(), timeout, state: Arc::new(Mutex::new(State::default())), on_error: None }
    }

    pub fn with_url(mut self, url: Option<String>) -> Speaker {
        if let Some(u) = url {
            self.url = u;
        }
        self
    }

    pub fn on_error(&mut self, handler: impl Fn(SpeechError) + Send + Sync + 'static) {
        self.on_error = Some(Arc::new(handler));
    }

    pub fn speak(&self, text: &str, lang: &str) -> Result<(), SpeechError> {
        if text.trim().is_empty() {
            return Err(SpeechError::Empty);
        }
        self.stop();
        let generation = {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.generation += 1;
            s.playing = true;
            s.generation
        };
        match self.provider {
            SpeechProvider::Espeak => self.start_espeak(text, lang, generation),
            SpeechProvider::Google => {
                let state = self.state.clone();
                let chunks = tts_chunks(text);
                let lang = lang.to_string();
                let timeout = self.timeout;
                let url = self.url.clone();
                let on_error = self.on_error.clone();
                std::thread::spawn(move || {
                    if let Err(e) = play_google(&state, generation, &url, &chunks, &lang, timeout)
                        && current(&state, generation)
                    {
                        report(on_error.as_ref(), e);
                    }
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    if s.generation == generation {
                        s.playing = false;
                        s.player = None;
                    }
                });
                Ok(())
            }
        }
    }

    fn start_espeak(&self, text: &str, lang: &str, generation: u64) -> Result<(), SpeechError> {
        let child = Command::new("espeak-ng")
            .args(espeak_args(text, lang))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        let child = match child {
            Ok(c) => c,
            Err(e) => {
                self.state.lock().unwrap_or_else(|e| e.into_inner()).playing = false;
                return Err(if e.kind() == std::io::ErrorKind::NotFound {
                    SpeechError::Espeak("espeak-ng is not installed".to_string())
                } else {
                    SpeechError::Espeak(format!("espeak-ng failed: {e}"))
                });
            }
        };
        self.state.lock().unwrap_or_else(|e| e.into_inner()).child = Some(child);
        let state = self.state.clone();
        let on_error = self.on_error.clone();
        let voice = espeak_voice(lang);
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(20));
                let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                if s.generation != generation {
                    return;
                }
                let finished = match s.child.as_mut() {
                    Some(c) => match c.try_wait() {
                        Ok(None) => None,
                        Ok(Some(status)) => Some(status.success()),
                        Err(_) => Some(false),
                    },
                    None => Some(true),
                };
                let Some(ok) = finished else { continue };
                s.child = None;
                drop(s);
                if !ok {
                    report(on_error.as_ref(), SpeechError::Espeak(format!("espeak-ng could not speak with the voice \"{voice}\"")));
                }
                let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                if s.generation == generation {
                    s.playing = false;
                }
                return;
            }
        });
        Ok(())
    }

    pub fn stop(&self) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.generation += 1;
        s.playing = false;
        if let Some(p) = s.player.take() {
            p.stop();
        }
        if let Some(mut c) = s.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    pub fn is_playing(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).playing
    }

    pub fn speak_blocking(mut self, text: &str, lang: &str) -> Result<(), SpeechError> {
        let failure = Arc::new(Mutex::new(None));
        let slot = failure.clone();
        self.on_error(move |e| *slot.lock().unwrap_or_else(|p| p.into_inner()) = Some(e));
        self.speak(text, lang)?;
        self.wait();
        match failure.lock().unwrap_or_else(|p| p.into_inner()).take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    pub fn wait(&self) {
        while self.is_playing() {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn report(on_error: Option<&ErrorHandler>, e: SpeechError) {
    match on_error {
        Some(handler) => handler(e),
        None => eprintln!("pock: {e}"),
    }
}

fn current(state: &Mutex<State>, generation: u64) -> bool {
    state.lock().unwrap_or_else(|e| e.into_inner()).generation == generation
}

fn play_google(state: &Mutex<State>, generation: u64, url: &str, chunks: &[String], lang: &str, timeout: Duration) -> Result<(), SpeechError> {
    let mut clips = Vec::with_capacity(chunks.len());
    for c in chunks {
        if !current(state, generation) {
            return Ok(());
        }
        clips.push(fetch_google(url, c, lang, timeout)?);
    }
    if !current(state, generation) {
        return Ok(());
    }
    let mut sink = rodio::DeviceSinkBuilder::open_default_sink().map_err(|e| SpeechError::Audio(e.to_string()))?;
    sink.log_on_drop(false);
    let player = Arc::new(rodio::Player::connect_new(sink.mixer()));
    for clip in clips {
        let source = rodio::Decoder::new(Cursor::new(clip)).map_err(|e| SpeechError::Audio(e.to_string()))?;
        player.append(source);
    }
    {
        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
        if s.generation != generation {
            return Ok(());
        }
        s.player = Some(player.clone());
    }
    player.sleep_until_end();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speak_blocking_reports_a_failed_espeak() {
        let speaker = Speaker::new(SpeechProvider::Espeak, Duration::from_secs(2));
        assert!(matches!(speaker.speak_blocking("hi", "nonexistentvoice"), Err(SpeechError::Espeak(_))));
    }

    fn refusing_server() -> String {
        refusing_server_after(Duration::ZERO)
    }

    fn refusing_server_after(delay: Duration) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                std::thread::sleep(delay);
                let _ = stream.write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        format!("http://{addr}/translate_tts")
    }

    #[test]
    fn speak_blocking_reports_a_failed_download() {
        let speaker = Speaker::new(SpeechProvider::Google, Duration::from_secs(2)).with_url(Some(refusing_server()));
        assert_eq!(speaker.speak_blocking("hello", "en"), Err(SpeechError::Network("HTTP 500".into())));
    }

    #[test]
    fn chunks_fit_limit() {
        let t = "This is one sentence. ".repeat(30);
        let c = tts_chunks(&t);
        assert!(c.len() > 1);
        assert!(c.iter().all(|x| x.len() <= TTS_MAX_BYTES && !x.is_empty() && x == x.trim()));
    }

    #[test]
    fn empty_text_has_no_chunks() {
        assert!(tts_chunks("   ").is_empty());
    }

    #[test]
    fn query_fields() {
        let q = google_tts_query("مرحبا", "ar");
        assert!(q.contains(&("tl", "ar".to_string())));
        assert!(q.contains(&("q", "مرحبا".to_string())));
        assert!(q.contains(&("client", "gtx".to_string())));
    }

    #[test]
    fn espeak_mapping() {
        assert_eq!(espeak_voice("iw"), "he");
        assert_eq!(espeak_voice("ar"), "ar");
        assert_eq!(espeak_args("hi", "zh-CN"), vec!["-v", "cmn", "--", "hi"]);
    }

    #[test]
    fn speak_empty_is_error() {
        assert!(matches!(
            Speaker::new(SpeechProvider::Google, Duration::from_secs(1)).speak("  ", "en"),
            Err(SpeechError::Empty)
        ));
    }

    #[test]
    fn async_failure_reaches_handler() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut s = Speaker::new(SpeechProvider::Google, Duration::from_secs(2)).with_url(Some(refusing_server()));
        s.on_error(move |e| {
            let _ = tx.send(e.to_string());
        });
        s.speak("hello", "en").unwrap();
        let msg = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(msg.contains("pronunciation"), "{msg}");
        s.wait();
        assert!(!s.is_playing());
    }

    #[test]
    fn stopped_speech_reports_nothing() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut s = Speaker::new(SpeechProvider::Google, Duration::from_secs(2)).with_url(Some(refusing_server_after(Duration::from_millis(200))));
        s.on_error(move |e| {
            let _ = tx.send(e.to_string());
        });
        s.speak("hello", "en").unwrap();
        std::thread::sleep(Duration::from_millis(60));
        s.stop();
        assert!(rx.recv_timeout(Duration::from_millis(800)).is_err());
    }
}
