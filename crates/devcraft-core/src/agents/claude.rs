//! Claude Code sessions and Claude Desktop MCP servers plus log errors,
//! all read-only.
//!
//! - Sessions live as `<slug>/<session-id>.jsonl` under `~/.claude/projects/`.
//!   Subagent transcripts (`<slug>/<id>/subagents/*.jsonl`) are sidechains and
//!   are never listed. Every line is parsed on its own; a malformed line is
//!   skipped, never fatal.
//! - Token totals come from `message.usage` on assistant lines.
//! - MCP servers come from `claude_desktop_config.json` (names and commands
//!   only, never `env` or arguments) and per-server error counts from a bounded
//!   tail scan of `%LOCALAPPDATA%/Claude/Logs/mcp-server-*.log`.
//!
//! `~/.claude/.credentials.json` and any `*token*` / `auth.json` file are
//! never opened (see the plan's deny list).

use super::mcp_config::{self, McpServer};
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Sessions scanned per call; the total on disk is about a hundred files.
const SESSION_CAP: usize = 2000;
/// Lines read per transcript; a transcript past this is truncated, not failed.
const LINE_CAP: usize = 200_000;
/// Transcript lines returned per call.
const TRANSCRIPT_CAP: usize = 2000;
/// Bytes of log tail scanned per MCP server log file.
const LOG_TAIL: u64 = 256 * 1024;
/// Log files scanned per call (newest first).
const LOG_CAP: usize = 40;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionRow {
    pub id: String,
    pub project: String,
    pub directory: String,
    pub title: String,
    pub messages: i64,
    /// RFC 3339 of the newest line, empty when unreadable.
    pub last_active: String,
    /// Milliseconds since the Unix epoch, 0 when unreadable.
    pub last_ms: i64,
    pub tokens_input: i64,
    pub tokens_output: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TranscriptLine {
    pub time: String,
    pub role: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DesktopConfig {
    pub path: String,
    pub servers: Vec<McpServer>,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct McpLogErrors {
    pub server: String,
    pub lines: usize,
    pub sample: Vec<String>,
}

/// `D--Dev-repos-devcraft` to `D:\dev\...`. The slug scheme is lossy about
/// literal dashes, so a `cwd` line in the file always wins; this is the
/// fallback. Returns an empty string when the slug has no drive prefix.
pub fn slug_to_dir(slug: &str) -> String {
    let bytes = slug.as_bytes();
    if bytes.len() < 4 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b'-' || bytes[2] != b'-' {
        return String::new();
    }
    let mut out = String::with_capacity(slug.len() + 2);
    out.push(bytes[0] as char);
    out.push(':');
    out.push(std::path::MAIN_SEPARATOR);
    for c in slug[3..].chars() {
        if c == '-' {
            out.push(std::path::MAIN_SEPARATOR);
        } else {
            out.push(c);
        }
    }
    out
}

fn text_field(value: &serde_json::Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// Render one message's `content` (a string or an array of content blocks)
/// into display lines. Tool calls collapse to one line each.
fn content_lines(content: &serde_json::Value) -> Vec<(String, String)> {
    if let Some(text) = content.as_str() {
        if text.trim().is_empty() {
            return Vec::new();
        }
        return vec![("text".to_string(), text.to_string())];
    }
    let mut out = Vec::new();
    let blocks = match content.as_array() {
        Some(blocks) => blocks,
        None => return out,
    };
    for block in blocks {
        let kind = block.get("type").and_then(|t| t.as_str()).unwrap_or("");
        match kind {
            "text" => {
                let text = block.get("text").and_then(|t| t.as_str()).unwrap_or("");
                if !text.trim().is_empty() {
                    out.push(("text".to_string(), text.to_string()));
                }
            }
            "tool_use" => {
                let name = block.get("name").and_then(|n| n.as_str()).unwrap_or("tool");
                out.push(("tool".to_string(), format!("tool: {name}")));
            }
            _ => {}
        }
    }
    out
}

struct Scan {
    title: String,
    messages: i64,
    last_active: String,
    last_ms: i64,
    tokens_input: i64,
    tokens_output: i64,
    cwd: String,
    lines: Vec<TranscriptLine>,
}

impl Scan {
    fn empty() -> Self {
        Self {
            title: String::new(),
            messages: 0,
            last_active: String::new(),
            last_ms: 0,
            tokens_input: 0,
            tokens_output: 0,
            cwd: String::new(),
            lines: Vec::new(),
        }
    }
}

/// Stream one transcript. `want_lines` collects rendered lines for a drawer;
/// otherwise only the summary numbers are kept.
fn scan_file(path: &Path, want_lines: bool) -> Scan {
    let mut scan = Scan::empty();
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(_) => return scan,
    };
    for (index, line) in text.lines().enumerate() {
        if index >= LINE_CAP {
            break;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let value: serde_json::Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => continue,
        };
        // Session summaries (when present) make good titles.
        if value.get("type").and_then(|t| t.as_str()) == Some("summary") {
            if scan.title.is_empty() {
                scan.title = text_field(&value, "summary");
            }
            continue;
        }
        let role = value.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if role != "user" && role != "assistant" {
            continue;
        }
        scan.messages += 1;
        let stamp = text_field(&value, "timestamp");
        if !stamp.is_empty() {
            scan.last_active = stamp.clone();
            if let Ok(at) = chrono::DateTime::parse_from_rfc3339(&stamp) {
                scan.last_ms = at.timestamp_millis();
            }
        }
        if scan.cwd.is_empty() {
            scan.cwd = text_field(&value, "cwd");
        }
        let message = match value.get("message") {
            Some(m) => m,
            None => continue,
        };
        if role == "user" {
            if let Some(content) = message.get("content") {
                for (kind, text) in content_lines(content) {
                    if kind != "text" {
                        continue;
                    }
                    if scan.title.is_empty() {
                        scan.title = first_line(&text, 120);
                    }
                    if want_lines && scan.lines.len() < TRANSCRIPT_CAP {
                        scan.lines.push(TranscriptLine {
                            time: short_time(&stamp),
                            role: "you".to_string(),
                            text,
                        });
                    }
                    break;
                }
            }
            continue;
        }
        if let Some(usage) = message.get("usage") {
            scan.tokens_input += usage
                .get("input_tokens")
                .and_then(|n| n.as_i64())
                .unwrap_or(0)
                .max(0);
            scan.tokens_output += usage
                .get("output_tokens")
                .and_then(|n| n.as_i64())
                .unwrap_or(0)
                .max(0);
        }
        if let Some(content) = message.get("content") {
            for (kind, text) in content_lines(content) {
                if want_lines && scan.lines.len() < TRANSCRIPT_CAP {
                    scan.lines.push(TranscriptLine {
                        time: short_time(&stamp),
                        role: if kind == "tool" {
                            "tool".to_string()
                        } else {
                            "agent".to_string()
                        },
                        text,
                    });
                }
            }
        }
    }
    scan
}

pub(super) fn first_line(text: &str, max: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let cut: String = flat.chars().take(max).collect();
    format!("{cut}...")
}

/// `HH:MM` in local time from the UTC stamp in the file, like the other tabs.
fn short_time(stamp: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(stamp)
        .map(|at| at.with_timezone(&chrono::Local).format("%H:%M").to_string())
        .unwrap_or_default()
}

/// Sessions newest first. Only `*.jsonl` files directly inside a project slug
/// directory are sessions; anything nested (subagents) is skipped.
pub fn list_sessions(
    projects_dir: &Path,
    project: Option<&str>,
    limit: usize,
) -> Result<Vec<SessionRow>, String> {
    let entries = match std::fs::read_dir(projects_dir) {
        Ok(entries) => entries,
        Err(_) => return Err(format!("no Claude projects at {}", projects_dir.display())),
    };
    let want = project.map(str::trim).filter(|p| !p.is_empty());
    let mut rows = Vec::new();
    for entry in entries.flatten() {
        if rows.len() >= SESSION_CAP {
            break;
        }
        let slug_path = entry.path();
        if !slug_path.is_dir() {
            continue;
        }
        let slug = entry.file_name().to_string_lossy().into_owned();
        if let Some(w) = want {
            if !slug.contains(w) && slug_to_dir(&slug).find(w).is_none() {
                continue;
            }
        }
        let files = match std::fs::read_dir(&slug_path) {
            Ok(files) => files,
            Err(_) => continue,
        };
        for file in files.flatten() {
            if rows.len() >= SESSION_CAP {
                break;
            }
            let path = file.path();
            if !path.is_file() {
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let id = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            if id.is_empty() {
                continue;
            }
            let scan = scan_file(&path, false);
            if scan.messages == 0 {
                continue;
            }
            let directory = if scan.cwd.is_empty() {
                slug_to_dir(&slug)
            } else {
                scan.cwd
            };
            rows.push(SessionRow {
                id,
                project: slug.clone(),
                directory,
                title: scan.title,
                messages: scan.messages,
                last_active: scan.last_active,
                last_ms: scan.last_ms,
                tokens_input: scan.tokens_input,
                tokens_output: scan.tokens_output,
            });
        }
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.last_ms));
    rows.truncate(limit.min(SESSION_CAP));
    Ok(rows)
}

/// One transcript for the drawer, oldest first.
pub fn transcript(path: &Path, max: usize) -> Result<Vec<TranscriptLine>, String> {
    if !path.is_file() {
        return Err("no such transcript".into());
    }
    let mut scan = scan_file(path, true);
    scan.lines.truncate(max.min(TRANSCRIPT_CAP));
    Ok(scan.lines)
}

/// Session file for a drawer, by project slug and session id. The id must be
/// a plain file stem so no path escapes the projects dir.
pub fn session_file(projects_dir: &Path, project: &str, id: &str) -> Result<PathBuf, String> {
    if project.contains("..") || project.contains('/') || project.contains('\\') {
        return Err("no such session".into());
    }
    if id.trim().is_empty()
        || id.contains("..")
        || id.contains('/')
        || id.contains('\\')
        || id.contains(':')
    {
        return Err("no such session".into());
    }
    let root = projects_dir
        .canonicalize()
        .map_err(|_| "no such session".to_string())?;
    let path = root.join(project).join(format!("{id}.jsonl"));
    let canonical = path
        .canonicalize()
        .map_err(|_| "no such session".to_string())?;
    if !canonical.starts_with(&root) || !canonical.is_file() {
        return Err("no such session".into());
    }
    Ok(canonical)
}

/// Claude Desktop MCP servers: names and commands only, never `env`.
pub fn desktop_config(path: &Path) -> DesktopConfig {
    let display = path.display().to_string();
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(_) => {
            return DesktopConfig {
                path: display,
                servers: Vec::new(),
                count: 0,
            }
        }
    };
    let servers = mcp_config::parse_servers(&text);
    DesktopConfig {
        path: display,
        count: servers.len(),
        servers,
    }
}

fn is_error_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    [
        "error",
        "failed",
        "failure",
        "exception",
        "traceback",
        "enoent",
        "epipe",
        "econnrefused",
        "exited with",
        "crash",
    ]
    .iter()
    .any(|w| lower.contains(w))
}

/// Error counts per MCP server from a bounded tail of each
/// `mcp-server-*.log`. Newest files first; unreadable files are skipped.
pub fn log_errors(log_dir: &Path) -> Vec<McpLogErrors> {
    let entries = match std::fs::read_dir(log_dir) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if !name.starts_with("mcp-server-") || !name.ends_with(".log") {
            continue;
        }
        let when = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .unwrap_or(std::time::UNIX_EPOCH);
        files.push((when, path));
    }
    files.sort_by_key(|row| std::cmp::Reverse(row.0));
    let mut out = Vec::new();
    for (_, path) in files.into_iter().take(LOG_CAP) {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let server = name
            .strip_prefix("mcp-server-")
            .unwrap_or(&name)
            .to_string();
        let (lines, sample) = tail_errors(&path);
        if lines > 0 {
            out.push(McpLogErrors {
                server,
                lines,
                sample,
            });
        }
    }
    out.sort_by_key(|e| std::cmp::Reverse(e.lines));
    out
}

