//! Antigravity (the IDE) conversations, skills and MCP config, read-only.
//!
//! - Conversations and full-text search come from `conversation_summaries.db`
//!   (`conversation_summaries` plus the FTS5 table `conversations_fts`).
//! - Skills come from `~/.agents/skills/` plus the source each one was
//!   installed from in `~/.agents/.skill-lock.json`.
//! - The MCP server count comes from the IDE `mcp_config.json`; the roughly
//!   50-tool budget is agy-fleet-mcp's rule, and DevCraft only counts.
//!
//! Quota and tokens are not stored anywhere local, so there is no token
//! feed: the week strip counts conversations and steps instead.

use super::mcp_config::{self, McpServer};
use super::store;
use chrono::{DateTime, Utc};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Server count above this draws the over-budget warning (agy-fleet-mcp rule).
pub const MCP_BUDGET: usize = 50;
/// Upper bound on rows one call reads; the table is small (hundreds of rows).
const ROW_CAP: usize = 5000;
/// A skill body shown in the drawer is cut here.
const SKILL_BODY_CAP: usize = 32 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub preview: String,
    pub steps: i64,
    /// Raw `last_modified_time` text from the database.
    pub last_modified: String,
    /// Milliseconds since the Unix epoch, 0 when the timestamp is unreadable.
    pub last_ms: i64,
    pub workspace: String,
    pub project: String,
    pub status: String,
    pub agent: String,
    pub busy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WeekStats {
    pub conversations: usize,
    pub steps: i64,
    pub busy_now: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Hit {
    pub id: String,
    pub title: String,
    pub last_modified: String,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Skill {
    pub name: String,
    pub source: String,
    pub source_type: String,
    pub path: String,
    pub has_skill_md: bool,
    pub body_chars: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct McpConfig {
    pub path: String,
    pub servers: Vec<McpServer>,
    pub count: usize,
    pub over_budget: bool,
    pub note: String,
}

fn text(row: &rusqlite::Row<'_>, idx: usize) -> String {
    row.get::<_, Option<String>>(idx)
        .unwrap_or(None)
        .unwrap_or_default()
}

/// `2026-12-12 10:44:42.2649996+00:00` and the shapes around it to UTC.
pub fn parse_dt(raw: &str) -> Option<DateTime<Utc>> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    let mut norm = text.to_string();
    if norm.len() > 10 && norm.as_bytes()[10] == b' ' {
        norm.replace_range(10..11, "T");
    }
    if let Ok(at) = DateTime::parse_from_rfc3339(&norm) {
        return Some(at.with_timezone(&Utc));
    }
    for fmt in [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
    ] {
        if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(&norm, fmt) {
            return Some(naive.and_utc());
        }
    }
    if norm.len() >= 10 {
        if let Ok(day) = chrono::NaiveDate::parse_from_str(&norm[..10], "%Y-%m-%d") {
            if let Some(midnight) = day.and_hms_opt(0, 0, 0) {
                return Some(midnight.and_utc());
            }
        }
    }
    None
}

fn row_to_conversation(row: &rusqlite::Row<'_>) -> rusqlite::Result<Conversation> {
    let last_modified: String = text(row, 4);
    let last_ms = parse_dt(&last_modified)
        .map(|at| at.timestamp_millis())
        .unwrap_or(0);
    let busy: i64 = row.get(8).unwrap_or(0);
    Ok(Conversation {
        id: row.get(0)?,
        title: text(row, 1),
        preview: text(row, 2),
        steps: row.get(3).unwrap_or(0),
        last_modified,
        last_ms,
        workspace: text(row, 5),
        project: text(row, 6),
        status: text(row, 7),
        agent: String::new(),
        busy: busy != 0,
    })
}

/// Newest conversations first, optionally filtered by a substring of the
/// title. Cap the rows; the table stays small.
pub fn list_conversations(
    conn: &Connection,
    query: Option<&str>,
    limit: usize,
) -> Result<Vec<Conversation>, String> {
    if !store::has_table(conn, "conversation_summaries") {
        return Err("no conversation_summaries table in this database".into());
    }
    const COLS: &str = "conversation_id, title, preview, step_count, last_modified_time, \
         workspace_uris, project_id, status, not_fully_idle, agent_name";
    let mut convos = Vec::new();
    if let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) {
        let like = format!("%{q}%");
        let mut stmt = store::prepare(
            conn,
            &format!(
                "SELECT {COLS} FROM conversation_summaries WHERE title LIKE ?1 \
                 ORDER BY last_modified_time DESC LIMIT ?2"
            ),
        )?;
        let rows = stmt
            .query_map(rusqlite::params![like, limit.min(ROW_CAP) as i64], |row| {
                let mut convo = row_to_conversation(row)?;
                convo.agent = text(row, 9);
                Ok(convo)
            })
            .map_err(|e| format!("list conversations: {e}"))?;
        for row in rows {
            convos.push(row.map_err(|e| format!("list conversations: {e}"))?);
        }
    } else {
        let mut stmt = store::prepare(
            conn,
            &format!(
                "SELECT {COLS} FROM conversation_summaries \
                 ORDER BY last_modified_time DESC LIMIT ?1"
            ),
        )?;
        let rows = stmt
            .query_map(rusqlite::params![limit.min(ROW_CAP) as i64], |row| {
                let mut convo = row_to_conversation(row)?;
                convo.agent = text(row, 9);
                Ok(convo)
            })
            .map_err(|e| format!("list conversations: {e}"))?;
        for row in rows {
            convos.push(row.map_err(|e| format!("list conversations: {e}"))?);
        }
    }
    Ok(convos)
}

/// Conversations and steps touched in the last 7 days, plus how many are busy
/// now (`not_fully_idle`).
pub fn week_stats(conn: &Connection, now_ms: i64) -> Result<WeekStats, String> {
    if !store::has_table(conn, "conversation_summaries") {
        return Err("no conversation_summaries table in this database".into());
    }
    let mut stmt = store::prepare(
        conn,
        "SELECT last_modified_time, step_count, not_fully_idle FROM conversation_summaries",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                text(row, 0),
                row.get::<_, i64>(1).unwrap_or(0),
                row.get::<_, i64>(2).unwrap_or(0),
            ))
        })
        .map_err(|e| format!("week stats: {e}"))?;
    let cutoff = now_ms - 7 * 86_400_000;
    let mut stats = WeekStats {
        conversations: 0,
        steps: 0,
        busy_now: 0,
    };
    let mut scanned = 0usize;
    for row in rows {
        let (when, steps, busy) = row.map_err(|e| format!("week stats: {e}"))?;
        scanned += 1;
        if scanned > ROW_CAP {
            break;
        }
        if busy != 0 {
            stats.busy_now += 1;
        }
        if let Some(at) = parse_dt(&when) {
            if at.timestamp_millis() >= cutoff {
                stats.conversations += 1;
                stats.steps += steps.max(0);
            }
        }
    }
    Ok(stats)
}

