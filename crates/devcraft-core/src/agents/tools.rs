//! MCP / CLI tools of the Agents area. The cockpit hands every name that
//! one of the `TOOLS` lists here, so `cockpit.rs` only carries three
//! one-line hooks (dispatch, read-only flag, specs).

use super::{antigravity, claude, oc_index, opencode, store, AgentPaths};
use std::time::Duration;

/// How long one search call may spend bringing the prose index up to date
/// before it falls back to a bounded scan (the next call resumes the build).
const INDEX_BUDGET: Duration = Duration::from_secs(20);
const DAY_MS: i64 = 86_400_000;
use serde_json::{json, Value};

/// Tool names served by this module. The five write tools need
/// `confirm=true`; everything else is read-only.
pub const TOOLS: &[&str] = &[
    "devcraft_opencode_sessions",
    "devcraft_opencode_session",
    "devcraft_opencode_search",
    "devcraft_opencode_stats",
    "devcraft_agy_conversations",
    "devcraft_agy_skills",
    "devcraft_claude_sessions",
    "devcraft_agents_overview",
    "devcraft_mcp_matrix",
    "devcraft_opencode_session_update",
    "devcraft_opencode_session_delete",
    "devcraft_agy_skill_install",
    "devcraft_agy_skill_delete",
    "devcraft_mcp_copy_server",
];

/// Write tools: excluded from `is_read_only`, so the chat dock asks Allow
/// once, and they need `confirm=true` on top.
pub const WRITE_TOOLS: &[&str] = &[
    "devcraft_opencode_session_update",
    "devcraft_opencode_session_delete",
    "devcraft_agy_skill_install",
    "devcraft_agy_skill_delete",
    "devcraft_mcp_copy_server",
];

pub fn handles(name: &str) -> bool {
    TOOLS.contains(&name)
}

