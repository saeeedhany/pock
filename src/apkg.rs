use std::io::Write;
use std::path::Path;

use rusqlite::{Connection, params};
use serde_json::{Value, json};
use zip::write::SimpleFileOptions;

use crate::anki::{CSS, NOTE_FIELDS, fields, note_type, templates};
use crate::model::Translation;

const MODEL_ID: i64 = 1_764_460_800_001;
const MODEL_REVERSED_ID: i64 = 1_764_460_800_002;
const FIELD_SEP: char = '\u{1f}';

pub struct Note {
    pub id: i64,
    pub translation: Translation,
    pub sound: Option<Vec<u8>>,
}

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("could not write {0}: {1}")]
    Write(String, String),
}

fn sha1_hex(s: &str) -> String {
    sha1_smol::Sha1::from(s).digest().to_string()
}

pub fn guid(t: &Translation) -> String {
    let digest = sha1_hex(&format!("pock{FIELD_SEP}{}{FIELD_SEP}{}{FIELD_SEP}{}", t.source_text, t.source_lang, t.target_lang));
    format!("pock{}", &digest[..16])
}

pub fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")
}

pub fn checksum(first_field: &str) -> i64 {
    i64::from_str_radix(&sha1_hex(&strip_html(first_field))[..8], 16).unwrap_or(0)
}

pub fn deck_id(name: &str) -> i64 {
    (1 << 30) | (i64::from_str_radix(&sha1_hex(name)[..8], 16).unwrap_or(0) & 0x3fff_ffff)
}

fn model(reverse: bool, deck: i64, now: i64) -> Value {
    let id = if reverse { MODEL_REVERSED_ID } else { MODEL_ID };
    let flds: Vec<Value> = NOTE_FIELDS
        .iter()
        .enumerate()
        .map(|(i, name)| json!({ "name": name, "ord": i, "sticky": false, "rtl": false, "font": "Arial", "size": 20, "media": [] }))
        .collect();
    let tmpls: Vec<Value> = templates(reverse)
        .iter()
        .enumerate()
        .map(|(i, (name, front, back))| json!({ "name": name, "ord": i, "qfmt": front, "afmt": back, "did": null, "bqfmt": "", "bafmt": "" }))
        .collect();
    let req: Vec<Value> = templates(reverse).iter().enumerate().map(|(i, _)| json!([i, "all", [i]])).collect();
    json!({
        "id": id,
        "name": note_type(reverse),
        "type": 0,
        "mod": now,
        "usn": -1,
        "sortf": 0,
        "did": deck,
        "tmpls": tmpls,
        "flds": flds,
        "css": CSS,
        "latexPre": "\\documentclass[12pt]{article}\n\\special{papersize=3in,5in}\n\\usepackage[utf8]{inputenc}\n\\usepackage{amssymb,amsmath}\n\\pagestyle{empty}\n\\setlength{\\parindent}{0in}\n\\begin{document}\n",
        "latexPost": "\\end{document}",
        "latexsvg": false,
        "req": req,
        "tags": [],
        "vers": [],
    })
}

fn deck(id: i64, name: &str, now: i64) -> Value {
    json!({
        "id": id, "name": name, "desc": "", "mod": now, "usn": -1, "collapsed": false, "browserCollapsed": false, "dyn": 0, "conf": 1,
        "extendNew": 10, "extendRev": 50, "newToday": [0, 0], "revToday": [0, 0], "lrnToday": [0, 0], "timeToday": [0, 0],
    })
}

fn deck_conf() -> Value {
    json!({
        "1": {
            "id": 1, "name": "Default", "mod": 0, "usn": 0, "maxTaken": 60, "autoplay": true, "timer": 0, "replayq": true, "dyn": false,
            "new": { "bury": true, "delays": [1.0, 10.0], "initialFactor": 2500, "ints": [1, 4, 7], "order": 1, "perDay": 20, "separate": true },
            "lapse": { "delays": [10.0], "leechAction": 0, "leechFails": 8, "minInt": 1, "mult": 0.0 },
            "rev": { "bury": true, "ease4": 1.3, "fuzz": 0.05, "ivlFct": 1.0, "maxIvl": 36500, "minSpace": 1, "perDay": 100 },
        }
    })
}

