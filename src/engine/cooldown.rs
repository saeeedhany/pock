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
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = self.path.with_extension("tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &self.path);
        }
    }

    pub fn cooling(&self, name: &str, now: u64) -> bool {
        self.read().get(name).is_some_and(|until| now < *until)
    }

    pub fn mark(&self, name: &str, now: u64) {
        let mut map = self.read();
        map.retain(|_, until| *until > now);
        map.insert(name.to_string(), now + COOLDOWN_SECS);
        self.write(&map);
    }

    pub fn clear(&self, name: &str) {
        let mut map = self.read();
        if map.remove(name).is_some() {
            self.write(&map);
        }
    }
}
