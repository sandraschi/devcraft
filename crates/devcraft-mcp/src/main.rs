//! DevCraft FastMCP Server & Universal CLI.
//!
//! Follows the MCP 2026-07-28 standard: stdout is 100% JSON-RPC, diagnostics go to stderr.

use clap::{Parser, Subcommand};
use craft_biz::confine::Confinement;
use craft_biz::mcp::ParamCheck;
use craft_biz::mcp_setup::{run_setup, ClientKind, ServerEntry, SetupAction, SetupOptions};
use devcraft_core::cockpit::Cockpit;
use devcraft_core::{
    backup::BackupEngine, fleet::FleetScanner, meta::MetaMcpDepot, ports::PortSentinel,
    resolve_workspace_root, skills, DevCraftStatus, APP_VERSION,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

mod mcp_app;
mod mcp_guard;
mod mcp_host;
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
    /// Run as MCP 2026-07-28 stdio server (legacy flag; equivalent to `devcraft-mcp mcp`)
    #[arg(long)]
    mcp: bool,
    /// Compact Core tool mode (11 core tools + find_commands/call_command/batch; cuts token cost)
    #[arg(long, global = true)]
    compact: bool,
    /// List all 92 tools explicitly (overrides DEVCRAFT_MCP_COMPACT)
    #[arg(long, global = true)]
    all_tools: bool,
    /// Include structuredContent on every tool reply (for programmatic clients)
    #[arg(long, global = true)]
    structured: bool,
    /// Argument validation level: off (default), warn, or strict
    #[arg(long, global = true, default_value = "off")]
    param_check: String,
    /// Allow MCP file tools to reach DIR (repeatable)
    #[arg(long = "allow-path", global = true)]
    allow_paths: Vec<PathBuf>,
    /// Fail at startup if no usable --allow-path is given
    #[arg(long, global = true)]
    require_allow_path: bool,
    /// Force headless in-process execution (never bridge to a running DevCraft GUI)
    #[arg(long, global = true)]
    headless: bool,
    /// Bridge MCP calls to a running DevCraft GUI control port (e.g. 127.0.0.1:11259)
    #[arg(long, global = true)]
    connect: Option<String>,
    /// Serve MCP Streamable HTTP on loopback HOST:PORT (e.g. 127.0.0.1:8765)
    #[arg(long, global = true)]
    http: Option<String>,
    /// Write Streamable HTTP {url, token, pid} metadata JSON to PATH (required for generated tokens)
    #[arg(long, global = true)]
    http_info_file: Option<PathBuf>,
    /// Read explicit Streamable HTTP Bearer token from PATH (or set DEVCRAFT_MCP_TOKEN)
    #[arg(long, global = true)]
    http_token_file: Option<PathBuf>,
    /// Override the fleet workspace root (default: DEVCRAFT_ROOT, ancestor walk, or the working directory)
    #[arg(long, global = true)]
    root: Option<PathBuf>,
}

