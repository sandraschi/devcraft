//! DevCraft MCP host built on `craft_biz::mcp` + `craft_mcp_connect`.
//!
//! Replaces the legacy hand-rolled JSON-RPC stdio loop with:
//! - Full MCP `2026-07-28`..`2024-11-05` negotiation, `instructions`, `ping`,
//!   bounded framing, BOM guard, and `notifications/cancelled`.
//! - Real MCP tool `annotations` on all 92 tools (wired from `tool_read_only`).
//! - Compact Core mode (`--compact`: 11 tools with `find_commands`,
//!   `describe_command`, `call_command`, `batch`) vs Full mode (default / `--all-tools`).
//! - `resources/list` (`skill://`, SEP-1865 `ui://devcraft/dashboard.html`,
//!   `devcraft://status`), `resources/templates/list` (`devcraft://skill/{name}`,
//!   `devcraft://repo/{name}`), `resources/subscribe` + revision tracking,
//!   workflow `prompts`, and `completion/complete`.
//! - Loopback Streamable HTTP (`--http`) and authenticated Auto/Bridged/Headless
//!   live GUI bridging (`craft-mcp-connect`).

use crate::{mcp_app, mcp_guard, open_cockpit, workspace_root};
use craft_biz::confine::Confinement;
use craft_biz::mcp::{
    annotate_tool, CompletionRef, ParamCheck, Server, ServerOptions, ToolEffect, ToolHost,
    ToolMode, ToolOutput,
};
use craft_mcp_connect::bridge::{ConnectMode, LiveBridge};
use craft_mcp_connect::http::{resolve_token, spawn_http, HttpConfig};
use craft_mcp_connect::{default_control_dir, parse_loopback_addr};
use devcraft_core::backup::BackupEngine;
use devcraft_core::cockpit::{tool_read_only, tool_specs};
use devcraft_core::fleet::FleetScanner;
use devcraft_core::meta::MetaMcpDepot;
use devcraft_core::ports::PortSentinel;
use devcraft_core::sandbox::ContainerSandbox;
use devcraft_core::services::ServiceSentinel;
use devcraft_core::{skills, APP_VERSION};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Runtime options for launching DevCraft's MCP server (stdio or Streamable HTTP).
#[derive(Debug, Clone, Default)]
pub struct McpRunConfig {
    pub compact: bool,
    pub all_tools: bool,
    pub structured: bool,
    pub param_check: ParamCheck,
    pub allow_paths: Vec<PathBuf>,
    pub require_allow_path: bool,
    pub headless: bool,
    pub connect: Option<String>,
    pub control_token: Option<String>,
    pub http_bind: Option<String>,
    pub http_info_file: Option<PathBuf>,
    pub http_token_file: Option<PathBuf>,
}

/// DevCraft [`ToolHost`] implementation shared by stdio, Streamable HTTP, and live bridge.
pub struct DevCraftHost {
    confinement: Confinement,
    revision: u64,
}

impl DevCraftHost {
    pub fn new(confinement: Confinement) -> Self {
        Self {
            confinement,
            revision: 0,
        }
    }

    /// The arguments with their paths checked and resolved, see [`mcp_guard::lock`].
    fn locked(&self, name: &str, args: &Value) -> Result<Value, String> {
        if self.confinement.0.is_none() {
            return Ok(args.clone());
        }
        let tools = annotated_tools();
        let schema = tools
            .iter()
            .find(|t| t["name"] == name)
            .map(|t| &t["inputSchema"]);
        mcp_guard::lock(&self.confinement, &workspace_root(), name, args, schema)
    }

