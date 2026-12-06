//! DevCraft FastMCP Server & Universal CLI.
//!
//! Follows the MCP 2026-07-28 standard: stdout is 100% JSON-RPC, diagnostics go to stderr.

use clap::{Parser, Subcommand};
use devcraft_core::cockpit::{tool_specs, Cockpit};
use devcraft_core::{
    backup::BackupEngine, fleet::FleetScanner, meta::MetaMcpDepot, ports::PortSentinel,
    resolve_workspace_root, sandbox::ContainerSandbox, services::ServiceSentinel, skills,
    DevCraftStatus, APP_VERSION,
};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

mod mcp_app;
mod mobile;
mod serve;

static ROOT_OVERRIDE: OnceLock<PathBuf> = OnceLock::new();

fn workspace_root() -> PathBuf {
    ROOT_OVERRIDE
        .get()
        .cloned()
        .unwrap_or_else(resolve_workspace_root)
}

#[derive(Parser)]
#[command(name = "devcraft-mcp")]
#[command(about = "DevCraft: Sovereign Developer Cockpit & Compound MCP Server", version = APP_VERSION)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
    /// Run as MCP 2026-07-28 stdio server
    #[arg(long)]
    mcp: bool,
    /// Override the fleet workspace root (default: DEVCRAFT_ROOT, ancestor walk, or the working directory)
    #[arg(long, global = true)]
    root: Option<PathBuf>,
}