#[derive(Subcommand)]
enum McpAction {
    /// Atomically configure installed AI clients (Antigravity, Claude, Cursor, OpenCode, Codex, ...)
    Setup {
        /// Preview changes without writing any client config file
        #[arg(long)]
        dry_run: bool,
        /// Target only one client (antigravity, claude-desktop, claude-code, cursor, opencode, codex, gemini, windsurf, vscode, copilot, zed)
        #[arg(long)]
        client: Option<String>,
        /// Overwrite existing custom entries
        #[arg(long)]
        force: bool,
        /// Remove managed DevCraft entries instead of adding them
        #[arg(long)]
        remove: bool,
        /// Also add a `devcraft-live` entry that bridges to a running GUI on --connect PORT
        #[arg(long)]
        live: Option<u16>,
    },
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
    /// Run MCP server (stdio or --http) or `mcp setup` to configure AI clients
    Mcp {
        #[command(subcommand)]
        action: Option<McpAction>,
    },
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

fn build_mcp_config(cli: &Cli) -> Result<mcp_host::McpRunConfig, String> {
    let param_check = ParamCheck::parse(&cli.param_check)?;
    Ok(mcp_host::McpRunConfig {
        compact: cli.compact,
        all_tools: cli.all_tools,
        structured: cli.structured,
        param_check,
        allow_paths: cli.allow_paths.clone(),
        require_allow_path: cli.require_allow_path,
        headless: cli.headless,
        connect: cli.connect.clone(),
        control_token: None,
        http_bind: cli.http.clone(),
        http_info_file: cli.http_info_file.clone(),
        http_token_file: cli.http_token_file.clone(),
    })
}

/// The start options a client is registered with: the same ones `mcp setup` was given, so a
/// folder lock is not lost on the way.
fn client_args(cli: &Cli) -> Result<Vec<String>, String> {
    ParamCheck::parse(&cli.param_check)?;
    if cli.connect.is_some() {
        return Err(
            "--connect cannot be registered; `mcp setup --live PORT` registers the DevCraft window"
                .into(),
        );
    }
    let mut args = vec!["--mcp".to_string()];
    for (on, flag) in [
        (cli.compact, "--compact"),
        (cli.all_tools, "--all-tools"),
        (cli.structured, "--structured"),
        (cli.headless, "--headless"),
        (cli.require_allow_path, "--require-allow-path"),
    ] {
        if on {
            args.push(flag.to_string());
        }
    }
    if cli.param_check != "off" {
        args.push("--param-check".to_string());
        args.push(cli.param_check.clone());
    }
    // A locked server refuses a workspace outside, so it is told which one it has.
    let locked = cli.require_allow_path || !cli.allow_paths.is_empty();
    let root = cli.root.clone().or_else(|| locked.then(workspace_root));
    if let Some(root) = &root {
        // The client starts the server in another folder, so a relative path would be lost.
        let full = root
            .canonicalize()
            .map_err(|e| format!("--root {}: {e}", root.display()))?;
        args.push("--root".to_string());
        args.push(craft_biz::confine::plain(full).display().to_string());
    }
    // Checked here, so a wrong folder is noticed now and not when the client starts.
    let lock = if cli.require_allow_path {
        Confinement::roots_required(&cli.allow_paths)?
    } else {
        Confinement::roots(&cli.allow_paths)?
    };
    if locked {
        let root = workspace_root();
        lock.check(&root.to_string_lossy(), false)
            .map_err(|e| format!("the workspace: {e}; name one inside with --root"))?;
    }
    for folder in lock.0.unwrap_or_default() {
        args.push("--allow-path".to_string());
        args.push(folder.display().to_string());
    }
    Ok(args)
}

fn run_mcp_setup(
    dry_run: bool,
    client: Option<String>,
    force: bool,
    remove: bool,
    live: Option<u16>,
    args: Vec<String>,
) -> Result<(), String> {
    let filter = match client {
        Some(ref c) => Some(ClientKind::parse(c)?),
        None => None,
    };
    let exe = std::env::current_exe()
        .map(|p| craft_biz::confine::plain(p).display().to_string())
        .unwrap_or_else(|_| "devcraft-mcp".to_string());
    let mut entries = vec![ServerEntry {
        server_name: "devcraft".to_string(),
        command: exe.clone(),
        args,
    }];
    if let Some(port) = live {
        entries.push(ServerEntry {
            server_name: "devcraft-live".to_string(),
            command: exe,
            args: vec![
                "--mcp".to_string(),
                "--connect".to_string(),
                format!("127.0.0.1:{port}"),
            ],
        });
    }
    let opts = SetupOptions {
        dry_run,
        force,
        remove,
    };
    let mut report = Vec::new();
    let mut left = Vec::new();
    for entry in &entries {
        for res in run_setup(entry, filter, &opts) {
            match res {
                Ok(out) => {
                    if matches!(
                        out.action,
                        SetupAction::SkippedCustom | SetupAction::SkippedUnparseable
                    ) {
                        left.push(format!("{} in {}", entry.server_name, out.client));
                    }
                    report.push(json!({
                        "server": entry.server_name,
                        "client": out.client,
                        "config_path": out.config_path,
                        "action": out.action,
                        "detail": out.detail,
                    }));
                }
                Err(err) => {
                    left.push(err.clone());
                    report.push(json!({
                        "server": entry.server_name,
                        "error": err,
                    }));
                }
            }
        }
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({ "dry_run": dry_run, "results": report }))
            .unwrap_or_default()
    );
    if left.is_empty() {
        return Ok(());
    }
    Err(format!(
        "left as they were: {}. An entry with other options (such as another folder lock) is only replaced or removed with --force.",
        left.join(", ")
    ))
}