/// Full-text search over titles and bodies. A query the FTS parser rejects
/// (quotes, `*`, `-`) falls back to a LIKE search instead of failing.
pub fn search(conn: &Connection, query: &str, limit: usize) -> Result<(Vec<Hit>, String), String> {
    let q = query.trim();
    if q.chars().count() < 2 {
        return Err("the search needs at least 2 characters".into());
    }
    if store::has_table(conn, "conversations_fts") && !q.contains('"') && q.len() < 200 {
        let phrase = format!("\"{q}\"");
        let fts = store::prepare(
            conn,
            "SELECT conversation_id, snippet(conversations_fts, -1, '[', ']', ' ... ', 16) \
             FROM conversations_fts WHERE conversations_fts MATCH ?1 LIMIT ?2",
        )
        .and_then(|mut stmt| {
            stmt.query_map(rusqlite::params![phrase, limit.min(100) as i64], |row| {
                Ok((row.get::<_, String>(0)?, text(row, 1)))
            })
            .map_err(|e| format!("fts search: {e}"))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| format!("fts search: {e}"))
        });
        match fts {
            Ok(pairs) => {
                let hits = join_titles(conn, &pairs, limit)?;
                return Ok((hits, "all history (index)".into()));
            }
            Err(_) => { /* fall through to LIKE */ }
        }
    }
    // The FTS parser rejects quotes and dangling operators; LIKE treats the
    // same characters as wildcards so the search still answers.
    let loose: String = q
        .chars()
        .map(|c| match c {
            '"' | '*' | '(' | ')' | '-' | ':' => '%',
            _ => c,
        })
        .collect();
    let like = format!("%{loose}%");
    let mut stmt = store::prepare(
        conn,
        "SELECT conversation_id, title, last_modified_time FROM conversation_summaries \
         WHERE title LIKE ?1 OR preview LIKE ?1 ORDER BY last_modified_time DESC LIMIT ?2",
    )?;
    let rows = stmt
        .query_map(rusqlite::params![like, limit.min(100) as i64], |row| {
            Ok(Hit {
                id: row.get(0)?,
                title: text(row, 1),
                last_modified: text(row, 2),
                snippet: String::new(),
            })
        })
        .map_err(|e| format!("search: {e}"))?;
    let mut hits = Vec::new();
    for row in rows {
        hits.push(row.map_err(|e| format!("search: {e}"))?);
    }
    Ok((hits, "titles and previews (scan)".into()))
}

