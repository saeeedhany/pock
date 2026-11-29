use unicode_normalization::UnicodeNormalization;

const CLITIC_ARTICLES: &[&str] = &["\u{0648}\u{0627}\u{0644}", "\u{0641}\u{0627}\u{0644}", "\u{0628}\u{0627}\u{0644}", "\u{0643}\u{0627}\u{0644}"];
const ARTICLE: &str = "\u{0627}\u{0644}";
const LAM_LAM: &str = "\u{0644}\u{0644}";

pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.nfkc() {
        match c {
            '\u{0610}'..='\u{061A}' | '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{06D6}'..='\u{06ED}' | '\u{08D3}'..='\u{08FF}' | '\u{0640}' => {}
            '\u{0623}' | '\u{0625}' | '\u{0622}' | '\u{0671}' => out.push('\u{0627}'),
            '\u{0649}' | '\u{06CC}' => out.push('\u{064A}'),
            '\u{06A9}' => out.push('\u{0643}'),
            '\u{0629}' => out.push('\u{0647}'),
            '\u{0624}' | '\u{0626}' => out.push('\u{0621}'),
            other => out.extend(other.to_lowercase()),
        }
    }
    out
}

fn long_enough(s: &str) -> bool {
    s.chars().count() >= 2
}

fn article_variants(token: &str) -> Vec<String> {
    for prefix in CLITIC_ARTICLES {
        if let Some(rest) = token.strip_prefix(prefix)
            && long_enough(rest)
        {
            return vec![format!("{ARTICLE}{rest}"), rest.to_string()];
        }
    }
    if let Some(rest) = token.strip_prefix(LAM_LAM)
        && long_enough(rest)
    {
        return vec![format!("{ARTICLE}{rest}"), rest.to_string()];
    }
    if let Some(rest) = token.strip_prefix(ARTICLE)
        && long_enough(rest)
    {
        return vec![rest.to_string()];
    }
    Vec::new()
}

pub fn index_form(s: &str) -> String {
    let normalized = normalize(s);
    let extra: Vec<String> = normalized.split_whitespace().flat_map(article_variants).collect();
    if extra.is_empty() { normalized } else { format!("{normalized} {}", extra.join(" ")) }
}

fn query_token(token: &str) -> String {
    article_variants(token).pop().unwrap_or_else(|| token.to_string())
}

pub fn fts_query(input: &str) -> Option<String> {
    let terms: Vec<String> = input
        .split_whitespace()
        .map(|w| query_token(&normalize(w).replace('"', "")))
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .map(|w| format!("\"{w}\"*"))
        .collect();
    if terms.is_empty() { None } else { Some(terms.join(" ")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_arabic() {
        assert_eq!(normalize("أَحْمَدُ"), "احمد");
        assert_eq!(normalize("مدرسـة"), "مدرسه");
        assert_eq!(normalize("إلى مستشفى"), "الي مستشفي");
        assert_eq!(normalize("Hello"), "hello");
    }

    #[test]
    fn builds_queries() {
        assert_eq!(fts_query("run fast").as_deref(), Some("\"run\"* \"fast\"*"));
        assert_eq!(fts_query("  ").as_deref(), None);
        assert_eq!(fts_query("\"\"").as_deref(), None);
        assert_eq!(fts_query("Run").as_deref(), Some("\"run\"*"));
    }
    #[test]
    fn normalizes_more_arabic_forms() {
        assert_eq!(normalize("ﻣﺮﺣﺒﺎ"), normalize("مرحبا"));
        assert_eq!(normalize("كلؐمه"), "كلمه");
        assert_eq!(normalize("کتاب یک"), normalize("كتاب يك"));
        assert_eq!(normalize("مسئول"), normalize("مسؤول"));
    }

}