fn main() {
    let cli = Cli::parse();
    if let Some(root) = cli.root.clone() {
        let _ = ROOT_OVERRIDE.set(root);
    }

    if cli.mcp || cli.http.is_some() {
        if !matches!(cli.command, None | Some(Commands::Mcp { action: None })) {
            eprintln!(
                "--mcp and --http cannot be combined with a CLI subcommand (use `devcraft-mcp mcp` or omit the subcommand)"
            );
            std::process::exit(2);
        }
        match build_mcp_config(&cli).and_then(mcp_host::run_mcp) {
            Ok(()) => return,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }

    let setup_args = client_args(&cli);
    let locked = cli.require_allow_path || !cli.allow_paths.is_empty();
    match cli.command {
        Some(Commands::Mcp {
            action:
                Some(McpAction::Setup {
                    dry_run,
                    client,
                    force,
                    remove,
                    live,
                }),
        }) => {
            // Removing an entry needs no valid folders: the locked one may be gone by now.
            let args = if remove {
                Ok(setup_args.unwrap_or_else(|_| vec!["--mcp".to_string()]))
            } else if locked && live.is_some() {
                Err("--live registers the DevCraft window, which does not know --allow-path; use one of them".to_string())
            } else {
                setup_args
            };
            if let Err(e) =
                args.and_then(|args| run_mcp_setup(dry_run, client, force, remove, live, args))
            {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        Some(Commands::Mcp { action: None }) => {
            if let Err(e) = build_mcp_config(&cli).and_then(mcp_host::run_mcp) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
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

#[cfg(test)]
fn listed_tools() -> Vec<Value> {
    mcp_host::annotated_tools()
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
        None => Cockpit::open(workspace_root()),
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
        let mut srv = craft_biz::mcp::Server::new(
            mcp_host::DevCraftHost::new(craft_biz::confine::Confinement::unrestricted()),
            craft_biz::mcp::ServerOptions::default(),
        );
        let init = |srv: &mut craft_biz::mcp::Server<mcp_host::DevCraftHost>, v: Option<&str>| {
            let params = match v {
                Some(ver) => serde_json::json!({ "protocolVersion": ver }),
                None => serde_json::json!({}),
            };
            let line = serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": params
            })
            .to_string();
            srv.handle_line(&line).unwrap()["result"]["protocolVersion"].clone()
        };
        assert_eq!(init(&mut srv, Some("2024-11-05")), "2024-11-05");
        assert_eq!(init(&mut srv, Some("2025-06-18")), "2025-06-18");
        assert_eq!(
            init(&mut srv, Some("1999-01-01")),
            craft_biz::mcp::PROTOCOL_VERSION
        );
        assert_eq!(init(&mut srv, None), craft_biz::mcp::PROTOCOL_VERSION);
    }

    use super::*;

    /// Without this the programs need VCRUNTIME140.dll, which a fresh Windows lacks.
    #[test]
    #[cfg(all(windows, target_env = "msvc"))]
    fn the_c_runtime_is_built_in() {
        let linked_in = std::hint::black_box(cfg!(target_feature = "crt-static"));
        assert!(linked_in, "see .cargo/config.toml");
    }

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