    fn legacy_effect(name: &str) -> ToolEffect {
        match name {
            "devcraft_audit_fleet"
            | "devcraft_audit_ports"
            | "devcraft_discover_tools"
            | mcp_app::TOOL_NAME => ToolEffect::ReadOnly,
            "devcraft_checkpoint_worktree"
            | "devcraft_sandbox_run"
            | "devcraft_restart_service"
            | "devcraft_restart"
            | "devcraft_nssm_control"
            | "devcraft_nssm_install"
            | "devcraft_nssm_edit"
            | "devcraft_nssm_remove"
            | "devcraft_craft_start"
            | "devcraft_craft_smoke"
            | "devcraft_kill_stale_processes"
            | "devcraft_focus"
            | "devcraft_opencode_session_update"
            | "devcraft_agy_skill_install"
            | "devcraft_agy_skill_delete"
            | "devcraft_mcp_copy_server"
            | "devcraft_export" => ToolEffect::Files,
            other if tool_read_only(other) => ToolEffect::ReadOnly,
            other
                if other.contains("delete")
                    || other.contains("clear")
                    || other.contains("kill")
                    || other.contains("release_all") =>
            {
                ToolEffect::Replaces
            }
            other
                if other.contains("restart")
                    || other.contains("sandbox")
                    || other.contains("checkpoint")
                    || other.contains("build")
                    || other.contains("open")
                    || other.contains("reveal") =>
            {
                ToolEffect::Files
            }
            _ => ToolEffect::Edits,
        }
    }

    /// Run a tool. The flag says whether the answer is a failure; the answer keeps its details.
    fn run_tool(&mut self, name: &str, args: &Value) -> Result<(Value, bool), String> {
        let args = &self.locked(name, args)?;
        let result: Result<Value, String> = match name {
            "devcraft_audit_fleet" => {
                let root = args.get("root").and_then(Value::as_str).map(str::trim);
                let target = match root {
                    Some(r) if r != ".." && !r.is_empty() => PathBuf::from(r),
                    _ => workspace_root(),
                };
                if !target.is_dir() {
                    return Err(format!("{} is not a folder", target.display()));
                }
                Ok(json!(FleetScanner::scan_workspace(&target)))
            }
            "devcraft_checkpoint_worktree" => {
                let tag = args
                    .get("tag")
                    .and_then(Value::as_str)
                    .unwrap_or("agent-checkpoint");
                let desc = args
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let files: Vec<PathBuf> = mcp_guard::file_list(args)?
                    .into_iter()
                    .map(PathBuf::from)
                    .collect();
                // The ledger that `devcraft_snapshots` lists, wherever this server was started.
                BackupEngine::create_snapshot(&workspace_root(), &files, tag, desc).map(|rec| {
                    let not_saved: Vec<&PathBuf> = files.iter().filter(|f| !f.is_file()).collect();
                    let mut value = json!(rec);
                    if !not_saved.is_empty() {
                        value["not_saved"] = json!(not_saved);
                    }
                    value
                })
            }
            "devcraft_audit_ports" => Ok(json!(PortSentinel::audit_ports(&workspace_root()))),
            "devcraft_sandbox_run" => {
                let confirmed = matches!(args.get("confirm"), Some(Value::Bool(true)))
                    || args
                        .get("confirm")
                        .and_then(Value::as_str)
                        .is_some_and(|s| s.eq_ignore_ascii_case("true"));
                if !confirmed {
                    return Err("confirm=true is required to run a sandbox command".into());
                }
                let repo_str = args.get("repo").and_then(Value::as_str).unwrap_or(".");
                // Without Docker the command runs on this PC and can reach every file.
                if self.confinement.0.is_some() && !ContainerSandbox::is_docker_available() {
                    return Err(
                        "refused: Docker is not running, so the command would run outside a sandbox, and this server is locked to folders"
                            .into(),
                    );
                }
                let cmd = args
                    .get("command")
                    .and_then(Value::as_str)
                    .unwrap_or("cargo check");
                let image = args.get("image").and_then(Value::as_str);
                ContainerSandbox::execute(Path::new(repo_str), image, cmd).map(|res| json!(res))
            }
            "devcraft_restart_service" => {
                let sname = args
                    .get("service_name")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let port = match args.get("expected_port") {
                    None | Some(Value::Null) => None,
                    Some(v) => {
                        let raw = v.as_u64().ok_or_else(|| {
                            "expected_port must be an integer 1..=65535".to_string()
                        })?;
                        let p = u16::try_from(raw)
                            .ok()
                            .filter(|&p| p > 0)
                            .ok_or_else(|| format!("expected_port {raw} out of range 1..=65535"))?;
                        Some(p)
                    }
                };
                Ok(json!(ServiceSentinel::restart_service_safely(sname, port)))
            }
            "devcraft_discover_tools" => {
                let q = args.get("query").and_then(Value::as_str);
                Ok(json!(MetaMcpDepot::discover_servers(&workspace_root(), q)))
            }
            other => {
                let mut pit = open_cockpit()?;
                pit.call(other, args)
            }
        };

        if result.is_ok() && !matches!(Self::legacy_effect(name), ToolEffect::ReadOnly) {
            self.revision = self.revision.saturating_add(1);
        }
        result.map(|mut value| {
            mcp_guard::trim(&self.confinement, name, &mut value);
            let failed = mcp_guard::failed(name, args, &value);
            (value, failed)
        })
    }

