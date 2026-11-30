use crate::app::MAX_INPUT_BYTES;
use crate::history::Origin;
use crate::lang::{self, LangInfo};
use crate::model::Translation;

pub const SCROLL_STEP: f32 = 48.0;
const PICKER_LIMIT: usize = 8;
pub const NO_TEXT: &str = "No text found here";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Copy,
    CopySource,
    Swap,
    Speak,
    SpeakSource,
    PickTarget,
    ToggleAlternatives,
    Retry,
    Close,
    ScrollUp,
    ScrollDown,
    TogglePin,
    Edit,
    Star,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Phase {
    Empty,
    Reading,
    Loading,
    Ready(Box<Translation>),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picker {
    pub query: String,
    pub selected: usize,
}

impl Picker {
    pub fn matches(&self) -> Vec<&'static LangInfo> {
        let q = self.query.trim().to_lowercase();
        let all = lang::all();
        if q.is_empty() {
            return all.iter().take(PICKER_LIMIT).collect();
        }
        let mut out: Vec<&'static LangInfo> = Vec::new();
        let mut push = |l: &'static LangInfo| {
            if out.len() < PICKER_LIMIT && !out.iter().any(|x| x.code == l.code) {
                out.push(l);
            }
        };
        all.iter().filter(|l| l.code.to_lowercase() == q).for_each(&mut push);
        all.iter().filter(|l| l.name.to_lowercase().starts_with(&q)).for_each(&mut push);
        all.iter().filter(|l| l.name.to_lowercase().contains(&q)).for_each(&mut push);
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerInput {
    Char(char),
    Backspace,
    Up,
    Down,
    Enter,
    Cancel,
    Clear,
    DeleteWord,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Popup {
    pub id: u64,
    pub source_text: String,
    pub source: Option<String>,
    pub target: Option<String>,
    pub phase: Phase,
    pub expanded: bool,
    pub picker: Option<Picker>,
    pub scroll: f32,
    pub notice: Option<String>,
    pub pinned: bool,
    pub origin: Origin,
    pub edit: Option<String>,
    pub starred: bool,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Translate { id: u64, text: String, source: Option<String>, target: Option<String> },
    Refresh { id: u64, text: String, source: Option<String>, target: Option<String> },
    Star { translation: Translation, on: bool },
    Record(Translation, Origin),
    Copy(String),
    Speak { text: String, lang: String },
    Close,
    Redraw,
}

fn has_more(t: &Translation) -> bool {
    !t.dictionary.is_empty() || !t.alternatives.is_empty() || !t.definitions.is_empty() || !t.examples.is_empty()
}

pub fn buttons(p: &Popup) -> Vec<Action> {
    use Action::*;
    match &p.phase {
        _ if p.truncated => vec![],
        Phase::Loading | Phase::Reading => vec![],
        Phase::Failed(_) | Phase::Empty if p.source_text.is_empty() => vec![Edit],
        Phase::Failed(_) => vec![Retry, PickTarget],
        Phase::Ready(t) if has_more(t) => vec![Copy, Swap, Speak, PickTarget, ToggleAlternatives],
        _ => vec![Copy, Swap, Speak, PickTarget],
    }
}

fn delete_word(s: &mut String) {
    let kept = s.trim_end().trim_end_matches(|c: char| !c.is_whitespace()).len();
    s.truncate(kept);
}

#[derive(Debug, Default)]
pub struct Controller {
    popup: Option<Popup>,
    next_id: u64,
    last: Option<Translation>,
}

impl Controller {
    pub fn popup(&self) -> Option<&Popup> {
        self.popup.as_ref()
    }

    fn fresh_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn new_popup(&mut self, text: String, source: Option<String>, target: Option<String>, phase: Phase, origin: Origin) -> &mut Popup {
        let id = self.fresh_id();
        self.popup.insert(Popup {
            id,
            source_text: text,
            source,
            target,
            phase,
            expanded: false,
            picker: None,
            scroll: 0.0,
            notice: None,
            pinned: false,
            origin,
            edit: None,
            starred: false,
            truncated: false,
        })
    }

    fn start(&mut self, text: String, source: Option<String>, target: Option<String>) -> Vec<Effect> {
        let (origin, pinned) = self.popup.as_ref().map_or((Origin::Popup, false), |p| (p.origin, p.pinned));
        let effects = self.start_as(text, source, target, origin);
        if let Some(p) = self.popup.as_mut() {
            p.pinned = pinned;
        }
        effects
    }

    fn start_as(&mut self, text: String, source: Option<String>, target: Option<String>, origin: Origin) -> Vec<Effect> {
        let p = self.new_popup(text.clone(), source.clone(), target.clone(), Phase::Loading, origin);
        vec![Effect::Translate { id: p.id, text, source, target }, Effect::Redraw]
    }

    pub fn reading(&mut self) -> Vec<Effect> {
        self.new_popup(String::new(), None, None, Phase::Reading, Origin::Ocr);
        vec![Effect::Redraw]
    }

    pub fn recognized(&mut self, id: u64, result: Result<String, String>) -> Vec<Effect> {
        let Some(p) = self.popup.as_mut().filter(|p| p.id == id && p.phase == Phase::Reading) else {
            return Vec::new();
        };
        let text = match result {
            Ok(t) => t.trim().to_string(),
            Err(m) => {
                p.phase = Phase::Failed(m);
                return vec![Effect::Redraw];
            }
        };
        if text.is_empty() {
            p.phase = Phase::Failed(NO_TEXT.to_string());
            return vec![Effect::Redraw];
        }
        if text.len() > MAX_INPUT_BYTES {
            p.source_text = text.chars().take(240).collect();
            p.truncated = true;
            p.phase = Phase::Failed(format!("text too long ({} bytes, limit {MAX_INPUT_BYTES})", text.len()));
            return vec![Effect::Redraw];
        }
        p.source_text = text.clone();
        p.phase = Phase::Loading;
        vec![Effect::Translate { id, text, source: None, target: None }, Effect::Redraw]
    }

    pub fn edit_input(&mut self, input: PickerInput) -> Vec<Effect> {
        let Some(p) = self.popup.as_mut() else { return Vec::new() };
        let Some(line) = p.edit.as_mut() else { return Vec::new() };
        match input {
            PickerInput::Char(c) => line.push(c),
            PickerInput::Backspace => {
                line.pop();
            }
            PickerInput::Clear => line.clear(),
            PickerInput::DeleteWord => delete_word(line),
            PickerInput::Cancel => p.edit = None,
            PickerInput::Up | PickerInput::Down => return Vec::new(),
            PickerInput::Enter => {
                let text = line.trim().to_string();
                if text.is_empty() || text.len() > MAX_INPUT_BYTES {
                    return Vec::new();
                }
                let target = p.target.clone();
                return self.start(text, None, target);
            }
        }
        vec![Effect::Redraw]
    }

    pub fn open(&mut self, text: Option<String>) -> Vec<Effect> {
        self.open_to(text, None)
    }

    pub fn open_to(&mut self, text: Option<String>, target: Option<String>) -> Vec<Effect> {
        let text = text.map(|t| t.trim().to_string()).unwrap_or_default();
        if text.is_empty() {
            self.new_popup(String::new(), None, None, Phase::Empty, Origin::Popup);
            return vec![Effect::Redraw];
        }
        if text.len() > MAX_INPUT_BYTES {
            let message = format!("selection too long ({} bytes, limit {MAX_INPUT_BYTES})", text.len());
            let preview: String = text.chars().take(240).collect();
            self.new_popup(preview, None, None, Phase::Failed(message), Origin::Popup).truncated = true;
            return vec![Effect::Redraw];
        }
        if let Some(last) = self.last.clone()
            && last.source_text.trim() == text
            && target.as_ref().is_none_or(|t| *t == last.target_lang)
        {
            self.new_popup(text, None, target, Phase::Ready(Box::new(last.clone())), Origin::Popup);
            return vec![Effect::Record(last, Origin::Popup), Effect::Redraw];
        }
        self.start_as(text, None, target, Origin::Popup)
    }

    pub fn translated(&mut self, id: u64, result: Result<Translation, String>) -> Vec<Effect> {
        let Some(p) = self.popup.as_mut().filter(|p| p.id == id && p.phase == Phase::Loading) else {
            return Vec::new();
        };
        p.notice = None;
        match result {
            Ok(t) => {
                p.phase = Phase::Ready(Box::new(t.clone()));
                self.last = Some(t.clone());
                vec![Effect::Record(t, p.origin), Effect::Redraw]
            }
            Err(m) => {
                p.phase = Phase::Failed(m);
                vec![Effect::Redraw]
            }
        }
    }

    pub fn set_starred(&mut self, on: bool, notice: Option<&str>) -> Vec<Effect> {
        let Some(p) = self.popup.as_mut() else { return Vec::new() };
        p.starred = on;
        if let Some(n) = notice {
            p.notice = Some(n.to_string());
        }
        vec![Effect::Redraw]
    }

    fn source_lang(p: &Popup) -> String {
        match &p.phase {
            Phase::Ready(t) if !t.source_lang.is_empty() => t.source_lang.clone(),
            _ => p.source.clone().or_else(|| lang::detect(&p.source_text)).unwrap_or_else(|| "en".to_string()),
        }
    }

    pub fn action(&mut self, a: Action) -> Vec<Effect> {
        let Some(p) = self.popup.as_mut() else { return Vec::new() };
        if p.picker.is_some() || p.edit.is_some() {
            if a == Action::Close {
                p.picker = None;
                p.edit = None;
                return vec![Effect::Redraw];
            }
            return Vec::new();
        }
        match a {
            Action::Copy => match &p.phase {
                Phase::Ready(t) => {
                    let text = t.text.clone();
                    p.notice = Some("Copied".to_string());
                    vec![Effect::Copy(text), Effect::Redraw]
                }
                _ => Vec::new(),
            },
            Action::CopySource => {
                if p.source_text.is_empty() {
                    return Vec::new();
                }
                p.notice = Some("Copied source".to_string());
                vec![Effect::Copy(p.source_text.clone()), Effect::Redraw]
            }
            Action::Swap => match p.phase.clone() {
                Phase::Ready(t) => self.start(t.text.clone(), Some(t.target_lang.clone()), Some(t.source_lang.clone())),
                _ => Vec::new(),
            },
            Action::Speak => match &p.phase {
                Phase::Ready(t) => vec![Effect::Speak { text: t.text.clone(), lang: t.target_lang.clone() }],
                _ => Vec::new(),
            },
            Action::SpeakSource => {
                if p.source_text.is_empty() {
                    return Vec::new();
                }
                vec![Effect::Speak { text: p.source_text.clone(), lang: Controller::source_lang(p) }]
            }
            Action::PickTarget => {
                if p.source_text.is_empty() {
                    return Vec::new();
                }
                p.picker = Some(Picker { query: String::new(), selected: 0 });
                vec![Effect::Redraw]
            }
            Action::ToggleAlternatives => {
                if let Phase::Ready(t) = &p.phase
                    && !has_more(t)
                {
                    p.notice = Some(format!("No more details from {}", t.engine));
                    return vec![Effect::Redraw];
                }
                p.expanded = !p.expanded;
                vec![Effect::Redraw]
            }
            Action::Retry => match &p.phase {
                Phase::Failed(_) if !p.source_text.is_empty() && !p.truncated => {
                    let (text, source, target) = (p.source_text.clone(), p.source.clone(), p.target.clone());
                    self.start(text, source, target)
                }
                Phase::Ready(t) if t.saved => {
                    let (text, source, target) = (p.source_text.clone(), p.source.clone(), p.target.clone());
                    self.start(text, source, target)
                        .into_iter()
                        .map(|e| match e {
                            Effect::Translate { id, text, source, target } => Effect::Refresh { id, text, source, target },
                            other => other,
                        })
                        .collect()
                }
                _ => Vec::new(),
            },
            Action::Close => {
                self.popup = None;
                vec![Effect::Close]
            }
            Action::Edit => {
                if p.phase == Phase::Reading {
                    return Vec::new();
                }
                p.edit = Some(p.source_text.clone());
                vec![Effect::Redraw]
            }
            Action::TogglePin => {
                p.pinned = !p.pinned;
                vec![Effect::Redraw]
            }
            Action::Star => match &p.phase {
                Phase::Ready(t) => vec![Effect::Star { translation: (**t).clone(), on: !p.starred }],
                _ => Vec::new(),
            },
            Action::ScrollUp | Action::ScrollDown => Vec::new(),
        }
    }

    pub fn picker_input(&mut self, input: PickerInput) -> Vec<Effect> {
        let Some(p) = self.popup.as_mut() else { return Vec::new() };
        let Some(picker) = p.picker.as_mut() else { return Vec::new() };
        match input {
            PickerInput::Char(c) => {
                picker.query.push(c);
                picker.selected = 0;
            }
            PickerInput::Backspace => {
                picker.query.pop();
                picker.selected = 0;
            }
            PickerInput::Clear => {
                picker.query.clear();
                picker.selected = 0;
            }
            PickerInput::DeleteWord => {
                delete_word(&mut picker.query);
                picker.selected = 0;
            }
            PickerInput::Up => picker.selected = picker.selected.saturating_sub(1),
            PickerInput::Down => {
                let n = picker.matches().len();
                if n > 0 {
                    picker.selected = (picker.selected + 1).min(n - 1);
                }
            }
            PickerInput::Cancel => p.picker = None,
            PickerInput::Enter => {
                let Some(choice) = picker.matches().get(picker.selected).map(|l| l.code.to_string()) else {
                    return Vec::new();
                };
                let (text, source) = (p.source_text.clone(), p.source.clone());
                return self.start(text, source, Some(choice));
            }
        }
        vec![Effect::Redraw]
    }

    pub fn pin(&mut self) {
        if let Some(p) = self.popup.as_mut() {
            p.pinned = true;
        }
    }

    pub fn current_id(&self) -> Option<u64> {
        self.popup.as_ref().map(|p| p.id)
    }

    pub fn notice(&mut self, id: u64, message: &str) -> Vec<Effect> {
        match self.popup.as_mut() {
            Some(p) if p.id == id => {
                p.notice = Some(message.to_string());
                vec![Effect::Redraw]
            }
            _ => Vec::new(),
        }
    }

    pub fn dismiss(&mut self) -> Vec<Effect> {
        if self.popup.take().is_some() { vec![Effect::Close] } else { Vec::new() }
    }

    pub fn scroll_by(&mut self, delta: f32, max: f32) -> Vec<Effect> {
        let Some(p) = self.popup.as_mut() else { return Vec::new() };
        let next = (p.scroll + delta).clamp(0.0, max.max(0.0));
        if (next - p.scroll).abs() < f32::EPSILON {
            return Vec::new();
        }
        p.scroll = next;
        vec![Effect::Redraw]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready(text: &str, sl: &str, tl: &str) -> Translation {
        let out = if sl == "en" { "مرحبا" } else { "hello" };
        Translation {
            source_text: text.into(),
            text: out.into(),
            source_lang: sl.into(),
            target_lang: tl.into(),
            engine: "google".into(),
            ..Default::default()
        }
    }

    fn ready_controller() -> Controller {
        let mut c = Controller::default();
        c.open(Some("hello".into()));
        c.translated(1, Ok(ready("hello", "en", "ar")));
        c
    }

    #[test]
    fn open_translates() {
        let mut c = Controller::default();
        let e = c.open(Some(" hello \n".into()));
        assert_eq!(e[0], Effect::Translate { id: 1, text: "hello".into(), source: None, target: None });
        assert_eq!(c.popup().unwrap().phase, Phase::Loading);
    }

    #[test]
    fn empty_selection() {
        let mut c = Controller::default();
        assert_eq!(c.open(None), vec![Effect::Redraw]);
        assert_eq!(c.popup().unwrap().phase, Phase::Empty);
        c.open(Some("  ".into()));
        assert_eq!(c.popup().unwrap().phase, Phase::Empty);
    }

    #[test]
    fn too_long_selection() {
        let mut c = Controller::default();
        let e = c.open(Some("a".repeat(100_001)));
        assert!(!e.iter().any(|x| matches!(x, Effect::Translate { .. })));
        assert!(matches!(&c.popup().unwrap().phase, Phase::Failed(m) if m.starts_with("selection too long")));
    }

    #[test]
    fn result_becomes_ready_and_recorded() {
        let mut c = Controller::default();
        c.open(Some("hello".into()));
        let t = ready("hello", "en", "ar");
        assert_eq!(c.translated(1, Ok(t.clone())), vec![Effect::Record(t.clone(), Origin::Popup), Effect::Redraw]);
        assert_eq!(c.popup().unwrap().phase, Phase::Ready(Box::new(t)));
    }

    #[test]
    fn stale_result_ignored() {
        let mut c = Controller::default();
        c.open(Some("one".into()));
        c.open(Some("two".into()));
        assert!(c.translated(1, Ok(ready("one", "en", "ar"))).is_empty());
        assert_eq!(c.popup().unwrap().phase, Phase::Loading);
        assert_eq!(c.popup().unwrap().source_text, "two");
    }

    #[test]
    fn result_after_close_ignored() {
        let mut c = Controller::default();
        c.open(Some("one".into()));
        c.action(Action::Close);
        assert!(c.translated(1, Ok(ready("one", "en", "ar"))).is_empty());
        assert!(c.popup().is_none());
    }

    #[test]
    fn same_text_reuses_last() {
        let mut c = ready_controller();
        let e = c.open(Some("hello".into()));
        assert!(!e.iter().any(|x| matches!(x, Effect::Translate { .. })));
        assert!(matches!(c.popup().unwrap().phase, Phase::Ready(_)));
    }

    #[test]
    fn retry_on_a_saved_answer_refreshes() {
        let mut c = Controller::default();
        c.open(Some("hello".into()));
        let mut t = ready("hello", "en", "ar");
        t.saved = true;
        c.translated(1, Ok(t));
        let e = c.action(Action::Retry);
        assert_eq!(e[0], Effect::Refresh { id: 2, text: "hello".into(), source: None, target: None });
        assert_eq!(c.popup().unwrap().phase, Phase::Loading);
    }

    #[test]
    fn retry_on_a_fresh_answer_does_nothing() {
        let mut c = ready_controller();
        assert!(c.action(Action::Retry).is_empty());
    }

    #[test]
    fn star_toggles_through_an_effect() {
        let mut c = ready_controller();
        let e = c.action(Action::Star);
        assert!(matches!(&e[..], [Effect::Star { on: true, translation }] if translation.source_text == "hello"));
        assert_eq!(c.set_starred(true, Some("Starred")), vec![Effect::Redraw]);
        let p = c.popup().unwrap();
        assert!(p.starred);
        assert_eq!(p.notice.as_deref(), Some("Starred"));
        assert!(matches!(&c.action(Action::Star)[..], [Effect::Star { on: false, .. }]));
    }

    #[test]
    fn star_does_nothing_while_loading() {
        let mut c = Controller::default();
        c.open(Some("hello".into()));
        assert!(c.action(Action::Star).is_empty());
    }

    #[test]
    fn record_reports_starred_state_quietly() {
        let mut c = ready_controller();
        c.set_starred(true, None);
        let p = c.popup().unwrap();
        assert!(p.starred);
        assert!(p.notice.is_none());
    }

    #[test]
    fn failure_then_retry() {
        let mut c = Controller::default();
        c.open(Some("hello".into()));
        c.translated(1, Err("all engines failed: google: timed out".into()));
        assert!(matches!(c.popup().unwrap().phase, Phase::Failed(_)));
        let e = c.action(Action::Retry);
        assert_eq!(e[0], Effect::Translate { id: 2, text: "hello".into(), source: None, target: None });
        assert_eq!(c.popup().unwrap().phase, Phase::Loading);
    }

    #[test]
    fn copy_and_notice() {
        let mut c = ready_controller();
        assert_eq!(c.action(Action::Copy), vec![Effect::Copy("مرحبا".into()), Effect::Redraw]);
        assert_eq!(c.popup().unwrap().notice.as_deref(), Some("Copied"));
        c.action(Action::CopySource);
        assert_eq!(c.popup().unwrap().notice.as_deref(), Some("Copied source"));
    }

    #[test]
    fn copy_while_loading_does_nothing() {
        let mut c = Controller::default();
        c.open(Some("hello".into()));
        assert!(c.action(Action::Copy).is_empty());
        assert_eq!(c.action(Action::CopySource)[0], Effect::Copy("hello".into()));
    }

    #[test]
    fn swap_reverses() {
        let mut c = ready_controller();
        let e = c.action(Action::Swap);
        assert_eq!(e[0], Effect::Translate { id: 2, text: "مرحبا".into(), source: Some("ar".into()), target: Some("en".into()) });
        assert_eq!(c.popup().unwrap().source_text, "مرحبا");
    }

    #[test]
    fn speak_uses_languages() {
        let mut c = ready_controller();
        assert_eq!(c.action(Action::Speak), vec![Effect::Speak { text: "مرحبا".into(), lang: "ar".into() }]);
        assert_eq!(c.action(Action::SpeakSource), vec![Effect::Speak { text: "hello".into(), lang: "en".into() }]);
    }

    #[test]
    fn speak_source_while_loading_detects() {
        let mut c = Controller::default();
        c.open(Some("مرحبا بالعالم".into()));
        assert_eq!(c.action(Action::SpeakSource), vec![Effect::Speak { text: "مرحبا بالعالم".into(), lang: "ar".into() }]);
        assert!(c.action(Action::Speak).is_empty());
    }

    #[test]
    fn picker_flow() {
        let mut c = ready_controller();
        assert_eq!(c.action(Action::PickTarget), vec![Effect::Redraw]);
        for ch in "fre".chars() {
            c.picker_input(PickerInput::Char(ch));
        }
        assert_eq!(c.popup().unwrap().picker.as_ref().unwrap().matches()[0].code, "fr");
        assert!(c.action(Action::Copy).is_empty());
        let e = c.picker_input(PickerInput::Enter);
        assert!(matches!(&e[0], Effect::Translate { target: Some(t), id: 2, .. } if t == "fr"));
        assert!(c.popup().unwrap().picker.is_none());
        assert_eq!(c.popup().unwrap().target.as_deref(), Some("fr"));
    }

    #[test]
    fn picker_navigation_and_cancel() {
        let mut c = ready_controller();
        c.action(Action::PickTarget);
        c.picker_input(PickerInput::Down);
        c.picker_input(PickerInput::Down);
        c.picker_input(PickerInput::Up);
        assert_eq!(c.popup().unwrap().picker.as_ref().unwrap().selected, 1);
        c.picker_input(PickerInput::Char('x'));
        assert_eq!(c.popup().unwrap().picker.as_ref().unwrap().selected, 0);
        c.picker_input(PickerInput::Backspace);
        assert_eq!(c.popup().unwrap().picker.as_ref().unwrap().query, "");
        c.picker_input(PickerInput::Cancel);
        assert!(c.popup().unwrap().picker.is_none());
    }

    #[test]
    fn picker_enter_without_match_does_nothing() {
        let mut c = ready_controller();
        c.action(Action::PickTarget);
        for ch in "zzz".chars() {
            c.picker_input(PickerInput::Char(ch));
        }
        assert!(!c.picker_input(PickerInput::Enter).iter().any(|e| matches!(e, Effect::Translate { .. })));
    }

    #[test]
    fn picker_matching() {
        let p = Picker { query: "ar".into(), selected: 0 };
        assert_eq!(p.matches()[0].code, "ar");
        assert!(p.matches().len() <= 8);
        assert!(Picker { query: "zzz".into(), selected: 0 }.matches().is_empty());
        assert_eq!(Picker { query: "ger".into(), selected: 0 }.matches()[0].code, "de");
    }

    #[test]
    fn close_inside_picker_closes_picker_only() {
        let mut c = ready_controller();
        c.action(Action::PickTarget);
        assert!(c.action(Action::Close).iter().all(|e| *e != Effect::Close));
        assert!(c.popup().is_some());
        assert_eq!(c.action(Action::Close), vec![Effect::Close]);
        assert!(c.popup().is_none());
    }

    #[test]
    fn toggle_alternatives() {
        let mut c = rich_controller();
        assert_eq!(c.action(Action::ToggleAlternatives), vec![Effect::Redraw]);
        assert!(c.popup().unwrap().expanded);
    }

    fn rich_controller() -> Controller {
        let mut c = Controller::default();
        c.open(Some("run".into()));
        let mut t = ready("run", "en", "ar");
        t.dictionary =
            vec![crate::model::DictGroup { pos: "verb".into(), entries: vec![crate::model::DictEntry { word: "ركض".into(), reverse: vec![], score: 0.1 }] }];
        c.translated(1, Ok(t));
        c
    }

    #[test]
    fn more_without_details_says_so() {
        let mut c = ready_controller();
        assert_eq!(c.action(Action::ToggleAlternatives), vec![Effect::Redraw]);
        let p = c.popup().unwrap();
        assert!(!p.expanded);
        assert_eq!(p.notice.as_deref(), Some("No more details from google"));
    }

    #[test]
    fn no_buttons_while_working() {
        let mut c = Controller::default();
        c.open(Some("hello".into()));
        assert!(buttons(c.popup().unwrap()).is_empty());
        c.reading();
        assert!(buttons(c.popup().unwrap()).is_empty());
    }

    #[test]
    fn too_long_selection_cannot_be_retried() {
        let mut c = Controller::default();
        c.open(Some("x".repeat(MAX_INPUT_BYTES + 1)));
        assert!(buttons(c.popup().unwrap()).is_empty());
        assert!(c.action(Action::Retry).is_empty());
    }

    #[test]
    fn buttons_follow_the_popup() {
        use Action::*;
        assert_eq!(buttons(ready_controller().popup().unwrap()), vec![Copy, Swap, Speak, PickTarget]);
        assert_eq!(buttons(rich_controller().popup().unwrap()), vec![Copy, Swap, Speak, PickTarget, ToggleAlternatives]);
        let mut c = Controller::default();
        c.open(Some("hello".into()));
        c.translated(1, Err("Google can't be reached.".into()));
        assert_eq!(buttons(c.popup().unwrap()), vec![Retry, PickTarget]);
        let mut c = Controller::default();
        c.open(None);
        assert_eq!(buttons(c.popup().unwrap()), vec![Edit]);
    }

    #[test]
    fn scroll_clamps() {
        let mut c = ready_controller();
        assert_eq!(c.scroll_by(100.0, 60.0), vec![Effect::Redraw]);
        assert_eq!(c.popup().unwrap().scroll, 60.0);
        assert!(c.scroll_by(10.0, 60.0).is_empty());
        c.scroll_by(-500.0, 60.0);
        assert_eq!(c.popup().unwrap().scroll, 0.0);
    }

    #[test]
    fn actions_without_popup() {
        let mut c = Controller::default();
        for a in [Action::Copy, Action::Swap, Action::Speak, Action::Close, Action::Retry, Action::PickTarget] {
            assert!(c.action(a).is_empty());
        }
        assert!(c.picker_input(PickerInput::Enter).is_empty());
    }

    #[test]
    fn dismiss_closes_even_with_picker() {
        let mut c = ready_controller();
        c.action(Action::PickTarget);
        assert_eq!(c.dismiss(), vec![Effect::Close]);
        assert!(c.popup().is_none());
        assert!(c.dismiss().is_empty());
    }

    #[test]
    fn notice_shows_on_current_popup() {
        let mut c = ready_controller();
        assert_eq!(c.notice(1, "espeak-ng is not installed"), vec![Effect::Redraw]);
        assert_eq!(c.popup().unwrap().notice.as_deref(), Some("espeak-ng is not installed"));
        assert!(c.notice(99, "stale").is_empty());
    }

    #[test]
    fn reopening_same_text_records_again() {
        let mut c = ready_controller();
        let e = c.open(Some("hello".into()));
        assert!(e.iter().any(|x| matches!(x, Effect::Record(t, Origin::Popup) if t.source_text == "hello")));
    }

    #[test]
    fn pin_toggles_and_new_popup_starts_unpinned() {
        let mut c = Controller::default();
        c.open(Some("hello".into()));
        assert_eq!(c.action(Action::TogglePin), vec![Effect::Redraw]);
        assert!(c.popup().unwrap().pinned);
        c.action(Action::TogglePin);
        assert!(!c.popup().unwrap().pinned);
        c.action(Action::TogglePin);
        c.open(Some("other".into()));
        assert!(!c.popup().unwrap().pinned);
    }

    #[test]
    fn open_to_asks_for_that_target() {
        let mut c = ready_controller();
        let e = c.open_to(Some("hello".into()), Some("fr".into()));
        assert_eq!(e[0], Effect::Translate { id: 2, text: "hello".into(), source: None, target: Some("fr".into()) });
        assert_eq!(c.popup().unwrap().target.as_deref(), Some("fr"));
        let mut c = ready_controller();
        let e = c.open_to(Some("hello".into()), Some("ar".into()));
        assert!(matches!(&e[0], Effect::Record(t, _) if t.target_lang == "ar"));
    }

    #[test]
    fn pin_survives_swap_language_retry_and_edit() {
        let mut c = ready_controller();
        c.action(Action::TogglePin);
        c.action(Action::Swap);
        assert!(c.popup().unwrap().pinned);
        c.action(Action::PickTarget);
        c.picker_input(PickerInput::Enter);
        assert!(c.popup().unwrap().pinned);
        let id = c.current_id().unwrap();
        c.translated(id, Err("offline".into()));
        c.action(Action::Retry);
        assert!(c.popup().unwrap().pinned);
        let id = c.current_id().unwrap();
        c.translated(id, Ok(ready("hello", "en", "ar")));
        c.action(Action::Edit);
        c.edit_input(PickerInput::Enter);
        assert!(c.popup().unwrap().pinned);
    }

    #[test]
    fn pin_holds_the_popup_without_a_redraw() {
        let mut c = Controller::default();
        c.pin();
        assert!(c.popup().is_none());
        c.open(Some("hello".into()));
        c.pin();
        assert!(c.popup().unwrap().pinned);
        let id = c.current_id().unwrap();
        c.translated(id, Ok(ready("hello", "en", "ar")));
        assert!(c.popup().unwrap().pinned);
    }

    #[test]
    fn pin_is_ignored_while_picker_is_open() {
        let mut c = Controller::default();
        c.open(Some("hello".into()));
        c.action(Action::PickTarget);
        assert!(c.action(Action::TogglePin).is_empty());
        assert!(!c.popup().unwrap().pinned);
    }

    fn translate_text(e: &[Effect]) -> Option<String> {
        e.iter().find_map(|x| match x {
            Effect::Translate { text, .. } => Some(text.clone()),
            _ => None,
        })
    }

    #[test]
    fn reading_then_text_translates_as_ocr() {
        let mut c = Controller::default();
        assert_eq!(c.reading(), vec![Effect::Redraw]);
        let p = c.popup().unwrap();
        assert_eq!((p.phase.clone(), p.origin), (Phase::Reading, Origin::Ocr));
        let id = c.current_id().unwrap();
        let e = c.recognized(id, Ok(" hello ".into()));
        assert_eq!(e[0], Effect::Translate { id, text: "hello".into(), source: None, target: None });
        assert_eq!(c.popup().unwrap().source_text, "hello");
        let t = ready("hello", "en", "ar");
        assert_eq!(c.translated(id, Ok(t.clone())), vec![Effect::Record(t, Origin::Ocr), Effect::Redraw]);
    }

    #[test]
    fn reading_keeps_pin() {
        let mut c = Controller::default();
        c.reading();
        c.action(Action::TogglePin);
        let id = c.current_id().unwrap();
        c.recognized(id, Ok("hello".into()));
        assert!(c.popup().unwrap().pinned);
    }

    #[test]
    fn reading_empty_says_no_text() {
        let mut c = Controller::default();
        c.reading();
        let id = c.current_id().unwrap();
        assert_eq!(c.recognized(id, Ok("  \n ".into())), vec![Effect::Redraw]);
        assert_eq!(c.popup().unwrap().phase, Phase::Failed("No text found here".into()));
        assert!(c.action(Action::Retry).is_empty());
    }

    #[test]
    fn reading_error_is_shown() {
        let mut c = Controller::default();
        c.reading();
        let id = c.current_id().unwrap();
        c.recognized(id, Err("OCR needs tesseract".into()));
        assert_eq!(c.popup().unwrap().phase, Phase::Failed("OCR needs tesseract".into()));
    }

    #[test]
    fn stale_recognition_is_ignored() {
        let mut c = Controller::default();
        c.reading();
        let id = c.current_id().unwrap();
        assert!(c.recognized(id + 1, Ok("x".into())).is_empty());
        c.recognized(id, Ok("x".into()));
        assert!(c.recognized(id, Ok("y".into())).is_empty());
        assert_eq!(c.popup().unwrap().source_text, "x");
    }

    #[test]
    fn swap_after_ocr_keeps_ocr_origin_and_open_resets_it() {
        let mut c = Controller::default();
        c.reading();
        let id = c.current_id().unwrap();
        c.recognized(id, Ok("hello".into()));
        c.translated(id, Ok(ready("hello", "en", "ar")));
        c.action(Action::Swap);
        assert_eq!(c.popup().unwrap().origin, Origin::Ocr);
        c.open(Some("other".into()));
        assert_eq!(c.popup().unwrap().origin, Origin::Popup);
    }

    #[test]
    fn edit_retranslates_changed_text() {
        let mut c = Controller::default();
        c.open(Some("helo".into()));
        assert_eq!(c.action(Action::Edit), vec![Effect::Redraw]);
        assert_eq!(c.popup().unwrap().edit.as_deref(), Some("helo"));
        for _ in 0..4 {
            c.edit_input(PickerInput::Backspace);
        }
        for ch in "hello".chars() {
            c.edit_input(PickerInput::Char(ch));
        }
        let e = c.edit_input(PickerInput::Enter);
        assert_eq!(translate_text(&e).as_deref(), Some("hello"));
        assert_eq!(c.popup().unwrap().edit, None);
        assert_eq!(c.popup().unwrap().source_text, "hello");
    }

    #[test]
    fn edit_blocks_other_actions_until_closed() {
        let mut c = ready_controller();
        c.action(Action::Edit);
        assert!(c.action(Action::Copy).is_empty());
        assert!(c.action(Action::PickTarget).is_empty());
        assert_eq!(c.action(Action::Close), vec![Effect::Redraw]);
        assert!(c.popup().is_some());
        assert_eq!(c.popup().unwrap().edit, None);
    }

    #[test]
    fn edit_escape_keeps_text() {
        let mut c = ready_controller();
        c.action(Action::Edit);
        c.edit_input(PickerInput::Char('x'));
        assert_eq!(c.edit_input(PickerInput::Cancel), vec![Effect::Redraw]);
        assert_eq!(c.popup().unwrap().edit, None);
        assert_eq!(c.popup().unwrap().source_text, "hello");
    }

    #[test]
    fn edit_clear_and_empty_enter_does_nothing() {
        let mut c = ready_controller();
        c.action(Action::Edit);
        c.edit_input(PickerInput::Clear);
        assert_eq!(c.popup().unwrap().edit.as_deref(), Some(""));
        assert_eq!(translate_text(&c.edit_input(PickerInput::Enter)), None);
        assert_eq!(c.popup().unwrap().edit.as_deref(), Some(""));
    }

    #[test]
    fn edit_on_empty_popup_types_new_text() {
        let mut c = Controller::default();
        c.open(None);
        c.action(Action::Edit);
        c.edit_input(PickerInput::Char('a'));
        assert_eq!(translate_text(&c.edit_input(PickerInput::Enter)).as_deref(), Some("a"));
    }

    #[test]
    fn edit_ignored_while_reading_and_picking() {
        let mut c = Controller::default();
        c.reading();
        assert!(c.action(Action::Edit).is_empty());
        let mut c = ready_controller();
        c.action(Action::PickTarget);
        assert!(c.action(Action::Edit).is_empty());
        assert!(c.edit_input(PickerInput::Char('a')).is_empty());
    }

    #[test]
    fn delete_word_in_edit_and_picker() {
        let mut c = Controller::default();
        c.open(Some("good morning".into()));
        c.action(Action::Edit);
        c.edit_input(PickerInput::Char(' '));
        assert_eq!(c.edit_input(PickerInput::DeleteWord), vec![Effect::Redraw]);
        assert_eq!(c.popup().unwrap().edit.as_deref(), Some("good "));
        c.edit_input(PickerInput::DeleteWord);
        assert_eq!(c.popup().unwrap().edit.as_deref(), Some(""));
        c.edit_input(PickerInput::DeleteWord);
        assert_eq!(c.popup().unwrap().edit.as_deref(), Some(""));
        let mut c = ready_controller();
        c.action(Action::PickTarget);
        for ch in "en fr".chars() {
            c.picker_input(PickerInput::Char(ch));
        }
        c.picker_input(PickerInput::DeleteWord);
        assert_eq!(c.popup().unwrap().picker.as_ref().unwrap().query, "en ");
    }
}
