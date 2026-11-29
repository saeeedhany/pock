const SENTENCE_ENDS: &[char] = &['.', '!', '?', '\u{061F}', '\u{06D4}', '\u{3002}'];

pub fn split(text: &str, max_bytes: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while rest.len() > max_bytes {
        let cut = find_cut(rest, max_bytes);
        out.push(&rest[..cut]);
        rest = &rest[cut..];
    }
    if !rest.is_empty() || out.is_empty() {
        out.push(rest);
    }
    out
}

fn find_cut(s: &str, max_bytes: usize) -> usize {
    let limit = s.floor_char_boundary(max_bytes);
    if limit == 0 {
        return s.chars().next().map_or(s.len(), char::len_utf8);
    }
    let mut sentence = 0;
    let mut space = 0;
    let mut prev: Option<char> = None;
    for (i, c) in s[..limit].char_indices() {
        let end = i + c.len_utf8();
        if c.is_whitespace() {
            space = end;
            let after_end = prev.is_some_and(|p| SENTENCE_ENDS.contains(&p));
            if c == '\n' || after_end || (sentence > 0 && sentence == i) {
                sentence = end;
            }
        }
        prev = Some(c);
    }
    if sentence > 0 {
        sentence
    } else if space > 0 {
        space
    } else {
        limit
    }
}

pub fn join(sources: &[&str], translations: &[String]) -> String {
    let mut out = String::new();
    for (source, translation) in sources.iter().zip(translations) {
        if source.trim().is_empty() {
            out.push_str(source);
            continue;
        }
        let leading = &source[..source.len() - source.trim_start().len()];
        let trailing = &source[source.trim_end().len()..];
        let mut body = translation.as_str();
        if !leading.is_empty() {
            body = body.trim_start();
        }
        if !trailing.is_empty() {
            body = body.trim_end();
        }
        out.push_str(leading);
        out.push_str(body);
        out.push_str(trailing);
    }
    out
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_everything() {
        let t = "One. Two! Three? Four.\nFive six seven";
        let p = split(t, 10);
        assert_eq!(p.concat(), t);
        assert!(p.iter().all(|c| c.len() <= 10));
    }

    #[test]
    fn prefers_sentence_end() {
        assert_eq!(split("Hello there. General Kenobi.", 16), vec!["Hello there. ", "General Kenobi."]);
    }

    #[test]
    fn arabic_question_mark() {
        assert_eq!(split("كيف حالك؟ أنا بخير.", 25)[0], "كيف حالك؟ ");
    }

    #[test]
    fn never_cuts_utf8() {
        let t = "مرحبا ".repeat(50);
        let p = split(&t, 17);
        assert_eq!(p.concat(), t);
        assert!(p.iter().all(|c| c.len() <= 17));
    }

    #[test]
    fn long_word_cut_on_char_boundary() {
        let t = "ا".repeat(30);
        let p = split(&t, 7);
        assert_eq!(p.concat(), t);
        assert!(p.iter().all(|c| c.len() <= 7 && !c.is_empty()));
    }

    #[test]
    fn short_input_single_chunk() {
        assert_eq!(split("hi", 100), vec!["hi"]);
    }

    #[test]
    fn join_restores_whitespace() {
        assert_eq!(join(&["Hi. ", "Bye."], &["A.".into(), "B.".into()]), "A. B.");
        assert_eq!(join(&["Hi.\n", "Bye."], &["A.\n".into(), "B.".into()]), "A.\nB.");
        assert_eq!(join(&["Hi.\n\n", "Bye."], &["A.".into(), "B.".into()]), "A.\n\nB.");
    }
    #[test]
    fn join_restores_leading_whitespace() {
        assert_eq!(split("Para one.\n\nPara two.", 10), vec!["Para one.\n", "\nPara two."]);
        assert_eq!(join(&["Para one.\n", "\nPara two."], &["A.".into(), "B.".into()]), "A.\n\nB.");
    }

}
