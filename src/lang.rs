#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LangInfo {
    pub code: &'static str,
    pub name: &'static str,
    pub rtl: bool,
    pub iso3: Option<&'static str>,
}

static LANGS: &[LangInfo] = &[
    LangInfo { code: "af", name: "Afrikaans", rtl: false, iso3: Some("afr") },
    LangInfo { code: "sq", name: "Albanian", rtl: false, iso3: None },
    LangInfo { code: "am", name: "Amharic", rtl: false, iso3: Some("amh") },
    LangInfo { code: "ar", name: "Arabic", rtl: true, iso3: Some("ara") },
    LangInfo { code: "hy", name: "Armenian", rtl: false, iso3: Some("hye") },
    LangInfo { code: "as", name: "Assamese", rtl: false, iso3: None },
    LangInfo { code: "ay", name: "Aymara", rtl: false, iso3: None },
    LangInfo { code: "az", name: "Azerbaijani", rtl: false, iso3: Some("aze") },
    LangInfo { code: "bm", name: "Bambara", rtl: false, iso3: None },
    LangInfo { code: "eu", name: "Basque", rtl: false, iso3: None },
    LangInfo { code: "be", name: "Belarusian", rtl: false, iso3: Some("bel") },
    LangInfo { code: "bn", name: "Bengali", rtl: false, iso3: Some("ben") },
    LangInfo { code: "bho", name: "Bhojpuri", rtl: false, iso3: None },
    LangInfo { code: "bs", name: "Bosnian", rtl: false, iso3: None },
    LangInfo { code: "bg", name: "Bulgarian", rtl: false, iso3: Some("bul") },
    LangInfo { code: "ca", name: "Catalan", rtl: false, iso3: Some("cat") },
    LangInfo { code: "ceb", name: "Cebuano", rtl: false, iso3: None },
    LangInfo { code: "ny", name: "Chichewa", rtl: false, iso3: None },
    LangInfo { code: "zh-CN", name: "Chinese (Simplified)", rtl: false, iso3: Some("cmn") },
    LangInfo { code: "zh-TW", name: "Chinese (Traditional)", rtl: false, iso3: None },
    LangInfo { code: "co", name: "Corsican", rtl: false, iso3: None },
    LangInfo { code: "hr", name: "Croatian", rtl: false, iso3: Some("hrv") },
    LangInfo { code: "cs", name: "Czech", rtl: false, iso3: Some("ces") },
    LangInfo { code: "da", name: "Danish", rtl: false, iso3: Some("dan") },
    LangInfo { code: "dv", name: "Dhivehi", rtl: true, iso3: None },
    LangInfo { code: "doi", name: "Dogri", rtl: false, iso3: None },
    LangInfo { code: "nl", name: "Dutch", rtl: false, iso3: Some("nld") },
    LangInfo { code: "en", name: "English", rtl: false, iso3: Some("eng") },
    LangInfo { code: "eo", name: "Esperanto", rtl: false, iso3: Some("epo") },
    LangInfo { code: "et", name: "Estonian", rtl: false, iso3: Some("est") },
    LangInfo { code: "ee", name: "Ewe", rtl: false, iso3: None },
    LangInfo { code: "tl", name: "Filipino", rtl: false, iso3: Some("tgl") },
    LangInfo { code: "fi", name: "Finnish", rtl: false, iso3: Some("fin") },
    LangInfo { code: "fr", name: "French", rtl: false, iso3: Some("fra") },
    LangInfo { code: "fy", name: "Frisian", rtl: false, iso3: None },
    LangInfo { code: "gl", name: "Galician", rtl: false, iso3: None },
    LangInfo { code: "ka", name: "Georgian", rtl: false, iso3: Some("kat") },
    LangInfo { code: "de", name: "German", rtl: false, iso3: Some("deu") },
    LangInfo { code: "el", name: "Greek", rtl: false, iso3: Some("ell") },
    LangInfo { code: "gn", name: "Guarani", rtl: false, iso3: None },
    LangInfo { code: "gu", name: "Gujarati", rtl: false, iso3: Some("guj") },
    LangInfo { code: "ht", name: "Haitian Creole", rtl: false, iso3: None },
    LangInfo { code: "ha", name: "Hausa", rtl: false, iso3: None },
    LangInfo { code: "haw", name: "Hawaiian", rtl: false, iso3: None },
    LangInfo { code: "iw", name: "Hebrew", rtl: true, iso3: Some("heb") },
    LangInfo { code: "hi", name: "Hindi", rtl: false, iso3: Some("hin") },
    LangInfo { code: "hmn", name: "Hmong", rtl: false, iso3: None },
    LangInfo { code: "hu", name: "Hungarian", rtl: false, iso3: Some("hun") },
    LangInfo { code: "is", name: "Icelandic", rtl: false, iso3: None },
    LangInfo { code: "ig", name: "Igbo", rtl: false, iso3: None },
    LangInfo { code: "ilo", name: "Ilocano", rtl: false, iso3: None },
    LangInfo { code: "id", name: "Indonesian", rtl: false, iso3: Some("ind") },
    LangInfo { code: "ga", name: "Irish", rtl: false, iso3: None },
    LangInfo { code: "it", name: "Italian", rtl: false, iso3: Some("ita") },
    LangInfo { code: "ja", name: "Japanese", rtl: false, iso3: Some("jpn") },
    LangInfo { code: "jw", name: "Javanese", rtl: false, iso3: Some("jav") },
    LangInfo { code: "kn", name: "Kannada", rtl: false, iso3: Some("kan") },
    LangInfo { code: "kk", name: "Kazakh", rtl: false, iso3: None },
    LangInfo { code: "km", name: "Khmer", rtl: false, iso3: Some("khm") },
    LangInfo { code: "rw", name: "Kinyarwanda", rtl: false, iso3: None },
    LangInfo { code: "gom", name: "Konkani", rtl: false, iso3: None },
    LangInfo { code: "ko", name: "Korean", rtl: false, iso3: Some("kor") },
    LangInfo { code: "kri", name: "Krio", rtl: false, iso3: None },
    LangInfo { code: "ku", name: "Kurdish (Kurmanji)", rtl: false, iso3: None },
    LangInfo { code: "ckb", name: "Kurdish (Sorani)", rtl: true, iso3: None },
    LangInfo { code: "ky", name: "Kyrgyz", rtl: false, iso3: None },
    LangInfo { code: "lo", name: "Lao", rtl: false, iso3: None },
    LangInfo { code: "la", name: "Latin", rtl: false, iso3: Some("lat") },
    LangInfo { code: "lv", name: "Latvian", rtl: false, iso3: Some("lav") },
    LangInfo { code: "ln", name: "Lingala", rtl: false, iso3: None },
    LangInfo { code: "lt", name: "Lithuanian", rtl: false, iso3: Some("lit") },
    LangInfo { code: "lg", name: "Luganda", rtl: false, iso3: None },
    LangInfo { code: "lb", name: "Luxembourgish", rtl: false, iso3: None },
    LangInfo { code: "mk", name: "Macedonian", rtl: false, iso3: Some("mkd") },
    LangInfo { code: "mai", name: "Maithili", rtl: false, iso3: None },
    LangInfo { code: "mg", name: "Malagasy", rtl: false, iso3: None },
    LangInfo { code: "ms", name: "Malay", rtl: false, iso3: None },
    LangInfo { code: "ml", name: "Malayalam", rtl: false, iso3: Some("mal") },
    LangInfo { code: "mt", name: "Maltese", rtl: false, iso3: None },
    LangInfo { code: "mi", name: "Maori", rtl: false, iso3: None },
    LangInfo { code: "mr", name: "Marathi", rtl: false, iso3: Some("mar") },
    LangInfo { code: "mni-Mtei", name: "Meiteilon (Manipuri)", rtl: false, iso3: None },
    LangInfo { code: "lus", name: "Mizo", rtl: false, iso3: None },
    LangInfo { code: "mn", name: "Mongolian", rtl: false, iso3: None },
    LangInfo { code: "my", name: "Myanmar (Burmese)", rtl: false, iso3: Some("mya") },
    LangInfo { code: "ne", name: "Nepali", rtl: false, iso3: Some("nep") },
    LangInfo { code: "no", name: "Norwegian", rtl: false, iso3: Some("nob") },
    LangInfo { code: "or", name: "Odia (Oriya)", rtl: false, iso3: Some("ori") },
    LangInfo { code: "om", name: "Oromo", rtl: false, iso3: None },
    LangInfo { code: "ps", name: "Pashto", rtl: true, iso3: None },
    LangInfo { code: "fa", name: "Persian", rtl: true, iso3: Some("pes") },
    LangInfo { code: "pl", name: "Polish", rtl: false, iso3: Some("pol") },
    LangInfo { code: "pt", name: "Portuguese", rtl: false, iso3: Some("por") },
    LangInfo { code: "pa", name: "Punjabi", rtl: false, iso3: Some("pan") },
    LangInfo { code: "qu", name: "Quechua", rtl: false, iso3: None },
    LangInfo { code: "ro", name: "Romanian", rtl: false, iso3: Some("ron") },
    LangInfo { code: "ru", name: "Russian", rtl: false, iso3: Some("rus") },
    LangInfo { code: "sm", name: "Samoan", rtl: false, iso3: None },
    LangInfo { code: "sa", name: "Sanskrit", rtl: false, iso3: None },
    LangInfo { code: "gd", name: "Scots Gaelic", rtl: false, iso3: None },
    LangInfo { code: "nso", name: "Sepedi", rtl: false, iso3: None },
    LangInfo { code: "sr", name: "Serbian", rtl: false, iso3: Some("srp") },
    LangInfo { code: "st", name: "Sesotho", rtl: false, iso3: None },
    LangInfo { code: "sn", name: "Shona", rtl: false, iso3: Some("sna") },
    LangInfo { code: "sd", name: "Sindhi", rtl: true, iso3: None },
    LangInfo { code: "si", name: "Sinhala", rtl: false, iso3: Some("sin") },
    LangInfo { code: "sk", name: "Slovak", rtl: false, iso3: Some("slk") },
    LangInfo { code: "sl", name: "Slovenian", rtl: false, iso3: Some("slv") },
    LangInfo { code: "so", name: "Somali", rtl: false, iso3: None },
    LangInfo { code: "es", name: "Spanish", rtl: false, iso3: Some("spa") },
    LangInfo { code: "su", name: "Sundanese", rtl: false, iso3: None },
    LangInfo { code: "sw", name: "Swahili", rtl: false, iso3: None },
    LangInfo { code: "sv", name: "Swedish", rtl: false, iso3: Some("swe") },
    LangInfo { code: "tg", name: "Tajik", rtl: false, iso3: None },
    LangInfo { code: "ta", name: "Tamil", rtl: false, iso3: Some("tam") },
    LangInfo { code: "tt", name: "Tatar", rtl: false, iso3: None },
    LangInfo { code: "te", name: "Telugu", rtl: false, iso3: Some("tel") },
    LangInfo { code: "th", name: "Thai", rtl: false, iso3: Some("tha") },
    LangInfo { code: "ti", name: "Tigrinya", rtl: false, iso3: None },
    LangInfo { code: "ts", name: "Tsonga", rtl: false, iso3: None },
    LangInfo { code: "tr", name: "Turkish", rtl: false, iso3: Some("tur") },
    LangInfo { code: "tk", name: "Turkmen", rtl: false, iso3: Some("tuk") },
    LangInfo { code: "ak", name: "Twi", rtl: false, iso3: Some("aka") },
    LangInfo { code: "uk", name: "Ukrainian", rtl: false, iso3: Some("ukr") },
    LangInfo { code: "ur", name: "Urdu", rtl: true, iso3: Some("urd") },
    LangInfo { code: "ug", name: "Uyghur", rtl: true, iso3: None },
    LangInfo { code: "uz", name: "Uzbek", rtl: false, iso3: Some("uzb") },
    LangInfo { code: "vi", name: "Vietnamese", rtl: false, iso3: Some("vie") },
    LangInfo { code: "cy", name: "Welsh", rtl: false, iso3: None },
    LangInfo { code: "xh", name: "Xhosa", rtl: false, iso3: None },
    LangInfo { code: "yi", name: "Yiddish", rtl: true, iso3: Some("yid") },
    LangInfo { code: "yo", name: "Yoruba", rtl: false, iso3: None },
    LangInfo { code: "zu", name: "Zulu", rtl: false, iso3: Some("zul") },
];