    /// The interactive dashboard. The flag says whether the cockpit could not be read.
    fn run_dashboard(&self, args: &Value) -> Result<(Value, bool), String> {
        let args = self.locked(mcp_app::TOOL_NAME, args)?;
        let mut pit = open_cockpit().map_err(|e| format!("DevCraft error: {e}"))?;
        let raw = mcp_app::call_dashboard(&mut pit, &args);
        let shown = &raw["structuredContent"];
        let failed = ["status", "board", "todos"]
            .iter()
            .any(|part| shown[*part]["error"].is_string());
        Ok((raw, failed))
    }
}

/// Complete annotated DevCraft tool catalog (exact 92-tool parity with `mcpb/manifest.json`).
pub fn annotated_tools() -> Vec<Value> {
    let mut raw = vec![
        json!({
            "name": "devcraft_audit_fleet",
            "description": "Audit workspace repositories, git status, and AGENTS.md.",
            "inputSchema": { "type": "object", "properties": { "root": { "type": "string" } } }
        }),
        json!({
            "name": "devcraft_checkpoint_worktree",
            "description": "Snapshot files into the time-machine ledger.",
            "inputSchema": { "type": "object", "properties": {
                "tag": { "type": "string" },
                "description": { "type": "string" },
                "files": { "type": "array", "items": { "type": "string" } }
            }, "required": ["tag", "description", "files"] }
        }),
        json!({
            "name": "devcraft_audit_ports",
            "description": "Audit reserved ports against listeners.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "devcraft_sandbox_run",
            "description": "Run a command in Docker or a local subprocess. Requires confirm=true.",
            "inputSchema": { "type": "object", "properties": {
                "repo": { "type": "string" },
                "command": { "type": "string" },
                "image": { "type": "string" },
                "confirm": { "type": "boolean", "description": "true to execute the command" }
            }, "required": ["repo", "command"] }
        }),
        json!({
            "name": "devcraft_restart_service",
            "description": "Restart a Windows service with sc.exe.",
            "inputSchema": { "type": "object", "properties": {
                "service_name": { "type": "string" },
                "expected_port": { "type": "integer" }
            }, "required": ["service_name"] }
        }),
        json!({
            "name": "devcraft_discover_tools",
            "description": "Find MCP servers in the workspace by keyword.",
            "inputSchema": { "type": "object", "properties": { "query": { "type": "string" } } }
        }),
    ];
    raw.push(mcp_app::tool_spec());
    for spec in tool_specs() {
        let taken = raw.iter().any(|tool| tool["name"] == spec["name"]);
        if !taken {
            raw.push(spec);
        }
    }
    raw.into_iter()
        .map(|def| {
            let eff = def["name"]
                .as_str()
                .map(DevCraftHost::legacy_effect)
                .unwrap_or(ToolEffect::Edits);
            annotate_tool(def, eff)
        })
        .collect()
}

impl ToolHost for DevCraftHost {
    fn server_name(&self) -> &str {
        "devcraft-mcp"
    }

    fn server_title(&self) -> Option<&str> {
        Some("DevCraft")
    }