fn join_titles(
    conn: &Connection,
    pairs: &[(String, String)],
    limit: usize,
) -> Result<Vec<Hit>, String> {
    let mut hits = Vec::new();
    for (id, snippet) in pairs.iter().take(limit) {
        let mut stmt = store::prepare(
            conn,
            "SELECT title, last_modified_time FROM conversation_summaries \
             WHERE conversation_id = ?1",
        )?;
        let found: Option<(String, String)> = stmt
            .query_row(rusqlite::params![id], |row| {
                Ok((text(row, 0), text(row, 1)))
            })
            .ok();
        let (title, last_modified) = found.unwrap_or_default();
        hits.push(Hit {
            id: id.clone(),
            title,
            last_modified,
            snippet: snippet.clone(),
        });
    }
    Ok(hits)
}

/// Skills from `~/.agents/skills/` plus each one's lock-file source.
/// Reads `SKILL.md` heads only (capped); bodies stay in the file.
pub fn skills(skills_dir: &Path, lock_path: &Path) -> Vec<Skill> {
    let lock: serde_json::Value = std::fs::read_to_string(lock_path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(serde_json::Value::Null);
    let entries = match std::fs::read_dir(skills_dir) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let info = lock.get("skills").and_then(|s| s.get(&name));
        let skill_md = path.join("SKILL.md");
        let body_chars = std::fs::read_to_string(&skill_md)
            .ok()
            .map(|text| text.chars().take(SKILL_BODY_CAP + 1).count())
            .unwrap_or(0);
        out.push(Skill {
            name,
            source: info
                .and_then(|i| i.get("source"))
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            source_type: info
                .and_then(|i| i.get("sourceType"))
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string(),
            path: path.display().to_string(),
            has_skill_md: skill_md.is_file(),
            body_chars,
        });
        if out.len() >= 500 {
            break;
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Read one `SKILL.md` head (capped). The path must sit inside the skills dir.
pub fn skill_body(skills_dir: &Path, name: &str) -> Result<String, String> {
    if name.trim().is_empty() || name.contains("..") || name.contains('/') || name.contains('\\') {
        return Err("no such skill".into());
    }
    let path = skills_dir.join(name).join("SKILL.md");
    let canonical_dir = skills_dir
        .canonicalize()
        .map_err(|_| "no such skill".to_string())?;
    let canonical = path
        .canonicalize()
        .map_err(|_| "no such skill".to_string())?;
    if !canonical.starts_with(&canonical_dir) {
        return Err("no such skill".into());
    }
    let text = std::fs::read_to_string(&canonical).map_err(|_| "no such skill".to_string())?;
    Ok(text.chars().take(SKILL_BODY_CAP).collect())
}

/// Count the IDE MCP servers against the ~50-tool budget. Credential blocks
/// and argument lists never leave the file (see `mcp_config`).
pub fn mcp_config(path: &Path) -> McpConfig {
    let display = path.display().to_string();
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(_) => {
            return McpConfig {
                path: display,
                servers: Vec::new(),
                count: 0,
                over_budget: false,
                note: "no config file".into(),
            }
        }
    };
    if text.trim().is_empty() {
        return McpConfig {
            path: display,
            servers: Vec::new(),
            count: 0,
            over_budget: false,
            note: "the config file is empty".into(),
        };
    }
    let servers = mcp_config::parse_servers(&text);
    McpConfig {
        path: display,
        count: servers.len(),
        over_budget: servers.len() > MCP_BUDGET,
        servers,
        note: String::new(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn fixture_dir(tag: &str) -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "devcraft-agy-{tag}-{}-{}-{n}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fixture_db() -> (std::path::PathBuf, Connection) {
        let dir = fixture_dir("db");
        let conn = Connection::open(dir.join("conversation_summaries.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (conversation_id text PRIMARY KEY, title text,
              preview text, step_count integer, last_modified_time text, workspace_uris text,
              project_id text, status text, not_fully_idle integer, agent_name text);
             CREATE VIRTUAL TABLE conversations_fts USING fts5(conversation_id UNINDEXED,
              chunk_index UNINDEXED, title, user_body, agent_body);
             INSERT INTO conversation_summaries VALUES
              ('c1', 'Splat pipeline', 'A preview', 12, '2026-12-12 10:00:00+00:00',
               '[\"file:///repos/splat\"]', 'splat', 'IDLE', 0, 'agent-a'),
              ('c2', 'Old work', 'Dusty', 3, '2026-11-01 10:00:00+00:00',
               '[\"file:///repos/old\"]', 'old', 'IDLE', 1, 'agent-b');",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO conversations_fts (conversation_id, chunk_index, title, user_body, agent_body)
             VALUES ('c1', 0, 'Splat pipeline', 'remember the quokka plan', 'done')",
            [],
        )
        .unwrap();
        (dir, conn)
    }

    #[test]
    fn parses_the_shapes_in_the_wild() {
        assert!(parse_dt("2026-12-12 10:44:42.2649996+00:00").is_some());
        assert!(parse_dt("2026-12-12T10:44:42Z").is_some());
        assert!(parse_dt("2026-12-12").is_some());
        assert!(parse_dt("").is_none());
        assert!(parse_dt("yesterday").is_none());
    }

    #[test]
    fn lists_newest_first_with_optional_filter() {
        let (dir, conn) = fixture_db();
        let all = list_conversations(&conn, None, 10).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, "c1");
        assert_eq!(all[0].agent, "agent-a");
        assert!(!all[0].busy);
        assert!(all[1].busy);
        let filtered = list_conversations(&conn, Some("splat"), 10).unwrap();
        assert_eq!(filtered.len(), 1);
        // A missing table is a note, not a panic.
        let empty = Connection::open_in_memory().unwrap();
        assert!(list_conversations(&empty, None, 10).is_err());
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn week_counts_recent_steps_and_busy() {
        let (dir, conn) = fixture_db();
        let now = parse_dt("2026-12-12 12:00:00+00:00").unwrap();
        let stats = week_stats(&conn, now.timestamp_millis()).unwrap();
        assert_eq!(stats.conversations, 1);
        assert_eq!(stats.steps, 12);
        // Busy counts regardless of age: c2 is old and busy.
        assert_eq!(stats.busy_now, 1);
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fts_then_like_fallback() {
        let (dir, conn) = fixture_db();
        let (hits, scope) = search(&conn, "quokka", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "c1");
        assert!(scope.contains("index"));
        // Quotes break the FTS parser: LIKE still answers.
        let (hits, scope) = search(&conn, "\"splat", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(scope.contains("scan"));
        assert!(search(&conn, "x", 10).is_err());
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn skills_read_the_lock_and_stay_inside_the_dir() {
        let dir = std::env::temp_dir().join(format!("devcraft-agy-skills-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("skills").join("demo")).unwrap();
        std::fs::write(dir.join("skills").join("demo").join("SKILL.md"), "# Demo").unwrap();
        std::fs::write(
            dir.join(".skill-lock.json"),
            r#"{"skills": {"demo": {"source": "org/repo", "sourceType": "github"}}}"#,
        )
        .unwrap();
        let found = skills(&dir.join("skills"), &dir.join(".skill-lock.json"));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].source, "org/repo");
        assert!(found[0].has_skill_md);
        let body = skill_body(&dir.join("skills"), "demo").unwrap();
        assert!(body.contains("Demo"));
        assert!(skill_body(&dir.join("skills"), "../lock").is_err());
        assert!(skill_body(&dir.join("skills"), "missing").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_config_is_an_honest_note() {
        let dir = std::env::temp_dir().join(format!("devcraft-agy-mcp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mcp_config.json"), "").unwrap();
        let cfg = mcp_config(&dir.join("mcp_config.json"));
        assert_eq!(cfg.count, 0);
        assert!(!cfg.note.is_empty());
        let missing = mcp_config(&dir.join("nope.json"));
        assert!(!missing.note.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
