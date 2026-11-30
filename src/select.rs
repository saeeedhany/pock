use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Instant;

pub fn wanted(text: &str, max_chars: usize, showing: Option<&str>) -> Option<String> {
    let text = text.trim();
    if !text.chars().any(char::is_alphabetic) || text.chars().count() > max_chars || showing == Some(text) {
        return None;
    }
    Some(text.to_string())
}

pub fn ignored(classes: &[String], ignore: &[String]) -> bool {
    classes.iter().any(|c| ignore.iter().any(|i| i.eq_ignore_ascii_case(c)))
}

pub struct Debounce {
    tx: Sender<Instant>,
}

impl Debounce {
    pub fn spawn(fire: impl Fn() + Send + 'static) -> Debounce {
        let (tx, rx) = channel();
        std::thread::spawn(move || run(&rx, fire));
        Debounce { tx }
    }

    pub fn at(&self, deadline: Instant) {
        let _ = self.tx.send(deadline);
    }
}

fn run(rx: &Receiver<Instant>, fire: impl Fn()) {
    let mut next: Option<Instant> = None;
    loop {
        let got = match next {
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => rx.recv_timeout(at.saturating_duration_since(Instant::now())),
        };
        match got {
            Ok(at) => next = Some(at),
            Err(RecvTimeoutError::Timeout) => {
                next = None;
                fire();
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[test]
    fn wanted_text() {
        assert_eq!(wanted("  hello \n", 400, None).as_deref(), Some("hello"));
        assert_eq!(wanted("مرحبا", 400, None).as_deref(), Some("مرحبا"));
        assert_eq!(wanted("   ", 400, None), None);
        assert_eq!(wanted("42 + 7", 400, None), None);
        assert_eq!(wanted("abcdef", 5, None), None);
        assert_eq!(wanted("ab", 2, None).as_deref(), Some("ab"));
        assert_eq!(wanted(" hello ", 400, Some("hello")), None);
    }

    #[test]
    fn ignore_matches_class_or_instance_in_any_case() {
        let ignore = vec!["Alacritty".to_string(), "st-256color".to_string()];
        assert!(ignored(&["alacritty".into(), "Alacritty".into()], &ignore));
        assert!(ignored(&["st-256color".into(), "St".into()], &ignore));
        assert!(!ignored(&["Navigator".into(), "firefox".into()], &ignore));
        assert!(!ignored(&[], &ignore));
    }

    #[test]
    fn a_burst_fires_once_after_the_last_deadline() {
        let fired = Arc::new(AtomicUsize::new(0));
        let count = fired.clone();
        let d = Debounce::spawn(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        let start = Instant::now();
        for i in 0..20 {
            d.at(start + Duration::from_millis(100 + i * 5));
        }
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(fired.load(Ordering::SeqCst), 0);
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(fired.load(Ordering::SeqCst), 1);
        d.at(Instant::now());
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(fired.load(Ordering::SeqCst), 2);
    }
}
