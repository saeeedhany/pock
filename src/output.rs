use std::io::{self, Write};

use crate::history::Entry;
use crate::model::Translation;

pub fn write_translation(out: &mut dyn Write, t: &Translation, json: bool) -> io::Result<()> {
    if json {
        serde_json::to_writer(&mut *out, t)?;
        writeln!(out)
    } else {
        writeln!(out, "{}", t.text)
    }
}

pub fn write_blank(out: &mut dyn Write, json: bool) -> io::Result<()> {
    if json { writeln!(out, "null") } else { writeln!(out) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryFormat {
    Plain,
    Json,
    Tsv,
    Csv,
}

const HEADER: [&str; 7] = ["id", "last_used", "from", "to", "starred", "source", "translation"];

pub fn tsv_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

pub fn single_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn local_time(unix: i64) -> time::OffsetDateTime {
    let utc = time::OffsetDateTime::from_unix_timestamp(unix).unwrap_or(time::OffsetDateTime::UNIX_EPOCH);
    time::UtcOffset::current_local_offset().map_or(utc, |o| utc.to_offset(o))
}

pub fn timestamp(unix: i64) -> String {
    local_time(unix).format(&time::format_description::well_known::Rfc3339).unwrap_or_default()
}

fn row(e: &Entry) -> [String; 7] {
    [
        e.id.to_string(),
        timestamp(e.last_used),
        e.translation.source_lang.clone(),
        e.translation.target_lang.clone(),
        if e.starred { "1" } else { "0" }.to_string(),
        e.translation.source_text.clone(),
        e.translation.text.clone(),
    ]
}

fn csv_io(e: csv::Error) -> io::Error {
    match e.into_kind() {
        csv::ErrorKind::Io(e) => e,
        other => io::Error::other(format!("{other:?}")),
    }
}

pub fn write_history(out: &mut dyn Write, entries: &[Entry], format: HistoryFormat) -> io::Result<()> {
    match format {
        HistoryFormat::Plain => {
            for e in entries {
                writeln!(out, "{}\t{}\t{}", e.id, single_line(&e.translation.source_text), single_line(&e.translation.text))?;
            }
            Ok(())
        }
        HistoryFormat::Json => {
            serde_json::to_writer(&mut *out, entries)?;
            writeln!(out)
        }
        HistoryFormat::Tsv => {
            writeln!(out, "{}", HEADER.join("\t"))?;
            for e in entries {
                let fields: Vec<String> = row(e).iter().map(|f| tsv_escape(f)).collect();
                writeln!(out, "{}", fields.join("\t"))?;
            }
            Ok(())
        }
        HistoryFormat::Csv => {
            let mut w = csv::Writer::from_writer(&mut *out);
            w.write_record(HEADER).map_err(csv_io)?;
            for e in entries {
                w.write_record(row(e)).map_err(csv_io)?;
            }
            w.flush()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tsv_escaping() {
        assert_eq!(tsv_escape("a\tb\nc\\d\re"), "a\\tb\\nc\\\\d\\re");
    }

    #[test]
    fn single_line_collapses_whitespace() {
        assert_eq!(single_line("line one\nline\ttwo  \n"), "line one line two");
    }
    struct Closed;

    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::BrokenPipe))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn csv_keeps_broken_pipe_kind() {
        let e = write_history(&mut Closed, &[], HistoryFormat::Csv).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::BrokenPipe);
    }
}
