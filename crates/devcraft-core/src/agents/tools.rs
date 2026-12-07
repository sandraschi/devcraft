//! MCP / CLI tools of the Agents area. The cockpit hands every name that
//! starts with `devcraft_opencode_` here, so `cockpit.rs` only carries three
//! one-line hooks (dispatch, read-only flag, specs).

use super::{oc_index, opencode, store, AgentPaths};
use std::time::Duration;

/// How long one search call may spend bringing the prose index up to date
/// before it falls back to a bounded scan (the next call resumes the build).
const INDEX_BUDGET: Duration = Duration::from_secs(20);
const DAY_MS: i64 = 86_400_000;
use serde_json::{json, Value};

/// Tool names served by this module, all read-only.
pub const TOOLS: &[&str] = &[
    "devcraft_opencode_sessions",
    "devcraft_opencode_session",
    "devcraft_opencode_search",
    "devcraft_opencode_stats",
];

pub fn handles(name: &str) -> bool {
    TOOLS.contains(&name)
}

pub fn is_read_only(name: &str) -> bool {
    handles(name)
}

/// A number given as a JSON number or as a numeric string (`--args limit=5`).
fn num(args: &Value, key: &str) -> Option<u64> {
    match args.get(key)? {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn flag(args: &Value, key: &str) -> bool {
    match args.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => {
            matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes")
        }
        _ => false,
    }
}

fn text(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Run one Agents tool against the agent stores found by `paths`.
pub fn call(name: &str, args: &Value, paths: &AgentPaths) -> Result<Value, String> {
    let conn = store::open_ro(&paths.opencode_db)?;
    match name {
        "devcraft_opencode_sessions" => {
            let filter = opencode::Filter {
                query: text(args, "query"),
                project: text(args, "project"),
                include_archived: flag(args, "include_archived"),
                limit: num(args, "limit").unwrap_or(50) as usize,
                offset: num(args, "offset").unwrap_or(0) as usize,
            };
            let rows = opencode::list_sessions(&conn, &filter)?;
            Ok(json!({ "count": rows.len(), "sessions": rows }))
        }
        "devcraft_opencode_session" => {
            let id = text(args, "id").ok_or("id is required")?;
            let row = opencode::session(&conn, &id)?.ok_or_else(|| format!("no session {id}"))?;
            let max = num(args, "max_messages").unwrap_or(200) as usize;
            let lines = opencode::transcript(&conn, &id, max)?;
            Ok(json!({ "session": row, "lines": lines }))
        }
        "devcraft_opencode_search" => {
            let query = text(args, "query").ok_or("query is required")?;
            let limit = num(args, "limit").unwrap_or(20) as usize;
            let days = num(args, "days").map(|d| d.min(3650) as u32);
            let now = now_ms();
            // Indexed path: whole history in milliseconds once the index is
            // built. Any index trouble falls back to the scan below.
            let mut index_note = Value::Null;
            if query.chars().count() >= 3 {
                let indexed = oc_index::open_index(&paths.opencode_index()).and_then(|mut idx| {
                    let report = oc_index::sync(&conn, &mut idx, Some(INDEX_BUDGET))?;
                    Ok((idx, report))
                });
                match indexed {
                    Ok((idx, report)) if report.complete => {
                        let since = match days {
                            None | Some(0) => None,
                            Some(d) => Some(now - i64::from(d) * DAY_MS),
                        };
                        let hits = oc_index::search(&idx, &conn, &query, limit, since)?;
                        let scope = match since {
                            None => "all history (index)".to_string(),
                            Some(_) => format!("last {} days (index)", days.unwrap_or(0)),
                        };
                        return Ok(json!({
                            "query": query, "scope": scope, "count": hits.len(),
                            "hits": hits, "index": report,
                        }));
                    }
                    Ok((_, report)) => index_note = json!(report),
                    Err(e) => index_note = json!({ "error": e }),
                }
            }
            // While the index is still building, a default search scans only
            // the last 30 days so the call stays quick.
            let building = index_note.get("complete").is_some();
            let days = if building && days.is_none() {
                Some(30)
            } else {
                days
            };
            let hits = opencode::search(&conn, &query, limit, days, now)?;
            let scope = match days {
                Some(0) => "all history".to_string(),
                Some(d) => format!("last {d} days"),
                None => "last 180 days (pass days=0 for all history, slow)".to_string(),
            };
            let scope = if building {
                format!(
                    "{scope}; the search index is still being built, the next search continues it"
                )
            } else {
                scope
            };
            Ok(json!({
                "query": query, "scope": scope, "count": hits.len(),
                "hits": hits, "index": index_note,
            }))
        }
        "devcraft_opencode_stats" => {
            let days = num(args, "days").unwrap_or(30).min(365) as u32;
            let stats = opencode::stats(&conn, days, now_ms())?;
            Ok(json!({ "days": days, "stats": stats }))
        }
        other => Err(format!("unknown agents tool: {other}")),
    }
}

/// One tool: name, description, `[(arg, description)]`.
pub type ToolSpec = (
    &'static str,
    &'static str,
    Vec<(&'static str, &'static str)>,
);

/// `(name, description, [(arg, description)])` for `tool_specs`.
pub fn specs() -> Vec<ToolSpec> {
    vec![
        (
            "devcraft_opencode_sessions",
            "OpenCode sessions newest first, read-only from the local OpenCode 2.x database: title, directory, agent, model, cost, tokens, archived",
            vec![
                ("query", "Substring of the title"),
                ("project", "Substring of the directory or project id"),
                ("include_archived", "true to include archived sessions"),
                ("limit", "Max rows (default 50)"),
                ("offset", "Rows to skip"),
            ],
        ),
        (
            "devcraft_opencode_session",
            "One OpenCode session with its transcript (user and assistant text, tool calls as one line each), read-only",
            vec![("id", "Session id"), ("max_messages", "Max transcript lines (default 200)")],
        ),
        (
            "devcraft_opencode_search",
            "Full-text search over OpenCode user and assistant text (not tool calls), newest first, read-only. Uses DevCraft's own prose index (built incrementally in its cache folder, first build takes a few calls) and searches all history; before the index is ready, or for 2-character queries, it scans 30 then 180 days (days=0: all history, slow).",
            vec![
                ("query", "Text to find (at least 2 characters)"),
                ("limit", "Max hits (default 20)"),
                ("days", "Only the last N days; 0 for all history"),
            ],
        ),
        (
            "devcraft_opencode_stats",
            "OpenCode cost and tokens per day, top projects and models over the last N days, read-only",
            vec![("days", "Window in days (default 30)")],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_flags_accept_cli_strings() {
        let args =
            json!({"limit": "5", "days": 7, "include_archived": "true", "query": "  splat "});
        assert_eq!(num(&args, "limit"), Some(5));
        assert_eq!(num(&args, "days"), Some(7));
        assert!(flag(&args, "include_archived"));
        assert!(!flag(&args, "missing"));
        assert_eq!(text(&args, "query").as_deref(), Some("splat"));
    }

    #[test]
    fn missing_database_is_an_error_not_a_panic() {
        let paths =
            AgentPaths::from_env(|k: &str| (k == "HOME").then(|| "/nonexistent-home".to_string()));
        let err = call("devcraft_opencode_sessions", &json!({}), &paths).unwrap_err();
        assert!(err.starts_with("not found"), "{err}");
    }

    #[test]
    fn search_builds_the_index_then_uses_it() {
        let dir =
            std::env::temp_dir().join(format!("devcraft-agents-tools-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("opencode.db");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE session_v2 (id text PRIMARY KEY, title text, directory text);
             CREATE TABLE session_message (id text PRIMARY KEY, session_id text, type text,
                 seq integer, time_created integer, data text);
             CREATE TABLE session_part (message_id text, session_id text, ordinal integer,
                 type text, time_created integer, data text);
             INSERT INTO session_v2 VALUES ('ses_a', 'Old work', '/repos/old');",
        )
        .unwrap();
        // Two years old: outside any scan window, found only through the index.
        let old = now_ms() - 700 * DAY_MS;
        conn.execute(
            "INSERT INTO session_message VALUES ('m1', 'ses_a', 'user', 0, ?1, ?2)",
            rusqlite::params![old, json!({"text": "remember the quokka plan"}).to_string()],
        )
        .unwrap();
        drop(conn);
        let db_s = db.display().to_string();
        let cache_s = dir.join("cache").display().to_string();
        let paths = AgentPaths::from_env(|k: &str| match k {
            "HOME" => Some("/nonexistent-home".to_string()),
            "DEVCRAFT_OPENCODE_DB" => Some(db_s.clone()),
            "DEVCRAFT_CACHE_DIR" => Some(cache_s.clone()),
            _ => None,
        });
        let out = call(
            "devcraft_opencode_search",
            &json!({"query": "quokka"}),
            &paths,
        )
        .unwrap();
        assert_eq!(out["count"], 1, "{out}");
        assert_eq!(out["scope"], "all history (index)");
        assert_eq!(out["hits"][0]["title"], "Old work");
        assert!(paths.opencode_index().is_file());
        // Two characters cannot use the trigram index: bounded scan, no hit.
        let short = call("devcraft_opencode_search", &json!({"query": "qu"}), &paths).unwrap();
        assert_eq!(short["count"], 0, "{short}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn specs_cover_every_tool() {
        let names: Vec<&str> = specs().iter().map(|s| s.0).collect();
        assert_eq!(names, TOOLS);
        assert!(TOOLS.iter().all(|t| is_read_only(t)));
    }
}
