pub const DAY: i64 = 86_400;
pub const AGAIN_DELAY: i64 = 600;
const MAX_INTERVAL: f64 = 3650.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grade {
    Again,
    Hard,
    Good,
    Easy,
}

impl Grade {
    pub fn from_key(c: char) -> Option<Grade> {
        match c {
            '1' => Some(Grade::Again),
            '2' => Some(Grade::Hard),
            '3' => Some(Grade::Good),
            '4' => Some(Grade::Easy),
            _ => None,
        }
    }
}

pub fn schedule(grade: Grade, interval: f64, now: i64) -> (i64, f64) {
    let fresh = interval < 1.0;
    let days = match grade {
        Grade::Again => return (now + AGAIN_DELAY, 0.0),
        Grade::Hard => (interval * 1.2).max(1.0),
        Grade::Good if fresh => 1.0,
        Grade::Good => interval * 2.5,
        Grade::Easy if fresh => 4.0,
        Grade::Easy => interval * 4.0,
    }
    .min(MAX_INTERVAL);
    (now + (days * DAY as f64).round() as i64, days)
}

pub fn when(due: i64, now: i64) -> String {
    let secs = (due - now).max(0);
    let minutes = (secs + 59) / 60;
    let hours = (secs + 1799) / 3600;
    let (n, unit) = if minutes < 60 {
        (minutes.max(1), "minute")
    } else if hours < 24 {
        (hours, "hour")
    } else {
        ((secs + DAY / 2) / DAY, "day")
    };
    format!("in {n} {unit}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_words_start_short() {
        assert_eq!(schedule(Grade::Again, 0.0, 1000), (1600, 0.0));
        assert_eq!(schedule(Grade::Hard, 0.0, 0), (DAY, 1.0));
        assert_eq!(schedule(Grade::Good, 0.0, 0), (DAY, 1.0));
        assert_eq!(schedule(Grade::Easy, 0.0, 0), (4 * DAY, 4.0));
    }

    #[test]
    fn known_words_grow_by_their_grade() {
        assert_eq!(schedule(Grade::Hard, 10.0, 0), (12 * DAY, 12.0));
        assert_eq!(schedule(Grade::Good, 10.0, 0), (25 * DAY, 25.0));
        assert_eq!(schedule(Grade::Easy, 10.0, 0), (40 * DAY, 40.0));
        assert_eq!(schedule(Grade::Again, 40.0, 0), (AGAIN_DELAY, 0.0));
        assert_eq!(schedule(Grade::Easy, 3000.0, 0).1, 3650.0);
    }

    #[test]
    fn keys_pick_grades() {
        assert_eq!(Grade::from_key('1'), Some(Grade::Again));
        assert_eq!(Grade::from_key('4'), Some(Grade::Easy));
        assert_eq!(Grade::from_key('5'), None);
    }

    #[test]
    fn when_reads_naturally() {
        assert_eq!(when(1000 + 600, 1000), "in 10 minutes");
        assert_eq!(when(1000 + 30, 1000), "in 1 minute");
        assert_eq!(when(5 * 3600, 0), "in 5 hours");
        assert_eq!(when(DAY, 0), "in 1 day");
        assert_eq!(when(DAY - 5, 0), "in 1 day");
        assert_eq!(when(3600 - 10, 0), "in 1 hour");
        assert_eq!(when(25 * DAY, 0), "in 25 days");
        assert_eq!(when(0, 100), "in 1 minute");
    }
}