static ALIASES: &[(&str, &str)] = &[
    ("he", "iw"),
    ("jv", "jw"),
    ("fil", "tl"),
    ("zh", "zh-CN"),
    ("zh-hans", "zh-CN"),
    ("zh-hant", "zh-TW"),
    ("zh-hk", "zh-TW"),
    ("zh-sg", "zh-CN"),
    ("nb", "no"),
    ("nn", "no"),
    ("mni", "mni-Mtei"),
];

pub fn all() -> &'static [LangInfo] {
    LANGS
}

pub fn info(code: &str) -> Option<&'static LangInfo> {
    LANGS.iter().find(|l| l.code == code)
}

pub fn name(code: &str) -> &str {
    info(code).map_or(code, |l| l.name)
}

pub fn is_rtl(code: &str) -> bool {
    info(code).is_some_and(|l| l.rtl)
}

pub fn normalize(input: &str) -> Option<&'static str> {
    let mut s = input.trim().to_lowercase().replace('_', "-");
    if let Some(i) = s.find(['.', '@']) {
        s.truncate(i);
    }
    if s.is_empty() {
        return None;
    }
    if let Some(l) = LANGS.iter().find(|l| l.code.to_lowercase() == s) {
        return Some(l.code);
    }
    if let Some((_, code)) = ALIASES.iter().find(|(a, _)| *a == s) {
        return Some(code);
    }
    if let Some(l) = LANGS.iter().find(|l| l.name.to_lowercase() == s) {
        return Some(l.code);
    }
    if let Some((primary, _)) = s.split_once('-') {
        return normalize(primary);
    }
    None
}