    fn server_version(&self) -> &str {
        APP_VERSION
    }

    fn instructions(&self) -> Option<String> {
        Some(
            "DevCraft sovereign fleet cockpit. Start with devcraft_status or devcraft_board \
             for a workspace overview. Meta-tools find_commands, describe_command, call_command, \
             and batch are callable by name in both full and --compact modes to search, inspect, \
             and pipeline any of the 92 cockpit tools cleanly. Read bundled SOPs via \
             skill://devcraft-workflow/SKILL.md and skill://devcraft-sops/SKILL.md, or open \
             the interactive SEP-1865 UI with devcraft_dashboard."
                .into(),
        )
    }

    fn tools(&self) -> Vec<Value> {
        annotated_tools()
    }

    fn core_tool_names(&self) -> Vec<&str> {
        vec![
            "devcraft_status",
            "devcraft_board",
            mcp_app::TOOL_NAME,
            "devcraft_doctor",
            "devcraft_todo_list",
            "devcraft_claim",
            "devcraft_release",
        ]
    }

    fn pre_call_check(&self, name: &str, args: &Value) -> Result<(), String> {
        self.locked(name, args).map(|_| ())
    }

    fn is_local_only(&self, name: &str) -> bool {
        matches!(
            name,
            mcp_app::TOOL_NAME
                | "devcraft_audit_fleet"
                | "devcraft_checkpoint_worktree"
                | "devcraft_audit_ports"
                | "devcraft_sandbox_run"
                | "devcraft_restart_service"
                | "devcraft_discover_tools"
                // Nothing of the window is needed for these, and only here a failure is noticed.
                | "devcraft_restart"
                | "devcraft_nssm_install"
                | "devcraft_nssm_edit"
                | "devcraft_nssm_remove"
                | "devcraft_nssm_control"
                | "devcraft_adn_search"
        )
    }

    fn is_dynamic_resource(&self, uri: &str) -> bool {
        !uri.starts_with("skill://")
            && !uri.starts_with("ui://")
            && !uri.starts_with("devcraft://skill/")
    }

    fn call(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        let (value, failed) = if name == mcp_app::TOOL_NAME {
            self.run_dashboard(args)?
        } else {
            self.run_tool(name, args)?
        };
        if failed {
            // `batch` stops at an error; the details go along.
            return Err(value.to_string());
        }
        Ok(value)
    }

    fn call_rich(&mut self, name: &str, args: &Value, opts: &ServerOptions) -> ToolOutput {
        if name == mcp_app::TOOL_NAME {
            return match self.run_dashboard(args) {
                Ok((raw, failed)) => ToolOutput {
                    content: raw["content"].as_array().cloned().unwrap_or_default(),
                    structured_content: raw.get("structuredContent").cloned(),
                    is_error: failed,
                },
                Err(e) => ToolOutput::error_text(e),
            };
        }
        match self.run_tool(name, args) {
            Ok((v, failed)) => {
                let mut out =
                    ToolOutput::json_value(&v, opts.compact_json, opts.structured_content);
                out.is_error = failed;
                out
            }
            Err(e) => ToolOutput::error_text(e),
        }
    }

    fn resources(&self) -> Vec<Value> {
        let mut out: Vec<Value> = skills::skills()
            .iter()
            .map(|s| {
                json!({
                    "uri": format!("skill://{}/SKILL.md", s.name),
                    "name": s.name,
                    "description": s.description,
                    "mimeType": "text/markdown"
                })
            })
            .collect();
        out.push(mcp_app::resource_entry());
        out.push(json!({
            "uri": "devcraft://status",
            "name": "DevCraft Fleet Status",
            "description": "Live DevCraft cockpit status snapshot (JSON).",
            "mimeType": "application/json"
        }));
        out
    }

