//! The MCP matrix: every MCP server against the five client configs, with
//! drift findings. Read-only; configs are parsed for names, commands, URLs
//! and flags, never for credentials (see `mcp_config`).
//!
//! Clients: OpenCode (`mcp` is the server map itself, entries carry
//! `type: local|remote`, `command` as a string or an array, `url`, and
//! `enabled`), Antigravity IDE and CLI, Claude Desktop and Cursor (all
//! `{"mcpServers": {...}}` with `command`, `url`, `disabled`).

use super::mcp_config;
use serde::{Deserialize, Serialize};

/// One client column of the matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Client {
    OpenCode,
    AntigravityIde,
    AntigravityCli,
    Claude,
    Cursor,
}

impl Client {
    pub const ALL: [Client; 5] = [
        Client::OpenCode,
        Client::AntigravityIde,
        Client::AntigravityCli,
        Client::Claude,
        Client::Cursor,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Client::OpenCode => "opencode",
            Client::AntigravityIde => "antigravity ide",
            Client::AntigravityCli => "antigravity cli",
            Client::Claude => "claude desktop",
            Client::Cursor => "cursor",
        }
    }
}

/// One normalized server entry from one client config.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServerEntry {
    pub server: String,
    pub client: String,
    pub command: String,
    pub url: String,
    pub disabled: bool,
    pub missing_exe: bool,
}

/// One matrix row: a server across the five clients.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServerRow {
    pub server: String,
    pub in_registry: bool,
    pub cells: Vec<ServerEntry>,
    pub drift: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Matrix {
    pub servers: Vec<String>,
    pub rows: Vec<ServerRow>,
    pub findings: Vec<String>,
    pub registry_servers: usize,
}

/// Parse one client config into normalized entries. Unknown shapes read as
/// empty; a hand-edited config is data, not a contract.
pub fn parse_client(client: Client, text: &str) -> Vec<ServerEntry> {
    let value: serde_json::Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    match client {
        Client::OpenCode => parse_opencode(&value),
        _ => parse_standard(text),
    }
    .into_iter()
    .map(|mut entry| {
        entry.client = client.label().to_string();
        entry.missing_exe = missing_executable(&entry.command);
        entry
    })
    .collect()
}

/// OpenCode: `mcp` is the map, or holds a `servers`/`mcpServers` map.
fn parse_opencode(value: &serde_json::Value) -> Vec<ServerEntry> {
    let mcp = match value.get("mcp") {
        Some(mcp) => mcp,
        None => return Vec::new(),
    };
    let map = mcp
        .get("servers")
        .or_else(|| mcp.get("mcpServers"))
        .unwrap_or(mcp);
    let map = match map.as_object() {
        Some(map) => map,
        None => return Vec::new(),
    };
    let mut out = Vec::new();
    for (name, entry) in map {
        if !entry.is_object() {
            continue;
        }
        let command = match entry.get("command") {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Array(items)) => items
                .iter()
                .filter_map(|i| i.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            _ => String::new(),
        };
        // `enabled: false` disables; a missing flag means enabled.
        let disabled = !entry
            .get("enabled")
            .and_then(|e| e.as_bool())
            .unwrap_or(true);
        let url = entry
            .get("url")
            .and_then(|u| u.as_str())
            .unwrap_or("")
            .to_string();
        // Skip non-server keys if the map ever carries them: an entry with
        // neither command nor url is not a server.
        if command.is_empty() && url.is_empty() {
            continue;
        }
        out.push(ServerEntry {
            server: name.clone(),
            client: String::new(),
            command,
            url,
            disabled,
            missing_exe: false,
        });
    }
    out.sort_by(|a, b| a.server.cmp(&b.server));
    out
}

/// `{"mcpServers": {...}}`: names and commands only, never `env`.
fn parse_standard(text: &str) -> Vec<ServerEntry> {
    mcp_config::parse_servers(text)
        .into_iter()
        .map(|server| ServerEntry {
            server: server.name,
            client: String::new(),
            command: server.command,
            url: String::new(),
            disabled: server.disabled,
            missing_exe: false,
        })
        .collect()
}

/// True when the command names a local executable that is not there. Bare
/// tool names (`uv`, `npx`) resolve through PATH; remote entries (empty
/// command) are never missing.
fn missing_executable(command: &str) -> bool {
    let argv0 = match first_token(command) {
        Some(token) => token,
        None => return false,
    };
    // A URL or a scheme is not a local executable.
    if argv0.contains("://") {
        return false;
    }
    let looks_like_path = argv0.contains('/') || argv0.contains('\\') || argv0.contains('.');
    if !looks_like_path {
        return on_path(argv0);
    }
    let path = std::path::Path::new(argv0);
    if path.is_file() {
        return false;
    }
    if path.extension().is_none() {
        let with_exe = format!("{argv0}.exe");
        if std::path::Path::new(&with_exe).is_file() {
            return false;
        }
    }
    true
}

/// First whitespace-separated token, minus surrounding quotes.
fn first_token(command: &str) -> Option<&str> {
    let token = command.split_whitespace().next()?;
    Some(token.trim_matches(|c| c == '"' || c == '\''))
}

/// False when a bare tool name resolves through PATH.
fn on_path(name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    let Ok(path_var) = std::env::var("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return false;
        }
        if candidate.extension().is_none() {
            for ext in ["exe", "cmd", "bat", "com"] {
                if dir.join(format!("{name}.{ext}")).is_file() {
                    return false;
                }
            }
        }
    }
    true
}