pub fn mymemory_code(code: &str) -> String {
    match code {
        "iw" => "he".to_string(),
        "jw" => "jv".to_string(),
        other => other.to_string(),
    }
}

#[derive(Default)]
struct ScriptCounts {
    latin: usize,
    arabic: usize,
    hebrew: usize,
    other: Vec<(&'static str, usize)>,
}

fn single_language_script(c: char) -> Option<&'static str> {
    match c {
        '\u{0370}'..='\u{03FF}' => Some("el"),
        '\u{0E00}'..='\u{0E7F}' => Some("th"),
        '\u{10A0}'..='\u{10FF}' => Some("ka"),
        '\u{0530}'..='\u{058F}' => Some("hy"),
        '\u{AC00}'..='\u{D7AF}' | '\u{1100}'..='\u{11FF}' => Some("ko"),
        '\u{3040}'..='\u{30FF}' => Some("ja"),
        _ => None,
    }
}

fn is_arabic_script(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{06FF}' | '\u{0750}'..='\u{077F}' | '\u{08A0}'..='\u{08FF}' | '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
}

fn count_scripts(text: &str) -> ScriptCounts {
    let mut counts = ScriptCounts::default();
    for c in text.chars().filter(|c| c.is_alphabetic()) {
        if is_arabic_script(c) {
            counts.arabic += 1;
        } else if ('\u{0590}'..='\u{05FF}').contains(&c) {
            counts.hebrew += 1;
        } else if c.is_ascii_alphabetic() || ('\u{00C0}'..='\u{024F}').contains(&c) {
            counts.latin += 1;
        } else if let Some(code) = single_language_script(c) {
            match counts.other.iter_mut().find(|(k, _)| *k == code) {
                Some(entry) => entry.1 += 1,
                None => counts.other.push((code, 1)),
            }
        }
    }
    counts
}

