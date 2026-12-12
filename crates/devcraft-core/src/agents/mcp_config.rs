//! One shared reader for MCP client configs (Antigravity, Claude Desktop,
//! Cursor): server names, their command and whether they are disabled.
//!
//! Credentials are never returned: `env` values and full argument lists stay
//! out of every struct here, so a key pasted into an `env` block or an
//! argument can never reach the window, a tool answer or a log.

use serde::{Deserialize, Serialize};

/// One configured MCP server. No arguments, no environment: names and the
/// command are enough to say what is configured and what is missing.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct McpServer {
    pub name: String,
    pub command: String,
    pub disabled: bool,
}

/// Parse `{"mcpServers": {"name": {"command": ..., "disabled": ...}}}`.
/// Unknown shapes give an empty list, never an error: a hand-edited config is
/// data, not a contract.
pub fn parse_servers(text: &str) -> Vec<McpServer> {
    let value: serde_json::Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let servers = match value.get("mcpServers").and_then(|v| v.as_object()) {
        Some(map) => map,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    for (name, entry) in servers {
        let command = entry
            .get("command")
            .and_then(|c| c.as_str())
            .unwrap_or("")
            .to_string();
        let disabled = entry
            .get("disabled")
            .and_then(|d| d.as_bool())
            .unwrap_or(false);
        out.push(McpServer {
            name: name.clone(),
            command,
            disabled,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn servers_name_command_and_flag() {
        let servers = parse_servers(
            r#"{"mcpServers": {
                "b": {"command": "uv", "disabled": true},
                "a": {"command": "npx"}
            }}"#,
        );
        assert_eq!(servers.len(), 2);
        assert_eq!(servers[0].name, "a");
        assert!(!servers[0].disabled);
        assert_eq!(servers[1].command, "uv");
        assert!(servers[1].disabled);
    }

    #[test]
    fn secrets_never_leave_the_parser() {
        let servers = parse_servers(
            r#"{"mcpServers": {"x": {
                "command": "npx", "args": ["-y", "pkg"],
                "env": {"API_TOKEN": "live-secret-marker", "OTHER": "shh"}
            }}}"#,
        );
        assert_eq!(servers.len(), 1);
        let dumped = serde_json::to_string(&servers).unwrap();
        assert!(!dumped.contains("live-secret-marker"));
        assert!(!dumped.contains("API_TOKEN"));
        assert!(!dumped.contains("\"env\""));
        assert!(!dumped.contains("\"args\""));
    }

    #[test]
    fn broken_or_bare_configs_read_as_empty() {
        assert!(parse_servers("not json").is_empty());
        assert!(parse_servers(r#"{"other": {}}"#).is_empty());
        assert!(parse_servers(r#"{"mcpServers": []}"#).is_empty());
    }
}
