use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const COOLDOWN_SECS: u64 = 600;

#[derive(Debug, Clone)]
pub struct Cooldowns {
    path: PathBuf,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Cooldowns {
    pub fn at(path: PathBuf) -> Cooldowns {
        Cooldowns { path }
    }

    fn read(&self) -> BTreeMap<String, u64> {
        let text = std::fs::read_to_string(&self.path).unwrap_or_default();
        text.lines()
            .filter_map(|l| l.split_once(' '))
            .filter_map(|(name, until)| until.trim().parse().ok().map(|u| (name.to_string(), u)))
            .collect()
    }

    fn write(&self, map: &BTreeMap<String, u64>) {
        let text: String = map.iter().map(|(name, until)| format!("{name} {until}\n")).collect();
        let tmp = self.path.with_extension(format!("tmp{}", std::process::id()));
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }

    fn update(&self, change: impl FnOnce(&mut BTreeMap<String, u64>) -> bool) {
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(self.path.with_extension("lock"));
        let held = lock.as_ref().map(|f| f.lock().is_ok()).unwrap_or(false);
        let mut map = self.read();
        if change(&mut map) {
            self.write(&map);
        }
        if held && let Ok(f) = &lock {
            let _ = f.unlock();
        }
    }

    pub fn cooling(&self, name: &str, now: u64) -> bool {
        self.read().get(name).is_some_and(|until| now < *until && *until <= now + COOLDOWN_SECS)
    }

    pub fn mark(&self, name: &str, now: u64) {
        self.update(|map| {
            map.retain(|_, until| *until > now && *until <= now + COOLDOWN_SECS);
            map.insert(name.to_string(), now + COOLDOWN_SECS);
            true
        });
    }

    pub fn clear(&self, name: &str) {
        self.update(|map| map.remove(name).is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_marks_all_land() {
        for round in 0..20 {
            let dir = tempfile::tempdir().unwrap();
            let c = Cooldowns::at(dir.path().join("cooldown"));
            let names: Vec<String> = (0..8).map(|i| format!("engine{i}")).collect();
            std::thread::scope(|s| {
                for n in &names {
                    let c = c.clone();
                    s.spawn(move || c.mark(n, 1000));
                }
            });
            for n in &names {
                assert!(c.cooling(n, 1001), "round {round}: {n} lost");
            }
        }
    }

    #[test]
    fn a_stamp_from_a_wrong_clock_expires() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cooldown");
        std::fs::write(&path, "google 99999999999\n").unwrap();
        assert!(!Cooldowns::at(path).cooling("google", 1000));
    }
}
