use crate::history::Entry;
use crate::lang;

pub const LIMIT: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Up,
    Down,
    Enter,
    Escape,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Search(String),
    Star { id: i64, on: bool },
    Copy(String),
    Commit(i64),
    Hold(i64),
    Refresh(i64),
    Review,
    Open { text: String, target: String },
    FocusSearch,
    LeaveSearch,
    Close,
}

#[derive(Debug)]
struct Held {
    entry: Entry,
    index: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    pub starred: bool,
    pub pair: Option<(String, String)>,
}

#[derive(Debug, Default)]
pub struct Archive {
    entries: Vec<Entry>,
    selected: usize,
    query: String,
    searching: bool,
    notice: Option<String>,
    held: Option<Held>,
    capped: bool,
    filter: Filter,
    pairs: Vec<(String, String)>,
}

impl Archive {
    pub fn new() -> Archive {
        Archive::default()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        self.entries.get(self.selected)
    }

    pub fn query_text(&self) -> &str {
        &self.query
    }

    pub fn searching(&self) -> bool {
        self.searching
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn filter(&self) -> &Filter {
        &self.filter
    }

    pub fn filtered(&self) -> bool {
        self.filter != Filter::default()
    }

    pub fn filter_label(&self) -> Option<String> {
        let mut parts = Vec::new();
        if self.filter.starred {
            parts.push("starred".to_string());
        }
        if let Some((from, to)) = &self.filter.pair {
            parts.push(format!("{} \u{2192} {}", lang::name(from), lang::name(to)).to_lowercase());
        }
        (!parts.is_empty()).then(|| parts.join(" \u{00B7} "))
    }

    pub fn set_pairs(&mut self, pairs: Vec<(String, String)>) {
        self.pairs = pairs;
    }

    pub fn count_label(&self) -> String {
        match self.entries.len() {
            n if self.capped => format!("{n}+ entries"),
            1 => "1 entry".to_string(),
            n => format!("{n} entries"),
        }
    }

    pub fn key(&mut self, key: Key) -> Vec<Effect> {
        if self.searching {
            return match key {
                Key::Enter => {
                    self.searching = false;
                    vec![Effect::LeaveSearch]
                }
                Key::Escape => {
                    self.searching = false;
                    if self.query.is_empty() {
                        vec![Effect::LeaveSearch]
                    } else {
                        self.query.clear();
                        vec![Effect::LeaveSearch, Effect::Search(String::new())]
                    }
                }
                Key::Up => self.move_to(self.selected.saturating_sub(1)),
                Key::Down => self.move_to(self.selected + 1),
                Key::Char(_) => Vec::new(),
            };
        }
        match key {
            Key::Char('/') => {
                self.searching = true;
                vec![Effect::FocusSearch]
            }
            Key::Char('j') | Key::Down => self.move_to(self.selected + 1),
            Key::Char('k') | Key::Up => self.move_to(self.selected.saturating_sub(1)),
            Key::Char('g') => self.move_to(0),
            Key::Char('G') => self.move_to(self.entries.len().saturating_sub(1)),
            Key::Char('s') => match self.selected_entry() {
                Some(e) => vec![Effect::Star { id: e.id, on: !e.starred }],
                None => Vec::new(),
            },
            Key::Char('y') => self.copy(true),
            Key::Char('Y') => self.copy(false),
            Key::Char('d') => self.delete(),
            Key::Char('u') => {
                self.undo();
                Vec::new()
            }
            Key::Char('q') => self.close(),
            Key::Char('v') => vec![Effect::Review],
            Key::Char('S') => {
                self.filter.starred = !self.filter.starred;
                vec![Effect::Search(self.query.clone())]
            }
            Key::Char('l') => self.next_pair(),
            Key::Char('r') => match self.selected_entry() {
                Some(e) => {
                    let id = e.id;
                    self.notice = Some("Asking the engines again\u{2026}".to_string());
                    vec![Effect::Refresh(id)]
                }
                None => Vec::new(),
            },
            Key::Enter => match self.selected_entry() {
                Some(e) => vec![Effect::Open { text: e.translation.source_text.clone(), target: e.translation.target_lang.clone() }],
                None => Vec::new(),
            },
            Key::Escape if !self.query.is_empty() => {
                self.query.clear();
                vec![Effect::Search(String::new())]
            }
            Key::Escape => self.close(),
            _ => Vec::new(),
        }
    }

    pub fn query(&mut self, text: String) -> Vec<Effect> {
        self.searching = true;
        self.query = text.clone();
        vec![Effect::Search(text)]
    }

    pub fn results(&mut self, mut entries: Vec<Entry>) {
        if let Some(h) = &self.held {
            entries.retain(|e| e.id != h.entry.id);
        }
        self.capped = entries.len() > LIMIT;
        entries.truncate(LIMIT);
        self.entries = entries;
        self.selected = 0;
    }

    pub fn starred(&mut self, id: i64, on: bool, notice: String) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            e.starred = on;
        }
        self.notice = Some(notice);
    }

    pub fn refreshed(&mut self, entry: Entry, notice: String) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == entry.id) {
            *e = entry;
            self.notice = Some(notice);
        }
    }

    pub fn notify(&mut self, notice: String) {
        self.notice = Some(notice);
    }

    pub fn due(&mut self, id: i64) -> Vec<Effect> {
        match &self.held {
            Some(h) if h.entry.id == id => {
                self.held = None;
                vec![Effect::Commit(id)]
            }
            _ => Vec::new(),
        }
    }

    pub fn select(&mut self, index: usize) -> Vec<Effect> {
        if index >= self.entries.len() {
            return Vec::new();
        }
        self.selected = index;
        if self.searching {
            self.searching = false;
            vec![Effect::LeaveSearch]
        } else {
            Vec::new()
        }
    }

    pub fn close(&mut self) -> Vec<Effect> {
        let mut effects: Vec<Effect> = self.held.take().map(|h| Effect::Commit(h.entry.id)).into_iter().collect();
        effects.push(Effect::Close);
        effects
    }

    fn next_pair(&mut self) -> Vec<Effect> {
        if self.pairs.is_empty() {
            return Vec::new();
        }
        let at = self.filter.pair.as_ref().and_then(|p| self.pairs.iter().position(|x| x == p));
        self.filter.pair = match at {
            Some(i) => self.pairs.get(i + 1).cloned(),
            None => self.pairs.first().cloned(),
        };
        vec![Effect::Search(self.query.clone())]
    }

    fn move_to(&mut self, index: usize) -> Vec<Effect> {
        if !self.entries.is_empty() {
            self.selected = index.min(self.entries.len() - 1);
            self.notice = None;
        }
        Vec::new()
    }

    fn copy(&mut self, translation: bool) -> Vec<Effect> {
        let Some(e) = self.selected_entry() else { return Vec::new() };
        let text = if translation { e.translation.text.clone() } else { e.translation.source_text.clone() };
        self.notice = Some(if translation { "Copied the translation" } else { "Copied the source" }.to_string());
        vec![Effect::Copy(text)]
    }

    fn delete(&mut self) -> Vec<Effect> {
        if self.entries.is_empty() {
            return Vec::new();
        }
        let mut effects: Vec<Effect> = self.held.take().map(|h| Effect::Commit(h.entry.id)).into_iter().collect();
        let entry = self.entries.remove(self.selected);
        effects.push(Effect::Hold(entry.id));
        self.held = Some(Held { entry, index: self.selected });
        if self.selected >= self.entries.len() {
            self.selected = self.entries.len().saturating_sub(1);
        }
        self.notice = Some("Deleted, u to undo".to_string());
        effects
    }

    fn undo(&mut self) {
        let Some(h) = self.held.take() else { return };
        let index = h.index.min(self.entries.len());
        self.entries.insert(index, h.entry);
        self.selected = index;
        self.notice = Some("Restored".to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::Origin;
    use crate::model::Translation;

    fn entry(id: i64, source: &str, text: &str) -> Entry {
        Entry {
            id,
            starred: false,
            origin: Origin::Cli,
            first_used: id,
            last_used: id,
            use_count: 1,
            translation: Translation {
                source_text: source.into(),
                text: text.into(),
                source_lang: "en".into(),
                target_lang: "ar".into(),
                ..Default::default()
            },
        }
    }

    fn three() -> Archive {
        let mut a = Archive::new();
        a.results(vec![entry(1, "run", "يجري"), entry(2, "good morning", "صباح الخير"), entry(3, "see you", "أراك")]);
        a
    }

    fn ids(a: &Archive) -> Vec<i64> {
        a.entries().iter().map(|e| e.id).collect()
    }

    #[test]
    fn keys_on_an_empty_list_do_nothing() {
        let mut a = Archive::new();
        a.results(vec![]);
        for k in ['j', 'k', 'g', 'G', 's', 'y', 'Y', 'd', 'u'] {
            assert!(a.key(Key::Char(k)).is_empty(), "{k}");
        }
        assert_eq!(a.selected_entry(), None);
        assert_eq!(a.count_label(), "0 entries");
    }

    #[test]
    fn moving_clamps_at_both_ends() {
        let mut a = three();
        a.key(Key::Char('k'));
        assert_eq!(a.selected(), 0);
        a.key(Key::Char('j'));
        a.key(Key::Down);
        a.key(Key::Char('j'));
        assert_eq!(a.selected(), 2);
        a.key(Key::Up);
        assert_eq!(a.selected(), 1);
        a.key(Key::Char('g'));
        assert_eq!(a.selected(), 0);
        a.key(Key::Char('G'));
        assert_eq!(a.selected(), 2);
    }

    #[test]
    fn slash_focuses_the_search_and_letters_then_are_not_commands() {
        let mut a = three();
        assert_eq!(a.key(Key::Char('/')), vec![Effect::FocusSearch]);
        assert!(a.searching());
        for k in ['j', 'd', 's', 'q'] {
            assert!(a.key(Key::Char(k)).is_empty(), "{k}");
        }
        assert_eq!(a.selected(), 0);
        assert_eq!(a.entries().len(), 3);
    }

    #[test]
    fn typing_searches_and_enter_leaves_the_search_keeping_it() {
        let mut a = three();
        assert_eq!(a.query("mor".into()), vec![Effect::Search("mor".into())]);
        assert!(a.searching());
        assert_eq!(a.key(Key::Enter), vec![Effect::LeaveSearch]);
        assert!(!a.searching());
        assert_eq!(a.query_text(), "mor");
    }

    #[test]
    fn escape_clears_the_search_then_closes() {
        let mut a = three();
        a.query("mor".into());
        assert_eq!(a.key(Key::Escape), vec![Effect::LeaveSearch, Effect::Search(String::new())]);
        assert_eq!(a.query_text(), "");
        a.query("run".into());
        a.key(Key::Enter);
        assert_eq!(a.key(Key::Escape), vec![Effect::Search(String::new())]);
        assert_eq!(a.key(Key::Escape), vec![Effect::Close]);
    }

    #[test]
    fn q_closes() {
        assert_eq!(three().key(Key::Char('q')), vec![Effect::Close]);
    }

    #[test]
    fn star_flips_the_selected_entry() {
        let mut a = three();
        a.key(Key::Char('j'));
        assert_eq!(a.key(Key::Char('s')), vec![Effect::Star { id: 2, on: true }]);
        a.starred(2, true, "Starred, sent to Anki".into());
        assert!(a.selected_entry().unwrap().starred);
        assert_eq!(a.notice(), Some("Starred, sent to Anki"));
        assert_eq!(a.key(Key::Char('s')), vec![Effect::Star { id: 2, on: false }]);
    }

    #[test]
    fn copy_takes_the_translation_or_the_source() {
        let mut a = three();
        assert_eq!(a.key(Key::Char('y')), vec![Effect::Copy("يجري".into())]);
        assert_eq!(a.notice(), Some("Copied the translation"));
        assert_eq!(a.key(Key::Char('Y')), vec![Effect::Copy("run".into())]);
        assert_eq!(a.notice(), Some("Copied the source"));
    }

    #[test]
    fn delete_hides_the_row_and_holds_it() {
        let mut a = three();
        assert_eq!(a.key(Key::Char('d')), vec![Effect::Hold(1)]);
        assert_eq!(ids(&a), vec![2, 3]);
        assert_eq!(a.selected(), 0);
        assert_eq!(a.notice(), Some("Deleted, u to undo"));
    }

    #[test]
    fn a_second_delete_commits_the_first() {
        let mut a = three();
        a.key(Key::Char('d'));
        assert_eq!(a.key(Key::Char('d')), vec![Effect::Commit(1), Effect::Hold(2)]);
        assert_eq!(ids(&a), vec![3]);
    }

    #[test]
    fn deleting_the_last_row_selects_the_one_above() {
        let mut a = three();
        a.key(Key::Char('G'));
        a.key(Key::Char('d'));
        assert_eq!(a.selected(), 1);
        assert_eq!(a.selected_entry().unwrap().id, 2);
    }

    #[test]
    fn undo_puts_the_row_back_where_it_was() {
        let mut a = three();
        a.key(Key::Char('j'));
        a.key(Key::Char('d'));
        assert!(a.key(Key::Char('u')).is_empty());
        assert_eq!(ids(&a), vec![1, 2, 3]);
        assert_eq!(a.selected(), 1);
        assert_eq!(a.notice(), Some("Restored"));
        assert!(a.due(2).is_empty());
    }

    #[test]
    fn the_held_delete_commits_when_due() {
        let mut a = three();
        a.key(Key::Char('d'));
        assert!(a.due(7).is_empty());
        assert_eq!(a.due(1), vec![Effect::Commit(1)]);
        assert!(a.due(1).is_empty());
        assert!(a.key(Key::Char('u')).is_empty());
        assert_eq!(ids(&a), vec![2, 3]);
    }

    #[test]
    fn results_hide_the_row_waiting_to_be_deleted() {
        let mut a = three();
        a.key(Key::Char('d'));
        a.results(vec![entry(1, "run", "يجري"), entry(3, "see you", "أراك")]);
        assert_eq!(ids(&a), vec![3]);
        assert_eq!(a.count_label(), "1 entry");
    }

    #[test]
    fn closing_commits_the_held_delete() {
        let mut a = three();
        a.key(Key::Char('d'));
        assert_eq!(a.close(), vec![Effect::Commit(1), Effect::Close]);
        assert_eq!(three().close(), vec![Effect::Close]);
    }

    #[test]
    fn results_start_at_the_top_and_are_capped() {
        let mut a = three();
        a.key(Key::Char('G'));
        a.results((0..LIMIT as i64 + 1).map(|i| entry(i, "w", "t")).collect());
        assert_eq!(a.selected(), 0);
        assert_eq!(a.entries().len(), LIMIT);
        assert_eq!(a.count_label(), "500+ entries");
    }

    fn pairs() -> Vec<(String, String)> {
        vec![("en".into(), "ar".into()), ("ar".into(), "en".into())]
    }

    #[test]
    fn capital_s_shows_only_starred_and_searches_again() {
        let mut a = three();
        a.query("mor".into());
        a.key(Key::Enter);
        assert_eq!(a.key(Key::Char('S')), vec![Effect::Search("mor".into())]);
        assert!(a.filter().starred);
        assert_eq!(a.filter_label().as_deref(), Some("starred"));
        a.key(Key::Char('S'));
        assert!(!a.filter().starred);
        assert_eq!(a.filter_label(), None);
    }

    #[test]
    fn l_cycles_through_the_language_pairs_then_back_to_all() {
        let mut a = three();
        assert!(a.key(Key::Char('l')).is_empty());
        a.set_pairs(pairs());
        assert_eq!(a.key(Key::Char('l')), vec![Effect::Search(String::new())]);
        assert_eq!(a.filter().pair, Some(("en".into(), "ar".into())));
        assert_eq!(a.filter_label().as_deref(), Some("english \u{2192} arabic"));
        a.key(Key::Char('l'));
        assert_eq!(a.filter().pair, Some(("ar".into(), "en".into())));
        a.key(Key::Char('S'));
        assert_eq!(a.filter_label().as_deref(), Some("starred \u{00B7} arabic \u{2192} english"));
        a.key(Key::Char('l'));
        assert_eq!(a.filter().pair, None);
    }

    #[test]
    fn a_pair_that_is_gone_starts_the_cycle_over() {
        let mut a = three();
        a.set_pairs(pairs());
        a.key(Key::Char('l'));
        a.set_pairs(vec![("fr".into(), "en".into())]);
        a.key(Key::Char('l'));
        assert_eq!(a.filter().pair, Some(("fr".into(), "en".into())));
    }

    #[test]
    fn r_asks_again_and_the_answer_replaces_the_row() {
        let mut a = three();
        a.key(Key::Char('j'));
        assert_eq!(a.key(Key::Char('r')), vec![Effect::Refresh(2)]);
        assert_eq!(a.notice(), Some("Asking the engines again\u{2026}"));
        a.refreshed(entry(2, "good morning", "صباح النور"), "Updated from google".into());
        assert_eq!(a.selected(), 1);
        assert_eq!(a.selected_entry().unwrap().translation.text, "صباح النور");
        assert_eq!(a.notice(), Some("Updated from google"));
        a.refreshed(entry(9, "gone", "x"), "Updated".into());
        assert_eq!(ids(&a), vec![1, 2, 3]);
    }

    #[test]
    fn v_starts_a_review() {
        assert_eq!(three().key(Key::Char('v')), vec![Effect::Review]);
    }

    #[test]
    fn enter_opens_the_entry_in_the_popup() {
        let mut a = three();
        a.key(Key::Char('j'));
        assert_eq!(a.key(Key::Enter), vec![Effect::Open { text: "good morning".into(), target: "ar".into() }]);
        assert!(Archive::new().key(Key::Enter).is_empty());
    }

    #[test]
    fn clicking_a_row_selects_it_and_leaves_the_search() {
        let mut a = three();
        a.key(Key::Char('/'));
        assert_eq!(a.select(2), vec![Effect::LeaveSearch]);
        assert_eq!(a.selected(), 2);
        assert!(a.select(9).is_empty());
        assert_eq!(a.selected(), 2);
    }
}
