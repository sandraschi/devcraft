//! DevCraft's own search index over OpenCode prose.
//!
//! OpenCode's database is opened read-only and is many GB: a substring scan
//! over all of it reads every message's JSON and takes minutes on a cold
//! cache. This index lives in DevCraft's cache folder (never next to the
//! agent store), holds only user and assistant prose (no tool calls, no file
//! contents, no credentials), and is kept current incrementally by
//! `time_created`. FTS5's trigram tokenizer makes a query match the same
//! case-insensitive substrings the scan matches, for queries of 3 or more
//! characters.
//!
//! The index is a cache: deleting the file only costs one rebuild.

use super::opencode::{prose_texts, require_v2, snippet, Hit};
use super::store;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;
use std::time::{Duration, Instant};

/// Source rows newer than `watermark - REWRITE_MS` are read again on every
/// sync, so an assistant message that was still streaming when it was
/// indexed ends up with its final text.
const REWRITE_MS: i64 = 6 * 3_600_000;
const SCHEMA_VERSION: i64 = 1;
/// Rows per index transaction; also how often the time budget is checked.
const BATCH: usize = 500;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SyncReport {
    /// Source messages read in this sync.
    pub rows_read: usize,
    /// Prose entries written in this sync.
    pub docs_added: usize,
    /// Every source message up to this `time_created` (ms) is indexed.
    pub indexed_through: i64,
    /// Newest `time_created` in the source.
    pub source_newest: i64,
    /// False when the time budget ran out first; the next sync resumes.
    pub complete: bool,
    pub elapsed_ms: u128,
}

fn err(ctx: &str) -> impl Fn(rusqlite::Error) -> String + '_ {
    move |e| format!("{ctx}: {e}")
}

/// Open (or create) the index at `path`.
pub fn open_index(path: &Path) -> Result<Connection, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("index folder: {e}"))?;
    }
    let conn = Connection::open(path).map_err(|e| format!("index {}: {e}", path.display()))?;
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(err("index"))?;
    conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))
        .map_err(err("index wal"))?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS doc (id INTEGER PRIMARY KEY, ts INTEGER NOT NULL);
         CREATE INDEX IF NOT EXISTS doc_ts ON doc (ts);
         CREATE VIRTUAL TABLE IF NOT EXISTS prose USING fts5 (
             text, sid UNINDEXED, role UNINDEXED, tokenize = 'trigram'
         );",
    )
    .map_err(err("index schema"))?;
    match meta_get(&conn, "schema")? {
        Some(SCHEMA_VERSION) => {}
        found => {
            // Unknown or older layout: the index is only a cache, start over.
            if found.is_some() {
                conn.execute_batch("DELETE FROM prose; DELETE FROM doc; DELETE FROM meta;")
                    .map_err(err("index reset"))?;
            }
            conn.execute(
                "INSERT OR REPLACE INTO meta (key, value) VALUES ('schema', ?1)",
                [SCHEMA_VERSION],
            )
            .map_err(err("index schema"))?;
        }
    }
    Ok(conn)
}

fn meta_get(conn: &Connection, key: &str) -> Result<Option<i64>, String> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .optional()
        .map_err(err("index meta"))
}

fn meta_set(tx: &Transaction<'_>, key: &str, value: i64) -> Result<(), String> {
    tx.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES (?1, ?2)",
        params![key, value],
    )
    .map(|_| ())
    .map_err(err("index meta"))
}

fn add_doc(tx: &Transaction<'_>, sid: &str, role: &str, ts: i64, text: &str) -> Result<(), String> {
    tx.execute("INSERT INTO doc (ts) VALUES (?1)", [ts])
        .map_err(err("index doc"))?;
    let id = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO prose (rowid, text, sid, role) VALUES (?1, ?2, ?3, ?4)",
        params![id, text, sid, role],
    )
    .map(|_| ())
    .map_err(err("index prose"))
}

