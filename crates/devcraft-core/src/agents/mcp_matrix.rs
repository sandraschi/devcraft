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
use std::path::Path;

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

/// The five client configs, parsed. A missing file reads as no servers.
pub fn read_clients(paths: &super::AgentPaths) -> Vec<(Client, Vec<ServerEntry>)> {
    [
        (Client::OpenCode, paths.opencode_config.clone()),
        (Client::AntigravityIde, paths.agy_mcp_config()),
        (Client::AntigravityCli, paths.agy_cli_mcp_config.clone()),
        (Client::Claude, paths.claude_desktop_config.clone()),
        (Client::Cursor, paths.cursor_mcp.clone()),
    ]
    .into_iter()
    .map(|(client, path)| {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        (client, parse_client(client, &text))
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

/// Parse a client name as the tab and the tools spell it (`opencode`,
/// `antigravity-ide`, `antigravity-cli`, `claude`, `claude desktop`,
/// `cursor`; hyphens and spaces are equivalent, case does not matter).
pub fn parse_client_name(name: &str) -> Option<Client> {
    let norm = name.trim().to_ascii_lowercase().replace('-', " ");
    match norm.as_str() {
        "opencode" => Some(Client::OpenCode),
        "antigravity ide" | "antigravity" => Some(Client::AntigravityIde),
        "antigravity cli" => Some(Client::AntigravityCli),
        "claude" | "claude desktop" => Some(Client::Claude),
        "cursor" => Some(Client::Cursor),
        _ => None,
    }
}

/// Split a command line the way a shell would (double or single quotes
/// group), for writing OpenCode's `command` arrays.
fn split_argv(command: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for c in command.chars() {
        match (quote, c) {
            (None, '"') | (None, '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, c) if c.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Render one normalized entry in a client's own shape (no `client` field,
/// never `env` or full argument lists from elsewhere: only what the entry
/// carries).
pub fn render_entry(client: Client, entry: &ServerEntry) -> serde_json::Value {
    let mut map = serde_json::Map::new();
    match client {
        Client::OpenCode => {
            if entry.url.is_empty() {
                map.insert("type".to_string(), "local".into());
                let argv: Vec<serde_json::Value> = split_argv(&entry.command)
                    .into_iter()
                    .map(serde_json::Value::String)
                    .collect();
                map.insert("command".to_string(), serde_json::Value::Array(argv));
            } else {
                map.insert("type".to_string(), "remote".into());
                map.insert(
                    "url".to_string(),
                    serde_json::Value::String(entry.url.clone()),
                );
            }
            map.insert(
                "enabled".to_string(),
                serde_json::Value::Bool(!entry.disabled),
            );
        }
        _ => {
            if !entry.command.is_empty() {
                map.insert(
                    "command".to_string(),
                    serde_json::Value::String(entry.command.clone()),
                );
            }
            if !entry.url.is_empty() {
                map.insert(
                    "url".to_string(),
                    serde_json::Value::String(entry.url.clone()),
                );
            }
            map.insert(
                "disabled".to_string(),
                serde_json::Value::Bool(entry.disabled),
            );
        }
    }
    serde_json::Value::Object(map)
}

/// Navigate (creating) to the server map inside a client doc. OpenCode keeps
/// its servers directly under `mcp` (or `mcp.servers`); the other four use
/// a top-level `mcpServers` object.
fn server_map_mut(
    client: Client,
    doc: &mut serde_json::Value,
) -> Result<&mut serde_json::Map<String, serde_json::Value>, String> {
    let obj = doc
        .as_object_mut()
        .ok_or_else(|| "the config is not a JSON object".to_string())?;
    match client {
        Client::OpenCode => {
            let mcp = obj
                .entry("mcp")
                .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
            let mcp_obj = mcp
                .as_object_mut()
                .ok_or_else(|| "the opencode mcp section is not an object".to_string())?;
            for key in ["servers", "mcpServers"] {
                if mcp_obj.contains_key(key) {
                    return mcp_obj
                        .get_mut(key)
                        .and_then(|v| v.as_object_mut())
                        .ok_or_else(|| format!("the opencode mcp.{key} section is not an object"));
                }
            }
            Ok(mcp_obj)
        }
        _ => {
            let servers = obj
                .entry("mcpServers")
                .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
            servers
                .as_object_mut()
                .ok_or_else(|| "the mcpServers section is not an object".to_string())
        }
    }
}

/// The before/after for copying one server: `before` is `Null` when the
/// target does not configure it yet. Nothing is written.
pub fn copy_preview(
    from_text: &str,
    from: Client,
    to_text: &str,
    to: Client,
    server: &str,
) -> Result<(serde_json::Value, serde_json::Value), String> {
    let found: Vec<ServerEntry> = parse_client(from, from_text)
        .into_iter()
        .filter(|e| e.server == server)
        .collect();
    let entry = found
        .into_iter()
        .next()
        .ok_or_else(|| format!("{server} is not configured in {}", from.label()))?;
    let mut to_doc: serde_json::Value = serde_json::from_str(to_text)
        .unwrap_or_else(|_| serde_json::Value::Object(Default::default()));
    let before = server_map_mut(to, &mut to_doc)
        .ok()
        .and_then(|map| map.get(server).cloned())
        .unwrap_or(serde_json::Value::Null);
    let after = render_entry(to, &entry);
    Ok((before, after))
}

/// Backup a client file beside itself (`<name>.json.<stamp>.bak`) and write
/// the new text through a temp file and a rename. Returns the backup path.
pub fn backup_and_write(path: &Path, text: &str) -> Result<String, String> {
    let stamp = chrono::Utc::now().format("%Y%m%d_%H%M%S").to_string();
    let backup = if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        path.with_file_name(format!("{name}.{stamp}.bak"))
    } else {
        return Err("not a file path".into());
    };
    if path.is_file() {
        std::fs::copy(path, &backup).map_err(|e| e.to_string())?;
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(backup.display().to_string())
}

/// Copy one server's rendered entry into the target doc text.
pub fn copy_apply(
    to_text: &str,
    to: Client,
    server: &str,
    rendered: &serde_json::Value,
) -> Result<String, String> {
    let mut to_doc: serde_json::Value = serde_json::from_str(to_text)
        .unwrap_or_else(|_| serde_json::Value::Object(Default::default()));
    if !to_doc.is_object() {
        return Err("the target config is not a JSON object".into());
    }
    server_map_mut(to, &mut to_doc)?.insert(server.to_string(), rendered.clone());
    serde_json::to_string_pretty(&to_doc).map_err(|e| e.to_string())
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
        // A bare name goes through PATH. `uv` is not on every CI runner, so the
        // positive case uses a shell that is, and the fixture's unknown name
        // must come out missing.
        assert!(!missing_executable(if cfg!(windows) {
            "cmd"
        } else {
            "sh"
        }));
        assert!(entries[2].missing_exe);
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
    fn client_names_parse_loosely() {
        assert_eq!(parse_client_name("opencode"), Some(Client::OpenCode));
        assert_eq!(parse_client_name("Claude Desktop"), Some(Client::Claude));
        assert_eq!(
            parse_client_name("antigravity-cli"),
            Some(Client::AntigravityCli)
        );
        assert_eq!(parse_client_name("nope"), None);
    }

    #[test]
    fn renders_match_each_client_shape() {
        let entry = ServerEntry {
            server: "x".into(),
            client: String::new(),
            command: "uv run x".into(),
            url: String::new(),
            disabled: false,
            missing_exe: false,
        };
        let oc = render_entry(Client::OpenCode, &entry);
        assert_eq!(oc["type"], "local");
        assert_eq!(oc["command"][1], "run");
        assert_eq!(oc["enabled"], true);
        let remote = ServerEntry {
            url: "http://127.0.0.1:1/mcp".into(),
            command: String::new(),
            ..entry.clone()
        };
        assert_eq!(render_entry(Client::OpenCode, &remote)["type"], "remote");
        let claude = render_entry(Client::Claude, &entry);
        assert_eq!(claude["command"], "uv run x");
        assert_eq!(claude["disabled"], false);
        assert!(claude.get("env").is_none());
    }

    #[test]
    fn copy_preview_then_apply() {
        let from =
            r#"{"mcp": {"x": {"type": "local", "command": ["uv", "run", "x"], "enabled": true}}}"#;
        let (before, after) = copy_preview(
            from,
            Client::OpenCode,
            r#"{"mcpServers": {}}"#,
            Client::Cursor,
            "x",
        )
        .unwrap();
        assert!(before.is_null());
        assert_eq!(after["command"], "uv run x");
        let applied = copy_apply(r#"{"mcpServers": {}}"#, Client::Cursor, "x", &after).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&applied).unwrap();
        assert_eq!(doc["mcpServers"]["x"]["command"], "uv run x");
        // Overwriting shows the before value.
        let (before, _) =
            copy_preview(from, Client::OpenCode, &applied, Client::Cursor, "x").unwrap();
        assert_eq!(before["command"], "uv run x");
        assert!(copy_preview(from, Client::OpenCode, "{}", Client::Cursor, "missing").is_err());
    }

    #[test]
    fn empty_configs_read_as_empty() {
        assert!(parse_client(Client::OpenCode, "").is_empty());
        assert!(parse_client(Client::Claude, "").is_empty());
    }
}
