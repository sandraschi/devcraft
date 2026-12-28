//! Inventory: what is installed on this machine, and whether the local LLM
//! servers are up.
//!
//! Four groups of tools (IDEs, terminal clients, CLI coding agents, LLM
//! harnesses) are found without running anything: the executable name is looked
//! up along `PATH` and a few well-known folders, all resolved from environment
//! variables (no drive letters). Versions are read only on request
//! (`--version`, short timeout, a few tools only).
//!
//! Local LLM runtimes (Ollama, llama-server, LM Studio) are also probed over
//! loopback HTTP. A runtime that was answering and is now gone is "AWOL": the
//! page and the tool explain what that means for the agents pointed at it and
//! give a recovery workflow. DevCraft remembers the last time each runtime was
//! seen running in `{workspace}/.devcraft/inventory_seen.json`.
//!
//! Nothing here opens a port or leaves the machine. The only write is that
//! small "last seen running" file.

use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long one loopback probe may wait for a connect or an answer.
pub const PROBE_TIMEOUT: Duration = Duration::from_millis(900);
/// How long `--version` may run before the tool is given up on.
pub const VERSION_TIMEOUT: Duration = Duration::from_secs(6);

/// An environment lookup. Tests pass their own map.
pub type EnvGet<'a> = &'a dyn Fn(&str) -> Option<String>;

fn env_get(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.trim().is_empty())
}

// ---------------------------------------------------------------------------
// Catalog
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Ide,
    Terminal,
    CodingAgent,
    Harness,
}