/// Registry server names from `fleet-registry.json` (`fleet: [{id|name}]`).
/// A missing or broken registry reads as empty.
pub fn registry_names(text: &str) -> Vec<String> {
    let value: serde_json::Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let fleet = match value.get("fleet").and_then(|f| f.as_array()) {
        Some(fleet) => fleet,
        None => return Vec::new(),
    };
    let mut names = Vec::new();
    for entry in fleet {
        if let Some(name) = entry
            .get("id")
            .or_else(|| entry.get("name"))
            .and_then(|n| n.as_str())
        {
            if !name.trim().is_empty() {
                names.push(name.to_string());
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

/// Assemble the matrix: registry names plus anything configured anywhere.
/// Findings name command/URL drift between clients and missing executables.
pub fn build(clients: Vec<(Client, Vec<ServerEntry>)>, registry: &[String]) -> Matrix {
    use std::collections::{BTreeMap, BTreeSet};
    let mut names = BTreeSet::new();
    for name in registry {
        names.insert(name.clone());
    }
    for (_, entries) in &clients {
        for entry in entries {
            names.insert(entry.server.clone());
        }
    }
    let mut by_server: BTreeMap<String, Vec<ServerEntry>> = BTreeMap::new();
    for (client, entries) in &clients {
        for entry in entries {
            let mut entry = entry.clone();
            entry.client = client.label().to_string();
            by_server
                .entry(entry.server.clone())
                .or_default()
                .push(entry);
        }
    }
    // One row per client, in client order, so the grid columns stay put.
    let mut rows = Vec::new();
    let mut findings = Vec::new();
    for server in &names {
        let mut cells = Vec::new();
        for client in Client::ALL {
            let label = client.label();
            if let Some(entry) = by_server
                .get(server)
                .and_then(|entries| entries.iter().find(|e| e.client == label))
            {
                cells.push(entry.clone());
            } else {
                cells.push(ServerEntry {
                    server: server.clone(),
                    client: label.to_string(),
                    command: String::new(),
                    url: String::new(),
                    disabled: false,
                    missing_exe: false,
                });
            }
        }
        let present: Vec<&ServerEntry> = cells
            .iter()
            .filter(|c| !c.command.is_empty() || !c.url.is_empty())
            .collect();
        let mut drift = false;
        if present.len() > 1 {
            let first = present[0];
            if present[1..]
                .iter()
                .any(|c| c.command != first.command || c.url != first.url)
            {
                drift = true;
                findings.push(format!(
                    "{server}: the command or URL differs between clients"
                ));
            }
        }
        for cell in present {
            if cell.missing_exe {
                drift = true;
                findings.push(format!(
                    "{}: executable not found ({}, {})",
                    server,
                    cell.client,
                    cell.command
                        .split_whitespace()
                        .next()
                        .unwrap_or(&cell.command)
                ));
            }
        }
        rows.push(ServerRow {
            server: server.clone(),
            in_registry: registry.iter().any(|n| n == server),
            cells,
            drift,
        });
    }
    Matrix {
        servers: names.into_iter().collect(),
        rows,
        findings,
        registry_servers: registry.len(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const OPENCODE: &str = r#"{"mcp": {
        "a": {"type": "local", "command": ["uv", "run", "x"], "enabled": true},
        "b": {"type": "remote", "url": "http://127.0.0.1:1/mcp", "enabled": true},
        "c": {"type": "local", "command": "gone-missing-exe --flag"},
        "note": "not a server"
    }}"#;

    const STANDARD: &str = r#"{"mcpServers": {
        "a": {"command": "uv", "args": ["run", "x"], "env": {"K": "live-secret"}},
        "b": {"command": "uv", "disabled": true}
    }}"#;

    #[test]
    fn opencode_map_and_remote_entries() {
        let entries = parse_client(Client::OpenCode, OPENCODE);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].command, "uv run x");
        assert!(!entries[0].disabled);
        assert_eq!(entries[1].url, "http://127.0.0.1:1/mcp");
        assert!(!entries[2].disabled);
        // Not an executable path: a bare name goes through PATH.
        assert!(!entries[0].missing_exe);
    }

    #[test]
    fn standard_configs_ignore_secrets() {
        let entries = parse_client(Client::Claude, STANDARD);
        assert_eq!(entries.len(), 2);
        assert!(entries[1].disabled);
        let dumped = serde_json::to_string(&entries).unwrap();
        assert!(!dumped.contains("live-secret"));
        assert!(parse_client(Client::Cursor, "broken").is_empty());
    }

    #[test]
    fn matrix_flags_drift_and_missing_paths() {
        let open = parse_client(Client::OpenCode, OPENCODE);
        let claude = parse_client(
            Client::Claude,
            r#"{"mcpServers": {"a": {"command": "other-x"}}}"#,
        );
        let matrix = build(
            vec![(Client::OpenCode, open), (Client::Claude, claude)],
            &["a".to_string()],
        );
        let row = matrix.rows.iter().find(|r| r.server == "a").unwrap();
        assert!(row.drift);
        assert!(row.in_registry);
        assert!(matrix.findings.iter().any(|f| f.contains("differs")));
        let missing = matrix.rows.iter().find(|r| r.server == "c").unwrap();
        assert!(!missing.in_registry);
        assert!(matrix.findings.iter().any(|f| f.contains("not found")));
    }

    #[test]
    fn registry_reads_ids() {
        let names = registry_names(r#"{"fleet": [{"id": "a"}, {"name": "b"}, {}]}"#);
        assert_eq!(names, vec!["a".to_string(), "b".to_string()]);
        assert!(registry_names("broken").is_empty());
    }

    #[test]
    fn empty_configs_read_as_empty() {
        assert!(parse_client(Client::OpenCode, "").is_empty());
        assert!(parse_client(Client::Claude, "").is_empty());
    }
}
