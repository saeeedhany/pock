use std::collections::VecDeque;

use crate::archive::model::Key;
use crate::history::ReviewCard;
use crate::review::{Grade, schedule};

pub const SESSION_LIMIT: usize = 100;

#[derive(Debug, Clone, PartialEq)]
pub enum ReviewEffect {
    Save { id: i64, due: i64, interval: f64 },
    Speak { text: String, lang: String },
    Leave,
}

#[derive(Debug, Default)]
pub struct Session {
    queue: VecDeque<ReviewCard>,
    shown: bool,
    reviewed: usize,
}

impl Session {
    pub fn new(cards: Vec<ReviewCard>) -> Session {
        Session { queue: cards.into(), shown: false, reviewed: 0 }
    }

    pub fn current(&self) -> Option<&ReviewCard> {
        self.queue.front()
    }

    pub fn shown(&self) -> bool {
        self.shown
    }

    pub fn left(&self) -> usize {
        self.queue.len()
    }

    pub fn reviewed(&self) -> usize {
        self.reviewed
    }

    pub fn key(&mut self, key: Key, now: i64) -> Vec<ReviewEffect> {
        match key {
            Key::Escape | Key::Char('q') => vec![ReviewEffect::Leave],
            Key::Char('p') => match self.current() {
                Some(c) => vec![ReviewEffect::Speak { text: c.entry.translation.source_text.clone(), lang: c.entry.translation.source_lang.clone() }],
                None => Vec::new(),
            },
            Key::Char(' ') | Key::Enter if !self.shown && self.current().is_some() => {
                self.shown = true;
                Vec::new()
            }
            Key::Char(c) if self.shown => match Grade::from_key(c) {
                Some(grade) => self.grade(grade, now),
                None => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    fn grade(&mut self, grade: Grade, now: i64) -> Vec<ReviewEffect> {
        let Some(mut card) = self.queue.pop_front() else { return Vec::new() };
        let (due, interval) = schedule(grade, card.interval, now);
        self.shown = false;
        self.reviewed += 1;
        let id = card.entry.id;
        if grade == Grade::Again {
            card.interval = interval;
            self.queue.push_back(card);
        }
        vec![ReviewEffect::Save { id, due, interval }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{Entry, Origin};
    use crate::model::Translation;
    use crate::review::{AGAIN_DELAY, DAY};

    fn card(id: i64, word: &str, interval: f64) -> ReviewCard {
        let translation = Translation { source_text: word.into(), text: "x".into(), source_lang: "en".into(), target_lang: "ar".into(), ..Default::default() };
        ReviewCard { entry: Entry { id, starred: true, origin: Origin::Cli, first_used: 1, last_used: 1, use_count: 1, translation }, interval }
    }

    #[test]
    fn space_shows_the_answer_then_a_grade_saves_and_moves_on() {
        let mut s = Session::new(vec![card(1, "run", 0.0), card(2, "walk", 10.0)]);
        assert!(s.key(Key::Char('3'), 0).is_empty(), "grading needs the answer shown");
        assert!(s.key(Key::Char(' '), 0).is_empty());
        assert!(s.shown());
        assert_eq!(s.key(Key::Char('3'), 0), vec![ReviewEffect::Save { id: 1, due: DAY, interval: 1.0 }]);
        assert!(!s.shown());
        assert_eq!(s.current().unwrap().entry.id, 2);
        s.key(Key::Enter, 0);
        assert_eq!(s.key(Key::Char('4'), 0), vec![ReviewEffect::Save { id: 2, due: 40 * DAY, interval: 40.0 }]);
        assert_eq!((s.left(), s.reviewed()), (0, 2));
        assert!(s.key(Key::Char(' '), 0).is_empty());
        assert!(!s.shown());
    }

    #[test]
    fn again_comes_back_at_the_end_of_the_session() {
        let mut s = Session::new(vec![card(1, "run", 5.0), card(2, "walk", 0.0)]);
        s.key(Key::Char(' '), 100);
        assert_eq!(s.key(Key::Char('1'), 100), vec![ReviewEffect::Save { id: 1, due: 100 + AGAIN_DELAY, interval: 0.0 }]);
        let order: Vec<i64> = s.queue.iter().map(|c| c.entry.id).collect();
        assert_eq!(order, vec![2, 1]);
        assert_eq!(s.queue[1].interval, 0.0);
    }

    #[test]
    fn p_speaks_the_word_and_escape_leaves() {
        let mut s = Session::new(vec![card(1, "run", 0.0)]);
        assert_eq!(s.key(Key::Char('p'), 0), vec![ReviewEffect::Speak { text: "run".into(), lang: "en".into() }]);
        assert_eq!(s.key(Key::Escape, 0), vec![ReviewEffect::Leave]);
        assert_eq!(Session::new(vec![]).key(Key::Char('q'), 0), vec![ReviewEffect::Leave]);
        assert!(Session::new(vec![]).key(Key::Char('p'), 0).is_empty());
    }

    #[test]
    fn other_keys_do_nothing() {
        let mut s = Session::new(vec![card(1, "run", 0.0)]);
        s.key(Key::Char(' '), 0);
        for k in ['5', 'j', 'd'] {
            assert!(s.key(Key::Char(k), 0).is_empty(), "{k}");
        }
        assert_eq!(s.left(), 1);
    }
}
