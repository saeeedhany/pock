use std::io::{self, Write};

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