/// Bring the index up to date with the source. With a `budget` the sync
/// stops at the next batch boundary once the budget is spent and reports
/// `complete: false`; the next call resumes where it stopped.
pub fn sync(
    src: &Connection,
    idx: &mut Connection,
    budget: Option<Duration>,
) -> Result<SyncReport, String> {
    require_v2(src)?;
    let started = Instant::now();
    let watermark = meta_get(idx, "watermark")?.unwrap_or(0);
    let start = (watermark - REWRITE_MS).max(0);
    let source_newest: i64 = store::prepare(
        src,
        "SELECT COALESCE(MAX(time_created), 0) FROM session_message",
    )?
    .query_row([], |r| r.get(0))
    .map_err(err("source"))?;

    let mut docs_added = 0;
    {
        let tx = idx.transaction().map_err(err("index"))?;
        tx.execute(
            "DELETE FROM prose WHERE rowid IN (SELECT id FROM doc WHERE ts > ?1)",
            [start],
        )
        .map_err(err("index trim"))?;
        tx.execute("DELETE FROM doc WHERE ts > ?1", [start])
            .map_err(err("index trim"))?;
        // Newer rows keep assistant text as parts. The table is small, so
        // the whole tail is rewritten in one go.
        let mut parts = store::prepare(
            src,
            "SELECT session_id, data, time_created FROM session_part \
             WHERE type = 'text' AND time_created > ?1",
        )?;
        let rows = parts
            .query_map([start], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })
            .map_err(err("source parts"))?;
        for row in rows {
            let (sid, data, ts) = row.map_err(err("source parts"))?;
            let value: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
            if let Some(text) = value.get("text").and_then(Value::as_str) {
                if !text.trim().is_empty() {
                    add_doc(&tx, &sid, "assistant", ts, text)?;
                    docs_added += 1;
                }
            }
        }
        tx.commit().map_err(err("index"))?;
    }

    let mut stmt = store::prepare(
        src,
        "SELECT session_id, type, data, time_created FROM session_message \
         WHERE time_created > ?1 AND type IN ('user', 'assistant') ORDER BY time_created",
    )?;
    let mut rows = stmt.query([start]).map_err(err("source messages"))?;
    let mut tx = idx.transaction().map_err(err("index"))?;
    let mut rows_read = 0;
    let mut pending = 0;
    let mut last_ts: Option<i64> = None;
    let mut complete = true;
    while let Some(row) = rows.next().map_err(err("source messages"))? {
        let sid: String = row.get(0).map_err(err("source messages"))?;
        let role: String = row.get(1).map_err(err("source messages"))?;
        let data: String = row.get(2).map_err(err("source messages"))?;
        let ts: i64 = row.get(3).map_err(err("source messages"))?;
        let value: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
        for text in prose_texts(&role, &value) {
            if !text.trim().is_empty() {
                add_doc(&tx, &sid, &role, ts, text)?;
                docs_added += 1;
            }
        }
        rows_read += 1;
        pending += 1;
        last_ts = Some(ts);
        if pending >= BATCH {
            // Rows sharing `ts` may straddle the batch edge: record ts - 1
            // so the next sync reads them again (the trim removes copies).
            meta_set(&tx, "watermark", ts - 1)?;
            tx.commit().map_err(err("index"))?;
            tx = idx.transaction().map_err(err("index"))?;
            pending = 0;
            if budget.is_some_and(|b| started.elapsed() >= b) {
                complete = false;
                break;
            }
        }
    }
    let indexed_through = if complete {
        source_newest.max(last_ts.unwrap_or(0)).max(watermark)
    } else {
        last_ts.map_or(watermark, |t| t - 1)
    };
    if complete || pending > 0 {
        meta_set(&tx, "watermark", indexed_through)?;
    }
    tx.commit().map_err(err("index"))?;
    Ok(SyncReport {
        rows_read,
        docs_added,
        indexed_through,
        source_newest,
        complete,
        elapsed_ms: started.elapsed().as_millis(),
    })
}