impl Category {
    pub const ALL: [Category; 4] = [
        Category::Ide,
        Category::Terminal,
        Category::CodingAgent,
        Category::Harness,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Category::Ide => "ide",
            Category::Terminal => "terminal",
            Category::CodingAgent => "coding_agent",
            Category::Harness => "harness",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Category::Ide => "IDEs and editors",
            Category::Terminal => "Terminal clients",
            Category::CodingAgent => "Coding agents (CLI)",
            Category::Harness => "LLM harnesses and assistants",
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Base {
    LocalAppData,
    AppData,
    ProgramFiles,
    Home,
}

/// A folder or file below an environment-derived base. `/` separates parts.
#[derive(Debug, Clone, Copy)]
struct Loc(Base, &'static str);

struct Spec {
    id: &'static str,
    name: &'static str,
    category: Category,
    /// Executable names without extension, searched along PATH and the extra folders.
    exes: &'static [&'static str],
    /// Exact files that count as installed (installer locations off PATH).
    files: &'static [Loc],
    /// Safe to run `--version` on this tool.
    version: bool,
    note: &'static str,
}

const TOOLS: &[Spec] = &[
    Spec {
        id: "cursor",
        name: "Cursor",
        category: Category::Ide,
        exes: &["cursor"],
        files: &[Loc(Base::LocalAppData, "Programs/cursor/Cursor.exe")],
        version: true,
        note: "VS Code fork with built-in agent",
    },
    Spec {
        id: "vscode",
        name: "VS Code",
        category: Category::Ide,
        exes: &["code"],
        files: &[
            Loc(Base::LocalAppData, "Programs/Microsoft VS Code/Code.exe"),
            Loc(Base::ProgramFiles, "Microsoft VS Code/Code.exe"),
        ],
        version: true,
        note: "Ollama's extension adds models to VS Code Chat",
    },
    Spec {
        id: "windsurf",
        name: "Windsurf",
        category: Category::Ide,
        exes: &["windsurf"],
        files: &[Loc(Base::LocalAppData, "Programs/Windsurf/Windsurf.exe")],
        version: true,
        note: "",
    },
    Spec {
        id: "antigravity",
        name: "Antigravity IDE",
        category: Category::Ide,
        exes: &["antigravity"],
        files: &[Loc(
            Base::LocalAppData,
            "Programs/Antigravity/Antigravity.exe",
        )],
        version: false,
        note: "Google's IDE; the agy CLI is listed under coding agents",
    },
    Spec {
        id: "zed",
        name: "Zed",
        category: Category::Ide,
        exes: &["zed"],
        files: &[
            Loc(Base::LocalAppData, "Programs/Zed/zed.exe"),
            Loc(Base::LocalAppData, "Programs/Zed/bin/zed.exe"),
            Loc(Base::LocalAppData, "Programs/Zed Preview/bin/zed.exe"),
        ],
        version: false,
        note: "First-class Ollama and LM Studio provider",
    },
    Spec {
        id: "claude-desktop",
        name: "Claude Desktop",
        category: Category::Ide,
        exes: &[],
        files: &[Loc(Base::LocalAppData, "AnthropicClaude/claude.exe")],
        version: false,
        note: "Standalone build only; the Store (MSIX) build is not detected",
    },
    Spec {
        id: "windows-terminal",
        name: "Windows Terminal",
        category: Category::Terminal,
        exes: &["wt"],
        files: &[],
        version: false,
        note: "",
    },
    Spec {
        id: "pwsh",
        name: "PowerShell 7",
        category: Category::Terminal,
        exes: &["pwsh"],
        files: &[Loc(Base::ProgramFiles, "PowerShell/7/pwsh.exe")],
        version: true,
        note: "",
    },
    Spec {
        id: "powershell",
        name: "Windows PowerShell",
        category: Category::Terminal,
        exes: &["powershell"],
        files: &[],
        version: false,
        note: "The 5.1 shell that ships with Windows",
    },
    Spec {
        id: "wezterm",
        name: "WezTerm",
        category: Category::Terminal,
        exes: &["wezterm"],
        files: &[Loc(Base::ProgramFiles, "WezTerm/wezterm.exe")],
        version: true,
        note: "",
    },
    Spec {
        id: "alacritty",
        name: "Alacritty",
        category: Category::Terminal,
        exes: &["alacritty"],
        files: &[Loc(Base::ProgramFiles, "Alacritty/alacritty.exe")],
        version: true,
        note: "",
    },
    Spec {
        id: "claude",
        name: "Claude Code",
        category: Category::CodingAgent,
        exes: &["claude"],
        files: &[Loc(Base::Home, ".local/bin/claude.exe")],
        version: true,
        note: "Anthropic; reaches Ollama through the Anthropic-compatible API",
    },
    Spec {
        id: "opencode",
        name: "OpenCode",
        category: Category::CodingAgent,
        exes: &["opencode"],
        files: &[],
        version: true,
        note: "Open source, any provider",
    },
    Spec {
        id: "codex",
        name: "Codex CLI",
        category: Category::CodingAgent,
        exes: &["codex"],
        files: &[],
        version: true,
        note: "OpenAI",
    },
    Spec {
        id: "copilot",
        name: "Copilot CLI",
        category: Category::CodingAgent,
        exes: &["copilot"],
        files: &[],
        version: true,
        note: "GitHub",
    },
    Spec {
        id: "droid",
        name: "Droid",
        category: Category::CodingAgent,
        exes: &["droid"],
        files: &[Loc(Base::Home, "bin/droid.exe")],
        version: true,
        note: "Factory; wants a 64k context or more",
    },
    Spec {
        id: "cline",
        name: "Cline CLI",
        category: Category::CodingAgent,
        exes: &["cline"],
        files: &[],
        version: true,
        note: "",
    },
    Spec {
        id: "qwen",
        name: "Qwen Code",
        category: Category::CodingAgent,
        exes: &["qwen"],
        files: &[],
        version: true,
        note: "Alibaba; a Gemini CLI fork tuned for Qwen3-Coder",
    },
    Spec {
        id: "gemini",
        name: "Gemini CLI",
        category: Category::CodingAgent,
        exes: &["gemini"],
        files: &[],
        version: true,
        note: "",
    },
    Spec {
        id: "agy",
        name: "Antigravity CLI (agy)",
        category: Category::CodingAgent,
        // The Antigravity installer ships the CLI as `agy-node.cmd` in
        // %APPDATA%\Antigravity\bin (it runs Antigravity.exe as node).
        exes: &["agy", "agy-node"],
        files: &[Loc(Base::AppData, "Antigravity/bin/agy-node.cmd")],
        version: false,
        note: "",
    },
    Spec {
        id: "aider",
        name: "Aider",
        category: Category::CodingAgent,
        exes: &["aider"],
        files: &[],
        version: true,
        note: "",
    },
    Spec {
        id: "goose",
        name: "Goose",
        category: Category::CodingAgent,
        exes: &["goose"],
        files: &[],
        version: true,
        note: "",
    },
    Spec {
        id: "dsh",
        name: "DeepSeek Harness (dsh)",
        category: Category::Harness,
        exes: &["dsh"],
        files: &[],
        version: true,
        note: "Everything is a plugin; basis for DSHCraft",
    },
    Spec {
        id: "pi",
        name: "Pi",
        category: Category::Harness,
        exes: &["pi"],
        files: &[],
        version: true,
        note: "Minimal harness, four tools, extends itself",
    },
    Spec {
        id: "omp",
        name: "Oh My Pi (omp)",
        category: Category::Harness,
        exes: &["omp"],
        files: &[],
        version: true,
        note: "Pi fork with hash-anchored edits, LSP and debugger",
    },
    Spec {
        id: "hermes",
        name: "Hermes Agent",
        category: Category::Harness,
        exes: &["hermes"],
        files: &[Loc(Base::LocalAppData, "hermes/bin/hermes.exe")],
        version: true,
        note: "Nous Research; self-improving assistant with memory and skills",
    },
    Spec {
        id: "openclaw",
        name: "OpenClaw",
        category: Category::Harness,
        exes: &["openclaw"],
        files: &[],
        version: true,
        note: "Always-on assistant over messaging apps; treat inbound DMs as untrusted",
    },
];

struct RuntimeSpec {
    id: &'static str,
    name: &'static str,
    exes: &'static [&'static str],
    files: &'static [Loc],
    /// Environment variable that overrides the endpoint (`host:port`).
    host_env: &'static str,
    default_port: u16,
    health_path: &'static str,
    process_image: &'static str,
    /// Environment variable that names the binary when it sits off PATH.
    bin_env: &'static str,
}

const RUNTIMES: &[RuntimeSpec] = &[
    RuntimeSpec {
        id: "ollama",
        name: "Ollama",
        exes: &["ollama"],
        files: &[Loc(Base::LocalAppData, "Programs/Ollama/ollama.exe")],
        host_env: "OLLAMA_HOST",
        default_port: 11434,
        health_path: "/api/version",
        process_image: "ollama",
        bin_env: "",
    },
    RuntimeSpec {
        id: "llama-server",
        name: "llama-server (llama.cpp)",
        exes: &["llama-server"],
        files: &[],
        host_env: "DEVCRAFT_LLAMA_SERVER",
        default_port: 8080,
        health_path: "/health",
        process_image: "llama-server",
        bin_env: "DEVCRAFT_LLAMA_SERVER_BIN",
    },
    RuntimeSpec {
        id: "lmstudio",
        name: "LM Studio server",
        exes: &["lms"],
        files: &[Loc(Base::LocalAppData, "Programs/LM Studio/LM Studio.exe")],
        host_env: "DEVCRAFT_LMSTUDIO",
        default_port: 1234,
        health_path: "/v1/models",
        process_image: "LM Studio",
        bin_env: "",
    },
];

// ---------------------------------------------------------------------------
// Locating tools
// ---------------------------------------------------------------------------

#[cfg(windows)]
const EXTS: &[&str] = &["exe", "cmd", "bat", "com", "ps1"];
#[cfg(not(windows))]
const EXTS: &[&str] = &[""];

fn resolve(loc: Loc, get: EnvGet) -> Option<PathBuf> {
    let base = match loc.0 {
        Base::LocalAppData => get("LOCALAPPDATA")?,
        Base::AppData => get("APPDATA")?,
        Base::ProgramFiles => get("ProgramFiles")?,
        Base::Home => get("USERPROFILE").or_else(|| get("HOME"))?,
    };
    let mut path = PathBuf::from(base);
    for part in loc.1.split('/').filter(|part| !part.is_empty()) {
        path.push(part);
    }
    Some(path)
}

/// `PATH` first, then the folders where npm, Bun, uv, cargo, scoop and the
/// Hermes installer put shims, then `DEVCRAFT_INVENTORY_DIRS` for anything
/// elsewhere (separated like `PATH`).
pub fn search_dirs(get: EnvGet) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(path) = get("PATH").or_else(|| get("Path")) {
        dirs.extend(std::env::split_paths(&path));
    }
    for loc in [
        Loc(Base::AppData, "npm"),
        Loc(Base::Home, ".bun/bin"),
        Loc(Base::Home, ".local/bin"),
        Loc(Base::Home, ".cargo/bin"),
        Loc(Base::Home, "scoop/shims"),
        Loc(Base::LocalAppData, "hermes/bin"),
        Loc(Base::LocalAppData, "Microsoft/WindowsApps"),
        // Installers that keep their command line shims off PATH.
        Loc(Base::AppData, "Antigravity/bin"),
        Loc(Base::LocalAppData, "Programs/Zed/bin"),
        Loc(Base::LocalAppData, "Programs/Zed Preview/bin"),
    ] {
        if let Some(dir) = resolve(loc, get) {
            dirs.push(dir);
        }
    }
    if let Some(extra) = get("DEVCRAFT_INVENTORY_DIRS") {
        dirs.extend(std::env::split_paths(&extra));
    }
    dirs
}

