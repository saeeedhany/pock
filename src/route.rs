use crate::config::Languages;
use crate::engine::{Chain, ChainError, EngineError, Request};
use crate::lang;
use crate::model::Translation;

pub fn pick_target(text: &str, source: Option<&str>, explicit: Option<&str>, langs: &Languages) -> String {
    if let Some(t) = explicit {
        return t.to_string();
    }
    let detected = source.map(str::to_string).or_else(|| lang::detect(text));
    match (&langs.secondary, detected) {
        (Some(secondary), Some(detected)) if detected == langs.primary => secondary.clone(),
        _ => langs.primary.clone(),
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum RouteError {
    #[error(transparent)]
    Engines(#[from] ChainError),
    #[error("{}", same_language_message(.0))]
    SameLanguage(String),
}

impl RouteError {
    pub fn summary(&self) -> String {
        match self {
            RouteError::Engines(e) => e.summary(),
            RouteError::SameLanguage(_) => self.to_string(),
        }
    }
}

fn same_language_message(code: &str) -> String {
    let name = lang::info(code).map_or(code, |i| i.name);
    format!("This text is already {name}. Set a second language as secondary under [languages] in ~/.config/pock/config.toml.")
}

pub fn saved(store: &crate::history::Store, text: &str, source: Option<&str>, explicit_target: Option<&str>, langs: &Languages) -> Option<Translation> {
    let target = pick_target(text, source, explicit_target, langs);
    let usable = |e: &crate::history::Entry| explicit_target.is_some() || e.translation.source_lang != e.translation.target_lang;
    let mut found = store.find_saved(text, source, &target).ok().flatten().filter(usable);
    if found.is_none()
        && explicit_target.is_none()
        && target == langs.primary
        && let Some(secondary) = &langs.secondary
    {
        found = store.find_saved(text, Some(source.unwrap_or(&langs.primary)), secondary).ok().flatten().filter(usable);
    }
    let mut t = found?.translation;
    t.saved = true;
    Some(t)
}

pub fn translate_routed(chain: &Chain, text: &str, source: Option<&str>, explicit_target: Option<&str>, langs: &Languages) -> Result<Translation, RouteError> {
    let nowhere_else = |code: &str| explicit_target.is_none() && langs.secondary.is_none() && code == langs.primary;
    let target = pick_target(text, source, explicit_target, langs);
    let first = match chain.translate(&Request { text, source, target: &target }) {
        Ok(t) => t,
        Err(e) if nowhere_else(&target) && e.attempts.iter().any(|(_, a)| matches!(a, EngineError::Unsupported(m) if m.contains("distinct"))) => {
            return Err(RouteError::SameLanguage(target));
        }
        Err(e) => return Err(e.into()),
    };
    if nowhere_else(&first.source_lang) && first.source_lang == target {
        return Err(RouteError::SameLanguage(first.source_lang));
    }
    if explicit_target.is_none()
        && target == langs.primary
        && first.source_lang == langs.primary
        && let Some(secondary) = &langs.secondary
    {
        return Ok(chain.translate(&Request { text, source, target: secondary })?);
    }
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Chain, Engine, EngineError, Request};
    use crate::model::Translation;
    use std::sync::{Arc, Mutex};

    struct Fake {
        targets: Arc<Mutex<Vec<String>>>,
        detected: &'static str,
    }

    impl Engine for Fake {
        fn name(&self) -> &'static str {
            "fake"
        }
        fn translate(&self, req: &Request) -> Result<Translation, EngineError> {
            self.targets.lock().unwrap().push(req.target.to_string());
            Ok(Translation {
                source_text: req.text.to_string(),
                text: format!("{} in {}", req.text, req.target),
                source_lang: self.detected.to_string(),
                target_lang: req.target.to_string(),
                engine: "fake".to_string(),
                ..Default::default()
            })
        }
    }

    fn chain(detected: &'static str) -> (Chain, Arc<Mutex<Vec<String>>>) {
        let targets = Arc::new(Mutex::new(Vec::new()));
        (Chain::new(vec![Box::new(Fake { targets: targets.clone(), detected })]), targets)
    }

    fn ar_en() -> Languages {
        Languages { primary: "ar".into(), secondary: Some("en".into()) }
    }

    #[test]
    fn saved_answer_uses_the_routed_target() {
        let store = crate::history::Store::open_in_memory().unwrap();
        for tl in ["ar", "fr"] {
            let t = Translation {
                source_text: "hello".into(),
                text: format!("hello {tl}"),
                source_lang: "en".into(),
                target_lang: tl.into(),
                engine: "google".into(),
                ..Default::default()
            };
            store.record(&t, crate::history::Origin::Cli, 10).unwrap();
        }
        let plain = saved(&store, "hello", None, None, &ar_en()).unwrap();
        assert_eq!((plain.target_lang.as_str(), plain.saved), ("ar", true));
        assert_eq!(saved(&store, "hello", None, Some("fr"), &ar_en()).unwrap().target_lang, "fr");
        assert!(saved(&store, "goodbye", None, None, &ar_en()).is_none());
    }

    fn record(store: &crate::history::Store, text: &str, out: &str, sl: &str, tl: &str, now: i64) {
        let t = Translation {
            source_text: text.into(),
            text: out.into(),
            source_lang: sl.into(),
            target_lang: tl.into(),
            engine: "google".into(),
            ..Default::default()
        };
        store.record(&t, crate::history::Origin::Cli, now).unwrap();
    }

    fn en_ar() -> Languages {
        Languages { primary: "en".into(), secondary: Some("ar".into()) }
    }

    #[test]
    fn saved_echo_is_never_served() {
        let store = crate::history::Store::open_in_memory().unwrap();
        record(&store, "Hotel", "Hotel", "en", "en", 10);
        assert!(saved(&store, "Hotel", None, None, &english_only()).is_none());
        assert!(saved(&store, "Hotel", None, None, &en_ar()).is_none());
        record(&store, "Hotel", "فندق", "en", "ar", 20);
        assert_eq!(saved(&store, "Hotel", None, None, &en_ar()).unwrap().text, "فندق");
    }

    #[test]
    fn undetectable_primary_word_is_found_under_the_secondary() {
        let store = crate::history::Store::open_in_memory().unwrap();
        record(&store, "Taxi", "تاكسي", "en", "ar", 10);
        assert_eq!(saved(&store, "Taxi", None, None, &en_ar()).unwrap().target_lang, "ar");
    }

    #[test]
    fn explicit_target_may_serve_a_same_language_row() {
        let store = crate::history::Store::open_in_memory().unwrap();
        record(&store, "Hotel", "Hotel", "en", "en", 10);
        assert!(saved(&store, "Hotel", None, Some("en"), &en_ar()).is_some());
    }

    fn english_only() -> Languages {
        Languages { primary: "en".into(), secondary: None }
    }

    #[test]
    fn text_already_in_the_only_language_asks_for_a_second_one() {
        let (c, targets) = chain("en");
        let e = translate_routed(&c, "good morning everyone, how are you today?", None, None, &english_only()).unwrap_err();
        assert_eq!(e, RouteError::SameLanguage("en".into()));
        assert_eq!(*targets.lock().unwrap(), vec!["en"]);
        assert_eq!(e.summary(), "This text is already English. Set a second language as secondary under [languages] in ~/.config/pock/config.toml.");
    }

    #[test]
    fn persian_is_translated_when_arabic_is_the_only_language() {
        let (c, _) = chain("fa");
        let arabic_only = Languages { primary: "ar".into(), secondary: None };
        let t = translate_routed(&c, "خوب است", None, None, &arabic_only).unwrap();
        assert_eq!(t.source_lang, "fa");
    }

    #[test]
    fn engine_finding_the_same_language_asks_too() {
        let (c, _) = chain("en");
        let e = translate_routed(&c, "ok", None, None, &english_only()).unwrap_err();
        assert_eq!(e, RouteError::SameLanguage("en".into()));
    }

    struct Refuses;

    impl Engine for Refuses {
        fn name(&self) -> &'static str {
            "mymemory"
        }
        fn translate(&self, _: &Request) -> Result<Translation, EngineError> {
            Err(EngineError::Unsupported("please select two distinct languages".into()))
        }
    }

    #[test]
    fn engine_refusing_two_equal_languages_asks_too() {
        let c = Chain::new(vec![Box::new(Refuses)]);
        let e = translate_routed(&c, "good evening", None, None, &english_only()).unwrap_err();
        assert_eq!(e, RouteError::SameLanguage("en".into()));
    }

    #[test]
    fn an_explicit_target_is_respected_even_if_it_matches() {
        let (c, _) = chain("en");
        assert!(translate_routed(&c, "good morning everyone, how are you today?", None, Some("en"), &english_only()).is_ok());
    }

    #[test]
    fn english_goes_to_arabic() {
        assert_eq!(pick_target("hello world, how are you today?", None, None, &ar_en()), "ar");
    }

    #[test]
    fn arabic_goes_to_english() {
        assert_eq!(pick_target("مرحبا بالعالم", None, None, &ar_en()), "en");
    }

    #[test]
    fn explicit_wins() {
        assert_eq!(pick_target("hello", None, Some("fr"), &ar_en()), "fr");
    }

    #[test]
    fn no_secondary_stays_primary() {
        assert_eq!(pick_target("مرحبا", None, None, &Languages { primary: "ar".into(), secondary: None }), "ar");
    }

    #[test]
    fn engine_detection_corrects_route() {
        let (c, targets) = chain("ar");
        let t = translate_routed(&c, "ana bahebak", None, None, &ar_en()).unwrap();
        assert_eq!(*targets.lock().unwrap(), vec!["ar", "en"]);
        assert_eq!(t.target_lang, "en");
    }

    #[test]
    fn correct_detection_translates_once() {
        let (c, targets) = chain("en");
        translate_routed(&c, "good morning", None, None, &ar_en()).unwrap();
        assert_eq!(*targets.lock().unwrap(), vec!["ar"]);
    }

    #[test]
    fn explicit_target_never_reroutes() {
        let (c, targets) = chain("ar");
        translate_routed(&c, "ana bahebak", None, Some("ar"), &ar_en()).unwrap();
        assert_eq!(*targets.lock().unwrap(), vec!["ar"]);
    }
    #[test]
    fn explicit_source_drives_target() {
        let (c, targets) = chain("ar");
        let t = translate_routed(&c, "ana bahebak", Some("ar"), None, &ar_en()).unwrap();
        assert_eq!(*targets.lock().unwrap(), vec!["en"]);
        assert_eq!(t.target_lang, "en");
    }
}
