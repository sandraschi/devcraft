//! OpenCode 2.x sessions, transcripts, search and cost, read-only - plus
//! the Phase 4 write actions, which shell out to the `opencode` CLI the
//! same way DevCraft shells out to `gh`.
//!
//! Tables: `session_v2`, `session_message`, `session_part`. A 2.x database
//! still holds the 1.x tables `session` / `message` / `part`, frozen at the
//! upgrade; they are never read here. Text lives in three places:
//! user prose in `session_message.data.text`; assistant entries (text,
//! reasoning, tool) inline in `data.content` on older rows, or as
//! `session_part` rows when `content` is empty (newer rows).
//!
//! Every statement goes through `store::prepare`, which refuses the
//! credential tables and `*` column lists.

use super::store;
use chrono::{Local, TimeZone};
use rusqlite::{params_from_iter, types::Value as SqlValue, Connection, Row};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

const DAY_MS: i64 = 86_400_000;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SessionRow {
    pub id: String,
    pub title: String,
    pub directory: String,
    pub project_id: String,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub cost: f64,
    pub tokens_input: i64,
    pub tokens_output: i64,
    pub tokens_reasoning: i64,
    pub tokens_cache_read: i64,
    pub time_created: i64,
    pub time_updated: i64,
    pub archived: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Substring of the title.
    pub query: Option<String>,
    /// Substring of the directory or project id.
    pub project: Option<String>,
    pub include_archived: bool,
    pub limit: usize,
    pub offset: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Line {
    pub role: String,
    pub ts: i64,
    /// `text` or `tool`.
    pub kind: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Hit {
    pub session_id: String,
    pub title: String,
    pub directory: String,
    pub role: String,
    pub ts: i64,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct DayStat {
    pub day: String,
    pub messages: i64,
    pub cost: f64,
    pub tokens_input: i64,
    pub tokens_output: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Bucket {
    pub key: String,
    pub sessions: i64,
    pub cost: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Stats {
    pub days: Vec<DayStat>,
    pub by_project: Vec<Bucket>,
    pub by_model: Vec<Bucket>,
    pub sessions: i64,
    pub cost: f64,
}

pub(crate) fn require_v2(conn: &Connection) -> Result<(), String> {
    if store::has_table(conn, "session_v2") {
        Ok(())
    } else {
        Err("this OpenCode database has no session_v2 table; OpenCode 2.x is required".into())
    }
}

/// `LIKE` pattern for a literal substring (escapes `%`, `_` and `\`).
fn like_pattern(needle: &str) -> String {
    let mut out = String::with_capacity(needle.len() + 2);
    out.push('%');
    for c in needle.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

const SESSION_COLUMNS: &str =
    "id, COALESCE(title, ''), COALESCE(directory, ''), COALESCE(project_id, ''), agent, \
     CASE WHEN json_valid(model) THEN json_extract(model, '$.id') ELSE model END, \
     COALESCE(cost, 0), COALESCE(tokens_input, 0), COALESCE(tokens_output, 0), \
     COALESCE(tokens_reasoning, 0), COALESCE(tokens_cache_read, 0), \
     COALESCE(time_created, 0), COALESCE(time_updated, 0), time_archived IS NOT NULL";

fn session_row(row: &Row<'_>) -> rusqlite::Result<SessionRow> {
    Ok(SessionRow {
        id: row.get(0)?,
        title: row.get(1)?,
        directory: row.get(2)?,
        project_id: row.get(3)?,
        agent: row.get(4)?,
        model: row.get(5)?,
        cost: row.get(6)?,
        tokens_input: row.get(7)?,
        tokens_output: row.get(8)?,
        tokens_reasoning: row.get(9)?,
        tokens_cache_read: row.get(10)?,
        time_created: row.get(11)?,
        time_updated: row.get(12)?,
        archived: row.get(13)?,
    })
}

/// Sessions newest first, filtered.
pub fn list_sessions(conn: &Connection, filter: &Filter) -> Result<Vec<SessionRow>, String> {
    require_v2(conn)?;
    let mut sql = format!("SELECT {SESSION_COLUMNS} FROM session_v2 WHERE 1 = 1");
    let mut args: Vec<SqlValue> = Vec::new();
    if !filter.include_archived {
        sql.push_str(" AND time_archived IS NULL");
    }
    if let Some(q) = filter.query.as_deref().filter(|q| !q.trim().is_empty()) {
        sql.push_str(" AND title LIKE ? ESCAPE '\\'");
        args.push(SqlValue::Text(like_pattern(q.trim())));
    }
    if let Some(p) = filter.project.as_deref().filter(|p| !p.trim().is_empty()) {
        sql.push_str(" AND (directory LIKE ? ESCAPE '\\' OR project_id LIKE ? ESCAPE '\\')");
        args.push(SqlValue::Text(like_pattern(p.trim())));
        args.push(SqlValue::Text(like_pattern(p.trim())));
    }
    sql.push_str(" ORDER BY time_updated DESC LIMIT ? OFFSET ?");
    args.push(SqlValue::Integer(filter.limit.clamp(1, 1000) as i64));
    args.push(SqlValue::Integer(filter.offset as i64));
    let mut stmt = store::prepare(conn, &sql)?;
    let rows = stmt
        .query_map(params_from_iter(args), session_row)
        .map_err(|e| format!("sessions: {e}"))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("sessions: {e}"))
}

pub fn session(conn: &Connection, id: &str) -> Result<Option<SessionRow>, String> {
    require_v2(conn)?;
    let sql = format!("SELECT {SESSION_COLUMNS} FROM session_v2 WHERE id = ?1");
    let mut stmt = store::prepare(conn, &sql)?;
    let mut rows = stmt
        .query_map([id], session_row)
        .map_err(|e| format!("session: {e}"))?;
    match rows.next() {
        Some(row) => row.map(Some).map_err(|e| format!("session: {e}")),
        None => Ok(None),
    }
}

/// One line for a tool call: its name and the first telling argument.
fn tool_line(entry: &Value) -> String {
    let name = entry.get("name").and_then(Value::as_str).unwrap_or("tool");
    let input = entry.pointer("/state/input");
    let arg = [
        "path",
        "filePath",
        "command",
        "pattern",
        "url",
        "query",
        "description",
    ]
    .iter()
    .find_map(|k| input.and_then(|i| i.get(*k)).and_then(Value::as_str))
    .unwrap_or("");
    let arg: String = arg.lines().next().unwrap_or("").chars().take(120).collect();
    if arg.is_empty() {
        name.to_string()
    } else {
        format!("{name} {arg}")
    }
}

fn entry_line(role: &str, ts: i64, entry: &Value) -> Option<Line> {
    match entry.get("type").and_then(Value::as_str) {
        Some("text") => {
            let text = entry.get("text").and_then(Value::as_str)?.trim();
            (!text.is_empty()).then(|| Line {
                role: role.to_string(),
                ts,
                kind: "text".into(),
                text: text.to_string(),
            })
        }
        Some("tool") => Some(Line {
            role: role.to_string(),
            ts,
            kind: "tool".into(),
            text: tool_line(entry),
        }),
        _ => None,
    }
}

/// Transcript oldest first: user and assistant prose, tool calls collapsed
/// to one line each. At most `max` lines.
pub fn transcript(conn: &Connection, id: &str, max: usize) -> Result<Vec<Line>, String> {
    require_v2(conn)?;
    let mut parts: HashMap<String, Vec<Value>> = HashMap::new();
    {
        let mut stmt = store::prepare(
            conn,
            "SELECT message_id, data FROM session_part WHERE session_id = ?1 AND type IN ('text', 'tool') \
             ORDER BY message_id, ordinal",
        )?;
        let rows = stmt
            .query_map([id], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(|e| format!("parts: {e}"))?;
        for row in rows {
            let (message_id, data) = row.map_err(|e| format!("parts: {e}"))?;
            if let Ok(value) = serde_json::from_str::<Value>(&data) {
                parts.entry(message_id).or_default().push(value);
            }
        }
    }
    let mut stmt = store::prepare(
        conn,
        "SELECT id, type, COALESCE(time_created, 0), data FROM session_message \
         WHERE session_id = ?1 AND type IN ('user', 'assistant') ORDER BY seq",
    )?;
    let rows = stmt
        .query_map([id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(|e| format!("messages: {e}"))?;
    let cap = max.clamp(1, 5000);
    let mut out = Vec::new();
    for row in rows {
        let (message_id, kind, ts, data) = row.map_err(|e| format!("messages: {e}"))?;
        let msg: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
        if kind == "user" {
            if let Some(text) = msg.get("text").and_then(Value::as_str).map(str::trim) {
                if !text.is_empty() {
                    out.push(Line {
                        role: "user".into(),
                        ts,
                        kind: "text".into(),
                        text: text.to_string(),
                    });
                }
            }
        } else {
            let inline = msg
                .get("content")
                .and_then(Value::as_array)
                .filter(|c| !c.is_empty());
            let entries: Vec<&Value> = match inline {
                Some(content) => content.iter().collect(),
                None => parts
                    .get(&message_id)
                    .map(|v| v.iter().collect())
                    .unwrap_or_default(),
            };
            out.extend(
                entries
                    .into_iter()
                    .filter_map(|e| entry_line("assistant", ts, e)),
            );
        }
        if out.len() >= cap {
            out.truncate(cap);
            break;
        }
    }
    Ok(out)
}

/// Around 240 characters centered on the first case-insensitive match.
/// The prose of one `session_message`: the user's `text`, or the `text`
/// entries of an assistant's inline `content` (reasoning and tool entries are
/// not prose).
pub(crate) fn prose_texts<'a>(role: &str, value: &'a Value) -> Vec<&'a str> {
    match value.get("content").and_then(Value::as_array) {
        Some(content) if role == "assistant" => content
            .iter()
            .filter(|e| e.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|e| e.get("text").and_then(Value::as_str))
            .collect(),
        _ => value
            .get("text")
            .and_then(Value::as_str)
            .into_iter()
            .collect(),
    }
}

pub(crate) fn snippet(text: &str, needle: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let lower: Vec<char> = text.to_lowercase().chars().collect();
    let n: Vec<char> = needle.to_lowercase().chars().collect();
    let at = if lower.len() == chars.len() && !n.is_empty() {
        lower.windows(n.len()).position(|w| w == n.as_slice())
    } else {
        None
    };
    let width = 240usize;
    if chars.len() <= width {
        return text.to_string();
    }
    let start = at.map(|i| i.saturating_sub(width / 2)).unwrap_or(0);
    let end = (start + width).min(chars.len());
    let start = end.saturating_sub(width);
    let mut s: String = chars[start..end].iter().collect();
    if start > 0 {
        s.insert_str(0, "...");
    }
    if end < chars.len() {
        s.push_str("...");
    }
    s
}

/// Full-text search over user prose and assistant text, newest first.
///
/// Only prose counts: a raw `LIKE` on the message JSON is a cheap
/// pre-filter, `json_each` over `content` then keeps rows where a text entry
/// matches, so file paths and tool calls do not crowd out real hits.
/// Without `days`, the search widens newest-first (30 days, then 180 days)
/// and stops at `limit`. `days == Some(0)` searches all history: on a
/// multi-GB database that is a full read of every message's JSON and can
/// take minutes on a cold cache, so it is opt-in.
/// Searching all of history quickly needs an index of its own; this reader
/// cannot add one to OpenCode's database because it opens it read-only.
pub fn search(
    conn: &Connection,
    query: &str,
    limit: usize,
    days: Option<u32>,
    now_ms: i64,
) -> Result<Vec<Hit>, String> {
    require_v2(conn)?;
    let needle = query.trim();
    if needle.chars().count() < 2 {
        return Err("search needs at least 2 characters".into());
    }
    let limit = limit.clamp(1, 200);
    let like = like_pattern(needle);
    let windows: Vec<Option<i64>> = match days {
        Some(0) => vec![None],
        Some(d) => vec![Some(now_ms - i64::from(d) * DAY_MS)],
        None => vec![Some(now_ms - 30 * DAY_MS), Some(now_ms - 180 * DAY_MS)],
    };
    // Time bounds are written into the SQL only when present: a
    // `(?n IS NULL OR m.time_created > ?n)` form keeps SQLite from using the
    // time_created index and turns every window into a full scan. The bounds
    // are integers computed here, never user text.
    let bounds = |col: &str, lo: Option<i64>, hi: Option<i64>| -> String {
        let mut s = String::new();
        if let Some(lo) = lo {
            s.push_str(&format!(" AND {col} > {lo}"));
        }
        if let Some(hi) = hi {
            s.push_str(&format!(" AND {col} <= {hi}"));
        }
        s
    };
    let mut hits = Vec::new();
    let mut hi: Option<i64> = None;
    let needle_lower = needle.to_lowercase();
    for lo in windows {
        let sql = format!(
            "SELECT sid, title, dir, role, data, ts FROM (\
             SELECT s.id AS sid, COALESCE(s.title, '') AS title, COALESCE(s.directory, '') AS dir, \
                    m.type AS role, m.data AS data, m.time_created AS ts \
             FROM session_message m JOIN session_v2 s ON s.id = m.session_id \
             WHERE m.type IN ('user', 'assistant') AND m.data LIKE ?1 ESCAPE '\\'{mb} \
               AND ((m.type = 'user' AND json_extract(m.data, '$.text') LIKE ?1 ESCAPE '\\') \
                 OR (m.type = 'assistant' AND EXISTS (SELECT 1 FROM json_each(m.data, '$.content') e \
                     WHERE json_extract(e.value, '$.type') = 'text' \
                       AND json_extract(e.value, '$.text') LIKE ?1 ESCAPE '\\'))) \
             UNION ALL \
             SELECT s.id, COALESCE(s.title, ''), COALESCE(s.directory, ''), 'assistant', p.data, p.time_created \
             FROM session_part p JOIN session_v2 s ON s.id = p.session_id \
             WHERE p.type = 'text'{pb} AND json_extract(p.data, '$.text') LIKE ?1 ESCAPE '\\'\
             ) ORDER BY ts DESC LIMIT ?2",
            mb = bounds("m.time_created", lo, hi),
            pb = bounds("p.time_created", lo, hi),
        );
        let mut stmt = store::prepare(conn, &sql)?;
        let rows = stmt
            .query_map(rusqlite::params![like, (limit * 2) as i64], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            })
            .map_err(|e| format!("search: {e}"))?;
        for row in rows {
            let (sid, title, dir, role, data, ts) = row.map_err(|e| format!("search: {e}"))?;
            let value: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
            if let Some(text) = prose_texts(&role, &value)
                .into_iter()
                .find(|t| t.to_lowercase().contains(&needle_lower))
            {
                hits.push(Hit {
                    session_id: sid,
                    title,
                    directory: dir,
                    role,
                    ts,
                    snippet: snippet(text, needle),
                });
            }
            if hits.len() >= limit {
                return Ok(hits);
            }
        }
        match lo {
            Some(edge) => hi = Some(edge),
            None => break,
        }
    }
    Ok(hits)
}

/// Arguments for `opencode` that reopen session `id` in `directory`
/// (`opencode -s <id> <directory>`). The id must look like an OpenCode id,
/// so nothing odd ever reaches the command line.
pub fn resume_args(id: &str, directory: &str) -> Result<Vec<String>, String> {
    check_id(id)?;
    let mut args = vec!["-s".to_string(), id.to_string()];
    if !directory.trim().is_empty() {
        args.push(directory.to_string());
    }
    Ok(args)
}

/// A session id is letters, digits, `_` and `-`, at most 64 chars: anything
/// else never reaches the `opencode` command line.
pub fn check_id(id: &str) -> Result<(), String> {
    let ok = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !ok {
        return Err(format!("not an OpenCode session id: {id}"));
    }
    Ok(())
}

/// Arguments for `opencode api PATCH /api/session/<id>` with a JSON body.
/// Only `title` and `archived` are settable; anything else is refused.
pub fn session_update_args(
    id: &str,
    title: Option<&str>,
    archived: Option<bool>,
) -> Result<Vec<String>, String> {
    check_id(id)?;
    let mut body = serde_json::Map::new();
    if let Some(title) = title.map(str::trim).filter(|t| !t.is_empty()) {
        if title.chars().count() > 200 {
            return Err("the title holds 200 characters at most".into());
        }
        body.insert(
            "title".to_string(),
            serde_json::Value::String(title.to_string()),
        );
    }
    if let Some(archived) = archived {
        body.insert("archived".to_string(), serde_json::Value::Bool(archived));
    }
    if body.is_empty() {
        return Err("nothing to change: pass a title, archived, or both".into());
    }
    Ok(vec![
        "api".to_string(),
        "PATCH".to_string(),
        format!("/api/session/{id}"),
        "--data".to_string(),
        serde_json::Value::Object(body).to_string(),
    ])
}

/// Arguments for `opencode session delete <id>` (plus its child sessions).
pub fn session_delete_args(id: &str) -> Result<Vec<String>, String> {
    check_id(id)?;
    Ok(vec![
        "session".to_string(),
        "delete".to_string(),
        id.to_string(),
    ])
}

/// Arguments for `opencode service start`.
pub fn service_start_args() -> Vec<String> {
    vec!["service".to_string(), "start".to_string()]
}

/// How long a CLI call may take before it counts as hung.
const CLI_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Run the `opencode` CLI and return its stdout. Stderr (capped) becomes the
/// error; when the background service is not answering, the error says how
/// to start it. Never touches the database.
pub fn run_cli(args: &[String]) -> Result<String, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let args = args.to_vec();
    std::thread::spawn(move || {
        let mut cmd = std::process::Command::new("opencode");
        cmd.args(&args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let _ = tx.send(cmd.output());
    });
    let output = match rx.recv_timeout(CLI_TIMEOUT) {
        Ok(Ok(output)) => output,
        Ok(Err(e)) => return Err(format!("opencode did not run: {e}")),
        Err(_) => return Err("opencode took over 60 seconds; is its service wedged?".into()),
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if output.status.success() {
        return Ok(stdout.trim().to_string());
    }
    let mut detail: String = stderr.trim().chars().take(400).collect();
    if detail.is_empty() {
        detail = format!("exit {}", output.status);
    }
    if is_service_down(&detail) {
        return Err(format!(
            "the OpenCode background service is not answering ({detail}). Start it with `opencode service start`."
        ));
    }
    Err(detail)
}

/// The CLI cannot reach its background service: connection refused, no
/// server there, or the http client giving up.
fn is_service_down(detail: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    [
        "connection refused",
        "econnrefused",
        "failed to connect",
        "could not connect",
        "no connection could be made",
        "fetch failed",
        "network unreachable",
        "no such host",
    ]
    .iter()
    .any(|w| lower.contains(w))
}

fn local_day(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|t| t.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// Cost and tokens per local day from assistant messages, plus the sessions
/// updated in the window by project and model.
pub fn stats(conn: &Connection, days: u32, now_ms: i64) -> Result<Stats, String> {
    require_v2(conn)?;
    let days = days.clamp(1, 365);
    let since = now_ms - i64::from(days) * DAY_MS;
    let mut per_day: BTreeMap<String, DayStat> = BTreeMap::new();
    {
        let mut stmt = store::prepare(
            conn,
            "SELECT time_created, COALESCE(json_extract(data, '$.cost'), 0), \
                    COALESCE(json_extract(data, '$.tokens.input'), 0), \
                    COALESCE(json_extract(data, '$.tokens.output'), 0) \
             FROM session_message WHERE type = 'assistant' AND time_created > ?1",
        )?;
        let rows = stmt
            .query_map([since], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })
            .map_err(|e| format!("stats: {e}"))?;
        for row in rows {
            let (ts, cost, t_in, t_out) = row.map_err(|e| format!("stats: {e}"))?;
            let day = local_day(ts);
            let d = per_day.entry(day.clone()).or_insert_with(|| DayStat {
                day,
                ..DayStat::default()
            });
            d.messages += 1;
            d.cost += cost;
            d.tokens_input += t_in;
            d.tokens_output += t_out;
        }
    }
    let bucket = |sql: &str| -> Result<Vec<Bucket>, String> {
        let mut stmt = store::prepare(conn, sql)?;
        let rows = stmt
            .query_map([since], |r| {
                Ok(Bucket {
                    key: r
                        .get::<_, Option<String>>(0)?
                        .unwrap_or_else(|| "unknown".into()),
                    sessions: r.get(1)?,
                    cost: r.get(2)?,
                })
            })
            .map_err(|e| format!("stats: {e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("stats: {e}"))
    };
    let by_project = bucket(
        "SELECT directory, COUNT(*), COALESCE(SUM(cost), 0) FROM session_v2 \
         WHERE time_updated > ?1 GROUP BY directory ORDER BY 3 DESC, 2 DESC LIMIT 10",
    )?;
    let by_model = bucket(
        "SELECT CASE WHEN json_valid(model) THEN json_extract(model, '$.id') ELSE model END AS m, \
                COUNT(*), COALESCE(SUM(cost), 0) FROM session_v2 \
         WHERE time_updated > ?1 GROUP BY m ORDER BY 3 DESC, 2 DESC LIMIT 10",
    )?;
    let (sessions, cost) = {
        let mut stmt = store::prepare(
            conn,
            "SELECT COUNT(*), COALESCE(SUM(cost), 0) FROM session_v2 WHERE time_updated > ?1",
        )?;
        stmt.query_row([since], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)))
            .map_err(|e| format!("stats: {e}"))?
    };
    Ok(Stats {
        days: per_day.into_values().collect(),
        by_project,
        by_model,
        sessions,
        cost,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::{Path, PathBuf};

    const NOW: i64 = 1_796_550_000_000;
    const HOUR: i64 = 3_600_000;

    fn exec(conn: &Connection, sql: &str, args: &[SqlValue]) {
        conn.execute(sql, params_from_iter(args.iter().cloned()))
            .unwrap();
    }

    fn s(v: &str) -> SqlValue {
        SqlValue::Text(v.to_string())
    }

    fn i(v: i64) -> SqlValue {
        SqlValue::Integer(v)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_session(
        conn: &Connection,
        table: &str,
        id: &str,
        title: &str,
        dir: &str,
        cost: f64,
        updated: i64,
        archived: bool,
    ) {
        exec(
            conn,
            &format!(
                "INSERT INTO {table} (id, project_id, directory, title, agent, model, cost, tokens_input, \
                 tokens_output, tokens_reasoning, tokens_cache_read, time_created, time_updated, time_archived) \
                 VALUES (?1, 'p1', ?2, ?3, 'build', ?4, ?5, 1000, 200, 50, 4000, ?6, ?7, ?8)"
            ),
            &[
                s(id),
                s(dir),
                s(title),
                s(&json!({"id": "deepseek-v4-flash", "providerID": "deepseek"}).to_string()),
                SqlValue::Real(cost),
                i(updated - HOUR),
                i(updated),
                if archived { i(updated) } else { SqlValue::Null },
            ],
        );
    }

    fn msg(conn: &Connection, id: &str, sid: &str, kind: &str, seq: i64, ts: i64, data: Value) {
        exec(
            conn,
            "INSERT INTO session_message (id, session_id, type, seq, time_created, time_updated, data) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
            &[s(id), s(sid), s(kind), i(seq), i(ts), s(&data.to_string())],
        );
    }

    fn part(
        conn: &Connection,
        mid: &str,
        sid: &str,
        ordinal: i64,
        kind: &str,
        ts: i64,
        data: Value,
    ) {
        exec(
            conn,
            "INSERT INTO session_part (message_id, session_id, ordinal, type, time_created, time_updated, data) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6)",
            &[s(mid), s(sid), i(ordinal), s(kind), i(ts), s(&data.to_string())],
        );
    }

    /// A 2.x database as seen on Goliath (2026-12-06): frozen 1.x tables with
    /// stale data, live 2.x tables, a credential table with a marker.
    fn fixture(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("devcraft-opencode-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("opencode.db");
        let _ = std::fs::remove_file(&path);
        let conn = Connection::open(&path).unwrap();
        let session_cols = "id text PRIMARY KEY, project_id text, directory text, title text, agent text, \
             model text, cost real, tokens_input integer, tokens_output integer, tokens_reasoning integer, \
             tokens_cache_read integer, time_created integer, time_updated integer, time_archived integer";
        conn.execute_batch(&format!(
            "CREATE TABLE session ({session_cols});
             CREATE TABLE session_v2 ({session_cols});
             CREATE TABLE session_message (id text PRIMARY KEY, session_id text, type text, seq integer,
                 time_created integer, time_updated integer, data text);
             CREATE TABLE session_part (message_id text, session_id text, ordinal integer, type text,
                 time_created integer, time_updated integer, data text, PRIMARY KEY (message_id, ordinal));
             CREATE TABLE account (id text, access_token text);
             INSERT INTO account VALUES ('acc', 'SECRET-TOKEN-MARKER');"
        ))
        .unwrap();
        add_session(
            &conn,
            "session",
            "ses_a",
            "STALE A",
            "/old",
            9.0,
            NOW - 30 * DAY_MS,
            false,
        );
        add_session(
            &conn,
            "session_v2",
            "ses_a",
            "Splat pipeline",
            r"C:\repos\splatcraft",
            1.25,
            NOW - HOUR,
            false,
        );
        add_session(
            &conn,
            "session_v2",
            "ses_b",
            "Archived chat",
            r"C:\repos\devcraft",
            0.5,
            NOW - 2 * DAY_MS,
            true,
        );
        let t = NOW - 2 * HOUR;
        msg(
            &conn,
            "m1",
            "ses_a",
            "user",
            1,
            t,
            json!({"text": "Train a gaussian splat please"}),
        );
        msg(
            &conn,
            "m2",
            "ses_a",
            "assistant",
            2,
            t + 1000,
            json!({
                "content": [
                    {"type": "reasoning", "text": "secret plan mentions gaussian"},
                    {"type": "text", "text": "Starting ns-train splatfacto now."},
                    {"type": "tool", "name": "edit", "state": {"input": {"path": "src/train.py", "oldString": "a", "newString": "b"}}}
                ],
                "cost": 0.01, "tokens": {"input": 100, "output": 20}
            }),
        );
        msg(
            &conn,
            "m3",
            "ses_a",
            "assistant",
            3,
            t + 2000,
            json!({"content": [], "cost": 0.02, "tokens": {"input": 50, "output": 10}}),
        );
        part(
            &conn,
            "m3",
            "ses_a",
            0,
            "reasoning",
            t + 2000,
            json!({"type": "reasoning", "text": "think"}),
        );
        part(
            &conn,
            "m3",
            "ses_a",
            1,
            "text",
            t + 2001,
            json!({"type": "text", "text": "Done: the splat is exported."}),
        );
        part(
            &conn,
            "m3",
            "ses_a",
            2,
            "tool",
            t + 2002,
            json!({"type": "tool", "name": "shell", "state": {"input": {"command": "ns-export gaussian-splat\n--output out"}}}),
        );
        msg(
            &conn,
            "m4",
            "ses_a",
            "idle",
            4,
            t + 3000,
            json!({"outcome": "succeeded"}),
        );
        msg(
            &conn,
            "m5",
            "ses_b",
            "user",
            1,
            NOW - 2 * DAY_MS,
            json!({"text": "old archived gaussian question 100%_done"}),
        );
        msg(
            &conn,
            "m6",
            "ses_b",
            "user",
            2,
            NOW - 40 * DAY_MS,
            json!({"text": "forty days: ancient relic"}),
        );
        msg(
            &conn,
            "m7",
            "ses_b",
            "user",
            3,
            NOW - 200 * DAY_MS,
            json!({"text": "two hundred days: ancient relic"}),
        );
        path
    }

    fn open(path: &Path) -> Connection {
        store::open_ro(path).unwrap()
    }

    #[test]
    fn lists_v2_never_frozen_v1() {
        let conn = open(&fixture("list"));
        let all = list_sessions(
            &conn,
            &Filter {
                include_archived: true,
                limit: 50,
                ..Filter::default()
            },
        )
        .unwrap();
        let titles: Vec<&str> = all.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(titles, ["Splat pipeline", "Archived chat"]);
        assert_eq!(all[0].model.as_deref(), Some("deepseek-v4-flash"));
        assert!(all[1].archived);
        let active = list_sessions(
            &conn,
            &Filter {
                limit: 50,
                ..Filter::default()
            },
        )
        .unwrap();
        assert_eq!(active.len(), 1);
        let by_title = list_sessions(
            &conn,
            &Filter {
                query: Some("splat".into()),
                include_archived: true,
                limit: 5,
                ..Filter::default()
            },
        )
        .unwrap();
        assert_eq!(by_title.len(), 1);
        let by_dir = list_sessions(
            &conn,
            &Filter {
                project: Some("devcraft".into()),
                include_archived: true,
                limit: 5,
                ..Filter::default()
            },
        )
        .unwrap();
        assert_eq!(by_dir[0].id, "ses_b");
        assert!(session(&conn, "missing").unwrap().is_none());
    }

    #[test]
    fn transcript_merges_inline_content_and_parts() {
        let conn = open(&fixture("transcript"));
        let lines = transcript(&conn, "ses_a", 100).unwrap();
        let got: Vec<(&str, &str, &str)> = lines
            .iter()
            .map(|l| (l.role.as_str(), l.kind.as_str(), l.text.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("user", "text", "Train a gaussian splat please"),
                ("assistant", "text", "Starting ns-train splatfacto now."),
                ("assistant", "tool", "edit src/train.py"),
                ("assistant", "text", "Done: the splat is exported."),
                ("assistant", "tool", "shell ns-export gaussian-splat"),
            ]
        );
        assert_eq!(transcript(&conn, "ses_a", 2).unwrap().len(), 2);
    }

    #[test]
    fn search_counts_prose_only() {
        let conn = open(&fixture("search"));
        let hits = search(&conn, "splat", 10, None, NOW).unwrap();
        let mut snippets: Vec<&str> = hits.iter().map(|h| h.snippet.as_str()).collect();
        snippets.sort_unstable();
        assert_eq!(
            snippets,
            [
                "Done: the splat is exported.",
                "Starting ns-train splatfacto now.",
                "Train a gaussian splat please"
            ]
        );
        // Only in a reasoning entry.
        assert!(search(&conn, "secret plan", 10, None, NOW)
            .unwrap()
            .is_empty());
        // Only in a tool call.
        assert!(search(&conn, "train.py", 10, None, NOW).unwrap().is_empty());
        // LIKE wildcards in the query are literal.
        assert_eq!(search(&conn, "100%_done", 10, None, NOW).unwrap().len(), 1);
        assert!(search(&conn, "100%x", 10, None, NOW).unwrap().is_empty());
        assert!(search(&conn, "x", 10, None, NOW).is_err());
    }

    #[test]
    fn resume_args_refuse_odd_ids() {
        assert_eq!(
            resume_args("ses_4b2Xa-9", r"C:\repos\devcraft").unwrap(),
            vec!["-s", "ses_4b2Xa-9", r"C:\repos\devcraft"]
        );
        assert_eq!(resume_args("ses_a", "").unwrap(), vec!["-s", "ses_a"]);
        assert!(resume_args("ses_a & calc", "").is_err());
        assert!(resume_args("", "/x").is_err());
    }

    #[test]
    fn update_delete_and_service_args() {
        let update = session_update_args("ses_1", Some("New title"), Some(true)).unwrap();
        assert_eq!(&update[..3], ["api", "PATCH", "/api/session/ses_1"]);
        let body: serde_json::Value = serde_json::from_str(&update[4]).unwrap();
        assert_eq!(body["title"], "New title");
        assert_eq!(body["archived"], true);
        let archived_only = session_update_args("ses_1", None, Some(false)).unwrap();
        let body: serde_json::Value = serde_json::from_str(&archived_only[4]).unwrap();
        assert!(body.get("title").is_none());
        assert!(session_update_args("ses_1", None, None).is_err());
        assert!(session_update_args("ses 1", Some("x"), None).is_err());
        assert_eq!(
            session_delete_args("ses_1").unwrap(),
            vec!["session", "delete", "ses_1"]
        );
        assert!(session_delete_args("ses 1").is_err());
        assert_eq!(service_start_args(), vec!["service", "start"]);
    }

    #[test]
    fn service_down_is_recognized() {
        assert!(is_service_down("fetch failed"));
        assert!(is_service_down(
            "Error: connect ECONNREFUSED 127.0.0.1:28894"
        ));
        assert!(!is_service_down("session not found"));
        assert!(!is_service_down(""));
    }

    #[test]
    fn search_widens_and_respects_days() {
        let conn = open(&fixture("widen"));
        let hits = search(&conn, "ancient relic", 10, None, NOW).unwrap();
        assert_eq!(hits.len(), 1, "default stops at 180 days");
        assert_eq!(hits[0].snippet, "forty days: ancient relic");
        let all = search(&conn, "ancient relic", 10, Some(0), NOW).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].snippet, "two hundred days: ancient relic");
        assert_eq!(
            search(&conn, "ancient relic", 10, Some(60), NOW)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(search(&conn, "splat", 1, None, NOW).unwrap().len(), 1);
    }

    #[test]
    fn stats_from_v2_messages_and_sessions() {
        let conn = open(&fixture("stats"));
        let st = stats(&conn, 7, NOW).unwrap();
        assert_eq!(st.sessions, 2);
        assert!((st.cost - 1.75).abs() < 1e-9);
        let msgs: i64 = st.days.iter().map(|d| d.messages).sum();
        assert_eq!(msgs, 2);
        let day_cost: f64 = st.days.iter().map(|d| d.cost).sum();
        assert!((day_cost - 0.03).abs() < 1e-9);
        assert_eq!(st.by_model[0].key, "deepseek-v4-flash");
        assert_eq!(st.by_project[0].key, r"C:\repos\splatcraft");
        assert!(!serde_json::to_string(&st)
            .unwrap()
            .contains("SECRET-TOKEN-MARKER"));
    }

    #[test]
    fn v1_only_database_is_refused_with_a_note() {
        let dir = std::env::temp_dir().join(format!("devcraft-opencode-v1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("opencode.db");
        let _ = std::fs::remove_file(&path);
        Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE session (id text);")
            .unwrap();
        let err = list_sessions(
            &open(&path),
            &Filter {
                limit: 5,
                ..Filter::default()
            },
        )
        .unwrap_err();
        assert!(err.contains("OpenCode 2.x"));
    }

    #[test]
    fn snippet_centers_on_the_match() {
        let long = format!("{}needle{}", "a".repeat(400), "b".repeat(400));
        let s = snippet(&long, "NEEDLE");
        assert!(s.starts_with("...") && s.ends_with("...") && s.contains("needle"));
        assert_eq!(snippet("short", "x"), "short");
    }
}