fn find_exe(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    for dir in dirs {
        for ext in EXTS {
            let file = if ext.is_empty() {
                name.to_string()
            } else {
                format!("{name}.{ext}")
            };
            let candidate = dir.join(file);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// The first hit and how it was found (`path` or `known folder`).
fn locate(
    exes: &[&str],
    files: &[Loc],
    dirs: &[PathBuf],
    get: EnvGet,
) -> Option<(PathBuf, &'static str)> {
    for name in exes {
        if let Some(found) = find_exe(dirs, name) {
            return Some((found, "path"));
        }
    }
    for loc in files {
        if let Some(file) = resolve(*loc, get) {
            if file.is_file() {
                return Some((file, "known folder"));
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Results
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct ToolRow {
    pub id: String,
    pub name: String,
    pub category: Category,
    pub present: bool,
    pub path: String,
    pub via: String,
    pub version: Option<String>,
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeState {
    /// Probing was off; nothing is known.
    Unprobed,
    NotInstalled,
    /// Installed, nothing listening, no process.
    Stopped,
    /// A process exists or the port accepts connections, but there is no valid answer.
    NotAnswering,
    /// Up and loading its model (HTTP 503 "loading").
    Loading,
    Running,
    /// Something answered, but not like this runtime (wrong status).
    Foreign,
}

impl RuntimeState {
    pub fn label(self) -> &'static str {
        match self {
            RuntimeState::Unprobed => "not checked",
            RuntimeState::NotInstalled => "not installed",
            RuntimeState::Stopped => "stopped",
            RuntimeState::NotAnswering => "not answering",
            RuntimeState::Loading => "loading model",
            RuntimeState::Running => "running",
            RuntimeState::Foreign => "port taken",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Probe {
    /// Connection refused, unreachable or timed out.
    NoListener,
    Http {
        status: u16,
        body: String,
    },
    /// Something accepted the connection but sent no valid HTTP answer.
    NotHttp,
}

#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub title: String,
    pub detail: String,
    pub command: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Diagnosis {
    pub headline: String,
    /// What happened to the runtime, in plain words.
    pub what_happened: String,
    /// What it means for DevCraft and for the agents pointed at it.
    pub meaning: String,
    /// What the person sees in their tools when this happens.
    pub symptoms: Vec<String>,
    /// The recovery workflow, in order.
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Runtime {
    pub id: String,
    pub name: String,
    pub binary: String,
    pub endpoint: String,
    pub state: RuntimeState,
    pub detail: String,
    pub pids: Vec<u32>,
    /// When DevCraft last saw this runtime answering, if ever.
    pub last_running: Option<String>,
    /// It answered before and is gone now: absent without leave.
    pub awol: bool,
    pub diagnosis: Option<Diagnosis>,
}

impl Runtime {
    /// Worth a warning on the rail: it vanished, or something else took its port.
    pub fn needs_attention(&self) -> bool {
        self.awol || self.state == RuntimeState::Foreign
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CategoryCount {
    pub category: Category,
    pub found: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Inventory {
    pub tools: Vec<ToolRow>,
    pub runtimes: Vec<Runtime>,
    pub summary: Vec<CategoryCount>,
    pub probed: bool,
    pub versions: bool,
    /// Every folder the scan looked in, in order (PATH first), so a miss can be explained.
    pub searched: Vec<String>,
}

impl Inventory {
    pub fn attention_count(&self) -> usize {
        self.runtimes.iter().filter(|r| r.needs_attention()).count()
    }

    pub fn found_total(&self) -> usize {
        self.tools.iter().filter(|t| t.present).count()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Run `--version` on tools that allow it.
    pub versions: bool,
    /// Probe the runtimes over loopback and look for their processes.
    pub probe: bool,
}

// ---------------------------------------------------------------------------
// Probing
// ---------------------------------------------------------------------------

#[cfg(windows)]
fn quiet(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    // CREATE_NO_WINDOW: no console flashes from the GUI.
    command.creation_flags(0x0800_0000);
}

#[cfg(not(windows))]
fn quiet(_command: &mut Command) {}

/// One GET over plain HTTP/1.0 on loopback. No TLS, no redirects.
pub fn probe_http(hostport: &str, path: &str, timeout: Duration) -> Probe {
    let addrs = match hostport.to_socket_addrs() {
        Ok(addrs) => addrs,
        Err(_) => return Probe::NoListener,
    };
    for addr in addrs {
        let Ok(mut stream) = TcpStream::connect_timeout(&addr, timeout) else {
            continue;
        };
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(timeout));
        let request =
            format!("GET {path} HTTP/1.0\r\nHost: {hostport}\r\nConnection: close\r\n\r\n");
        if stream.write_all(request.as_bytes()).is_err() {
            return Probe::NotHttp;
        }
        let mut raw: Vec<u8> = Vec::new();
        let mut chunk = [0_u8; 1024];
        while raw.len() < 4096 {
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => raw.extend_from_slice(&chunk[..n]),
                Err(_) => break,
            }
        }
        return parse_http(&String::from_utf8_lossy(&raw));
    }
    Probe::NoListener
}

fn parse_http(text: &str) -> Probe {
    let Some(first) = text.lines().next() else {
        return Probe::NotHttp;
    };
    let mut parts = first.split_whitespace();
    let proto = parts.next().unwrap_or("");
    if !proto.starts_with("HTTP/") {
        return Probe::NotHttp;
    }
    let Some(status) = parts.next().and_then(|s| s.parse::<u16>().ok()) else {
        return Probe::NotHttp;
    };
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or("")
        .trim()
        .chars()
        .take(160)
        .collect();
    Probe::Http { status, body }
}

/// Process ids of every process whose image is `image` (no extension).
pub fn pids_of(image: &str) -> Vec<u32> {
    #[cfg(windows)]
    {
        let mut command = Command::new("tasklist");
        command
            .args([
                "/FI",
                &format!("IMAGENAME eq {image}.exe"),
                "/FO",
                "CSV",
                "/NH",
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        quiet(&mut command);
        match command.output() {
            Ok(out) => parse_tasklist_csv(&String::from_utf8_lossy(&out.stdout)),
            Err(_) => Vec::new(),
        }
    }
    #[cfg(not(windows))]
    {
        // visible: not a Windows program, there is no console to hide.
        let mut command = Command::new("pgrep");
        command
            .args(["-x", image])
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        match command.output() {
            Ok(out) => String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|line| line.trim().parse().ok())
                .collect(),
            Err(_) => Vec::new(),
        }
    }
}

/// `"llama-server.exe","12345","Console","1","1,234 K"` per line; the "no
/// tasks" notice has no quotes and yields nothing.
pub fn parse_tasklist_csv(text: &str) -> Vec<u32> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if !line.starts_with('"') {
                return None;
            }
            line.trim_matches('"')
                .split("\",\"")
                .nth(1)
                .and_then(|pid| pid.trim().parse().ok())
        })
        .collect()
}

/// `--version` with a hard timeout. The first non-empty line, trimmed.
pub fn probe_version(path: &Path, timeout: Duration) -> Option<String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut command = if ext == "ps1" {
        let mut c = Command::new("powershell");
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(path);
        c
    } else {
        Command::new(path)
    };
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    quiet(&mut command);
    let mut child = command.spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => return None,
        }
    }
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_string(&mut out);
    }
    if out.trim().is_empty() {
        if let Some(mut stderr) = child.stderr.take() {
            let _ = stderr.read_to_string(&mut out);
        }
    }
    first_line(&out)
}

fn first_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(80).collect())
}

/// `OLLAMA_HOST` style values to a `host:port` that can be dialled:
/// scheme dropped, `0.0.0.0` and a bare `:port` mapped to loopback.
pub fn normalize_hostport(raw: &str, default_port: u16) -> String {
    let mut text = raw.trim();
    for scheme in ["http://", "https://"] {
        if let Some(rest) = text.strip_prefix(scheme) {
            text = rest;
        }
    }
    let text = text.trim_end_matches('/');
    let (host, port) = match text.rsplit_once(':') {
        Some((host, port)) if port.parse::<u16>().is_ok() => (host, port.to_string()),
        _ => (text, default_port.to_string()),
    };
    let host = match host {
        "" | "0.0.0.0" | "::" | "[::]" => "127.0.0.1",
        other => other,
    };
    format!("{host}:{port}")
}

/// The state from what was seen. Pure, so every case is a test.
pub fn classify(installed: bool, pids: &[u32], probe: &Probe) -> RuntimeState {
    match probe {
        Probe::Http { status, .. } if (200..300).contains(status) => RuntimeState::Running,
        Probe::Http { status, body }
            if *status == 503 && body.to_ascii_lowercase().contains("loading") =>
        {
            RuntimeState::Loading
        }
        Probe::Http { .. } => RuntimeState::Foreign,
        Probe::NotHttp => RuntimeState::NotAnswering,
        Probe::NoListener => {
            if !pids.is_empty() {
                RuntimeState::NotAnswering
            } else if installed {
                RuntimeState::Stopped
            } else {
                RuntimeState::NotInstalled
            }
        }
    }
}

// ---------------------------------------------------------------------------
// "Last seen running" memory
// ---------------------------------------------------------------------------

fn seen_path(root: &Path) -> PathBuf {
    root.join(".devcraft").join("inventory_seen.json")
}

/// Runtime id to the local time it was last seen running. Missing or corrupt
/// files read as empty.
pub fn load_seen(root: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(seen_path(root))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_seen(root: &Path, seen: &BTreeMap<String, String>) {
    let path = seen_path(root);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(seen) {
        let _ = std::fs::write(path, text);
    }
}

// ---------------------------------------------------------------------------
// Scan
// ---------------------------------------------------------------------------

/// Scan this machine with the real environment, process list and network.
pub fn scan(root: &Path, opts: Options) -> Inventory {
    scan_with(
        Some(root),
        opts,
        &env_get,
        &pids_of,
        &|hostport, path| probe_http(hostport, path, PROBE_TIMEOUT),
        &|path| probe_version(path, VERSION_TIMEOUT),
    )
}

/// The scan with every outside lookup injected.
pub fn scan_with(
    root: Option<&Path>,
    opts: Options,
    get: EnvGet,
    pids: &dyn Fn(&str) -> Vec<u32>,
    probe: &dyn Fn(&str, &str) -> Probe,
    version: &dyn Fn(&Path) -> Option<String>,
) -> Inventory {
    let dirs = search_dirs(get);

    let mut tools = Vec::new();
    for spec in TOOLS {
        let hit = locate(spec.exes, spec.files, &dirs, get);
        let (path, via) = match &hit {
            Some((path, via)) => (crate::clean_display_path(path), (*via).to_string()),
            None => (String::new(), String::new()),
        };
        let version = match (&hit, opts.versions && spec.version) {
            (Some((path, _)), true) => version(path),
            _ => None,
        };
        tools.push(ToolRow {
            id: spec.id.to_string(),
            name: spec.name.to_string(),
            category: spec.category,
            present: hit.is_some(),
            path,
            via,
            version,
            note: spec.note.to_string(),
        });
    }

    let mut seen = root.map(load_seen).unwrap_or_default();
    let mut seen_changed = false;
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();

    let mut runtimes = Vec::new();
    for spec in RUNTIMES {
        let bin_override = get(spec.bin_env)
            .map(PathBuf::from)
            .filter(|path| !spec.bin_env.is_empty() && path.is_file());
        let hit = match bin_override {
            Some(path) => Some((path, "environment")),
            None => locate(spec.exes, spec.files, &dirs, get),
        };
        let hostport =
            normalize_hostport(&get(spec.host_env).unwrap_or_default(), spec.default_port);
        let endpoint = format!("http://{hostport}");
        let installed = hit.is_some();
        let binary = hit
            .as_ref()
            .map(|(path, _)| crate::clean_display_path(path))
            .unwrap_or_default();

        let (state, detail, found_pids) = if opts.probe {
            let seen_probe = probe(&hostport, spec.health_path);
            let found_pids = pids(spec.process_image);
            let state = classify(installed, &found_pids, &seen_probe);
            let detail = match &seen_probe {
                Probe::Http { status, body } if body.is_empty() => format!("HTTP {status}"),
                Probe::Http { status, body } => format!("HTTP {status}: {body}"),
                Probe::NotHttp => "connected, but no valid HTTP answer".to_string(),
                Probe::NoListener => "nothing listening".to_string(),
            };
            (state, detail, found_pids)
        } else {
            (RuntimeState::Unprobed, String::new(), Vec::new())
        };

        if state == RuntimeState::Running {
            seen.insert(spec.id.to_string(), stamp.clone());
            seen_changed = true;
        }
        let last_running = seen.get(spec.id).cloned();
        let awol = last_running.is_some()
            && matches!(state, RuntimeState::Stopped | RuntimeState::NotAnswering);
        let diagnosis = diagnose(
            spec.id,
            state,
            &found_pids,
            &endpoint,
            &binary,
            &detail,
            last_running.as_deref(),
        );
        runtimes.push(Runtime {
            id: spec.id.to_string(),
            name: spec.name.to_string(),
            binary,
            endpoint,
            state,
            detail,
            pids: found_pids,
            last_running,
            awol,
            diagnosis,
        });
    }
    if seen_changed {
        if let Some(root) = root {
            save_seen(root, &seen);
        }
    }

    let summary = Category::ALL
        .iter()
        .map(|category| {
            let of: Vec<&ToolRow> = tools.iter().filter(|t| t.category == *category).collect();
            CategoryCount {
                category: *category,
                found: of.iter().filter(|t| t.present).count(),
                total: of.len(),
            }
        })
        .collect();

    Inventory {
        tools,
        runtimes,
        summary,
        probed: opts.probe,
        versions: opts.versions,
        searched: dirs
            .iter()
            .map(|dir| crate::clean_display_path(dir))
            .collect(),
    }
}

// ---------------------------------------------------------------------------
// Diagnosis and recovery workflows
// ---------------------------------------------------------------------------

fn step(title: &str, detail: &str, command: Option<&str>) -> Step {
    Step {
        title: title.to_string(),
        detail: detail.to_string(),
        command: command.map(str::to_string),
    }
}

fn port_of(endpoint: &str) -> String {
    endpoint
        .rsplit_once(':')
        .map(|(_, port)| port.trim_end_matches('/').to_string())
        .unwrap_or_default()
}

/// Plain-language explanation and recovery workflow for a runtime that is not
/// running. `None` while it is running, or when nothing was probed.
pub fn diagnose(
    id: &str,
    state: RuntimeState,
    pids: &[u32],
    endpoint: &str,
    binary: &str,
    detail: &str,
    last_running: Option<&str>,
) -> Option<Diagnosis> {
    if matches!(state, RuntimeState::Running | RuntimeState::Unprobed) {
        return None;
    }
    match id {
        "llama-server" => Some(llama_server(
            state,
            pids,
            endpoint,
            binary,
            detail,
            last_running,
        )),
        "ollama" => Some(ollama(state, pids, endpoint, last_running)),
        "lmstudio" => Some(lmstudio(state, endpoint, last_running)),
        _ => None,
    }
}

fn was(last_running: Option<&str>) -> String {
    match last_running {
        Some(when) => {
            format!(" DevCraft last saw it answering at {when}, so it has gone missing since.")
        }
        None => String::new(),
    }
}

fn llama_server(
    state: RuntimeState,
    pids: &[u32],
    endpoint: &str,
    binary: &str,
    detail: &str,
    last_running: Option<&str>,
) -> Diagnosis {
    let port = port_of(endpoint);
    let health = format!("curl.exe -s {endpoint}/health");
    let pid_text = pids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let first_pid = pids
        .first()
        .map(u32::to_string)
        .unwrap_or_else(|| "<pid>".to_string());

    let meaning = format!(
        "DevCraft itself does not need llama-server. Agents and harnesses whose model provider points at {endpoint} do. \
When the server is gone they fail with 'connection refused', ECONNREFUSED or 'fetch failed', or they hang: many clients retry quietly for minutes, \
so the symptom looks like a frozen agent and not like a missing server."
    );
    let symptoms = vec![
        "A harness or agent prints 'connection refused', ECONNREFUSED or 'fetch failed' for the local provider.".to_string(),
        "A session sits on 'thinking' and never returns, because the client keeps retrying a dead endpoint.".to_string(),
        "After a restart without --jinja the server answers, but tool calls are ignored or rejected, so agents cannot edit files or run commands.".to_string(),
    ];

    let what_happened;
    let headline;
    let mut steps: Vec<Step> = Vec::new();

    match state {
        RuntimeState::Stopped => {
            headline = "llama-server is not running".to_string();
            what_happened = format!(
                "Nothing listens on {endpoint} and no llama-server process exists.{} It was never started, it exited (a crash, or the terminal it ran in was closed), or the machine restarted and nothing launches it at login.",
                was(last_running)
            );
            steps.push(step(
                "Confirm it is really down",
                "A healthy server answers {\"status\":\"ok\"}. A refused connection confirms the diagnosis.",
                Some(&health),
            ));
            steps.push(step(
                "Make sure no copy is half alive",
                "A leftover process holds the GPU memory and makes the next start fail with out of memory.",
                Some("Get-Process llama-server -ErrorAction SilentlyContinue | Select-Object Id,StartTime,WorkingSet64"),
            ));
        }
        RuntimeState::NotAnswering => {
            headline = "llama-server is running but not answering".to_string();
            let who = if pids.is_empty() {
                "The port accepts connections".to_string()
            } else {
                format!("A llama-server process exists (pid {pid_text})")
            };
            what_happened = format!(
                "{who}, but there is no valid answer to /health ({detail}).{} Usual causes: the model load is stuck, the process is wedged after a GPU or driver error, or it listens on a different port than {endpoint}.",
                was(last_running)
            );
            steps.push(step(
                "Check whether it is just busy loading",
                "Watch GPU memory for about a minute. If it is growing, the model is still loading; wait. If it is flat at a high value with no activity, the process is wedged.",
                Some("nvidia-smi"),
            ));
            steps.push(step(
                "Check which port it really listens on",
                &format!(
                    "If it was started with another --port, DevCraft probes the wrong one. Either point the harnesses at the real port, or set DEVCRAFT_LLAMA_SERVER=127.0.0.1:<port> so this page follows it (this page now probes port {port})."
                ),
                Some("Get-NetTCPConnection -State Listen -OwningProcess (Get-Process llama-server).Id | Select-Object LocalAddress,LocalPort"),
            ));
            steps.push(step(
                "If it is managed by NSSM, restart the service",
                "Open the Services page and restart the service there. Never kill the child process of an NSSM service: the service manager then fights you.",
                None,
            ));
            steps.push(step(
                "Otherwise kill the whole process tree",
                "A plain Stop-Process leaves orphans that keep the port and the GPU memory. /T takes the children too. Only do this after the wait above shows no progress.",
                Some(&format!("taskkill /PID {first_pid} /T /F")),
            ));
        }
        RuntimeState::Loading => {
            headline = "llama-server is still loading its model".to_string();
            what_happened = format!(
                "The server is up on {endpoint} and answers /health with 503 while the model loads ({detail}). Large GGUF files take minutes to read from disk and move to the GPU. This is normal for as long as it lasts."
            );
            steps.push(step(
                "Wait, and watch progress",
                "GPU memory should climb toward the model size. When /health returns {\"status\":\"ok\"} this page turns to running by itself on the next re-check.",
                Some("nvidia-smi"),
            ));
            steps.push(step(
                "If nothing changes for about ten minutes, treat it as stuck",
                "Memory flat and disk idle means the load is wedged. Follow the not-answering workflow: restart the service, or kill the process tree.",
                Some(&format!("taskkill /PID {first_pid} /T /F")),
            ));
        }
        RuntimeState::Foreign => {
            headline = "Something else is using the llama-server port".to_string();
            what_happened = format!(
                "Something answered on {endpoint}, but not like llama-server ({detail}). Another program holds the port, so a real llama-server cannot bind it and agents talk to the wrong service."
            );
            steps.push(step(
                "Find out who owns the port",
                "Look up the process id that listens, then its name.",
                Some(&format!(
                    "Get-NetTCPConnection -LocalPort {port} -State Listen | Select-Object OwningProcess"
                )),
            ));
            steps.push(step(
                "Stop that program, or move llama-server",
                "Either stop the other program, or start llama-server on a free port with --port and update the harnesses' base URL. Set DEVCRAFT_LLAMA_SERVER=127.0.0.1:<port> so this page follows it.",
                None,
            ));
        }
        _ => {
            headline = "llama-server is not installed".to_string();
            what_happened = format!(
                "llama-server was not found on PATH or in the usual folders, and nothing answers on {endpoint}."
            );
            steps.push(step(
                "Get a llama.cpp build",
                "Download a release build for your GPU (the CUDA build for an NVIDIA card) from the llama.cpp releases page on GitHub, unpack it to a folder of your choice and add that folder to PATH. A folder off PATH works too: set DEVCRAFT_LLAMA_SERVER_BIN to the exe, or DEVCRAFT_INVENTORY_DIRS to the folder.",
                None,
            ));
            steps.push(step(
                "Or skip it for now",
                "Ollama covers the same ground for most harnesses. Point them at Ollama instead (see the last step) and come back to llama-server when you need its flags or a model Ollama does not carry.",
                None,
            ));
        }
    }

    if matches!(
        state,
        RuntimeState::Stopped | RuntimeState::NotAnswering | RuntimeState::Foreign
    ) {
        let exe = if binary.is_empty() {
            "llama-server".to_string()
        } else {
            format!("\"{binary}\"")
        };
        steps.push(step(
            "Start it in a visible terminal first",
            "Run it in the foreground so its errors are readable: a wrong model path, out of VRAM (lower -c or -ngl, or use a smaller quant) or missing CUDA DLLs all show up in the first lines. --jinja is required for tool calls; without it agents cannot use tools.",
            Some(&format!(
                "{exe} -m \"<path\\to\\model.gguf>\" --host 127.0.0.1 --port {port} -c 65536 -ngl 99 --jinja"
            )),
        ));
        steps.push(step(
            "Wait for the load, then verify",
            "The model takes a while to load; /health answers 503 until it is ready. Re-check on this page. Running means /health answered 200.",
            Some(&health),
        ));
        steps.push(step(
            "Make it stay up",
            "Run llama-server as an NSSM service with restart on exit (Services page, Create), so a crash or a reboot does not leave the harnesses pointing at nothing. After that, restart it from the Services page, never by killing the process.",
            None,
        ));
    }
    steps.push(step(
        "If you cannot fix it right now, switch the harnesses to Ollama",
        "Ollama runs as its own service and its launcher wires many agents to a model in one step. This keeps work moving while llama-server is down.",
        Some("ollama launch <agent> --model <model>"),
    ));

    Diagnosis {
        headline,
        what_happened,
        meaning,
        symptoms,
        steps,
    }
}

fn ollama(
    state: RuntimeState,
    pids: &[u32],
    endpoint: &str,
    last_running: Option<&str>,
) -> Diagnosis {
    let headline = match state {
        RuntimeState::NotInstalled => "Ollama is not installed",
        RuntimeState::Stopped => "Ollama is not running",
        RuntimeState::NotAnswering => "Ollama is running but not answering",
        RuntimeState::Loading => "Ollama is busy",
        _ => "Something else is using the Ollama port",
    };
    let what_happened = format!(
        "No valid answer from {endpoint} ({} process found).{}",
        pids.len(),
        was(last_running)
    );
    Diagnosis {
        headline: headline.to_string(),
        what_happened,
        meaning: format!(
            "The Chat dock (Ctrl+J) talks only to Ollama at {endpoint}, and every agent started with 'ollama launch' uses it. Without it the dock shows an error and those agents cannot reach a model."
        ),
        symptoms: vec![
            "The Chat dock says Ollama is unreachable or shows 'Waiting for Ollama'.".to_string(),
            "'ollama launch' agents report a connection error.".to_string(),
        ],
        steps: vec![
            step("Check the service", "Start the Ollama desktop app or the service, then re-check. If it runs under NSSM, restart it from the Services page.", Some("ollama serve")),
            step("Check the answer", "A healthy Ollama returns its version.", Some(&format!("curl.exe -s {endpoint}/api/version"))),
            step("Raise the context length", "Agents degrade after a few turns at the default context. Set OLLAMA_CONTEXT_LENGTH to 65536 or more and restart Ollama.", None),
        ],
    }
}

fn lmstudio(state: RuntimeState, endpoint: &str, last_running: Option<&str>) -> Diagnosis {
    let headline = match state {
        RuntimeState::NotInstalled => "LM Studio is not installed",
        RuntimeState::Stopped => "The LM Studio server is not running",
        _ => "The LM Studio server is not answering",
    };
    Diagnosis {
        headline: headline.to_string(),
        what_happened: format!(
            "No valid answer from {endpoint}.{} LM Studio only serves while its local server is switched on.",
            was(last_running)
        ),
        meaning: "Clients configured for LM Studio's OpenAI-compatible endpoint fail with connection errors until the server is started.".to_string(),
        symptoms: vec!["Connection refused from any client pointed at the LM Studio endpoint.".to_string()],
        steps: vec![
            step("Start the server", "Switch the local server on in LM Studio (Developer tab), or from a terminal.", Some("lms server start")),
            step("Verify", "A healthy server lists its models.", Some(&format!("curl.exe -s {endpoint}/v1/models"))),
        ],
    }
}

// ---------------------------------------------------------------------------
// MCP / CLI tool
// ---------------------------------------------------------------------------

pub const TOOL_NAME: &str = "devcraft_inventory";

fn flag(args: &Value, key: &str, default: bool) -> bool {
    match args.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => {
            matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes")
        }
        _ => default,
    }
}

/// `devcraft_inventory`: everything found, plus runtime health and any
/// diagnosis. Arguments: `versions` (default false), `probe` (default true),
/// `category` (`ide`, `terminal`, `coding_agent`, `harness`).
pub fn call(root: &Path, args: &Value) -> Result<Value, String> {
    let opts = Options {
        versions: flag(args, "versions", false),
        probe: flag(args, "probe", true),
    };
    let mut inventory = scan(root, opts);
    if let Some(category) = args.get("category").and_then(Value::as_str) {
        let wanted = category.trim().to_ascii_lowercase();
        if !wanted.is_empty() {
            if !Category::ALL.iter().any(|c| c.key() == wanted) {
                return Err(format!(
                    "unknown category {wanted}; use ide, terminal, coding_agent or harness"
                ));
            }
            inventory.tools.retain(|t| t.category.key() == wanted);
        }
    }
    let mut value = serde_json::to_value(&inventory).map_err(|e| e.to_string())?;
    value["found"] = json!(inventory.found_total());
    value["attention"] = json!(inventory.attention_count());
    Ok(value)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "devcraft-inventory-{name}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn exe_name(name: &str) -> String {
        if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_string()
        }
    }

    /// A one-shot HTTP server that answers every connection with `reply`.
    fn serve(reply: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut buf = [0_u8; 512];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        addr
    }

    #[test]
    fn catalog_ids_are_unique_and_every_tool_can_be_found() {
        let mut ids: Vec<&str> = TOOLS.iter().map(|t| t.id).collect();
        ids.extend(RUNTIMES.iter().map(|r| r.id));
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count, "duplicate catalog id");
        for tool in TOOLS {
            assert!(
                !tool.exes.is_empty() || !tool.files.is_empty(),
                "{}",
                tool.id
            );
        }
    }

    #[test]
    fn a_tool_on_path_is_found_and_a_missing_one_is_not() {
        let dir = temp_dir("path");
        std::fs::write(dir.join(exe_name("dsh")), b"x").unwrap();
        let path = dir.to_string_lossy().to_string();
        let get = move |key: &str| (key == "PATH").then(|| path.clone());
        let inv = scan_with(
            None,
            Options {
                versions: false,
                probe: false,
            },
            &get,
            &|_| Vec::new(),
            &|_, _| Probe::NoListener,
            &|_| None,
        );
        let dsh = inv.tools.iter().find(|t| t.id == "dsh").unwrap();
        assert!(dsh.present);
        assert_eq!(dsh.via, "path");
        let pi = inv.tools.iter().find(|t| t.id == "pi").unwrap();
        assert!(!pi.present);
        assert!(pi.path.is_empty());
        assert_eq!(inv.found_total(), 1);
        let agents = inv
            .summary
            .iter()
            .find(|c| c.category == Category::Harness)
            .unwrap();
        assert_eq!((agents.found, agents.total), (1, 5));
    }

    #[test]
    fn extra_dirs_and_known_folders_count() {
        let extra = temp_dir("extra");
        std::fs::write(extra.join(exe_name("goose")), b"x").unwrap();
        let local = temp_dir("local");
        let hermes = local.join("hermes").join("bin");
        std::fs::create_dir_all(&hermes).unwrap();
        std::fs::write(hermes.join("hermes.exe"), b"x").unwrap();
        let extra_text = extra.to_string_lossy().to_string();
        let local_text = local.to_string_lossy().to_string();
        let get = move |key: &str| match key {
            "DEVCRAFT_INVENTORY_DIRS" => Some(extra_text.clone()),
            "LOCALAPPDATA" => Some(local_text.clone()),
            _ => None,
        };
        let inv = scan_with(
            None,
            Options {
                versions: false,
                probe: false,
            },
            &get,
            &|_| Vec::new(),
            &|_, _| Probe::NoListener,
            &|_| None,
        );
        assert!(inv.tools.iter().any(|t| t.id == "goose" && t.present));
        // hermes.exe sits in a folder both searched and a known file; either way it is found.
        assert!(inv.tools.iter().any(|t| t.id == "hermes" && t.present));
    }

    #[cfg(windows)]
    #[test]
    fn installer_folders_off_path_are_still_found() {
        let roaming = temp_dir("roaming");
        let local = temp_dir("local2");
        let agy_bin = roaming.join("Antigravity").join("bin");
        std::fs::create_dir_all(&agy_bin).unwrap();
        std::fs::write(agy_bin.join("agy-node.cmd"), b"@echo off").unwrap();
        let zed_bin = local.join("Programs").join("Zed").join("bin");
        std::fs::create_dir_all(&zed_bin).unwrap();
        std::fs::write(zed_bin.join("zed.exe"), b"x").unwrap();
        let roaming_text = roaming.to_string_lossy().to_string();
        let local_text = local.to_string_lossy().to_string();
        // No PATH at all: only the known folders can find anything.
        let get = move |key: &str| match key {
            "APPDATA" => Some(roaming_text.clone()),
            "LOCALAPPDATA" => Some(local_text.clone()),
            _ => None,
        };
        let inv = scan_with(
            None,
            Options {
                versions: false,
                probe: false,
            },
            &get,
            &|_| Vec::new(),
            &|_, _| Probe::NoListener,
            &|_| None,
        );
        assert!(inv.tools.iter().any(|t| t.id == "agy" && t.present));
        assert!(inv.tools.iter().any(|t| t.id == "zed" && t.present));
        assert!(inv.searched.iter().any(|d| d.contains("Antigravity")));
    }

    #[test]
    fn versions_are_read_only_when_asked_and_allowed() {
        let dir = temp_dir("ver");
        std::fs::write(dir.join(exe_name("pi")), b"x").unwrap();
        std::fs::write(dir.join(exe_name("agy")), b"x").unwrap();
        let path = dir.to_string_lossy().to_string();
        let get = move |key: &str| (key == "PATH").then(|| path.clone());
        let run = |versions: bool| {
            scan_with(
                None,
                Options {
                    versions,
                    probe: false,
                },
                &get,
                &|_| Vec::new(),
                &|_, _| Probe::NoListener,
                &|_| Some("9.9.9".to_string()),
            )
        };
        let off = run(false);
        assert!(off.tools.iter().all(|t| t.version.is_none()));
        let on = run(true);
        let pi = on.tools.iter().find(|t| t.id == "pi").unwrap();
        assert_eq!(pi.version.as_deref(), Some("9.9.9"));
        // agy is on the do-not-run list.
        let agy = on.tools.iter().find(|t| t.id == "agy").unwrap();
        assert!(agy.present && agy.version.is_none());
    }

    #[test]
    fn probe_reads_real_http_answers() {
        let ok =
            serve("HTTP/1.0 200 OK\r\nContent-Type: application/json\r\n\r\n{\"status\":\"ok\"}");
        assert_eq!(
            probe_http(&ok, "/health", Duration::from_millis(900)),
            Probe::Http {
                status: 200,
                body: "{\"status\":\"ok\"}".into()
            }
        );
        let loading = serve(
            "HTTP/1.1 503 Service Unavailable\r\n\r\n{\"error\":{\"message\":\"Loading model\"}}",
        );
        match probe_http(&loading, "/health", Duration::from_millis(900)) {
            Probe::Http { status, body } => {
                assert_eq!(status, 503);
                assert!(body.contains("Loading model"));
            }
            other => panic!("{other:?}"),
        }
        let junk = serve("hello there\r\n\r\n");
        assert_eq!(
            probe_http(&junk, "/", Duration::from_millis(900)),
            Probe::NotHttp
        );
    }

    #[test]
    fn a_closed_port_has_no_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        drop(listener);
        assert_eq!(
            probe_http(&addr, "/health", Duration::from_millis(400)),
            Probe::NoListener
        );
    }

    #[test]
    fn classification_covers_every_case() {
        let ok = Probe::Http {
            status: 200,
            body: String::new(),
        };
        let loading = Probe::Http {
            status: 503,
            body: "Loading model".into(),
        };
        let other503 = Probe::Http {
            status: 503,
            body: "busy".into(),
        };
        let missing = Probe::Http {
            status: 404,
            body: String::new(),
        };
        assert_eq!(classify(true, &[], &ok), RuntimeState::Running);
        // A server that runs but whose binary we cannot see is still running.
        assert_eq!(classify(false, &[], &ok), RuntimeState::Running);
        assert_eq!(classify(true, &[1], &loading), RuntimeState::Loading);
        assert_eq!(classify(true, &[1], &other503), RuntimeState::Foreign);
        assert_eq!(classify(true, &[], &missing), RuntimeState::Foreign);
        assert_eq!(
            classify(true, &[1], &Probe::NotHttp),
            RuntimeState::NotAnswering
        );
        assert_eq!(
            classify(true, &[7], &Probe::NoListener),
            RuntimeState::NotAnswering
        );
        assert_eq!(
            classify(true, &[], &Probe::NoListener),
            RuntimeState::Stopped
        );
        assert_eq!(
            classify(false, &[], &Probe::NoListener),
            RuntimeState::NotInstalled
        );
    }

    #[test]
    fn a_runtime_that_vanishes_is_awol_and_is_explained() {
        let root = temp_dir("awol");
        let addr = serve("HTTP/1.0 200 OK\r\n\r\n{\"status\":\"ok\"}");
        let port_text = addr.clone();
        let get = move |key: &str| (key == "DEVCRAFT_LLAMA_SERVER").then(|| port_text.clone());
        let opts = Options {
            versions: false,
            probe: true,
        };
        let up = scan_with(
            Some(&root),
            opts,
            &get,
            &|_| Vec::new(),
            &|hostport, path| probe_http(hostport, path, Duration::from_millis(900)),
            &|_| None,
        );
        let llama = up.runtimes.iter().find(|r| r.id == "llama-server").unwrap();
        assert_eq!(llama.state, RuntimeState::Running);
        assert!(llama.diagnosis.is_none());
        assert!(!llama.awol);
        assert!(load_seen(&root).contains_key("llama-server"));

        // Now the server vanishes.
        let down = scan_with(
            Some(&root),
            opts,
            &get,
            &|_| Vec::new(),
            &|_, _| Probe::NoListener,
            &|_| None,
        );
        let llama = down
            .runtimes
            .iter()
            .find(|r| r.id == "llama-server")
            .unwrap();
        assert_eq!(llama.state, RuntimeState::NotInstalled);
        assert!(!llama.awol, "never installed here, so not awol");

        // Same, but the binary is known (installed) and the process is gone.
        let bin_dir = temp_dir("bin");
        let bin = bin_dir.join(exe_name("llama-server"));
        std::fs::write(&bin, b"x").unwrap();
        let bin_text = bin.to_string_lossy().to_string();
        let addr_text = addr.clone();
        let get2 = move |key: &str| match key {
            "DEVCRAFT_LLAMA_SERVER" => Some(addr_text.clone()),
            "DEVCRAFT_LLAMA_SERVER_BIN" => Some(bin_text.clone()),
            _ => None,
        };
        let gone = scan_with(
            Some(&root),
            opts,
            &get2,
            &|_| Vec::new(),
            &|_, _| Probe::NoListener,
            &|_| None,
        );
        let llama = gone
            .runtimes
            .iter()
            .find(|r| r.id == "llama-server")
            .unwrap();
        assert_eq!(llama.state, RuntimeState::Stopped);
        assert!(llama.awol);
        assert!(llama.needs_attention());
        assert_eq!(gone.attention_count(), 1);
        let diagnosis = llama.diagnosis.as_ref().unwrap();
        assert!(diagnosis.what_happened.contains("last saw it answering"));
    }

    #[test]
    fn llama_server_workflow_is_complete_for_every_failure_state() {
        for state in [
            RuntimeState::Stopped,
            RuntimeState::NotAnswering,
            RuntimeState::Loading,
            RuntimeState::Foreign,
            RuntimeState::NotInstalled,
        ] {
            let d = diagnose(
                "llama-server",
                state,
                &[4242],
                "http://127.0.0.1:8080",
                "llama-server.exe",
                "HTTP 404",
                None,
            )
            .unwrap();
            assert!(!d.headline.is_empty(), "{state:?}");
            assert!(d.what_happened.contains("127.0.0.1:8080"), "{state:?}");
            assert!(d.meaning.contains("do not need") || d.meaning.contains("does not need"));
            assert!(d.symptoms.len() >= 3, "{state:?}");
            assert!(d.steps.len() >= 3, "{state:?}");
            for s in &d.steps {
                assert!(!s.title.is_empty() && !s.detail.is_empty());
            }
            // Every workflow ends with the Ollama fallback.
            let last = d.steps.last().unwrap();
            assert!(last.title.contains("Ollama"), "{state:?}");
        }
        let stopped = diagnose(
            "llama-server",
            RuntimeState::Stopped,
            &[],
            "http://127.0.0.1:8080",
            "",
            "",
            None,
        )
        .unwrap();
        let text = serde_json::to_string(&stopped).unwrap();
        assert!(text.contains("--jinja"));
        assert!(text.contains("/health"));
        assert!(text.contains("NSSM"));
        let stuck = diagnose(
            "llama-server",
            RuntimeState::NotAnswering,
            &[4242],
            "http://127.0.0.1:8080",
            "",
            "",
            None,
        )
        .unwrap();
        let text = serde_json::to_string(&stuck).unwrap();
        assert!(text.contains("taskkill /PID 4242 /T /F"));
        assert!(text.contains("Never kill the child process of an NSSM service"));
    }

    #[test]
    fn running_and_unprobed_runtimes_need_no_diagnosis() {
        for state in [RuntimeState::Running, RuntimeState::Unprobed] {
            assert!(diagnose(
                "llama-server",
                state,
                &[],
                "http://127.0.0.1:8080",
                "",
                "",
                None
            )
            .is_none());
        }
    }

    #[test]
    fn all_diagnosis_text_is_ascii() {
        for id in ["llama-server", "ollama", "lmstudio"] {
            for state in [
                RuntimeState::Stopped,
                RuntimeState::NotAnswering,
                RuntimeState::Loading,
                RuntimeState::Foreign,
                RuntimeState::NotInstalled,
            ] {
                let d =
                    diagnose(id, state, &[1], "http://127.0.0.1:1", "x", "d", Some("t")).unwrap();
                let text = serde_json::to_string(&d).unwrap();
                assert!(text.is_ascii(), "{id} {state:?}");
            }
        }
        for tool in TOOLS {
            assert!((tool.name.to_owned() + tool.note).is_ascii(), "{}", tool.id);
        }
    }

    #[test]
    fn hostport_normalising_follows_ollama_host_conventions() {
        assert_eq!(normalize_hostport("", 11434), "127.0.0.1:11434");
        assert_eq!(
            normalize_hostport("0.0.0.0:11500", 11434),
            "127.0.0.1:11500"
        );
        assert_eq!(normalize_hostport(":9000", 11434), "127.0.0.1:9000");
        assert_eq!(
            normalize_hostport("http://localhost:8081/", 8080),
            "localhost:8081"
        );
        assert_eq!(normalize_hostport("myhost", 8080), "myhost:8080");
    }

    #[test]
    fn tasklist_csv_yields_pids_and_ignores_the_no_task_notice() {
        let text = "\"llama-server.exe\",\"12345\",\"Console\",\"1\",\"1,234,567 K\"\r\n\"llama-server.exe\",\"777\",\"Services\",\"0\",\"9 K\"\r\n";
        assert_eq!(parse_tasklist_csv(text), vec![12345, 777]);
        assert!(parse_tasklist_csv(
            "INFO: No tasks are running which match the specified criteria."
        )
        .is_empty());
    }

    #[test]
    fn seen_file_survives_garbage() {
        let root = temp_dir("seen");
        assert!(load_seen(&root).is_empty());
        std::fs::create_dir_all(root.join(".devcraft")).unwrap();
        std::fs::write(seen_path(&root), "not json").unwrap();
        assert!(load_seen(&root).is_empty());
    }

    #[test]
    fn call_filters_by_category_and_rejects_unknown_ones() {
        let root = temp_dir("call");
        let value = call(&root, &json!({"probe": false, "category": "terminal"})).unwrap();
        let tools = value["tools"].as_array().unwrap();
        assert!(!tools.is_empty());
        assert!(tools.iter().all(|t| t["category"] == "terminal"));
        assert_eq!(value["probed"], false);
        assert!(call(&root, &json!({"category": "nonsense"})).is_err());
    }
}