#[derive(Subcommand)]
enum SkillAction {
    /// List bundled skills
    List,
    /// Print one skill body
    Show { name: String },
    /// Write skill folders for an agent
    Export {
        #[arg(long)]
        to: String,
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
#[allow(clippy::large_enum_variant)]
enum Commands {
    /// Check DevCraft status and active subsystems
    Status,
    /// Audit fleet workspace repos and git health
    Audit {
        #[arg(long, default_value = ".")]
        root: String,
    },
    /// Snapshot files to atomic backup ledger
    Snapshot {
        #[arg(short, long)]
        tag: String,
        #[arg(short, long)]
        desc: String,
        files: Vec<String>,
    },
    /// Inspect socket port reservations and active listeners
    Ports,
    /// Discover MCP servers in workspace
    Discover { query: Option<String> },
    /// Bundled skills: list, show, or export
    Skills {
        #[command(subcommand)]
        action: SkillAction,
    },
    /// Tailnet-only mobile companion (todos page + JSON). Opt-in, off by default.
    Serve {
        /// tailscale (localhost + Tailscale IP), localhost, or an explicit IP
        #[arg(long, default_value = "tailscale")]
        bind: String,
    },
    /// Claude Code statusline command: read the statusline JSON on stdin, store the
    /// rate-limit reading in .devcraft/claude_usage.json, print one line. Always exits 0.
    Statusline,
    /// Run a cockpit tool (devcraft_status, devcraft_refresh, devcraft_board, ...)
    Tool {
        name: String,
        #[arg(long)]
        repo: Option<String>,
        #[arg(long)]
        holder: Option<String>,
        #[arg(long)]
        card: Option<String>,
        #[arg(long)]
        to: Option<String>,
        #[arg(long)]
        ide: Option<String>,
        #[arg(long)]
        path: Option<String>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        due: Option<String>,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        query: Option<String>,
        #[arg(long)]
        hours: Option<String>,
        #[arg(long)]
        limit: Option<String>,
        #[arg(long)]
        gh_account: Option<String>,
        #[arg(long)]
        staleness_hours: Option<String>,
        #[arg(long)]
        sched_digest_mins: Option<String>,
        #[arg(long)]
        sched_html_mins: Option<String>,
        #[arg(long)]
        scan_git: Option<String>,
        #[arg(long)]
        scan_digest: Option<String>,
        #[arg(long)]
        scan_docker: Option<String>,
        #[arg(long)]
        scan_upstream: Option<String>,
        #[arg(long)]
        scan_ports: Option<String>,
        #[arg(long)]
        scan_telemetry: Option<String>,
        #[arg(long)]
        scan_adn: Option<String>,
        #[arg(long)]
        ci_watch: Option<String>,
        /// Further arguments for tools whose fields have no flag, merged last.
        /// Repeatable. Each is `key=value` (`--args name=speech-mcp`) or a JSON
        /// object. Windows PowerShell 5.1 strips the inner quotes of a JSON
        /// argument, so prefer `key=value` there.
        #[arg(long = "args")]
        args_json: Vec<String>,
    },
}

/// Newest MCP revision this server speaks.
const PROTOCOL_VERSION: &str = "2026-07-28";
/// Revisions this server can answer in. On `initialize` the client's requested version is
/// echoed when listed, else [`PROTOCOL_VERSION`] (MCP version negotiation, as in craft-biz).
/// Claude Desktop rejected a fixed 2026-07-28 reply ("protocol version is not supported").
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &[
    PROTOCOL_VERSION,
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];

fn negotiate_protocol(params: Option<&Value>) -> &'static str {
    let asked = params
        .and_then(|p| p.get("protocolVersion"))
        .and_then(Value::as_str);
    SUPPORTED_PROTOCOL_VERSIONS
        .iter()
        .copied()
        .find(|v| Some(*v) == asked)
        .unwrap_or(PROTOCOL_VERSION)
}

fn main() {
    let cli = Cli::parse();
    if let Some(root) = cli.root.clone() {
        let _ = ROOT_OVERRIDE.set(root);
    }

    if cli.mcp {
        run_mcp_server();
        return;
    }

    match cli.command {
        Some(Commands::Status) => {
            let status = DevCraftStatus::default();
            println!(
                "{}",
                serde_json::to_string_pretty(&status).unwrap_or_default()
            );
        }
        Some(Commands::Audit { root }) => {
            let target_root = if root == "." {
                workspace_root()
            } else {
                PathBuf::from(root)
            };
            let report = FleetScanner::scan_workspace(&target_root);
            println!(
                "{}",
                serde_json::to_string_pretty(&report).unwrap_or_default()
            );
        }
        Some(Commands::Snapshot { tag, desc, files }) => {
            let paths: Vec<PathBuf> = files.into_iter().map(PathBuf::from).collect();
            let ws = workspace_root();
            match BackupEngine::create_snapshot(&ws, &paths, &tag, &desc) {
                Ok(rec) => println!("{}", serde_json::to_string_pretty(&rec).unwrap_or_default()),
                Err(e) => eprintln!("Snapshot failed: {}", e),
            }
        }
        Some(Commands::Ports) => {
            let ws = workspace_root();
            let rep = PortSentinel::audit_ports(&ws);
            println!("{}", serde_json::to_string_pretty(&rep).unwrap_or_default());
        }
        Some(Commands::Discover { query }) => {
            let ws = workspace_root();
            let servers = MetaMcpDepot::discover_servers(&ws, query.as_deref());
            println!(
                "{}",
                serde_json::to_string_pretty(&servers).unwrap_or_default()
            );
        }
        Some(Commands::Statusline) => {
            use std::io::Read;
            let mut input = String::new();
            // A closed or unreadable stdin is the same as an empty reading.
            let _ = std::io::stdin().read_to_string(&mut input);
            println!(
                "{}",
                devcraft_core::usage::statusline_now(&workspace_root(), &input)
            );
        }
        Some(Commands::Skills { action }) => match action {
            SkillAction::List => {
                let rows: Vec<Value> = skills::skills()
                    .iter()
                    .map(|skill| json!({"name": skill.name, "description": skill.description}))
                    .collect();
                println!(
                    "{}",
                    serde_json::to_string_pretty(&rows).unwrap_or_default()
                );
            }
            SkillAction::Show { name } => match skills::skill(&name) {
                Some(skill) => println!("{}", skill.body),
                None => eprintln!("unknown skill: {name}"),
            },
            SkillAction::Export { to, force } => match export_skills(Path::new(&to), force) {
                Ok(paths) => {
                    for path in paths {
                        println!("{}", path.display());
                    }
                }
                Err(err) => eprintln!("{err}"),
            },
        },
        Some(Commands::Tool {
            name,
            repo,
            holder,
            card,
            to,
            ide,
            path,
            title,
            due,
            id,
            query,
            hours,
            limit,
            gh_account,
            staleness_hours,
            sched_digest_mins,
            sched_html_mins,
            scan_git,
            scan_digest,
            scan_docker,
            scan_upstream,
            scan_ports,
            scan_telemetry,
            scan_adn,
            ci_watch,
            args_json,
        }) => match merge_args(
            cockpit_args(
                repo,
                holder,
                card,
                to,
                ide,
                path,
                title,
                due,
                id,
                query,
                hours,
                limit,
                gh_account,
                staleness_hours,
                sched_digest_mins,
                sched_html_mins,
                scan_git,
                scan_digest,
                scan_docker,
                scan_upstream,
                scan_ports,
                scan_telemetry,
                scan_adn,
                ci_watch,
            ),
            &args_json,
        )
        .and_then(|args| run_cockpit(&name, &args))
        {
            Ok(v) => println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default()),
            Err(e) => eprintln!("{e}"),
        },
        Some(Commands::Serve { bind }) => {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build();
            match runtime {
                Ok(rt) => {
                    if let Err(e) = rt.block_on(serve::run(&bind)) {
                        eprintln!("{e}");
                    }
                }
                Err(e) => eprintln!("no async runtime: {e}"),
            }
        }
        None => {
            eprintln!(
                "DevCraft MCP CLI v{}. Use --mcp for stdio server or --help.",
                APP_VERSION
            );
        }
    }
}