fn from_whatlang(text: &str) -> Option<(String, bool)> {
    let info = whatlang::detect(text)?;
    let iso3 = info.lang().code();
    let code = LANGS.iter().find(|l| l.iso3 == Some(iso3))?.code;
    Some((code.to_string(), info.is_reliable()))
}

pub fn detect(text: &str) -> Option<String> {
    let counts = count_scripts(text);
    let top_other = counts.other.iter().max_by_key(|(_, n)| *n).copied();
    let top_other_n = top_other.map_or(0, |(_, n)| n);
    let max = counts.latin.max(counts.arabic).max(counts.hebrew).max(top_other_n);
    if max == 0 {
        return if text.chars().any(char::is_alphabetic) { from_whatlang(text).map(|(code, _)| code) } else { None };
    }
    if counts.arabic == max {
        return match from_whatlang(text) {
            Some((code, true)) if code == "fa" || code == "ur" => Some(code),
            _ => Some("ar".to_string()),
        };
    }
    if counts.hebrew == max {
        return match from_whatlang(text) {
            Some((code, true)) if code == "yi" => Some(code),
            _ => Some("iw".to_string()),
        };
    }
    if let Some((code, n)) = top_other
        && n == max
    {
        return Some(code.to_string());
    }
    if let Some((code, true)) = from_whatlang(text) {
        return Some(code);
    }
    looks_english(text).then(|| "en".to_string())
}