fn tail_errors(path: &Path) -> (usize, Vec<String>) {
    let mut file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return (0, Vec::new()),
    };
    let len = match file.metadata() {
        Ok(m) => m.len(),
        Err(_) => return (0, Vec::new()),
    };
    if len == 0 {
        return (0, Vec::new());
    }
    let start = len.saturating_sub(LOG_TAIL);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return (0, Vec::new());
    }
    let mut buf = Vec::new();
    if file.read_to_end(&mut buf).is_err() {
        return (0, Vec::new());
    }
    let text = String::from_utf8_lossy(&buf);
    let mut lines = 0usize;
    let mut sample = Vec::new();
    for line in text.lines() {
        // A partial first line (the seek cut one) still counts: it is text.
        if is_error_line(line) {
            lines += 1;
            if sample.len() < 3 {
                sample.push(line.chars().take(200).collect());
            }
        }
    }
    (lines, sample)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn projects() -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "devcraft-claude-{}-{}-{n}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let slug = dir.join("D--Dev-repos-demo");
        std::fs::create_dir_all(slug.join("ses1").join("subagents")).unwrap();
        // A sidechain transcript: never listed.
        std::fs::write(
            slug.join("ses1").join("subagents").join("agent-x.jsonl"),
            "{\"type\":\"user\",\"message\":{\"content\":\"side\"}}\n",
        )
        .unwrap();
        let main = serde_json::json!([
            {"parentUuid": null, "type": "user", "cwd": "C:\\fleet\\demo",
             "timestamp": "2026-12-12T10:00:00Z",
             "message": {"content": "Build the splat pipeline please"}},
            {"type": "assistant", "timestamp": "2026-12-12T10:01:00Z",
             "message": {"content": [{"type": "text", "text": "On it"},
                {"type": "tool_use", "name": "Write", "input": {}}],
                "usage": {"input_tokens": 100, "output_tokens": 20}}},
            "this line is broken",
            {"type": "queue-operation", "timestamp": "2026-12-12T10:02:00Z"},
        ]);
        let mut text = String::new();
        for entry in main.as_array().unwrap() {
            if entry.is_string() {
                text.push_str(entry.as_str().unwrap());
            } else {
                text.push_str(&serde_json::to_string(entry).unwrap());
            }
            text.push('\n');
        }
        std::fs::write(slug.join("ses1.jsonl"), &text).unwrap();
        dir
    }

    #[test]
    fn slug_decodes_drives() {
        assert_eq!(
            slug_to_dir("C--fleet-demo").replace('\\', "/"),
            "C:/fleet/demo"
        );
        assert_eq!(slug_to_dir(""), "");
        assert_eq!(slug_to_dir("nodrive"), "");
    }

    #[test]
    fn lists_main_sessions_not_sidechains() {
        let dir = projects();
        let rows = list_sessions(&dir, None, 50).unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.id, "ses1");
        assert_eq!(row.title, "Build the splat pipeline please");
        assert_eq!(row.messages, 2);
        assert_eq!(row.directory, "C:\\fleet\\demo");
        assert_eq!(row.tokens_input, 100);
        assert_eq!(row.tokens_output, 20);
        assert!(row.last_ms > 0);
        let filtered = list_sessions(&dir, Some("demo"), 50).unwrap();
        assert_eq!(filtered.len(), 1);
        assert!(list_sessions(&dir, Some("nope"), 50).unwrap().is_empty());
        assert!(list_sessions(&dir.join("missing"), None, 50).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn transcript_renders_tools_as_one_line() {
        let dir = projects();
        let path = session_file(&dir, "D--Dev-repos-demo", "ses1").unwrap();
        let lines = transcript(&path, 50).unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].role, "you");
        assert_eq!(lines[1].role, "agent");
        assert_eq!(
            lines[2],
            TranscriptLine {
                time: short_time("2026-12-12T10:01:00Z"),
                role: "tool".to_string(),
                text: "tool: Write".to_string(),
            }
        );
        assert!(session_file(&dir, "D--Dev-repos-demo", "../x").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn desktop_config_never_carries_secrets() {
        let dir = std::env::temp_dir().join(format!("devcraft-claude-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("cfg.json"),
            r#"{"mcpServers": {"x": {"command": "npx",
                "args": ["-y", "pkg"], "env": {"API_TOKEN": "live-marker"}}}}"#,
        )
        .unwrap();
        let cfg = desktop_config(&dir.join("cfg.json"));
        assert_eq!(cfg.count, 1);
        assert_eq!(cfg.servers[0].command, "npx");
        let dumped = serde_json::to_string(&cfg).unwrap();
        assert!(!dumped.contains("live-marker"));
        let missing = desktop_config(&dir.join("nope.json"));
        assert_eq!(missing.count, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn log_tails_count_errors_per_server() {
        let dir = std::env::temp_dir().join(format!("devcraft-claude-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("mcp-server-demo.log"),
            "2026-12-12 starting\n2026-12-12 Error: ECONNREFUSED 127.0.0.1\nall good\n",
        )
        .unwrap();
        std::fs::write(dir.join("other.txt"), "Error: ignored\n").unwrap();
        let errors = log_errors(&dir);
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].server, "demo");
        assert_eq!(errors[0].lines, 1);
        assert!(log_errors(&dir.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn transcript_times_are_local_like_the_other_tabs() {
        let at = chrono::DateTime::parse_from_rfc3339("2026-12-07T09:41:00Z").unwrap();
        let local = at.with_timezone(&chrono::Local).format("%H:%M").to_string();
        assert_eq!(short_time("2026-12-07T09:41:00.123Z"), local);
        assert_eq!(short_time("not a stamp"), "");
        assert_eq!(short_time("2026-12-07T\u{e9}\u{e9}\u{e9}\u{e9}"), "");
    }
}