    fn resource_templates(&self) -> Vec<Value> {
        vec![
            json!({
                "uriTemplate": "devcraft://skill/{name}",
                "name": "Bundled DevCraft Skill",
                "description": "Read a bundled DevCraft workflow or SOP skill by name.",
                "mimeType": "text/markdown"
            }),
            json!({
                "uriTemplate": "devcraft://repo/{name}",
                "name": "Fleet Repository Brief",
                "description": "Live cockpit brief and claim state for one fleet repository.",
                "mimeType": "application/json"
            }),
        ]
    }

    fn read_resource(&self, uri: &str) -> Result<Vec<Value>, String> {
        if uri == mcp_app::APP_URI {
            return Ok(mcp_app::resource_read()["contents"]
                .as_array()
                .cloned()
                .unwrap_or_default());
        }
        if uri == "devcraft://status" || uri.starts_with("devcraft://repo/") {
            mcp_guard::check_workspace(&self.confinement, &workspace_root())?;
        }
        if uri == "devcraft://status" {
            let mut pit = open_cockpit()?;
            let st = pit.call("devcraft_status", &json!({}))?;
            return Ok(vec![json!({
                "uri": uri,
                "mimeType": "application/json",
                "text": serde_json::to_string_pretty(&st).unwrap_or_else(|_| st.to_string())
            })]);
        }
        if let Some(skill_name) = uri.strip_prefix("devcraft://skill/") {
            let s = skills::skill(skill_name)
                .ok_or_else(|| format!("unknown skill resource: {uri}"))?;
            return Ok(vec![json!({
                "uri": uri,
                "mimeType": "text/markdown",
                "text": s.body
            })]);
        }
        if let Some(repo_name) = uri.strip_prefix("devcraft://repo/") {
            let mut pit = open_cockpit()?;
            let brief = pit.call("devcraft_brief", &json!({ "repo": repo_name }))?;
            return Ok(vec![json!({
                "uri": uri,
                "mimeType": "application/json",
                "text": serde_json::to_string_pretty(&brief).unwrap_or_else(|_| brief.to_string())
            })]);
        }
        skills::resource_read(uri)
            .map(|v| v["contents"].as_array().cloned().unwrap_or_default())
            .map_err(|(_, msg)| msg)
    }

    fn revision(&self) -> u64 {
        self.revision
    }

    fn prompts(&self) -> Vec<Value> {
        vec![
            json!({
                "name": "fleet-triage",
                "description": "Audit dirty worktrees, stale claims, CI failures, and open todos across the fleet.",
                "arguments": [
                    { "name": "focus", "description": "Optional focus area: dirty, claims, ci, or todos", "required": false }
                ]
            }),
            json!({
                "name": "repo-handover",
                "description": "Inspect one repository's brief, git status, claims, and next steps.",
                "arguments": [
                    { "name": "repo", "description": "Repository folder name under D:\\Dev\\repos", "required": true }
                ]
            }),
            json!({
                "name": "ci-investigate",
                "description": "List failing CI runs and inspect remediation steps.",
                "arguments": [
                    { "name": "repo", "description": "Optional repository filter", "required": false }
                ]
            }),
        ]
    }