static ENGLISH_WORDS: &[&str] = &[
    "the", "and", "of", "with", "from", "are", "were", "been", "does", "did", "have", "has", "had", "would", "could", "should", "not", "yes", "you", "she",
    "they", "my", "your", "his", "its", "our", "their", "this", "that", "these", "those", "what", "which", "who", "how", "why", "when", "where", "there",
    "here", "if", "then", "just", "very", "some", "any", "about", "into", "hello", "thanks", "please", "it", "can", "we", "is", "to", "be", "for",
];

static AMBIGUOUS: &[&str] = &["is", "to", "be", "for", "it", "can", "we", "here"];

fn looks_english(text: &str) -> bool {
    let words: Vec<String> = text.split(|c: char| !c.is_alphabetic() && c != '\'').filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect();
    if words.is_empty() {
        return false;
    }
    let hits = words.iter().filter(|w| ENGLISH_WORDS.contains(&w.as_str())).count();
    let strong = words.iter().filter(|w| ENGLISH_WORDS.contains(&w.as_str()) && !AMBIGUOUS.contains(&w.as_str())).count();
    strong > 0 && (hits >= 2 || words.len() <= 2) && hits * 4 >= words.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_forms() {
        assert_eq!(normalize("ar"), Some("ar"));
        assert_eq!(normalize("Arabic"), Some("ar"));
        assert_eq!(normalize("ar_EG.UTF-8"), Some("ar"));
        assert_eq!(normalize("en-US"), Some("en"));
        assert_eq!(normalize("zh_CN"), Some("zh-CN"));
        assert_eq!(normalize("zh-tw"), Some("zh-TW"));
        assert_eq!(normalize("he"), Some("iw"));
        assert_eq!(normalize("klingon"), None);
        assert_eq!(normalize(""), None);
    }

    #[test]
    fn rtl_flags() {
        assert!(is_rtl("ar"));
        assert!(is_rtl("iw"));
        assert!(!is_rtl("en"));
        assert!(!is_rtl("xx"));
    }

    #[test]
    fn detect_scripts() {
        assert_eq!(detect("مرحبا بالعالم، كيف حالك؟").as_deref(), Some("ar"));
        assert_eq!(detect("Hello, how are you doing today my friend?").as_deref(), Some("en"));
        assert_eq!(detect("שלום עולם").as_deref(), Some("iw"));
        assert_eq!(detect("12345 !!!").as_deref(), None);
        assert_eq!(detect("").as_deref(), None);
    }

    #[test]
    fn mymemory_codes() {
        assert_eq!(mymemory_code("iw"), "he");
        assert_eq!(mymemory_code("ar"), "ar");
    }
    #[test]
    fn detect_other_scripts_through_whatlang() {
        assert_eq!(detect("Привет, как у тебя дела сегодня?").as_deref(), Some("ru"));
        assert_eq!(detect("你好，今天天气怎么样？我们去公园散步吧。").as_deref(), Some("zh-CN"));
    }

    #[test]
    fn short_european_sentences_are_not_english() {
        for s in ["Ich habe es so gemacht", "Io sono in casa", "No sé a dónde ir", "Eu vou a praia do Rio", "Je me suis perdu", "Hij is in de tuin"] {
            assert_ne!(detect(s).as_deref(), Some("en"), "{s}");
        }
        assert_eq!(detect("hello").as_deref(), Some("en"));
        assert_eq!(detect("The weather is nice today.").as_deref(), Some("en"));
    }
}
