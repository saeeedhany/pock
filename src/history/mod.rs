pub mod search;

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter, types::Value as SqlValue};
use serde::{Deserialize, Serialize};

use crate::model::Translation;

pub use search::{fts_query, index_form, normalize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    Popup,
    Ocr,
    Cli,
}

impl Origin {
    fn as_str(self) -> &'static str {
        match self {
            Origin::Popup => "popup",
            Origin::Ocr => "ocr",
            Origin::Cli => "cli",
        }
    }

    fn from_str(s: &str) -> Origin {
        match s {
            "popup" => Origin::Popup,
            "ocr" => Origin::Ocr,
            _ => Origin::Cli,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub id: i64,
    pub starred: bool,
    pub origin: Origin,
    pub first_used: i64,
    pub last_used: i64,
    pub use_count: i64,
    #[serde(flatten)]
    pub translation: Translation,
}

#[derive(Debug, Clone, Default)]
pub struct Query {
    pub text: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub starred_only: bool,
    pub since: Option<i64>,
    pub until: Option<i64>,
    pub limit: Option<usize>,
}

#[derive(Debug, thiserror::Error)]
pub enum HistoryError {
    #[error("history database: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("history database: {0}")]
    Io(#[from] std::io::Error),
    #[error("history database: stored entry is corrupt: {0}")]
    Json(#[from] serde_json::Error),
    #[error("history database was created by a newer pock (schema {0})")]
    NewerSchema(i64),
}

const SCHEMA_VERSION: i64 = 3;

const ADD_ANKI: &str = "ALTER TABLE entries ADD COLUMN anki_sent INTEGER;";

const ADD_REVIEW_DUE: &str = "ALTER TABLE entries ADD COLUMN review_due INTEGER;";

const ADD_REVIEW_INTERVAL: &str = "ALTER TABLE entries ADD COLUMN review_interval REAL;";

#[derive(Debug, Clone, PartialEq)]
pub struct ReviewCard {
    pub entry: Entry,
    pub interval: f64,
}

const SCHEMA: &str = "
CREATE TABLE entries (
    id INTEGER PRIMARY KEY,
    source_text TEXT NOT NULL,
    source_lang TEXT NOT NULL,
    target_lang TEXT NOT NULL,
    translation TEXT NOT NULL,
    engine TEXT NOT NULL,
    extra TEXT NOT NULL,
    source_norm TEXT NOT NULL,
    translation_norm TEXT NOT NULL,
    starred INTEGER NOT NULL DEFAULT 0,
    origin TEXT NOT NULL,
    first_used INTEGER NOT NULL,
    last_used INTEGER NOT NULL,
    use_count INTEGER NOT NULL DEFAULT 1,
    UNIQUE (source_text, source_lang, target_lang)
);
CREATE INDEX entries_last_used ON entries (last_used);
CREATE VIRTUAL TABLE entries_fts USING fts5 (
    source_norm, translation_norm,
    content = 'entries', content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER entries_ai AFTER INSERT ON entries BEGIN
    INSERT INTO entries_fts (rowid, source_norm, translation_norm) VALUES (new.id, new.source_norm, new.translation_norm);
END;
CREATE TRIGGER entries_ad AFTER DELETE ON entries BEGIN
    INSERT INTO entries_fts (entries_fts, rowid, source_norm, translation_norm) VALUES ('delete', old.id, old.source_norm, old.translation_norm);
END;
CREATE TRIGGER entries_au AFTER UPDATE ON entries BEGIN
    INSERT INTO entries_fts (entries_fts, rowid, source_norm, translation_norm) VALUES ('delete', old.id, old.source_norm, old.translation_norm);
    INSERT INTO entries_fts (rowid, source_norm, translation_norm) VALUES (new.id, new.source_norm, new.translation_norm);
END;
";

const COLUMNS: &str = "e.id, e.starred, e.origin, e.first_used, e.last_used, e.use_count, e.extra";

const BUSY_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Store, HistoryError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        Store::use_wal(&conn)?;
        Store::init(conn)
    }

    fn use_wal(conn: &Connection) -> Result<(), HistoryError> {
        let deadline = std::time::Instant::now() + BUSY_WAIT;
        loop {
            match conn.pragma_update(None, "journal_mode", "WAL") {
                Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::DatabaseBusy && std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                r => return Ok(r?),
            }
        }
    }

    pub fn open_in_memory() -> Result<Store, HistoryError> {
        Store::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Store, HistoryError> {
        conn.busy_timeout(BUSY_WAIT)?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(HistoryError::NewerSchema(version));
        }
        if version < SCHEMA_VERSION {
            conn.execute_batch("BEGIN IMMEDIATE")?;
            let migrated = Store::migrate(&conn);
            conn.execute_batch(if migrated.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
            migrated?;
        }
        Ok(Store { conn })
    }

    pub fn record(&self, t: &Translation, origin: Origin, now: i64) -> Result<i64, HistoryError> {
        let extra = serde_json::to_string(t)?;
        let id = self.conn.query_row(
            "INSERT INTO entries (source_text, source_lang, target_lang, translation, engine, extra, source_norm, translation_norm, origin, first_used, last_used)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)
             ON CONFLICT (source_text, source_lang, target_lang) DO UPDATE SET
                 translation = excluded.translation, engine = excluded.engine, extra = excluded.extra,
                 translation_norm = excluded.translation_norm, last_used = excluded.last_used,
                 use_count = entries.use_count + 1
             RETURNING id",
            params![
                t.source_text,
                t.source_lang,
                t.target_lang,
                t.text,
                t.engine,
                extra,
                index_form(&t.source_text),
                index_form(&t.text),
                origin.as_str(),
                now
            ],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    fn entry(row: &Row) -> rusqlite::Result<(Entry, String)> {
        let origin: String = row.get(2)?;
        Ok((
            Entry {
                id: row.get(0)?,
                starred: row.get(1)?,
                origin: Origin::from_str(&origin),
                first_used: row.get(3)?,
                last_used: row.get(4)?,
                use_count: row.get(5)?,
                translation: Translation::default(),
            },
            row.get(6)?,
        ))
    }

    fn finish((mut entry, extra): (Entry, String)) -> Result<Entry, HistoryError> {
        entry.translation = serde_json::from_str(&extra)?;
        Ok(entry)
    }

    pub fn find_exact(&self, source_text: &str, source_lang: &str, target_lang: &str) -> Result<Option<Entry>, HistoryError> {
        self.conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM entries e WHERE source_text = ?1 AND source_lang = ?2 AND target_lang = ?3"),
                params![source_text, source_lang, target_lang],
                Store::entry,
            )
            .optional()?
            .map(Store::finish)
            .transpose()
    }

    pub fn find_saved(&self, source_text: &str, source_lang: Option<&str>, target_lang: &str) -> Result<Option<Entry>, HistoryError> {
        self.conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM entries e WHERE source_text = ?1 AND (?2 IS NULL OR source_lang = ?2) AND target_lang = ?3 ORDER BY last_used DESC, id DESC LIMIT 1"),
                params![source_text, source_lang, target_lang],
                Store::entry,
            )
            .optional()?
            .map(Store::finish)
            .transpose()
    }

    fn add_column(conn: &Connection, name: &str, sql: &str) -> Result<(), HistoryError> {
        let has: i64 = conn.query_row("SELECT COUNT(*) FROM pragma_table_info('entries') WHERE name = ?1", [name], |r| r.get(0))?;
        if has == 0 {
            conn.execute_batch(sql)?;
        }
        Ok(())
    }

    fn migrate(conn: &Connection) -> Result<(), HistoryError> {
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version == 0 {
            conn.execute_batch(SCHEMA)?;
        }
        if version < 2 {
            Store::add_column(conn, "anki_sent", ADD_ANKI)?;
        }
        if version < 3 {
            Store::add_column(conn, "review_due", ADD_REVIEW_DUE)?;
            Store::add_column(conn, "review_interval", ADD_REVIEW_INTERVAL)?;
        }
        conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
        Ok(())
    }

    pub fn due_reviews(&self, now: i64, limit: usize) -> Result<Vec<ReviewCard>, HistoryError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS}, COALESCE(e.review_interval, 0) FROM entries e WHERE starred = 1 AND (review_due IS NULL OR review_due <= ?1)
             ORDER BY review_due IS NULL, review_due, first_used, id LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![now, limit as i64], |r| Ok((Store::entry(r)?, r.get::<_, f64>(7)?)))?.collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(|(e, interval)| Ok(ReviewCard { entry: Store::finish(e)?, interval })).collect()
    }

    pub fn set_review(&self, id: i64, due: i64, interval: f64) -> Result<(), HistoryError> {
        self.conn.execute("UPDATE entries SET review_due = ?2, review_interval = ?3 WHERE id = ?1", params![id, due, interval])?;
        Ok(())
    }

    pub fn next_review(&self, now: i64) -> Result<Option<i64>, HistoryError> {
        Ok(self.conn.query_row("SELECT MIN(review_due) FROM entries WHERE starred = 1 AND review_due > ?1", [now], |r| r.get(0))?)
    }

    pub fn pending_anki(&self) -> Result<Vec<Entry>, HistoryError> {
        let mut stmt = self.conn.prepare(&format!("SELECT {COLUMNS} FROM entries e WHERE starred = 1 AND anki_sent IS NULL ORDER BY first_used, id"))?;
        let rows = stmt.query_map([], Store::entry)?.collect::<Result<Vec<_>, _>>()?;
        rows.into_iter().map(Store::finish).collect()
    }

    pub fn mark_anki_sent(&self, id: i64, now: i64) -> Result<(), HistoryError> {
        self.conn.execute("UPDATE entries SET anki_sent = ?2 WHERE id = ?1", params![id, now])?;
        Ok(())
    }

    pub fn get(&self, id: i64) -> Result<Option<Entry>, HistoryError> {
        self.conn.query_row(&format!("SELECT {COLUMNS} FROM entries e WHERE id = ?1"), params![id], Store::entry).optional()?.map(Store::finish).transpose()
    }

    pub fn search(&self, q: &Query) -> Result<Vec<Entry>, HistoryError> {
        let mut sql = String::new();
        let mut args: Vec<SqlValue> = Vec::new();
        let fts = q.text.as_deref().and_then(fts_query);
        match &fts {
            Some(m) => {
                sql.push_str(&format!("SELECT {COLUMNS} FROM entries_fts JOIN entries e ON e.id = entries_fts.rowid WHERE entries_fts MATCH ?"));
                args.push(SqlValue::Text(m.clone()));
            }
            None => sql.push_str(&format!("SELECT {COLUMNS} FROM entries e WHERE 1 = 1")),
        }
        if q.starred_only {
            sql.push_str(" AND e.starred = 1");
        }
        if let Some(from) = &q.from {
            sql.push_str(" AND e.source_lang = ?");
            args.push(SqlValue::Text(from.clone()));
        }
        if let Some(to) = &q.to {
            sql.push_str(" AND e.target_lang = ?");
            args.push(SqlValue::Text(to.clone()));
        }
        if let Some(since) = q.since {
            sql.push_str(" AND e.last_used >= ?");
            args.push(SqlValue::Integer(since));
        }
        if let Some(until) = q.until {
            sql.push_str(" AND e.last_used <= ?");
            args.push(SqlValue::Integer(until));
        }
        sql.push_str(if fts.is_some() { " ORDER BY bm25(entries_fts), e.last_used DESC" } else { " ORDER BY e.last_used DESC" });
        if let Some(limit) = q.limit {
            sql.push_str(" LIMIT ?");
            args.push(SqlValue::Integer(limit as i64));
        }
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), Store::entry)?;
        rows.map(|r| Store::finish(r?)).collect()
    }

    pub fn language_pairs(&self) -> Result<Vec<(String, String)>, HistoryError> {
        let mut stmt = self
            .conn
            .prepare("SELECT source_lang, target_lang FROM entries GROUP BY source_lang, target_lang ORDER BY COUNT(*) DESC, source_lang, target_lang")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn set_starred(&self, id: i64, starred: bool) -> Result<bool, HistoryError> {
        Ok(self.conn.execute("UPDATE entries SET starred = ?1 WHERE id = ?2", params![starred, id])? > 0)
    }

    pub fn delete(&self, id: i64) -> Result<bool, HistoryError> {
        Ok(self.conn.execute("DELETE FROM entries WHERE id = ?1", params![id])? > 0)
    }

    pub fn count(&self) -> Result<usize, HistoryError> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM entries", [], |r| r.get::<_, i64>(0))? as usize)
    }

    pub fn clear(&self) -> Result<usize, HistoryError> {
        Ok(self.conn.execute("DELETE FROM entries", [])?)
    }
}