    fn get_prompt(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        match name {
            "fleet-triage" => {
                let focus = args.get("focus").and_then(Value::as_str).unwrap_or("all");
                Ok(json!({
                    "description": "Fleet triage workflow grounded in DevCraft tools",
                    "messages": [{
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": format!(
                                "Run a DevCraft fleet triage (focus: {focus}). Start with devcraft_status, \
                                 devcraft_board, devcraft_todo_list, and devcraft_ci_failures (or use batch), \
                                 then summarize actionable blockers concisely."
                            )
                        }
                    }]
                }))
            }
            "repo-handover" => {
                let repo = args.get("repo").and_then(Value::as_str).unwrap_or("");
                Ok(json!({
                    "description": format!("Repository handover brief for {repo}"),
                    "messages": [{
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": format!(
                                "Inspect repository `{repo}` using devcraft_brief and devcraft_git. \
                                 Report dirty files, active claims, open PRs, and recommended next action."
                            )
                        }
                    }]
                }))
            }
            "ci-investigate" => {
                let repo = args
                    .get("repo")
                    .and_then(Value::as_str)
                    .unwrap_or("all repos");
                Ok(json!({
                    "description": "CI failure investigation workflow",
                    "messages": [{
                        "role": "user",
                        "content": {
                            "type": "text",
                            "text": format!(
                                "Inspect CI failures ({repo}) with devcraft_ci_failures and devcraft_logs. \
                                 Group root causes before proposing fixes."
                            )
                        }
                    }]
                }))
            }
            other => Err(format!("unknown prompt `{other}`")),
        }
    }

    fn complete(&mut self, reference: CompletionRef<'_>, arg: &str, value: &str) -> Vec<String> {
        let lower = value.to_ascii_lowercase();
        match (reference, arg) {
            (CompletionRef::Prompt("fleet-triage"), "focus") => {
                ["all", "dirty", "claims", "ci", "todos"]
                    .into_iter()
                    .filter(|s| s.starts_with(&lower))
                    .map(str::to_string)
                    .collect()
            }
            (CompletionRef::Resource("devcraft://skill/{name}"), "name") => skills::skills()
                .iter()
                .map(|s| s.name)
                .filter(|n| n.to_ascii_lowercase().starts_with(&lower))
                .map(str::to_string)
                .collect(),
            (CompletionRef::Prompt("repo-handover" | "ci-investigate"), "repo")
            | (CompletionRef::Resource("devcraft://repo/{name}"), "name") => {
                let root = workspace_root();
                if mcp_guard::check_workspace(&self.confinement, &root).is_err() {
                    return Vec::new();
                }
                let Ok(rd) = std::fs::read_dir(root) else {
                    return Vec::new();
                };
                let mut names: Vec<String> = rd
                    .flatten()
                    .filter(|e| e.path().is_dir())
                    .filter_map(|e| e.file_name().into_string().ok())
                    .filter(|n| !n.starts_with('.') && n.to_ascii_lowercase().starts_with(&lower))
                    .collect();
                names.sort();
                names
            }
            _ => Vec::new(),
        }
    }
}