const SCHEMA: &str = "
CREATE TABLE col (id integer primary key, crt integer not null, mod integer not null, scm integer not null, ver integer not null, dty integer not null, usn integer not null, ls integer not null, conf text not null, models text not null, decks text not null, dconf text not null, tags text not null);
CREATE TABLE notes (id integer primary key, guid text not null, mid integer not null, mod integer not null, usn integer not null, tags text not null, flds text not null, sfld integer not null, csum integer not null, flags integer not null, data text not null);
CREATE TABLE cards (id integer primary key, nid integer not null, did integer not null, ord integer not null, mod integer not null, usn integer not null, type integer not null, queue integer not null, due integer not null, ivl integer not null, factor integer not null, reps integer not null, lapses integer not null, left integer not null, odue integer not null, odid integer not null, flags integer not null, data text not null);
CREATE TABLE revlog (id integer primary key, cid integer not null, usn integer not null, ivl integer not null, lastIvl integer not null, factor integer not null, time integer not null, type integer not null);
CREATE TABLE graves (usn integer not null, oid integer not null, type integer not null);
CREATE INDEX ix_notes_usn on notes (usn);
CREATE INDEX ix_cards_usn on cards (usn);
CREATE INDEX ix_revlog_usn on revlog (usn);
CREATE INDEX ix_cards_nid on cards (nid);
CREATE INDEX ix_cards_sched on cards (did, queue, due);
CREATE INDEX ix_revlog_cid on revlog (cid);
CREATE INDEX ix_notes_csum on notes (csum);
";

pub fn sound_name(id: i64) -> String {
    format!("pock-{id}.mp3")
}

fn collection(path: &Path, deck_name: &str, notes: &[Note], reverse: bool, now: i64) -> rusqlite::Result<()> {
    let conn = Connection::open(path)?;
    conn.execute_batch(SCHEMA)?;
    let did = deck_id(deck_name);
    let mid = if reverse { MODEL_REVERSED_ID } else { MODEL_ID };
    let ms = now * 1000;
    let mut models = serde_json::Map::new();
    models.insert(mid.to_string(), model(reverse, did, now));
    let mut decks = serde_json::Map::new();
    decks.insert("1".to_string(), deck(1, "Default", now));
    decks.insert(did.to_string(), deck(did, deck_name, now));
    let conf = json!({
        "activeDecks": [1], "curDeck": 1, "newSpread": 0, "collapseTime": 1200, "timeLim": 0, "estTimes": true, "dueCounts": true,
        "curModel": mid.to_string(), "nextPos": notes.len() + 1, "sortType": "noteFld", "sortBackwards": false, "addToCur": true,
    });
    conn.execute(
        "INSERT INTO col VALUES (1, ?1, ?2, ?2, 11, 0, 0, 0, ?3, ?4, ?5, ?6, '{}')",
        params![now - now % 86_400, ms, conf.to_string(), Value::Object(models).to_string(), Value::Object(decks).to_string(), deck_conf().to_string()],
    )?;
    let cards_per_note = templates(reverse).len() as i64;
    let tx = conn.unchecked_transaction()?;
    for (i, n) in notes.iter().enumerate() {
        let i = i as i64;
        let mut values: Vec<String> = fields(&n.translation).into_iter().map(|(_, v)| v).collect();
        if n.sound.is_some() {
            values[NOTE_FIELDS.iter().position(|f| *f == "Sound").unwrap_or(5)] = format!("[sound:{}]", sound_name(n.id));
        }
        let nid = ms + i;
        tx.execute(
            "INSERT INTO notes VALUES (?1, ?2, ?3, ?4, -1, ' pock ', ?5, ?6, ?7, 0, '')",
            params![nid, guid(&n.translation), mid, now, values.join(&FIELD_SEP.to_string()), strip_html(&values[0]), checksum(&values[0])],
        )?;
        for ord in 0..cards_per_note {
            tx.execute(
                "INSERT INTO cards VALUES (?1, ?2, ?3, ?4, ?5, -1, 0, 0, ?6, 0, 0, 0, 0, 0, 0, 0, 0, '')",
                params![nid * cards_per_note + ord, nid, did, ord, now, i + 1],
            )?;
        }
    }
    tx.commit()
}