fn run_mcp_server() {
    eprintln!("DevCraft FastMCP Server starting (MCP 2026-07-28 protocol)...");
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };

        if line.trim().is_empty() {
            continue;
        }

        let req: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {}", e) }
                });
                let _ = writeln!(out, "{}", err);
                let _ = out.flush();
                continue;
            }
        };

        let id = req.get("id").cloned().unwrap_or(Value::Null);
        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");

        let resp = match method {
            "initialize" => {
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "protocolVersion": negotiate_protocol(req.get("params")),
                        "serverInfo": {
                            "name": "devcraft-mcp",
                            "version": APP_VERSION
                        },
                        "capabilities": {
                            "tools": {},
                            "resources": { "listChanged": false }
                        }
                    }
                })
            }
            "notifications/initialized" => continue,
            "resources/list" => {
                let mut list = skills::resources_list();
                if let Some(arr) = list.get_mut("resources").and_then(Value::as_array_mut) {
                    arr.push(mcp_app::resource_entry());
                }
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": list
                })
            }
            "resources/read" => {
                let uri = req
                    .get("params")
                    .and_then(|params| params.get("uri"))
                    .and_then(|uri| uri.as_str())
                    .unwrap_or("");
                if uri == mcp_app::APP_URI {
                    json!({"jsonrpc": "2.0", "id": id, "result": mcp_app::resource_read()})
                } else {
                    match skills::resource_read(uri) {
                        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                        Err((code, message)) => json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": code, "message": message }
                        }),
                    }
                }
            }
            "tools/list" => {
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "tools": listed_tools()
                    }
                })
            }
            "tools/call" => {
                let params = req.get("params").cloned().unwrap_or(json!({}));
                let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));

                if name == mcp_app::TOOL_NAME {
                    let result = match open_cockpit() {
                        Ok(mut pit) => mcp_app::call_dashboard(&mut pit, &args),
                        Err(e) => json!({
                            "content": [{ "type": "text", "text": format!("DevCraft error: {e}") }],
                            "isError": true
                        }),
                    };
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": result
                    })
                } else {
                    let result_value = match name {
                        "devcraft_audit_fleet" => {
                            let root_str =
                                args.get("root").and_then(|r| r.as_str()).unwrap_or("..");
                            let rep = FleetScanner::scan_workspace(Path::new(root_str));
                            json!(rep)
                        }
                        "devcraft_checkpoint_worktree" => {
                            let tag = args
                                .get("tag")
                                .and_then(|t| t.as_str())
                                .unwrap_or("agent-checkpoint");
                            let desc = args
                                .get("description")
                                .and_then(|d| d.as_str())
                                .unwrap_or("");
                            let files: Vec<PathBuf> = args
                                .get("files")
                                .and_then(|f| f.as_array())
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(|v| v.as_str())
                                        .map(PathBuf::from)
                                        .collect()
                                })
                                .unwrap_or_default();
                            match BackupEngine::create_snapshot(Path::new("."), &files, tag, desc) {
                                Ok(rec) => json!(rec),
                                Err(e) => json!({ "error": e }),
                            }
                        }
                        "devcraft_audit_ports" => {
                            let rep = PortSentinel::audit_ports(Path::new(".."));
                            json!(rep)
                        }
                        "devcraft_sandbox_run" => {
                            let repo_str = args.get("repo").and_then(|r| r.as_str()).unwrap_or(".");
                            let cmd = args
                                .get("command")
                                .and_then(|c| c.as_str())
                                .unwrap_or("cargo check");
                            let image = args.get("image").and_then(|i| i.as_str());
                            match ContainerSandbox::execute(Path::new(repo_str), image, cmd) {
                                Ok(res) => json!(res),
                                Err(e) => json!({ "error": e }),
                            }
                        }
                        "devcraft_restart_service" => {
                            let sname = args
                                .get("service_name")
                                .and_then(|s| s.as_str())
                                .unwrap_or("");
                            let port = args
                                .get("expected_port")
                                .and_then(|p| p.as_u64())
                                .map(|p| p as u16);
                            let res = ServiceSentinel::restart_service_safely(sname, port);
                            json!(res)
                        }
                        "devcraft_discover_tools" => {
                            let q = args.get("query").and_then(|s| s.as_str());
                            let servers = MetaMcpDepot::discover_servers(Path::new(".."), q);
                            json!(servers)
                        }
                        other => match run_cockpit(other, &args) {
                            Ok(v) => v,
                            Err(e) => json!({ "error": e }),
                        },
                    };

                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [
                                {
                                    "type": "text",
                                    "text": serde_json::to_string_pretty(&result_value).unwrap_or_default()
                                }
                            ]
                        }
                    })
                }
            }
            _ => {
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32601, "message": format!("Method not found: {}", method) }
                })
            }
        };

        let _ = writeln!(out, "{}", resp);
        let _ = out.flush();
    }
}