fn env_truthy(var: &str) -> bool {
    std::env::var(var).ok().is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// Build the configured MCP [`Server`] and run either stdio or Streamable HTTP (`--http`).
pub fn run_mcp(cfg: McpRunConfig) -> Result<(), String> {
    let confinement = if cfg.require_allow_path {
        Confinement::roots_required(&cfg.allow_paths)?
    } else if !cfg.allow_paths.is_empty() {
        Confinement::roots(&cfg.allow_paths)?
    } else {
        Confinement::unrestricted()
    };

    let tool_mode = if cfg.all_tools {
        ToolMode::All
    } else if cfg.compact {
        ToolMode::Core
    } else if env_truthy("DEVCRAFT_MCP_ALL_TOOLS") {
        ToolMode::All
    } else if env_truthy("DEVCRAFT_MCP_COMPACT") {
        ToolMode::Core
    } else {
        ToolMode::All
    };

    let options = ServerOptions {
        param_check: cfg.param_check,
        tool_mode,
        structured_content: cfg.structured,
        compact_json: tool_mode == ToolMode::Core,
        expose_meta_tools: false,
        strict_request_ids: false,
    };

    let control_dir = default_control_dir("devcraft");
    // The window works in a workspace of its own and does not know the lock.
    let locked = confinement.0.is_some();
    if locked && cfg.connect.is_some() && !cfg.headless {
        return Err("--connect hands calls to the DevCraft window, which does not know --allow-path; use one of them".into());
    }
    if locked {
        // Otherwise git takes a repository above the workspace for a folder that has none.
        // Git does not enter these on its way up; the parent is for a call in the folder itself.
        let mut stops = Vec::new();
        for folder in confinement.0.iter().flatten().chain([&workspace_root()]) {
            let full = folder.canonicalize().unwrap_or_else(|_| folder.clone());
            let full = craft_biz::confine::plain(full);
            stops.extend(full.parent().map(Path::to_path_buf));
            stops.push(full);
        }
        let stops = std::env::join_paths(stops)
            .map_err(|e| format!("a folder name git cannot take: {e}"))?;
        std::env::set_var("GIT_CEILING_DIRECTORIES", stops);
    }
    let connect_mode = if cfg.headless || locked {
        ConnectMode::Headless
    } else if let Some(addr_str) = &cfg.connect {
        let addr = parse_loopback_addr(addr_str)?;
        let explicit_token = cfg
            .control_token
            .clone()
            .or_else(|| std::env::var("DEVCRAFT_CONTROL_TOKEN").ok());
        ConnectMode::Bridged {
            addr,
            control_dir,
            explicit_token,
        }
    } else if let Some(dir) = control_dir {
        ConnectMode::Auto { control_dir: dir }
    } else {
        ConnectMode::Headless
    };

    let host = LiveBridge::new(DevCraftHost::new(confinement), connect_mode);
    let mut server = Server::new(host, options);

    if let Some(bind) = cfg.http_bind {
        let token = resolve_token(cfg.http_token_file.as_deref(), "DEVCRAFT_MCP_TOKEN")?;
        let running = spawn_http(
            server,
            HttpConfig {
                bind,
                token,
                info_file: cfg.http_info_file,
            },
        )?;
        running.wait();
        Ok(())
    } else {
        server
            .serve_stdio()
            .map_err(|e| format!("MCP stdio error: {e}"))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn all_tools_have_annotations_and_core_mode_cuts_listing_to_eleven() {
        let all = annotated_tools();
        assert!(all.len() >= 90);
        for t in &all {
            assert!(
                t["annotations"]["readOnlyHint"].is_boolean(),
                "missing annotation on {}",
                t["name"]
            );
        }
        let status = all.iter().find(|t| t["name"] == "devcraft_status").unwrap();
        assert_eq!(status["annotations"]["readOnlyHint"], true);
        let claim = all.iter().find(|t| t["name"] == "devcraft_claim").unwrap();
        assert_eq!(claim["annotations"]["readOnlyHint"], false);

        let mut srv = Server::new(
            DevCraftHost::new(Confinement::unrestricted()),
            ServerOptions {
                tool_mode: ToolMode::Core,
                compact_json: true,
                ..ServerOptions::default()
            },
        );
        let list = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .unwrap();
        let count = list["result"]["tools"].as_array().unwrap().len();
        assert_eq!(count, 11, "4 meta-tools + 7 core tools");

        let found = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"find_commands","arguments":{"query":"todo due"}}}"#)
            .unwrap();
        assert!(found["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("devcraft_todo"));
    }

    #[test]
    fn initialize_exposes_instructions_templates_prompts_and_completions() {
        let mut srv = Server::new(
            DevCraftHost::new(Confinement::unrestricted()),
            ServerOptions::default(),
        );
        let init = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#)
            .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert!(init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("find_commands"));
        assert_eq!(
            init["result"]["capabilities"]["resources"]["subscribe"],
            true
        );
        assert!(init["result"]["capabilities"]["prompts"].is_object());
        assert!(init["result"]["capabilities"]["completions"].is_object());

        let tpls = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"resources/templates/list"}"#)
            .unwrap();
        assert_eq!(
            tpls["result"]["resourceTemplates"]
                .as_array()
                .unwrap()
                .len(),
            2
        );

        let skill_read = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"devcraft://skill/devcraft-workflow"}}"#)
            .unwrap();
        assert!(
            skill_read["result"]["contents"][0]["text"]
                .as_str()
                .unwrap()
                .len()
                > 50
        );

        let comp = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":4,"method":"completion/complete","params":{"ref":{"type":"ref/prompt","name":"fleet-triage"},"argument":{"name":"focus","value":"cl"}}}"#)
            .unwrap();
        assert_eq!(comp["result"]["completion"]["values"], json!(["claims"]));

        let pr = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":5,"method":"prompts/get","params":{"name":"repo-handover","arguments":{"repo":"devcraft"}}}"#)
            .unwrap();
        assert!(pr["result"]["messages"][0]["content"]["text"]
            .as_str()
            .unwrap()
            .contains("devcraft"));
    }

    #[test]
    fn batch_preflight_and_strict_param_check_work() {
        let mut srv = Server::new(
            DevCraftHost::new(Confinement::unrestricted()),
            ServerOptions {
                param_check: ParamCheck::Strict,
                ..ServerOptions::default()
            },
        );
        let bad = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"devcraft_audit_fleet","arguments":{"roto":"."}}}"#)
            .unwrap();
        assert_eq!(bad["result"]["isError"], true);
        assert!(bad["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("did you mean `root`"));

        let dry = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"batch","arguments":{"commands":[{"command":"devcraft_discover_tools","params":{"query":"nonexistent_xyz"}}],"dry_run":true,"timings":true},"_meta":{"progressToken":"t1"}}}"#)
            .unwrap();
        assert_eq!(dry["result"]["isError"], false);
        assert!(srv
            .drain_notifications()
            .iter()
            .any(|n| n["method"] == "notifications/progress"));
    }

    #[test]
    fn sandbox_requires_confirm_port_checked_and_typed_schemas_pass_strict_validation() {
        let mut srv = Server::new(
            DevCraftHost::new(Confinement::unrestricted()),
            ServerOptions {
                param_check: ParamCheck::Strict,
                ..ServerOptions::default()
            },
        );

        // devcraft_sandbox_run MUST refuse without confirm: true
        let unconfirmed = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"devcraft_sandbox_run","arguments":{"repo":".","command":"echo hi"}}}"#)
            .unwrap();
        assert_eq!(unconfirmed["result"]["isError"], true);
        assert!(unconfirmed["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("confirm=true"));

        // expected_port > 65535 MUST fail instead of truncating via `as u16`
        let bad_port = srv
            .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"devcraft_restart_service","arguments":{"service_name":"demo","expected_port":70000}}}"#)
            .unwrap();
        assert_eq!(bad_port["result"]["isError"], true);
        assert!(bad_port["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("out of range"));

        // Typed cockpit schemas (boolean/integer/object) validate cleanly under ParamCheck::Strict
        let all = annotated_tools();
        let todo_list = all
            .iter()
            .find(|t| t["name"] == "devcraft_todo_list")
            .unwrap();
        assert_eq!(
            todo_list["inputSchema"]["properties"]["show_done"]["type"],
            "boolean"
        );
        let recent = all.iter().find(|t| t["name"] == "devcraft_recent").unwrap();
        assert_eq!(
            recent["inputSchema"]["properties"]["hours"]["type"],
            "integer"
        );
        let setup_set = all
            .iter()
            .find(|t| t["name"] == "devcraft_setup_set")
            .unwrap();
        assert!(setup_set["inputSchema"]["properties"]["ide_tiers"]["anyOf"].is_array());
        let nssm_rm = all
            .iter()
            .find(|t| t["name"] == "devcraft_nssm_remove")
            .unwrap();
        assert_eq!(
            nssm_rm["inputSchema"]["properties"]["confirm"]["type"],
            "string"
        );

        // Local-only and dynamic resource boundaries
        let host = DevCraftHost::new(Confinement::unrestricted());
        assert!(host.is_local_only(mcp_app::TOOL_NAME));
        assert!(host.is_local_only("devcraft_sandbox_run"));
        assert!(!host.is_local_only("devcraft_status"));
        assert!(!host.is_dynamic_resource("devcraft://skill/devcraft-workflow"));
        assert!(!host.is_dynamic_resource("skill://devcraft-workflow/SKILL.md"));
        assert!(host.is_dynamic_resource("devcraft://status"));

        // External side-effect tools carry openWorldHint: true
        for name in [
            "devcraft_nssm_control",
            "devcraft_craft_start",
            "devcraft_craft_smoke",
            "devcraft_kill_stale_processes",
        ] {
            let t = all.iter().find(|t| t["name"] == name).unwrap();
            assert_eq!(t["annotations"]["openWorldHint"], true, "for {name}");
        }
    }
}