/// Newest-first prose hits for `query` (3 or more characters), optionally
/// only newer than `since` (ms). Titles come from the source database.
pub fn search(
    idx: &Connection,
    src: &Connection,
    query: &str,
    limit: usize,
    since: Option<i64>,
) -> Result<Vec<Hit>, String> {
    let needle = query.trim();
    if needle.chars().count() < 3 {
        return Err("indexed search needs at least 3 characters".into());
    }
    let limit = limit.clamp(1, 200);
    // One FTS5 string token: with the trigram tokenizer that is a substring
    // match. Double quotes inside are escaped by doubling.
    let phrase = format!("\"{}\"", needle.replace('"', "\"\""));
    let mut ids = idx
        .prepare(
            "SELECT doc.id, doc.ts FROM prose JOIN doc ON doc.id = prose.rowid \
             WHERE prose MATCH ?1 AND doc.ts > ?2 ORDER BY doc.ts DESC LIMIT ?3",
        )
        .map_err(err("index search"))?;
    let found: Vec<(i64, i64)> = ids
        .query_map(
            params![phrase, since.unwrap_or(i64::MIN), limit as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(err("index search"))?
        .collect::<Result<_, _>>()
        .map_err(err("index search"))?;
    let mut doc = idx
        .prepare("SELECT text, sid, role FROM prose WHERE rowid = ?1")
        .map_err(err("index search"))?;
    let mut title = store::prepare(
        src,
        "SELECT COALESCE(title, ''), COALESCE(directory, '') FROM session_v2 WHERE id = ?1",
    )?;
    let mut hits = Vec::with_capacity(found.len());
    for (id, ts) in found {
        let (text, sid, role): (String, String, String) = doc
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(err("index search"))?;
        let (t, d): (String, String) = title
            .query_row([&sid], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(err("source titles"))?
            .unwrap_or_default();
        hits.push(Hit {
            session_id: sid,
            title: t,
            directory: d,
            role,
            ts,
            snippet: snippet(&text, needle),
        });
    }
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    const NOW: i64 = 1_796_000_000_000;
    const HOUR: i64 = 3_600_000;

    fn tmp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("devcraft-ocidx-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn source(dir: &Path) -> Connection {
        let conn = Connection::open(dir.join("opencode.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE session_v2 (id text PRIMARY KEY, title text, directory text);
             CREATE TABLE session_message (id text PRIMARY KEY, session_id text, type text,
                 seq integer, time_created integer, data text);
             CREATE TABLE session_part (message_id text, session_id text, ordinal integer,
                 type text, time_created integer, data text);
             CREATE TABLE account (id text, access_token text);
             INSERT INTO account VALUES ('acc', 'SECRET-TOKEN-MARKER');
             INSERT INTO session_v2 VALUES ('ses_a', 'Splat pipeline', '/repos/splatcraft');",
        )
        .unwrap();
        conn
    }

    fn msg(conn: &Connection, id: &str, kind: &str, ts: i64, data: Value) {
        conn.execute(
            "INSERT INTO session_message VALUES (?1, 'ses_a', ?2, 0, ?3, ?4)",
            params![id, kind, ts, data.to_string()],
        )
        .unwrap();
    }

    #[test]
    fn builds_resumes_and_finds_substrings() {
        let dir = tmp("build");
        let src = source(&dir);
        for n in 0..(BATCH as i64 * 2 + 10) {
            msg(
                &src,
                &format!("u{n}"),
                "user",
                NOW - 1000 * HOUR + n,
                json!({"text": format!("filler message number {n}")}),
            );
        }
        msg(
            &src,
            "a1",
            "assistant",
            NOW - 500 * HOUR,
            json!({"content": [
                {"type": "text", "text": "The WordStat counter is done"},
                {"type": "tool", "tool": "edit", "state": {"input": {"filePath": "wordstat.rs"}}}
            ]}),
        );
        src.execute(
            "INSERT INTO session_part VALUES ('a2', 'ses_a', 0, 'text', ?1, ?2)",
            params![
                NOW - HOUR,
                json!({"text": "Part text about gaussians"}).to_string()
            ],
        )
        .unwrap();
        let mut idx = open_index(&dir.join("cache").join("index.db")).unwrap();

        // A zero budget stops after the first batch and resumes later.
        let first = sync(&src, &mut idx, Some(Duration::ZERO)).unwrap();
        assert!(!first.complete);
        assert_eq!(first.rows_read, BATCH);
        let second = sync(&src, &mut idx, None).unwrap();
        assert!(second.complete);
        assert_eq!(second.indexed_through, NOW - 500 * HOUR);

        let hits = search(&idx, &src, "wordstat", 10, None).unwrap();
        assert_eq!(hits.len(), 1, "tool input is not prose: {hits:?}");
        assert_eq!(hits[0].title, "Splat pipeline");
        assert!(hits[0].snippet.contains("WordStat"));
        assert_eq!(search(&idx, &src, "ussian", 10, None).unwrap().len(), 1);
        assert_eq!(
            search(&idx, &src, "message number 7", 200, None)
                .unwrap()
                .len(),
            111,
            "7, 70-79, 700-799"
        );
        assert!(
            search(&idx, &src, "message number 7", 50, Some(NOW - 2 * HOUR))
                .unwrap()
                .is_empty()
        );
        let count: i64 = idx
            .query_row("SELECT count(*) FROM doc", [], |r| r.get(0))
            .unwrap();
        assert_eq!(
            count,
            BATCH as i64 * 2 + 10 + 2,
            "no duplicates after resume"
        );
        assert!(search(&idx, &src, "ab", 10, None).is_err());
        assert!(search(&idx, &src, "SECRET-TOKEN", 10, None)
            .unwrap()
            .is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rewrites_the_recent_tail() {
        let dir = tmp("tail");
        let src = source(&dir);
        msg(&src, "a1", "assistant", NOW - HOUR, json!({"content": []}));
        let mut idx = open_index(&dir.join("index.db")).unwrap();
        sync(&src, &mut idx, None).unwrap();
        assert!(search(&idx, &src, "finished", 5, None).unwrap().is_empty());
        // The message finished streaming after it was indexed.
        src.execute(
            "UPDATE session_message SET data = ?1 WHERE id = 'a1'",
            [json!({"content": [{"type": "text", "text": "finished answer"}]}).to_string()],
        )
        .unwrap();
        let rep = sync(&src, &mut idx, None).unwrap();
        assert_eq!(rep.rows_read, 1);
        assert_eq!(search(&idx, &src, "finished", 5, None).unwrap().len(), 1);
        sync(&src, &mut idx, None).unwrap();
        assert_eq!(search(&idx, &src, "finished", 5, None).unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
