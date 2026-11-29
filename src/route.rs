use crate::config::Languages;
use crate::engine::{Chain, ChainError, Request};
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

pub fn translate_routed(
    chain: &Chain,
    text: &str,
    source: Option<&str>,
    explicit_target: Option<&str>,
    langs: &Languages,
) -> Result<Translation, ChainError> {
    let target = pick_target(text, source, explicit_target, langs);
    let first = chain.translate(&Request { text, source, target: &target })?;
    if explicit_target.is_none()
        && target == langs.primary
        && first.source_lang == langs.primary
        && let Some(secondary) = &langs.secondary
    {
        return chain.translate(&Request { text, source, target: secondary });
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