pub fn write(out: &Path, deck_name: &str, notes: &[Note], reverse: bool, now: i64) -> Result<(), ExportError> {
    let fail = |e: &dyn std::fmt::Display| ExportError::Write(out.display().to_string(), e.to_string());
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let db = std::env::temp_dir().join(format!("pock-export-{}-{n}.anki2", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let built = collection(&db, deck_name, notes, reverse, now).map_err(|e| fail(&e)).and_then(|()| std::fs::read(&db).map_err(|e| fail(&e)));
    let _ = std::fs::remove_file(&db);
    let collection = built?;
    let file = std::fs::File::create(out).map_err(|e| fail(&e))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut media = serde_json::Map::new();
    let mut entries: Vec<(String, &[u8])> = vec![("collection.anki2".to_string(), &collection)];
    for (i, n) in notes.iter().filter(|n| n.sound.is_some()).enumerate() {
        media.insert(i.to_string(), Value::String(sound_name(n.id)));
        entries.push((i.to_string(), n.sound.as_deref().unwrap_or_default()));
    }
    let media = Value::Object(media).to_string();
    entries.push(("media".to_string(), media.as_bytes()));
    for (name, bytes) in entries {
        zip.start_file(name, opts).map_err(|e| fail(&e))?;
        zip.write_all(bytes).map_err(|e| fail(&e))?;
    }
    zip.finish().map_err(|e| fail(&e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn tr(word: &str, text: &str) -> Translation {
        Translation { source_text: word.into(), text: text.into(), source_lang: "en".into(), target_lang: "ar".into(), ..Default::default() }
    }

    fn open(path: &Path) -> (Connection, serde_json::Map<String, Value>, Vec<String>, tempfile::TempDir) {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("c.anki2");
        let mut bytes = Vec::new();
        zip.by_name("collection.anki2").unwrap().read_to_end(&mut bytes).unwrap();
        std::fs::write(&db, bytes).unwrap();
        let mut media = String::new();
        zip.by_name("media").unwrap().read_to_string(&mut media).unwrap();
        let media: serde_json::Map<String, Value> = serde_json::from_str(&media).unwrap();
        (Connection::open(&db).unwrap(), media, names, dir)
    }

    #[test]
    fn a_deck_file_holds_notes_cards_and_sound() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("pock.apkg");
        let notes =
            vec![Note { id: 7, translation: tr("run", "يجري"), sound: Some(vec![1, 2, 3]) }, Note { id: 9, translation: tr("a <b>", "x"), sound: None }];
        write(&out, "Words", &notes, false, 1_764_500_000).unwrap();
        let (conn, media, names, _d) = open(&out);
        assert_eq!(media, serde_json::from_str::<serde_json::Map<String, Value>>(r#"{"0":"pock-7.mp3"}"#).unwrap());
        assert!(names.contains(&"0".to_string()) && names.contains(&"collection.anki2".to_string()));
        let flds: Vec<String> = conn.prepare("SELECT flds FROM notes ORDER BY id").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        let first: Vec<&str> = flds[0].split(FIELD_SEP).collect();
        assert_eq!(first.len(), NOTE_FIELDS.len());
        assert_eq!((first[0], first[1], first[5]), ("run", "يجري", "[sound:pock-7.mp3]"));
        assert_eq!(flds[1].split(FIELD_SEP).nth(5), Some(""));
        let (sfld, csum): (String, i64) = conn.query_row("SELECT sfld, csum FROM notes ORDER BY id DESC", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(sfld, "a <b>");
        assert_eq!(csum, i64::from_str_radix(&sha1_hex("a <b>")[..8], 16).unwrap());
        let cards: i64 = conn.query_row("SELECT COUNT(*) FROM cards WHERE did = ?1", [deck_id("Words")], |r| r.get(0)).unwrap();
        assert_eq!(cards, 2);
        let (models, decks): (String, String) = conn.query_row("SELECT models, decks FROM col", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        let models: Value = serde_json::from_str(&models).unwrap();
        assert_eq!(models[MODEL_ID.to_string()]["name"], "pock");
        assert_eq!(models[MODEL_ID.to_string()]["tmpls"].as_array().unwrap().len(), 1);
        assert!(decks.contains("\"Words\""));
    }

    #[test]
    fn reversed_notes_get_two_cards_each() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("r.apkg");
        write(&out, "pock", &[Note { id: 1, translation: tr("run", "يجري"), sound: None }], true, 1_764_500_000).unwrap();
        let (conn, media, _, _d) = open(&out);
        assert!(media.is_empty());
        let ords: Vec<i64> = conn.prepare("SELECT ord FROM cards ORDER BY ord").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(ords, vec![0, 1]);
        let models: String = conn.query_row("SELECT models FROM col", [], |r| r.get(0)).unwrap();
        let models: Value = serde_json::from_str(&models).unwrap();
        let m = &models[MODEL_REVERSED_ID.to_string()];
        assert_eq!(m["name"], "pock (and reversed card)");
        assert!(m["tmpls"][1]["qfmt"].as_str().unwrap().contains("{{Translation}}"));
    }

    #[test]
    fn the_same_word_keeps_its_guid_and_another_pair_gets_a_new_one() {
        let a = tr("run", "يجري");
        let mut b = a.clone();
        b.text = "يركض".into();
        assert_eq!(guid(&a), guid(&b));
        b.target_lang = "fr".into();
        assert_ne!(guid(&a), guid(&b));
    }

    #[test]
    fn html_is_stripped_for_sorting() {
        assert_eq!(strip_html("one<br>two &amp; <b>three</b>"), "onetwo & three");
    }
}
