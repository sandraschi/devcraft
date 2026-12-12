//! Cursor MCP servers and the cursor-mcp inter-agent inbox, read-only.
//!
//! Cursor spend and cloud agents need an API key (plan decision D3a: out of
//! scope), so this tab shows local configuration only. The inbox directory
//! often does not exist; that is an empty inbox, not an error.

use super::mcp_config::{self, McpServer};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Files read per call; the inbox holds a handful of JSON files.
const INBOX_CAP: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CursorConfig {
    pub path: String,
    pub servers: Vec<McpServer>,
    pub count: usize,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct InboxMsg {
    pub file: String,
    pub title: String,
    pub body: String,
    pub from: String,
    /// File modification time as RFC 3339, empty when unreadable.
    pub modified: String,
}

/// Cursor MCP servers: names and commands only, never `env` (see
/// `mcp_config`).
pub fn config(path: &Path) -> CursorConfig {
    let display = path.display().to_string();
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let servers = mcp_config::parse_servers(&text);
            CursorConfig {
                path: display,
                count: servers.len(),
                servers,
                note: String::new(),
            }
        }
        Err(_) => CursorConfig {
            path: display,
            servers: Vec::new(),
            count: 0,
            note: "no Cursor MCP config".into(),
        },
    }
}

fn first_text(value: &serde_json::Value, keys: &[&str]) -> String {
    for key in keys {
        if let Some(text) = value.get(key).and_then(|v| v.as_str()) {
            if !text.trim().is_empty() {
                return text.to_string();
            }
        }
    }
    String::new()
}

/// The inbox is a folder of small JSON files. Missing folder or unreadable
/// files read as an empty inbox.
pub fn inbox(dir: &Path) -> Vec<InboxMsg> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        if out.len() >= INBOX_CAP {
            break;
        }
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(_) => continue,
        };
        let value: serde_json::Value = match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let modified = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339())
            .unwrap_or_default();
        let body = first_text(&value, &["body", "content", "message", "text"]);
        let title = first_text(&value, &["title", "subject"]);
        let title = if title.is_empty() {
            super::claude::first_line(&body, 80)
        } else {
            title
        };
        out.push(InboxMsg {
            file: entry.file_name().to_string_lossy().into_owned(),
            title,
            body,
            from: first_text(&value, &["from", "sender", "author"]),
            modified,
        });
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn config_lists_servers_without_secrets() {
        let dir = std::env::temp_dir().join(format!("devcraft-cursor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("mcp.json"),
            r#"{"mcpServers": {"a": {"command": "uv", "env": {"K": "marker"}}}}"#,
        )
        .unwrap();
        let cfg = config(&dir.join("mcp.json"));
        assert_eq!(cfg.count, 1);
        assert!(!serde_json::to_string(&cfg).unwrap().contains("marker"));
        assert!(!config(&dir.join("missing.json")).note.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn inbox_reads_loosely_and_missing_is_empty() {
        let dir = std::env::temp_dir().join(format!("devcraft-inbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let inbox_dir = dir.join("inbox");
        std::fs::create_dir_all(&inbox_dir).unwrap();
        std::fs::write(
            inbox_dir.join("one.json"),
            r#"{"from": "agy", "subject": "Hi", "body": "hello there"}"#,
        )
        .unwrap();
        std::fs::write(inbox_dir.join("broken.json"), "{oops").unwrap();
        std::fs::write(inbox_dir.join("notes.txt"), "skip").unwrap();
        let msgs = inbox(&inbox_dir);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].from, "agy");
        assert_eq!(msgs[0].title, "Hi");
        assert!(inbox(&dir.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
