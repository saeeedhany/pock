pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{06D6}'..='\u{06ED}' | '\u{0640}' => {}
            '\u{0623}' | '\u{0625}' | '\u{0622}' | '\u{0671}' => out.push('\u{0627}'),
            '\u{0649}' | '\u{0626}' => out.push('\u{064A}'),
            '\u{0629}' => out.push('\u{0647}'),
            '\u{0624}' => out.push('\u{0648}'),
            other => out.extend(other.to_lowercase()),
        }
    }
    out
}

pub fn fts_query(input: &str) -> Option<String> {
    let terms: Vec<String> = input
        .split_whitespace()
        .map(|w| normalize(w).replace('"', ""))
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
}