pub fn star(store: Option<&Store>, enabled: bool, t: &Translation, on: bool) -> (bool, String) {
    if !enabled {
        return (false, "History is off".to_string());
    }
    let Some(store) = store else {
        return (false, "History is unavailable".to_string());
    };
    match store.find_exact(&t.source_text, &t.source_lang, &t.target_lang) {
        Ok(Some(entry)) => match store.set_starred(entry.id, on) {
            Ok(_) => (on, if on { "Starred" } else { "Unstarred" }.to_string()),
            Err(e) => (entry.starred, e.to_string()),
        },
        Ok(None) => (false, "Not in history yet".to_string()),
        Err(e) => (false, e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Translation;

    fn tr(src: &str, text: &str, sl: &str, tl: &str) -> Translation {
        Translation {
            source_text: src.into(),
            text: text.into(),
            source_lang: sl.into(),
            target_lang: tl.into(),
            engine: "google".into(),
            ..Default::default()
        }
    }

    fn store() -> Store {
        Store::open_in_memory().unwrap()
    }

    #[test]
    fn language_pairs_are_listed_most_used_first() {
        let s = store();
        assert!(s.language_pairs().unwrap().is_empty());
        s.record(&tr("run", "يجري", "en", "ar"), Origin::Cli, 1).unwrap();
        s.record(&tr("walk", "يمشي", "en", "ar"), Origin::Cli, 2).unwrap();
        s.record(&tr("مرحبا", "hello", "ar", "en"), Origin::Cli, 3).unwrap();
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(s.language_pairs().unwrap(), vec![pair("en", "ar"), pair("ar", "en")]);
    }

    #[test]
    fn pending_anki_lists_starred_unsent() {
        let s = store();
        let a = s.record(&tr("run", "يجري", "en", "ar"), Origin::Cli, 10).unwrap();
        let b = s.record(&tr("walk", "يمشي", "en", "ar"), Origin::Cli, 11).unwrap();
        s.record(&tr("sit", "يجلس", "en", "ar"), Origin::Cli, 12).unwrap();
        s.set_starred(a, true).unwrap();
        s.set_starred(b, true).unwrap();
        s.mark_anki_sent(a, 20).unwrap();
        let pending: Vec<i64> = s.pending_anki().unwrap().iter().map(|e| e.id).collect();
        assert_eq!(pending, vec![b]);
    }

    #[test]
    fn version_one_database_upgrades() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(&format!("BEGIN; {SCHEMA} PRAGMA user_version = 1; COMMIT;")).unwrap();
            conn.execute(
                "INSERT INTO entries (source_text, source_lang, target_lang, translation, engine, extra, source_norm, translation_norm, starred, origin, first_used, last_used) VALUES ('run', 'en', 'ar', 'يجري', 'google', ?1, 'run', 'يجري', 1, 'cli', 1, 1)",
                params![serde_json::to_string(&tr("run", "يجري", "en", "ar")).unwrap()],
            )
            .unwrap();
        }
        let s = Store::open(&path).unwrap();
        let version: i64 = s.conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert_eq!(s.due_reviews(5, 10).unwrap().len(), 1);
        assert_eq!(s.pending_anki().unwrap().len(), 1);
    }

    fn version_one_file(path: &std::path::Path) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(&format!("BEGIN; {SCHEMA} PRAGMA user_version = 1; COMMIT;")).unwrap();
    }

    #[test]
    fn version_one_opened_by_many_at_once_upgrades_once() {
        for _ in 0..60 {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("history.db");
            version_one_file(&path);
            let results: Vec<bool> = std::thread::scope(|s| {
                let handles: Vec<_> = (0..8).map(|_| s.spawn(|| Store::open(&path).is_ok())).collect();
                handles.into_iter().map(|h| h.join().unwrap()).collect()
            });
            assert!(results.iter().all(|ok| *ok), "{results:?}");
        }
    }

    #[test]
    fn a_new_file_opened_by_many_at_once_opens_for_all() {
        for _ in 0..60 {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("history.db");
            let results: Vec<bool> = std::thread::scope(|s| {
                let handles: Vec<_> = (0..8).map(|_| s.spawn(|| Store::open(&path).is_ok())).collect();
                handles.into_iter().map(|h| h.join().unwrap()).collect()
            });
            assert!(results.iter().all(|ok| *ok), "{results:?}");
        }
    }

    #[test]
    fn version_two_database_gets_review_columns() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(&format!("BEGIN; {SCHEMA} {ADD_ANKI} PRAGMA user_version = 2; COMMIT;")).unwrap();
        }
        let s = Store::open(&path).unwrap();
        let id = s.record(&tr("run", "يجري", "en", "ar"), Origin::Cli, 1).unwrap();
        s.set_starred(id, true).unwrap();
        s.set_review(id, 100, 2.5).unwrap();
        assert_eq!(s.due_reviews(100, 10).unwrap()[0].interval, 2.5);
    }

    #[test]
    fn due_reviews_come_first_then_new_words_and_starred_only() {
        let s = store();
        let new_word = s.record(&tr("new", "جديد", "en", "ar"), Origin::Cli, 1).unwrap();
        let due = s.record(&tr("due", "مستحق", "en", "ar"), Origin::Cli, 2).unwrap();
        let later = s.record(&tr("later", "لاحقا", "en", "ar"), Origin::Cli, 3).unwrap();
        s.record(&tr("plain", "عادي", "en", "ar"), Origin::Cli, 4).unwrap();
        for id in [new_word, due, later] {
            s.set_starred(id, true).unwrap();
        }
        s.set_review(due, 50, 1.0).unwrap();
        s.set_review(later, 500, 4.0).unwrap();
        let ids: Vec<i64> = s.due_reviews(100, 10).unwrap().iter().map(|c| c.entry.id).collect();
        assert_eq!(ids, vec![due, new_word]);
        assert_eq!(s.due_reviews(100, 1).unwrap().len(), 1);
        assert_eq!(s.next_review(100).unwrap(), Some(500));
        assert_eq!(s.next_review(600).unwrap(), None);
    }

    #[test]
    fn version_one_that_already_has_the_column_opens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.db");
        version_one_file(&path);
        Connection::open(&path).unwrap().execute_batch(ADD_ANKI).unwrap();
        assert!(Store::open(&path).is_ok());
    }

    #[test]
    fn star_outcomes() {
        let s = store();
        let t = tr("run", "يجري", "en", "ar");
        assert_eq!(star(Some(&s), false, &t, true), (false, "History is off".to_string()));
        assert_eq!(star(None, true, &t, true), (false, "History is unavailable".to_string()));
        assert_eq!(star(Some(&s), true, &t, true), (false, "Not in history yet".to_string()));
        let id = s.record(&t, Origin::Popup, 10).unwrap();
        assert_eq!(star(Some(&s), true, &t, true), (true, "Starred".to_string()));
        assert!(s.get(id).unwrap().unwrap().starred);
        assert_eq!(star(Some(&s), true, &t, false), (false, "Unstarred".to_string()));
        assert!(!s.get(id).unwrap().unwrap().starred);
    }

    #[test]
    fn find_saved_matches_text_and_target() {
        let s = store();
        s.record(&tr("run", "يجري", "en", "ar"), Origin::Cli, 10).unwrap();
        assert!(s.find_saved("run", None, "ar").unwrap().is_some());
        assert!(s.find_saved("run", None, "fr").unwrap().is_none());
        assert!(s.find_saved("run", Some("de"), "ar").unwrap().is_none());
        assert!(s.find_saved("run", Some("en"), "ar").unwrap().is_some());
    }

    #[test]
    fn find_saved_prefers_the_latest_use() {
        let s = store();
        s.record(&tr("ok", "حسنا", "en", "ar"), Origin::Cli, 10).unwrap();
        s.record(&tr("ok", "حسنا", "tl", "ar"), Origin::Cli, 20).unwrap();
        assert_eq!(s.find_saved("ok", None, "ar").unwrap().unwrap().translation.source_lang, "tl");
    }

    #[test]
    fn saved_flag_is_never_stored() {
        let s = store();
        let mut t = tr("run", "يجري", "en", "ar");
        t.saved = true;
        assert!(!serde_json::to_string(&t).unwrap().contains("saved"));
        let id = s.record(&t, Origin::Cli, 10).unwrap();
        assert!(!s.get(id).unwrap().unwrap().translation.saved);
    }

    fn text_query(q: &str) -> Query {
        Query { text: Some(q.into()), ..Default::default() }
    }

    #[test]
    fn record_and_get() {
        let s = store();
        let mut t = tr("run", "يجري", "en", "ar");
        t.alternatives = vec!["ركض".into()];
        let id = s.record(&t, Origin::Cli, 100).unwrap();
        let e = s.get(id).unwrap().unwrap();
        assert_eq!(e.translation, t);
        assert_eq!(e.origin, Origin::Cli);
        assert_eq!((e.use_count, e.first_used, e.last_used, e.starred), (1, 100, 100, false));
    }

    #[test]
    fn dedupes_same_pair() {
        let s = store();
        let a = s.record(&tr("run", "يجري", "en", "ar"), Origin::Cli, 100).unwrap();
        s.set_starred(a, true).unwrap();
        let b = s.record(&tr("run", "ركض", "en", "ar"), Origin::Popup, 200).unwrap();
        let e = s.get(b).unwrap().unwrap();
        assert_eq!(a, b);
        assert_eq!(s.count().unwrap(), 1);
        assert_eq!((e.use_count, e.first_used, e.last_used, e.starred), (2, 100, 200, true));
        assert_eq!(e.translation.text, "ركض");
        assert_eq!(s.search(&text_query("ركض")).unwrap().len(), 1);
        assert_eq!(s.search(&text_query("يجري")).unwrap().len(), 0);
    }

    #[test]
    fn other_target_is_separate() {
        let s = store();
        s.record(&tr("run", "يجري", "en", "ar"), Origin::Cli, 1).unwrap();
        s.record(&tr("run", "courir", "en", "fr"), Origin::Cli, 2).unwrap();
        assert_eq!(s.count().unwrap(), 2);
    }

    #[test]
    fn find_exact_matches_key() {
        let s = store();
        s.record(&tr("run", "يجري", "en", "ar"), Origin::Cli, 1).unwrap();
        assert!(s.find_exact("run", "en", "ar").unwrap().is_some());
        assert!(s.find_exact("run", "en", "fr").unwrap().is_none());
    }

    #[test]
    fn prefix_search() {
        let s = store();
        s.record(&tr("running shoes", "حذاء جري", "en", "ar"), Origin::Cli, 1).unwrap();
        assert_eq!(s.search(&text_query("run")).unwrap().len(), 1);
        assert_eq!(s.search(&text_query("RUN sho")).unwrap().len(), 1);
        assert_eq!(s.search(&text_query("walk")).unwrap().len(), 0);
    }

    #[test]
    fn arabic_search_ignores_marks() {
        let s = store();
        s.record(&tr("Ahmed runs", "أَحْمَد يَرْكُضُ", "en", "ar"), Origin::Cli, 1).unwrap();
        for q in ["احمد", "يركض", "أحمد", "يـركـض", "إحمد"] {
            assert_eq!(s.search(&text_query(q)).unwrap().len(), 1, "{q}");
        }
    }

    #[test]
    fn syntax_never_errors() {
        let s = store();
        s.record(&tr("run", "يجري", "en", "ar"), Origin::Cli, 1).unwrap();
        for q in ["\"", "*", "a OR", "-x", "(", "col:val", "NEAR(a b)", "AND", "''", "^", "{x}", "run*"] {
            s.search(&text_query(q)).unwrap();
        }
    }

    #[test]
    fn filters() {
        let s = store();
        let a = s.record(&tr("one", "واحد", "en", "ar"), Origin::Cli, 1).unwrap();
        s.record(&tr("two", "اثنان", "en", "ar"), Origin::Cli, 2).unwrap();
        s.record(&tr("ثلاثة", "three", "ar", "en"), Origin::Cli, 3).unwrap();
        s.set_starred(a, true).unwrap();
        assert_eq!(s.search(&Query { starred_only: true, ..Default::default() }).unwrap().len(), 1);
        assert_eq!(s.search(&Query { from: Some("ar".into()), ..Default::default() }).unwrap().len(), 1);
        assert_eq!(s.search(&Query { to: Some("ar".into()), ..Default::default() }).unwrap().len(), 2);
        assert_eq!(s.search(&Query { since: Some(2), ..Default::default() }).unwrap().len(), 2);
        assert_eq!(s.search(&Query { until: Some(2), ..Default::default() }).unwrap().len(), 2);
        assert_eq!(s.search(&Query { limit: Some(1), ..Default::default() }).unwrap().len(), 1);
    }

    #[test]
    fn recent_first() {
        let s = store();
        s.record(&tr("a", "x", "en", "ar"), Origin::Cli, 1).unwrap();
        s.record(&tr("b", "x", "en", "ar"), Origin::Cli, 3).unwrap();
        s.record(&tr("c", "x", "en", "ar"), Origin::Cli, 2).unwrap();
        let times: Vec<i64> = s.search(&Query::default()).unwrap().iter().map(|e| e.last_used).collect();
        assert_eq!(times, vec![3, 2, 1]);
    }

    #[test]
    fn missing_ids() {
        let s = store();
        assert!(!s.delete(999).unwrap());
        assert!(!s.set_starred(999, true).unwrap());
        assert!(s.get(999).unwrap().is_none());
    }

    #[test]
    fn delete_removes_from_search() {
        let s = store();
        let id = s.record(&tr("run", "يجري", "en", "ar"), Origin::Cli, 1).unwrap();
        assert!(s.delete(id).unwrap());
        assert!(s.search(&text_query("run")).unwrap().is_empty());
    }

    #[test]
    fn clear_counts() {
        let s = store();
        s.record(&tr("run", "يجري", "en", "ar"), Origin::Cli, 1).unwrap();
        s.record(&tr("walk", "يمشي", "en", "ar"), Origin::Cli, 2).unwrap();
        assert_eq!(s.clear().unwrap(), 2);
        assert_eq!(s.count().unwrap(), 0);
        assert!(s.search(&text_query("run")).unwrap().is_empty());
    }

    #[test]
    fn persists_and_creates_dir() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a/b/history.db");
        Store::open(&p).unwrap().record(&tr("x", "y", "en", "ar"), Origin::Cli, 1).unwrap();
        assert_eq!(Store::open(&p).unwrap().count().unwrap(), 1);
    }
    #[test]
    fn arabic_article_and_clitics_do_not_block_search() {
        let s = store();
        s.record(&tr("the book", "الكتاب", "en", "ar"), Origin::Cli, 1).unwrap();
        s.record(&tr("with the book", "بالكتاب", "en", "ar"), Origin::Cli, 2).unwrap();
        s.record(&tr("a book", "كتاب", "en", "ar"), Origin::Cli, 3).unwrap();
        assert_eq!(s.search(&text_query("كتاب")).unwrap().len(), 3);
        assert_eq!(s.search(&text_query("الكتاب")).unwrap().len(), 3);
        assert_eq!(s.search(&text_query("ال")).unwrap().len(), 2);
    }

    #[test]
    fn pdf_presentation_forms_are_found() {
        let s = store();
        s.record(&tr("hello", "ﻣﺮﺣﺒﺎ", "en", "ar"), Origin::Cli, 1).unwrap();
        assert_eq!(s.search(&text_query("مرحبا")).unwrap().len(), 1);
    }
}