fn export_skills(dest: &Path, force: bool) -> Result<Vec<PathBuf>, String> {
    let mut written = Vec::new();
    for skill in skills::skills() {
        let dir = dest.join(skill.name);
        std::fs::create_dir_all(&dir).map_err(|err| err.to_string())?;
        let target = dir.join("SKILL.md");
        if target.exists() && !force {
            return Err(format!(
                "refusing to overwrite without --force: {}",
                target.display()
            ));
        }
        std::fs::write(&target, skill.body).map_err(|err| err.to_string())?;
        written.push(target);
    }
    Ok(written)
}

fn listed_tools() -> Vec<Value> {
    let mut tools = vec![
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
            "description": "Run a command in Docker or a local subprocess.",
            "inputSchema": { "type": "object", "properties": {
                "repo": { "type": "string" },
                "command": { "type": "string" },
                "image": { "type": "string" }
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
    tools.push(mcp_app::tool_spec());
    // `devcraft_sandbox_run` exists both as a legacy tool above and as a cockpit
    // spec. A name may be listed once; the legacy entry keeps answering the call.
    for spec in tool_specs() {
        let taken = tools.iter().any(|tool| tool["name"] == spec["name"]);
        if !taken {
            tools.push(spec);
        }
    }
    tools
}

/// Merge every `--args` (`key=value` or a JSON object) over the flag
/// arguments, in order.
fn merge_args(mut args: Value, extra: &[String]) -> Result<Value, String> {
    if !args.is_object() {
        args = json!({});
    }
    for item in extra {
        let item = item.trim();
        let add = if item.starts_with('{') {
            match serde_json::from_str::<Value>(item) {
                Ok(Value::Object(map)) => map,
                Ok(_) => return Err("--args JSON must be an object".into()),
                Err(e) => {
                    return Err(format!(
                        "--args is not JSON ({e}); in Windows PowerShell use --args key=value"
                    ))
                }
            }
        } else {
            let Some((key, value)) = item.split_once('=') else {
                return Err(format!("--args {item:?}: use key=value or a JSON object"));
            };
            let mut map = serde_json::Map::new();
            map.insert(key.trim().to_string(), Value::String(value.to_string()));
            map
        };
        if let Value::Object(map) = &mut args {
            map.extend(add);
        }
    }
    Ok(args)
}

#[allow(clippy::too_many_arguments)]
fn cockpit_args(
    repo: Option<String>,
    holder: Option<String>,
    card: Option<String>,
    to: Option<String>,
    ide: Option<String>,
    path: Option<String>,
    title: Option<String>,
    due: Option<String>,
    id: Option<String>,
    query: Option<String>,
    hours: Option<String>,
    limit: Option<String>,
    gh_account: Option<String>,
    staleness_hours: Option<String>,
    sched_digest_mins: Option<String>,
    sched_html_mins: Option<String>,
    scan_git: Option<String>,
    scan_digest: Option<String>,
    scan_docker: Option<String>,
    scan_upstream: Option<String>,
    scan_ports: Option<String>,
    scan_telemetry: Option<String>,
    scan_adn: Option<String>,
    ci_watch: Option<String>,
) -> Value {
    let mut args = serde_json::Map::new();
    if let Some(v) = repo {
        args.insert("repo".into(), json!(v));
    }
    if let Some(v) = holder {
        args.insert("holder".into(), json!(v));
    }
    if let Some(v) = card {
        args.insert("card".into(), json!(v));
    }
    if let Some(v) = to {
        args.insert("to".into(), json!(v));
    }
    if let Some(v) = ide {
        args.insert("ide".into(), json!(v));
    }
    if let Some(v) = path {
        args.insert("path".into(), json!(v));
    }
    if let Some(v) = title {
        args.insert("title".into(), json!(v));
    }
    if let Some(v) = due {
        args.insert("due".into(), json!(v));
    }
    if let Some(v) = id {
        args.insert("id".into(), json!(v));
    }
    if let Some(v) = query {
        args.insert("query".into(), json!(v));
    }
    if let Some(v) = hours {
        if let Ok(n) = v.parse::<u64>() {
            args.insert("hours".into(), json!(n));
        }
    }
    if let Some(v) = limit {
        if let Ok(n) = v.parse::<u64>() {
            args.insert("limit".into(), json!(n));
        }
    }
    if let Some(v) = gh_account {
        args.insert("gh_account".into(), json!(v));
    }
    if let Some(v) = ci_watch {
        args.insert("ci_watch".into(), json!(v));
    }
    for key in [
        "scan_git",
        "scan_digest",
        "scan_docker",
        "scan_upstream",
        "scan_ports",
        "scan_telemetry",
        "scan_adn",
    ] {
        let value = match key {
            "scan_git" => &scan_git,
            "scan_digest" => &scan_digest,
            "scan_docker" => &scan_docker,
            "scan_upstream" => &scan_upstream,
            "scan_ports" => &scan_ports,
            "scan_telemetry" => &scan_telemetry,
            _ => &scan_adn,
        };
        if let Some(v) = value {
            args.insert(key.into(), json!(v));
        }
    }
    for (key, value) in [
        ("staleness_hours", &staleness_hours),
        ("sched_digest_mins", &sched_digest_mins),
        ("sched_html_mins", &sched_html_mins),
    ] {
        if let Some(v) = value {
            if let Ok(n) = v.parse::<u64>() {
                args.insert(key.into(), json!(n));
            }
        }
    }
    Value::Object(args)
}

fn open_cockpit() -> Result<Cockpit, String> {
    match ROOT_OVERRIDE.get() {
        Some(root) => Cockpit::open(root),
        None => Cockpit::from_env(),
    }
}

fn run_cockpit(name: &str, args: &Value) -> Result<Value, String> {
    let mut pit = open_cockpit()?;
    pit.call(name, args)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    #[test]
    fn initialize_echoes_a_supported_client_version() {
        let p = |v: &str| serde_json::json!({ "protocolVersion": v });
        assert_eq!(
            super::negotiate_protocol(Some(&p("2024-11-05"))),
            "2024-11-05"
        );
        assert_eq!(
            super::negotiate_protocol(Some(&p("2025-06-18"))),
            "2025-06-18"
        );
        assert_eq!(
            super::negotiate_protocol(Some(&p("1999-01-01"))),
            super::PROTOCOL_VERSION
        );
        assert_eq!(super::negotiate_protocol(None), super::PROTOCOL_VERSION);
    }

    use super::*;

    fn names(tools: &[Value]) -> Vec<String> {
        tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn merges_json_args_over_flags() {
        let merged = merge_args(
            json!({"repo": "a", "refresh": "false"}),
            &[
                r#"{"refresh": true, "name": "speech-mcp"}"#.to_string(),
                "action=restart".to_string(),
                "parameters=--port=10770 -x".to_string(),
            ],
        )
        .unwrap();
        assert_eq!(
            merged,
            json!({"repo": "a", "refresh": true, "name": "speech-mcp",
                   "action": "restart", "parameters": "--port=10770 -x"})
        );
        assert_eq!(merge_args(json!({"a": 1}), &[]).unwrap(), json!({"a": 1}));
        assert!(merge_args(json!({}), &["[1]".to_string()]).is_err());
        let err = merge_args(json!({}), &["{name:x}".to_string()]).unwrap_err();
        assert!(err.contains("key=value"), "{err}");
        assert!(merge_args(json!({}), &["novalue".to_string()]).is_err());
    }

    #[test]
    fn served_tool_names_are_unique() {
        let mut served = names(&listed_tools());
        let total = served.len();
        served.sort();
        served.dedup();
        assert_eq!(served.len(), total, "a tool name is listed twice");
    }

    /// The mcpb manifest drifted 21 tools behind the server once. It must
    /// name exactly the tools the server lists, and count them correctly.
    #[test]
    fn mcpb_manifest_matches_the_served_tools() {
        let manifest: Value =
            serde_json::from_str(include_str!("../../../mcpb/manifest.json")).unwrap();
        let listed = names(manifest["tools"].as_array().unwrap());
        assert_eq!(listed, names(&listed_tools()));
        assert_eq!(
            manifest["description"],
            format!("DevCraft MCP server ({} tools).", listed.len())
        );
    }
}