pub fn is_read_only(name: &str) -> bool {
    handles(name) && !WRITE_TOOLS.contains(&name)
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

/// A flag that may be absent: true, false, or not given.
fn opt_flag(args: &Value, key: &str) -> Option<bool> {
    match args.get(key)? {
        Value::Bool(b) => Some(*b),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Some(true),
            "false" | "0" | "no" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// Write tools need an explicit `confirm=true`: changing agent state is
/// never a default.
fn require_confirm(args: &Value) -> Result<(), String> {
    if flag(args, "confirm") {
        Ok(())
    } else {
        Err("confirm=true is required: this tool changes agent state".into())
    }
}

/// The client config file for one MCP matrix client.
fn client_config_path(paths: &AgentPaths, client: super::mcp_matrix::Client) -> std::path::PathBuf {
    use super::mcp_matrix::Client;
    match client {
        Client::OpenCode => paths.opencode_config.clone(),
        Client::AntigravityIde => paths.agy_mcp_config(),
        Client::AntigravityCli => paths.agy_cli_mcp_config.clone(),
        Client::Claude => paths.claude_desktop_config.clone(),
        Client::Cursor => paths.cursor_mcp.clone(),
    }
}

/// Run one Agents tool against the agent stores found by `paths`. Each tool
/// opens only the store it reads, so a missing OpenCode database does not
/// break an Antigravity or Claude call.
pub fn call(
    name: &str,
    args: &Value,
    paths: &AgentPaths,
    workspace: &std::path::Path,
) -> Result<Value, String> {
    match name {
        "devcraft_opencode_sessions" => {
            let conn = store::open_ro(&paths.opencode_db)?;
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
            let conn = store::open_ro(&paths.opencode_db)?;
            let id = text(args, "id").ok_or("id is required")?;
            let row = opencode::session(&conn, &id)?.ok_or_else(|| format!("no session {id}"))?;
            let max = num(args, "max_messages").unwrap_or(200) as usize;
            let lines = opencode::transcript(&conn, &id, max)?;
            Ok(json!({ "session": row, "lines": lines }))
        }
        "devcraft_opencode_search" => {
            let conn = store::open_ro(&paths.opencode_db)?;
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
            let conn = store::open_ro(&paths.opencode_db)?;
            let days = num(args, "days").unwrap_or(30).min(365) as u32;
            let stats = opencode::stats(&conn, days, now_ms())?;
            Ok(json!({ "days": days, "stats": stats }))
        }
        "devcraft_agy_conversations" => {
            let conn = store::open_ro(&paths.agy_summaries_db())?;
            let limit = num(args, "limit").unwrap_or(50) as usize;
            // With a query this is a full-text search (LIKE fallback inside);
            // without one it lists newest first.
            if let Some(query) = text(args, "query") {
                let (hits, scope) = antigravity::search(&conn, &query, limit)?;
                return Ok(json!({
                    "query": query, "scope": scope,
                    "count": hits.len(), "hits": hits,
                }));
            }
            let rows = antigravity::list_conversations(&conn, None, limit)?;
            Ok(json!({ "count": rows.len(), "conversations": rows }))
        }
        "devcraft_agy_skills" => {
            let all = antigravity::skills(
                &paths.agy_skills_dir(),
                &paths.agents_dir.join(".skill-lock.json"),
            );
            if let Some(name) = text(args, "name") {
                let skill = all
                    .iter()
                    .find(|s| s.name == name)
                    .ok_or_else(|| format!("no skill {name}"))?;
                let body = antigravity::skill_body(&paths.agy_skills_dir(), &skill.name)?;
                return Ok(json!({ "skill": skill, "body": body }));
            }
            Ok(json!({ "count": all.len(), "skills": all }))
        }
        "devcraft_claude_sessions" => {
            let rows = claude::list_sessions(
                &paths.claude_projects(),
                text(args, "project").as_deref(),
                num(args, "limit").unwrap_or(50) as usize,
            )?;
            if let Some(id) = text(args, "id") {
                let row = rows
                    .iter()
                    .find(|r| r.id == id)
                    .ok_or_else(|| format!("no session {id}"))?;
                let path = claude::session_file(&paths.claude_projects(), &row.project, &row.id)?;
                let max = num(args, "max_messages").unwrap_or(200) as usize;
                let lines = claude::transcript(&path, max)?;
                return Ok(json!({ "session": row, "lines": lines }));
            }
            Ok(json!({ "count": rows.len(), "sessions": rows }))
        }
        "devcraft_agents_overview" => {
            let overview = super::overview::build(paths, now_ms());
            Ok(serde_json::to_value(&overview).map_err(|e| e.to_string())?)
        }
        "devcraft_mcp_matrix" => {
            use super::mcp_matrix::Client;
            let clients = vec![
                (
                    Client::OpenCode,
                    super::mcp_matrix::parse_client(
                        Client::OpenCode,
                        &read_config(&paths.opencode_config),
                    ),
                ),
                (
                    Client::AntigravityIde,
                    super::mcp_matrix::parse_client(
                        Client::AntigravityIde,
                        &read_config(&paths.agy_mcp_config()),
                    ),
                ),
                (
                    Client::AntigravityCli,
                    super::mcp_matrix::parse_client(
                        Client::AntigravityCli,
                        &read_config(&paths.agy_cli_mcp_config),
                    ),
                ),
                (
                    Client::Claude,
                    super::mcp_matrix::parse_client(
                        Client::Claude,
                        &read_config(&paths.claude_desktop_config),
                    ),
                ),
                (
                    Client::Cursor,
                    super::mcp_matrix::parse_client(
                        Client::Cursor,
                        &read_config(&paths.cursor_mcp),
                    ),
                ),
            ];
            let registry = registry_names(workspace);
            let mut matrix = super::mcp_matrix::build(clients, &registry);
            if let Some(server) = text(args, "server") {
                matrix
                    .rows
                    .retain(|r| r.server == server || r.server.eq_ignore_ascii_case(&server));
                matrix.servers = matrix.rows.iter().map(|r| r.server.clone()).collect();
            }
            Ok(serde_json::to_value(&matrix).map_err(|e| e.to_string())?)
        }
        "devcraft_opencode_session_update" => {
            require_confirm(args)?;
            let id = text(args, "id").ok_or("id is required")?;
            let title = text(args, "title");
            let archived = opt_flag(args, "archived");
            let out = opencode::run_cli(&opencode::session_update_args(
                &id,
                title.as_deref(),
                archived,
            )?)?;
            Ok(json!({ "id": id, "updated": out }))
        }
        "devcraft_opencode_session_delete" => {
            require_confirm(args)?;
            let id = text(args, "id").ok_or("id is required")?;
            let out = opencode::run_cli(&opencode::session_delete_args(&id)?)?;
            Ok(json!({ "id": id, "deleted": out }))
        }
        "devcraft_agy_skill_install" => {
            require_confirm(args)?;
            let repo = text(args, "repo").ok_or("repo is required")?;
            let name = text(args, "name");
            let skill = antigravity::skill_install(
                &paths.agy_skills_dir(),
                &paths.agents_dir.join(".skill-lock.json"),
                &repo,
                name.as_deref(),
            )?;
            Ok(json!({ "installed": skill }))
        }
        "devcraft_agy_skill_delete" => {
            require_confirm(args)?;
            let name = text(args, "name").ok_or("name is required")?;
            let trash = antigravity::skill_delete(
                &paths.agy_skills_dir(),
                &paths.agents_dir.join(".skill-lock.json"),
                &name,
            )?;
            Ok(json!({ "name": name, "moved_to": trash }))
        }
        "devcraft_mcp_copy_server" => {
            let server = text(args, "server").ok_or("server is required")?;
            let from = text(args, "from").ok_or("from is required")?;
            let to = text(args, "to").ok_or("to is required")?;
            let from_client = super::mcp_matrix::parse_client_name(&from)
                .ok_or_else(|| format!("unknown client: {from}"))?;
            let to_client = super::mcp_matrix::parse_client_name(&to)
                .ok_or_else(|| format!("unknown client: {to}"))?;
            if from_client == to_client {
                return Err("from and to are the same client".into());
            }
            let from_path = client_config_path(paths, from_client);
            let to_path = client_config_path(paths, to_client);
            let from_text = read_config(&from_path);
            let to_text = read_config(&to_path);
            let (before, after) = super::mcp_matrix::copy_preview(
                &from_text,
                from_client,
                &to_text,
                to_client,
                &server,
            )?;
            if !flag(args, "confirm") {
                return Ok(json!({
                    "server": server, "from": from, "to": to,
                    "applied": false, "before": before, "after": after,
                    "note": "preview only: pass confirm=true to back up the target and write",
                }));
            }
            let applied = super::mcp_matrix::copy_apply(&to_text, to_client, &server, &after)?;
            let backup = super::mcp_matrix::backup_and_write(&to_path, &applied)?;
            Ok(json!({
                "server": server, "from": from, "to": to,
                "applied": true, "backup": backup,
                "before": before, "after": after,
            }))
        }
        other => Err(format!("unknown agents tool: {other}")),
    }
}

/// Read one client config file; missing or broken reads as empty.
fn read_config(path: &std::path::Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Load the fleet registry names; a missing registry reads as empty.
fn registry_names(workspace: &std::path::Path) -> Vec<String> {
    let path = workspace
        .join("mcp-central-docs")
        .join("operations")
        .join("fleet-registry.json");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => return Vec::new(),
    };
    super::mcp_matrix::registry_names(&text)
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
        (
            "devcraft_agy_conversations",
            "Antigravity conversations newest first, or full-text search with a query (titles and bodies, LIKE fallback), read-only",
            vec![
                ("query", "Text to find; empty lists newest first"),
                ("limit", "Max rows (default 50)"),
            ],
        ),
        (
            "devcraft_agy_skills",
            "Antigravity skills from ~/.agents/skills with their lock-file source; with a name, the SKILL.md body, read-only",
            vec![("name", "Skill folder name. Empty lists them.")],
        ),
        (
            "devcraft_claude_sessions",
            "Claude Code sessions newest first with token totals; with an id, one transcript, read-only",
            vec![
                ("project", "Substring of the project slug or directory"),
                ("limit", "Max rows (default 50)"),
                ("id", "Session id for one transcript"),
                ("max_messages", "Max transcript lines (default 200)"),
            ],
        ),
        (
            "devcraft_agents_overview",
            "Per-agent activity over 14 days, busy-now lists and the newest session per checkout directory, read-only",
            vec![],
        ),
        (
            "devcraft_mcp_matrix",
            "Every MCP server against the five client configs (OpenCode, Antigravity IDE/CLI, Claude Desktop, Cursor), with drift and missing-executable findings, read-only",
            vec![("server", "Only one server. Empty lists all.")],
        ),
        (
            "devcraft_opencode_session_update",
            "Rename (title) and/or archive an OpenCode session through its CLI. Needs confirm=true.",
            vec![
                ("id", "Session id"),
                ("title", "New title (max 200 chars)"),
                ("archived", "true to archive, false to unarchive"),
                ("confirm", "true to change"),
            ],
        ),
        (
            "devcraft_opencode_session_delete",
            "Delete an OpenCode session and its child sessions through its CLI. Needs confirm=true.",
            vec![("id", "Session id"), ("confirm", "true to delete")],
        ),
        (
            "devcraft_agy_skill_install",
            "Install an Antigravity skill from a GitHub repo URL (shallow clone, SKILL.md at the top). Needs confirm=true.",
            vec![
                ("repo", "https GitHub URL of the skill repo"),
                ("name", "Folder name. Empty derives it from the URL."),
                ("confirm", "true to install"),
            ],
        ),
        (
            "devcraft_agy_skill_delete",
            "Delete an Antigravity skill: moves its folder to _to_delete and drops its lock entry. Needs confirm=true.",
            vec![("name", "Skill folder name"), ("confirm", "true to delete")],
        ),
        (
            "devcraft_mcp_copy_server",
            "Copy one MCP server entry from one client config to another. Without confirm it only previews before/after; with confirm=true it backs the target up and writes. Never touches the fleet registry.",
            vec![
                ("server", "Server name"),
                ("from", "opencode, antigravity-ide, antigravity-cli, claude or cursor"),
                ("to", "opencode, antigravity-ide, antigravity-cli, claude or cursor"),
                ("confirm", "true to write (backup first)"),
            ],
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
        let err = call(
            "devcraft_opencode_sessions",
            &json!({}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap_err();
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
            std::path::Path::new(""),
        )
        .unwrap();
        assert_eq!(out["count"], 1, "{out}");
        assert_eq!(out["scope"], "all history (index)");
        assert_eq!(out["hits"][0]["title"], "Old work");
        assert!(paths.opencode_index().is_file());
        // Two characters cannot use the trigram index: bounded scan, no hit.
        let short = call(
            "devcraft_opencode_search",
            &json!({"query": "qu"}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap();
        assert_eq!(short["count"], 0, "{short}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn specs_cover_every_tool() {
        let names: Vec<&str> = specs().iter().map(|s| s.0).collect();
        assert_eq!(names, TOOLS);
        for tool in super::WRITE_TOOLS {
            assert!(super::handles(tool));
            assert!(!super::is_read_only(tool), "{tool}");
        }
        assert!(
            TOOLS.iter().filter(|t| super::is_read_only(t)).count() + super::WRITE_TOOLS.len()
                == TOOLS.len()
        );
    }

    #[test]
    fn write_tools_need_confirm_and_validate_first() {
        let paths =
            AgentPaths::from_env(|k: &str| (k == "HOME").then(|| "/nonexistent-home".to_string()));
        // No confirm, no call: validation happens before any CLI runs.
        let err = super::call(
            "devcraft_opencode_session_update",
            &json!({"id": "s1", "title": "x"}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap_err();
        assert!(err.contains("confirm"), "{err}");
        // Bad ids are refused without touching the CLI.
        let err = super::call(
            "devcraft_opencode_session_delete",
            &json!({"id": "s 1", "confirm": true}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap_err();
        assert!(err.contains("session id"), "{err}");
        let err = super::call(
            "devcraft_agy_skill_install",
            &json!({"repo": "ftp://x/y", "confirm": true}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap_err();
        assert!(err.contains("https"), "{err}");
        assert!(super::call(
            "devcraft_agy_skill_delete",
            &json!({"name": "../x", "confirm": true}),
            &paths,
            std::path::Path::new("")
        )
        .unwrap_err()
        .contains("no such skill"));
        assert!(super::call(
            "devcraft_mcp_copy_server",
            &json!({"server": "a", "from": "nope", "to": "cursor"}),
            &paths,
            std::path::Path::new("")
        )
        .unwrap_err()
        .contains("unknown client"));
        // Write tools are not read-only.
        for tool in super::WRITE_TOOLS {
            assert!(super::handles(tool));
            assert!(!super::is_read_only(tool), "{tool}");
        }
    }

    #[test]
    fn overview_reads_missing_stores_as_absent() {
        let dir =
            std::env::temp_dir().join(format!("devcraft-agents-tools-p3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let home_s = dir.display().to_string();
        let oc_s = dir.join("missing-oc-db").display().to_string();
        let paths = AgentPaths::from_env(|k: &str| match k {
            "HOME" => Some(home_s.clone()),
            "DEVCRAFT_OPENCODE_DB" => Some(oc_s.clone()),
            "DEVCRAFT_AGY_HOME" => Some(home_s.clone()),
            "DEVCRAFT_CLAUDE_HOME" => Some(home_s.clone()),
            _ => None,
        });
        // Missing stores: overview reads as absent agents, not an error.
        let over = super::call(
            "devcraft_agents_overview",
            &json!({}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap();
        assert_eq!(over["days"].as_array().unwrap().len(), 14);
        assert!(over["agents"]
            .as_array()
            .unwrap()
            .iter()
            .all(|a| !a["present"].as_bool().unwrap()));
        // No configs: rows come from the real fleet registry, with no
        // findings and no drift.
        let matrix = super::call(
            "devcraft_mcp_matrix",
            &json!({}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap();
        assert_eq!(
            matrix["rows"].as_array().unwrap().len(),
            matrix["servers"].as_array().unwrap().len()
        );
        assert!(matrix["findings"].as_array().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mcp_copy_previews_then_writes_with_backup() {
        let dir =
            std::env::temp_dir().join(format!("devcraft-agents-tools-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let oc_dir = dir.join(".config").join("opencode");
        std::fs::create_dir_all(&oc_dir).unwrap();
        std::fs::write(
            oc_dir.join("opencode.json"),
            r#"{"mcp": {"demo": {"type": "local", "command": ["uv", "run", "x"], "enabled": true}}}"#,
        )
        .unwrap();
        let cursor_dir = dir.join(".cursor");
        std::fs::create_dir_all(&cursor_dir).unwrap();
        std::fs::write(cursor_dir.join("mcp.json"), r#"{"mcpServers": {}}"#).unwrap();
        let home_s = dir.display().to_string();
        let paths = AgentPaths::from_env(|k: &str| match k {
            "HOME" => Some(home_s.clone()),
            _ => None,
        });
        // Preview only: nothing is written.
        let preview = super::call(
            "devcraft_mcp_copy_server",
            &json!({"server": "demo", "from": "opencode", "to": "cursor"}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap();
        assert_eq!(preview["applied"], false);
        assert!(preview["before"].is_null());
        assert_eq!(preview["after"]["command"], "uv run x");
        assert!(preview["after"].get("env").is_none());
        assert_eq!(
            std::fs::read_to_string(cursor_dir.join("mcp.json")).unwrap(),
            r#"{"mcpServers": {}}"#
        );
        // Same client twice is refused.
        assert!(super::call(
            "devcraft_mcp_copy_server",
            &json!({"server": "demo", "from": "cursor", "to": "cursor", "confirm": true}),
            &paths,
            std::path::Path::new("")
        )
        .is_err());
        // With confirm: backup beside the target, then the write.
        let done = super::call(
            "devcraft_mcp_copy_server",
            &json!({"server": "demo", "from": "opencode", "to": "cursor", "confirm": true}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap();
        assert_eq!(done["applied"], true);
        assert!(std::path::Path::new(done["backup"].as_str().unwrap()).is_file());
        let written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(cursor_dir.join("mcp.json")).unwrap())
                .unwrap();
        assert_eq!(written["mcpServers"]["demo"]["command"], "uv run x");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn agy_tools_read_a_fixture_db() {
        let dir =
            std::env::temp_dir().join(format!("devcraft-agents-tools-agy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("conversation_summaries.db");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (conversation_id text PRIMARY KEY, title text,
              preview text, step_count integer, last_modified_time text, workspace_uris text,
              project_id text, status text, not_fully_idle integer, agent_name text);
             CREATE VIRTUAL TABLE conversations_fts USING fts5(conversation_id UNINDEXED,
              chunk_index UNINDEXED, title, user_body, agent_body);
             INSERT INTO conversation_summaries VALUES ('c9', 'Quokka work', 'prev', 5,
              '2026-12-12 10:00:00+00:00', '[]', 'p', 'IDLE', 0, 'a');",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO conversations_fts (conversation_id, chunk_index, title, user_body, agent_body)
             VALUES ('c9', 0, 'Quokka work', 'quokka snacks', 'done')",
            [],
        )
        .unwrap();
        drop(conn);
        let home = dir.join("home");
        std::fs::create_dir_all(home.join(".agents").join("skills").join("demo")).unwrap();
        std::fs::write(
            home.join(".agents")
                .join("skills")
                .join("demo")
                .join("SKILL.md"),
            "# Demo",
        )
        .unwrap();
        let agy = dir.join("agy");
        std::fs::create_dir_all(&agy).unwrap();
        std::fs::write(agy.join("mcp_config.json"), r#"{"mcpServers": {}}"#).unwrap();
        let home_s = home.display().to_string();
        let agy_s = agy.display().to_string();
        let paths = AgentPaths::from_env(|k: &str| match k {
            "HOME" => Some(home_s.clone()),
            "DEVCRAFT_AGY_HOME" => Some(agy_s.clone()),
            _ => None,
        });
        // The summaries DB lives under the agy home in the test env.
        std::fs::copy(&db, agy.join("conversation_summaries.db")).unwrap();
        let listed = super::call(
            "devcraft_agy_conversations",
            &json!({}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap();
        assert_eq!(listed["count"], 1);
        let found = super::call(
            "devcraft_agy_conversations",
            &json!({"query": "quokka"}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap();
        assert_eq!(found["count"], 1);
        assert_eq!(found["scope"], "all history (index)");
        let skills = super::call(
            "devcraft_agy_skills",
            &json!({}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap();
        assert_eq!(skills["count"], 1);
        let body = super::call(
            "devcraft_agy_skills",
            &json!({"name": "demo"}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap();
        assert!(body["body"].as_str().unwrap().contains("Demo"));
        assert!(super::call(
            "devcraft_agy_skills",
            &json!({"name": "nope"}),
            &paths,
            std::path::Path::new("")
        )
        .is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claude_tool_lists_sessions_and_transcripts() {
        let dir = std::env::temp_dir().join(format!(
            "devcraft-agents-tools-claude-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let slug = dir.join("projects").join("D--Dev-repos-demo");
        std::fs::create_dir_all(&slug).unwrap();
        std::fs::write(
            slug.join("ses1.jsonl"),
            "{\"type\":\"user\",\"cwd\":\"C:\\\\fleet\\\\demo\",\"timestamp\":\"2026-12-12T10:00:00Z\",\
             \"message\":{\"content\":\"Do the thing\"}}\n\
             {\"type\":\"assistant\",\"timestamp\":\"2026-12-12T10:01:00Z\",\
             \"message\":{\"content\":[{\"type\":\"text\",\"text\":\"ok\"}],\
             \"usage\":{\"input_tokens\":10,\"output_tokens\":5}}}\n",
        )
        .unwrap();
        let claude_home = dir.join("claude-home");
        std::fs::create_dir_all(claude_home.join("projects")).unwrap();
        // Sessions live one level down: <projects>/<slug>/*.jsonl.
        std::fs::create_dir_all(claude_home.join("projects").join("D--Dev-repos-demo")).unwrap();
        std::fs::copy(
            slug.join("ses1.jsonl"),
            claude_home
                .join("projects")
                .join("D--Dev-repos-demo")
                .join("ses1.jsonl"),
        )
        .unwrap();
        let home_s = claude_home.display().to_string();
        let paths = AgentPaths::from_env(|k: &str| match k {
            "HOME" => Some("/nonexistent-home".to_string()),
            "DEVCRAFT_CLAUDE_HOME" => Some(home_s.clone()),
            _ => None,
        });
        let listed = super::call(
            "devcraft_claude_sessions",
            &json!({}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap();
        assert_eq!(listed["count"], 1);
        assert_eq!(listed["sessions"][0]["tokens_input"], 10);
        let one = super::call(
            "devcraft_claude_sessions",
            &json!({"id": "ses1"}),
            &paths,
            std::path::Path::new(""),
        )
        .unwrap();
        assert_eq!(one["lines"].as_array().unwrap().len(), 2);
        assert!(super::call(
            "devcraft_claude_sessions",
            &json!({"id": "nope"}),
            &paths,
            std::path::Path::new("")
        )
        .is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
