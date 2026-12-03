//! NSSM-managed Windows services: list, health test, install, edit, remove,
//! start, stop and restart.
//!
//! Reads need no administrator. The service list comes from the service
//! control manager, the NSSM configuration from the registry
//! (`HKLM\SYSTEM\CurrentControlSet\Services\<name>\Parameters`, readable by a
//! normal user), and the listening ports from the TCP table, all in one
//! PowerShell call.
//!
//! Writes do need an administrator. Each action runs as one elevated
//! PowerShell script, which shows one UAC prompt on the desktop. Values are
//! written to the registry with `Set-ItemProperty`, not passed to `nssm set`
//! on a command line: Windows PowerShell 5.1 mangles embedded double quotes
//! in native arguments, and NSSM parameters often contain quoted paths.
//!
//! Fleet rule: never stop an NSSM service by killing its child process. NSSM
//! restarts the child. Stop, start and restart go through the service
//! control manager or NSSM.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// How long the elevated helper may run before DevCraft stops waiting. The
/// UAC prompt counts against it.
pub const ELEVATED_TIMEOUT: Duration = Duration::from_secs(120);
const PROBE_TIMEOUT: Duration = Duration::from_millis(800);
const LOG_TAIL_LINES: usize = 12;
const LOG_TAIL_BYTES: u64 = 16 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct NssmService {
    pub name: String,
    pub display_name: String,
    pub description: String,
    /// As the service control manager reports it: Running, Stopped,
    /// Start Pending, Stop Pending, Paused.
    pub state: String,
    /// Auto, Manual or Disabled.
    pub start_mode: String,
    /// The account the service runs as.
    pub account: String,
    /// PID of the nssm.exe wrapper; 0 when stopped.
    pub pid: u32,
    /// The wrapped application and everything it started.
    pub app_pids: Vec<u32>,
    pub application: String,
    pub parameters: String,
    pub directory: String,
    pub stdout: String,
    pub stderr: String,
    /// What NSSM does when the application exits (Restart, Ignore, Exit).
    pub exit_action: String,
    pub env_extra: Vec<String>,
    /// Ports the service's processes listen on right now.
    pub listening: Vec<u16>,
    /// Ports named in the parameters (`--port 10705`, `--rest-port=10732`).
    pub configured_ports: Vec<u16>,
}

impl NssmService {
    pub fn is_running(&self) -> bool {
        self.state.eq_ignore_ascii_case("running")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PortProbe {
    pub port: u16,
    /// The port answered a TCP connect on 127.0.0.1.
    pub tcp: bool,
    /// HTTP status for `GET /`, when the port speaks HTTP.
    pub http: Option<u16>,
    /// The port is named in the parameters.
    pub configured: bool,
    /// One of the service's processes listens on it.
    pub listening: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Healthy,
    Degraded,
    Down,
    /// Stopped and set to Disabled: nothing is expected to run.
    Disabled,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Health {
    pub name: String,
    pub state: String,
    pub verdict: Verdict,
    pub ports: Vec<PortProbe>,
    pub notes: Vec<String>,
    /// Last lines of the stdout log, then of the stderr log, each prefixed
    /// with `out:` or `err:`.
    pub log_tail: Vec<String>,
}

/// What a create or edit writes. Empty optional fields are left alone on an
/// edit and left at NSSM's default on a create.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ServiceSpec {
    pub name: String,
    pub application: String,
    #[serde(default)]
    pub parameters: String,
    #[serde(default)]
    pub directory: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub description: String,
    /// `auto`, `delayed`, `manual` or `disabled`; empty means `auto` on a
    /// create and unchanged on an edit.
    #[serde(default)]
    pub start_mode: String,
    #[serde(default)]
    pub stdout: String,
    #[serde(default)]
    pub stderr: String,
    #[serde(default)]
    pub env_extra: Vec<String>,
}

/// What an edit changes. `None` leaves a field alone; `Some("")` clears it
/// (the application cannot be cleared).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ServiceEdit {
    pub name: String,
    #[serde(default)]
    pub application: Option<String>,
    #[serde(default)]
    pub parameters: Option<String>,
    #[serde(default)]
    pub directory: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub start_mode: Option<String>,
    #[serde(default)]
    pub stdout: Option<String>,
    #[serde(default)]
    pub stderr: Option<String>,
    #[serde(default)]
    pub env_extra: Option<Vec<String>>,
}

impl ServiceEdit {
    /// The fields as a spec, unset ones empty, for validation.
    fn as_spec(&self) -> ServiceSpec {
        ServiceSpec {
            name: self.name.clone(),
            application: self.application.clone().unwrap_or_default(),
            parameters: self.parameters.clone().unwrap_or_default(),
            directory: self.directory.clone().unwrap_or_default(),
            display_name: self.display_name.clone().unwrap_or_default(),
            description: self.description.clone().unwrap_or_default(),
            start_mode: self.start_mode.clone().unwrap_or_default(),
            stdout: self.stdout.clone().unwrap_or_default(),
            stderr: self.stderr.clone().unwrap_or_default(),
            env_extra: self.env_extra.clone().unwrap_or_default(),
        }
    }
}

/// True for an environment entry whose name says it holds a secret.
pub fn is_secret_env(entry: &str) -> bool {
    let key = entry.split('=').next().unwrap_or("").to_ascii_uppercase();
    [
        "PASS",
        "SECRET",
        "TOKEN",
        "KEY",
        "CREDENTIAL",
        "PWD",
        "AUTH",
    ]
    .iter()
    .any(|word| key.contains(word))
}

/// Environment entries with secret values replaced by `***`, for showing.
pub fn masked_env(entries: &[String]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| match entry.split_once('=') {
            Some((key, _)) if is_secret_env(entry) => format!("{key}=***"),
            _ => entry.clone(),
        })
        .collect()
}

impl NssmService {
    /// A copy safe to hand to an agent or print: secret environment values
    /// masked.
    pub fn redacted(&self) -> Self {
        let mut copy = self.clone();
        copy.env_extra = masked_env(&self.env_extra);
        copy
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    Start,
    Stop,
    Restart,
}

impl Control {
    pub fn parse(text: &str) -> Result<Self, String> {
        match text.trim().to_ascii_lowercase().as_str() {
            "start" => Ok(Self::Start),
            "stop" => Ok(Self::Stop),
            "restart" => Ok(Self::Restart),
            other => Err(format!("unknown action {other:?}: start, stop or restart")),
        }
    }

    fn word(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ActionOutcome {
    pub name: String,
    pub action: String,
    pub ok: bool,
    /// True when the action ran through the elevated helper (one UAC prompt).
    pub elevated: bool,
    /// Lines the helper or sc.exe wrote.
    pub log: Vec<String>,
    /// The service state read back afterwards; empty after a remove.
    pub state_after: String,
}

// ---------------------------------------------------------------- reading

/// PowerShell that prints every NSSM service as one JSON array.
const LIST_SCRIPT: &str = r#"
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$kids = @{}
foreach ($p in Get-CimInstance Win32_Process) {
  $k = [string]$p.ParentProcessId
  if (-not $kids.ContainsKey($k)) { $kids[$k] = New-Object System.Collections.ArrayList }
  [void]$kids[$k].Add([int]$p.ProcessId)
}
$listen = @(Get-NetTCPConnection -State Listen | Select-Object LocalPort, OwningProcess)
$base = 'HKLM:\SYSTEM\CurrentControlSet\Services\'
$out = New-Object System.Collections.ArrayList
foreach ($s in Get-CimInstance Win32_Service | Where-Object { $_.PathName -match '(^|\\|")nssm\.exe' }) {
  $p = Get-ItemProperty -LiteralPath ($base + $s.Name + '\Parameters')
  $exit = (Get-ItemProperty -LiteralPath ($base + $s.Name + '\Parameters\AppExit')).'(default)'
  $tree = New-Object System.Collections.ArrayList
  if ([int]$s.ProcessId -gt 0) {
    $queue = @([string]$s.ProcessId)
    $guard = 0
    while ($queue.Count -gt 0 -and $guard -lt 8) {
      $next = @()
      foreach ($q in $queue) { foreach ($c in $kids[$q]) { [void]$tree.Add([int]$c); $next += [string]$c } }
      $queue = $next
      $guard++
    }
  }
  $own = @($tree) + @([int]$s.ProcessId)
  $ports = @($listen | Where-Object { $own -contains [int]$_.OwningProcess } | ForEach-Object { [int]$_.LocalPort } | Sort-Object -Unique)
  if ([int]$s.ProcessId -eq 0) { $ports = @() }
  $extra = @()
  if ($p.AppEnvironmentExtra) { $extra = @($p.AppEnvironmentExtra) }
  [void]$out.Add([pscustomobject]@{
    name = $s.Name; display_name = $s.DisplayName; description = [string]$s.Description
    state = $s.State; start_mode = $s.StartMode; account = $s.StartName
    pid = [int]$s.ProcessId; app_pids = @($tree)
    application = [string]$p.Application; parameters = [string]$p.AppParameters
    directory = [string]$p.AppDirectory; stdout = [string]$p.AppStdout; stderr = [string]$p.AppStderr
    exit_action = [string]$exit; env_extra = $extra; listening = $ports
  })
}
ConvertTo-Json -InputObject @($out) -Depth 4 -Compress
"#;

fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// Every NSSM-managed service on this machine, sorted by name.
pub fn list() -> Result<Vec<NssmService>, String> {
    if !cfg!(windows) {
        return Err("NSSM services exist on Windows only".into());
    }
    let out = hidden(Command::new("powershell.exe").args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        LIST_SCRIPT,
    ]))
    .output()
    .map_err(|e| format!("powershell did not run: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() && text.trim().is_empty() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("listing services failed: {}", err.trim()));
    }
    parse_list(&text)
}

/// One NSSM service by name.
pub fn find(name: &str) -> Result<NssmService, String> {
    list()?
        .into_iter()
        .find(|svc| svc.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("{name} is not an NSSM service on this machine"))
}

fn text(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn numbers(value: &Value, key: &str) -> Vec<u64> {
    match value.get(key) {
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_u64).collect(),
        Some(Value::Number(n)) => n.as_u64().into_iter().collect(),
        _ => Vec::new(),
    }
}

/// Parse the JSON the list script prints. Lenient: PowerShell 5.1 turns a
/// one-element array into a bare value, writes null for empty strings, and
/// an empty list into an empty string.
pub fn parse_list(json: &str) -> Result<Vec<NssmService>, String> {
    let json = json.trim().trim_start_matches('\u{feff}');
    if json.is_empty() {
        return Ok(Vec::new());
    }
    let value: Value =
        serde_json::from_str(json).map_err(|e| format!("service list is not JSON: {e}"))?;
    let rows = match value {
        Value::Array(rows) => rows,
        Value::Object(_) => vec![value],
        Value::Null => Vec::new(),
        _ => return Err("service list has an unexpected shape".into()),
    };
    let mut services: Vec<NssmService> = rows
        .iter()
        .filter(|row| !text(row, "name").is_empty())
        .map(|row| {
            let parameters = text(row, "parameters");
            let env_extra = match row.get("env_extra") {
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
                Some(Value::String(s)) if !s.is_empty() => vec![s.clone()],
                _ => Vec::new(),
            };
            let mut listening: Vec<u16> = numbers(row, "listening")
                .into_iter()
                .filter_map(|n| u16::try_from(n).ok())
                .collect();
            listening.sort_unstable();
            listening.dedup();
            NssmService {
                name: text(row, "name"),
                display_name: text(row, "display_name"),
                description: text(row, "description"),
                state: text(row, "state"),
                start_mode: text(row, "start_mode"),
                account: text(row, "account"),
                pid: numbers(row, "pid")
                    .first()
                    .and_then(|n| u32::try_from(*n).ok())
                    .unwrap_or(0),
                app_pids: numbers(row, "app_pids")
                    .into_iter()
                    .filter_map(|n| u32::try_from(n).ok())
                    .collect(),
                application: text(row, "application"),
                configured_ports: {
                    let mut ports = configured_ports(&parameters);
                    ports.extend(env_ports(&env_extra));
                    ports.sort_unstable();
                    ports.dedup();
                    ports
                },
                parameters,
                directory: text(row, "directory"),
                stdout: text(row, "stdout"),
                stderr: text(row, "stderr"),
                exit_action: text(row, "exit_action"),
                env_extra,
                listening,
            }
        })
        .collect();
    services.sort_by_key(|svc| svc.name.to_ascii_lowercase());
    Ok(services)
}

/// Ports set through the environment: `PORT=10756`, `SPEECH_MCP_PORT=10909`.
pub fn env_ports(entries: &[String]) -> Vec<u16> {
    entries
        .iter()
        .filter_map(|entry| entry.split_once('='))
        .filter(|(key, _)| key.trim().to_ascii_uppercase().ends_with("PORT"))
        .filter_map(|(_, value)| value.trim().parse::<u16>().ok())
        .filter(|port| *port != 0)
        .collect()
}

/// Ports named in a parameter string: the value after any flag whose name
/// ends in `port` (`--port 10705`, `--rest-port=10732`, `-p` is not read),
/// and `host:port` pairs on 127.0.0.1, localhost or 0.0.0.0.
pub fn configured_ports(parameters: &str) -> Vec<u16> {
    let words: Vec<&str> = parameters.split_whitespace().collect();
    let mut ports = Vec::new();
    for (i, word) in words.iter().enumerate() {
        let word = word.trim_matches('"');
        let flag = word.trim_start_matches('-');
        if word.starts_with('-') {
            let (name, inline) = match flag.split_once('=') {
                Some((name, value)) => (name, Some(value.trim_matches('"'))),
                None => (flag, None),
            };
            if name.to_ascii_lowercase().ends_with("port") {
                let value = inline.or_else(|| words.get(i + 1).map(|w| w.trim_matches('"')));
                if let Some(port) = value.and_then(|v| v.parse::<u16>().ok()) {
                    ports.push(port);
                }
            }
            continue;
        }
        for host in ["127.0.0.1:", "localhost:", "0.0.0.0:"] {
            if let Some(rest) = word.split(host).nth(1) {
                let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                if let Ok(port) = digits.parse::<u16>() {
                    ports.push(port);
                }
            }
        }
    }
    ports.retain(|port| *port != 0);
    ports.sort_unstable();
    ports.dedup();
    ports
}

// ---------------------------------------------------------------- health

/// Probe one port on 127.0.0.1: TCP connect, then `GET /` to see whether it
/// speaks HTTP. A port that accepts but sends nothing back is TCP-only.
pub fn probe_port(port: u16) -> (bool, Option<u16>) {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, PROBE_TIMEOUT) else {
        return (false, None);
    };
    let _ = stream.set_read_timeout(Some(PROBE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(PROBE_TIMEOUT));
    let request = b"GET / HTTP/1.0\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n";
    if stream.write_all(request).is_err() {
        return (true, None);
    }
    let mut head = [0u8; 64];
    let read = stream.read(&mut head).unwrap_or(0);
    (true, http_status(&head[..read]))
}

/// `HTTP/1.1 404 Not Found` -> 404.
pub fn http_status(head: &[u8]) -> Option<u16> {
    let line = String::from_utf8_lossy(head);
    let mut parts = line.split_whitespace();
    let proto = parts.next()?;
    if !proto.starts_with("HTTP/") {
        return None;
    }
    parts.next()?.parse().ok()
}

/// Test one service: probe every port it listens on or names, read the log
/// tails, and judge.
pub fn health(svc: &NssmService) -> Health {
    let mut ports: Vec<u16> = svc
        .listening
        .iter()
        .chain(svc.configured_ports.iter())
        .copied()
        .collect();
    ports.sort_unstable();
    ports.dedup();
    let probes: Vec<PortProbe> = ports
        .into_iter()
        .map(|port| {
            let (tcp, http) = if svc.is_running() {
                probe_port(port)
            } else {
                (false, None)
            };
            PortProbe {
                port,
                tcp,
                http,
                configured: svc.configured_ports.contains(&port),
                listening: svc.listening.contains(&port),
            }
        })
        .collect();
    let (verdict, notes) = judge(svc, &probes);
    let mut log_tail = Vec::new();
    for (label, path) in [("out", &svc.stdout), ("err", &svc.stderr)] {
        if path.is_empty() || (label == "err" && path == &svc.stdout) {
            continue;
        }
        for line in tail_lines(Path::new(path), LOG_TAIL_LINES) {
            log_tail.push(format!("{label}: {line}"));
        }
    }
    Health {
        name: svc.name.clone(),
        state: svc.state.clone(),
        verdict,
        ports: probes,
        notes,
        log_tail,
    }
}

/// The verdict and the reasons for it. Pure, so it can be tested.
pub fn judge(svc: &NssmService, probes: &[PortProbe]) -> (Verdict, Vec<String>) {
    let mut notes = Vec::new();
    if !svc.is_running() {
        if svc.start_mode.eq_ignore_ascii_case("disabled") {
            notes.push("stopped and disabled".to_string());
            return (Verdict::Disabled, notes);
        }
        notes.push(format!("{} (start mode {})", svc.state, svc.start_mode));
        if svc.start_mode.eq_ignore_ascii_case("auto") {
            notes.push("set to start automatically but not running".to_string());
        }
        return (Verdict::Down, notes);
    }
    let mut degraded = false;
    if svc.app_pids.is_empty() {
        degraded = true;
        notes.push(
            "nssm.exe runs but its application does not (crashed and waiting to be restarted?)"
                .to_string(),
        );
    }
    for probe in probes {
        if probe.configured && !probe.listening {
            degraded = true;
            notes.push(format!(
                "port {} is in the parameters but nothing of this service listens on it",
                probe.port
            ));
        }
        if probe.listening && !probe.tcp {
            degraded = true;
            notes.push(format!("port {} listens but refused a connect", probe.port));
        }
        if let Some(status) = probe.http {
            if status >= 500 {
                degraded = true;
                notes.push(format!("port {} answers HTTP {status}", probe.port));
            }
        }
    }
    if degraded {
        (Verdict::Degraded, notes)
    } else {
        if probes.is_empty() {
            notes.push("running; it listens on no TCP port".to_string());
        } else {
            notes.push("running and answering".to_string());
        }
        (Verdict::Healthy, notes)
    }
}

/// The last `count` lines of a text file, read from its last 16 KB.
pub fn tail_lines(path: &Path, count: usize) -> Vec<String> {
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(LOG_TAIL_BYTES);
    if file.seek(SeekFrom::Start(start)).is_err() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if file.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut lines: Vec<&str> = text.lines().collect();
    if start > 0 && !lines.is_empty() {
        // The first line is probably cut in half.
        lines.remove(0);
    }
    let lines: Vec<String> = lines
        .into_iter()
        .map(|line| line.trim_end().to_string())
        .filter(|line| !line.is_empty())
        .collect();
    let skip = lines.len().saturating_sub(count);
    lines.into_iter().skip(skip).collect()
}

// ---------------------------------------------------------------- writing

fn has_control(text: &str) -> bool {
    text.chars().any(char::is_control)
}

fn is_absolute_windows(path: &str) -> bool {
    let bytes = path.as_bytes();
    (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/'))
        || path.starts_with("\\\\")
}

/// A service name NSSM, sc.exe and the registry all accept, and that is
/// safe to put in a script: letters, digits, `-`, `_` and `.`.
pub fn valid_name(name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 80 {
        return Err("service name must be 1 to 80 characters".into());
    }
    if name.starts_with(['-', '.']) {
        return Err("service name may not start with - or .".into());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err("service name may use letters, digits, - _ and . only".into());
    }
    Ok(())
}

/// Check a spec before anything runs. `creating` demands an application;
/// `check_paths` also demands that the application file and the folders
/// exist (off in tests and for an edit that keeps the old path).
pub fn validate(spec: &ServiceSpec, creating: bool, check_paths: bool) -> Result<(), String> {
    valid_name(&spec.name)?;
    let fields = [
        ("application", &spec.application),
        ("parameters", &spec.parameters),
        ("directory", &spec.directory),
        ("display name", &spec.display_name),
        ("description", &spec.description),
        ("stdout log", &spec.stdout),
        ("stderr log", &spec.stderr),
    ];
    for (label, value) in fields {
        if has_control(value) {
            return Err(format!("{label} may not contain line breaks or tabs"));
        }
    }
    if creating && spec.application.trim().is_empty() {
        return Err("application is required".into());
    }
    if !spec.application.is_empty() {
        if spec.application.contains('"') {
            return Err("application path may not contain quotes".into());
        }
        if !is_absolute_windows(&spec.application) {
            return Err("application must be an absolute path such as C:\\x\\app.exe".into());
        }
        if check_paths && !Path::new(&spec.application).is_file() {
            return Err(format!("application {} does not exist", spec.application));
        }
    }
    for (label, value) in [
        ("directory", &spec.directory),
        ("stdout log", &spec.stdout),
        ("stderr log", &spec.stderr),
    ] {
        if !value.is_empty() && !is_absolute_windows(value) {
            return Err(format!("{label} must be an absolute path"));
        }
        if value.contains('"') {
            return Err(format!("{label} may not contain quotes"));
        }
    }
    if check_paths && !spec.directory.is_empty() && !Path::new(&spec.directory).is_dir() {
        return Err(format!("directory {} does not exist", spec.directory));
    }
    if !spec.start_mode.is_empty() {
        start_value(&spec.start_mode)?;
    }
    for entry in &spec.env_extra {
        if has_control(entry) {
            return Err("environment entries may not contain line breaks".into());
        }
        match entry.split_once('=') {
            Some((key, _)) if !key.trim().is_empty() => {}
            _ => return Err(format!("environment entry {entry:?} is not KEY=VALUE")),
        }
    }
    Ok(())
}

fn start_value(mode: &str) -> Result<&'static str, String> {
    match mode.trim().to_ascii_lowercase().as_str() {
        "auto" | "automatic" => Ok("SERVICE_AUTO_START"),
        "delayed" | "delayed-auto" | "delayed_auto" => Ok("SERVICE_DELAYED_AUTO_START"),
        "manual" | "demand" => Ok("SERVICE_DEMAND_START"),
        "disabled" => Ok("SERVICE_DISABLED"),
        other => Err(format!(
            "start mode {other:?}: auto, delayed, manual or disabled"
        )),
    }
}

/// A PowerShell single-quoted literal. PowerShell also ends a single-quoted
/// string at the typographic quotes U+2018 to U+201B, so those are doubled
/// as well.
pub fn ps_quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for c in text.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

fn script_head(nssm: &str, name: &str) -> String {
    format!(
        "$ErrorActionPreference = 'Stop'\n\
         $nssm = {}\n\
         $name = {}\n\
         $key = 'HKLM:\\SYSTEM\\CurrentControlSet\\Services\\' + $name + '\\Parameters'\n\
         function Nssm {{ & $nssm @args 2>&1 | ForEach-Object {{ Say ([string]$_ -replace \"`0\", '') }}; if ($LASTEXITCODE) {{ throw ('nssm ' + ($args -join ' ') + ' failed with exit code ' + $LASTEXITCODE) }} }}\n",
        ps_quote(nssm),
        ps_quote(name)
    )
}

fn set_value(lines: &mut String, value_name: &str, value: &str) {
    lines.push_str(&format!(
        "Set-ItemProperty -LiteralPath $key -Name {} -Value {}\nSay ('set {}')\n",
        value_name,
        ps_quote(value),
        value_name
    ));
}

fn set_env(lines: &mut String, entries: &[String]) {
    let list: Vec<String> = entries.iter().map(|e| ps_quote(e)).collect();
    lines.push_str(&format!(
        "New-ItemProperty -LiteralPath $key -Name AppEnvironmentExtra -PropertyType MultiString -Value @({}) -Force | Out-Null\nSay 'set AppEnvironmentExtra'\n",
        list.join(", ")
    ));
}

fn set_service_text(lines: &mut String, display_name: &str, description: &str) {
    if !display_name.is_empty() {
        lines.push_str(&format!(
            "Set-Service -Name $name -DisplayName {}\nSay 'set display name'\n",
            ps_quote(display_name)
        ));
    }
    if !description.is_empty() {
        lines.push_str(&format!(
            "Set-Service -Name $name -Description {}\nSay 'set description'\n",
            ps_quote(description)
        ));
    }
}

/// The body of the elevated script that creates a service. It does not
/// start it.
pub fn install_script(nssm: &str, spec: &ServiceSpec) -> Result<String, String> {
    validate(spec, true, false)?;
    let mut s = script_head(nssm, &spec.name);
    s.push_str("if (Get-Service -Name $name -ErrorAction SilentlyContinue) { throw ('a service named ' + $name + ' already exists') }\n");
    s.push_str(&format!(
        "Nssm install $name {}\n",
        ps_quote(&spec.application)
    ));
    if !spec.parameters.is_empty() {
        set_value(&mut s, "AppParameters", &spec.parameters);
    }
    if !spec.directory.is_empty() {
        set_value(&mut s, "AppDirectory", &spec.directory);
    }
    if !spec.stdout.is_empty() {
        set_value(&mut s, "AppStdout", &spec.stdout);
    }
    if !spec.stderr.is_empty() {
        set_value(&mut s, "AppStderr", &spec.stderr);
    }
    if !spec.env_extra.is_empty() {
        set_env(&mut s, &spec.env_extra);
    }
    let mode = if spec.start_mode.is_empty() {
        "auto"
    } else {
        &spec.start_mode
    };
    s.push_str(&format!("Nssm set $name Start {}\n", start_value(mode)?));
    set_service_text(&mut s, &spec.display_name, &spec.description);
    Ok(s)
}

/// The body of the elevated script that changes a service: only the fields
/// that are set and differ from `current`. Restarts it afterwards when
/// `restart` is set and it was running.
pub fn edit_script(
    nssm: &str,
    current: &NssmService,
    edit: &ServiceEdit,
    restart: bool,
) -> Result<String, String> {
    validate(&edit.as_spec(), false, false)?;
    if !edit.name.eq_ignore_ascii_case(&current.name) {
        return Err("renaming a service is not supported: remove it and create a new one".into());
    }
    if edit.application.as_deref() == Some("") {
        return Err("the application cannot be cleared".into());
    }
    let mut s = script_head(nssm, &current.name);
    let mut changed = 0;
    for (value_name, new, old) in [
        ("Application", &edit.application, &current.application),
        ("AppParameters", &edit.parameters, &current.parameters),
        ("AppDirectory", &edit.directory, &current.directory),
        ("AppStdout", &edit.stdout, &current.stdout),
        ("AppStderr", &edit.stderr, &current.stderr),
    ] {
        if let Some(new) = new {
            if new != old {
                set_value(&mut s, value_name, new);
                changed += 1;
            }
        }
    }
    if let Some(env) = &edit.env_extra {
        if env != &current.env_extra {
            if env.is_empty() {
                s.push_str("Remove-ItemProperty -LiteralPath $key -Name AppEnvironmentExtra -ErrorAction SilentlyContinue\nSay 'cleared AppEnvironmentExtra'\n");
            } else {
                set_env(&mut s, env);
            }
            changed += 1;
        }
    }
    if let Some(mode) = edit.start_mode.as_deref().filter(|m| !m.is_empty()) {
        let wanted = start_value(mode)?;
        let now = start_value(&current.start_mode).unwrap_or("");
        // A delayed start reads back from WMI as Auto, so always set it.
        if wanted != now || wanted == "SERVICE_DELAYED_AUTO_START" {
            s.push_str(&format!("Nssm set $name Start {wanted}\n"));
            changed += 1;
        }
    }
    let display = edit
        .display_name
        .as_deref()
        .filter(|d| !d.is_empty() && *d != current.display_name)
        .unwrap_or("");
    let description = edit
        .description
        .as_deref()
        .filter(|d| !d.is_empty() && *d != current.description)
        .unwrap_or("");
    if !display.is_empty() || !description.is_empty() {
        set_service_text(&mut s, display, description);
        changed += 1;
    }
    if changed == 0 {
        return Err("nothing to change".into());
    }
    if restart && current.is_running() {
        s.push_str("Nssm restart $name\n");
    }
    Ok(s)
}

/// The body of the elevated script that stops and removes a service.
pub fn remove_script(nssm: &str, name: &str) -> Result<String, String> {
    valid_name(name)?;
    let mut s = script_head(nssm, name);
    s.push_str("if ((Get-Service -Name $name).Status -ne 'Stopped') { Nssm stop $name }\n");
    s.push_str("Nssm remove $name confirm\n");
    Ok(s)
}

/// The body of the elevated script that starts, stops or restarts.
pub fn control_script(nssm: &str, name: &str, action: Control) -> Result<String, String> {
    valid_name(name)?;
    let mut s = script_head(nssm, name);
    s.push_str(&format!("Nssm {} $name\n", action.word()));
    Ok(s)
}

/// Wrap a script body so it logs every line and its outcome to `log`.
pub fn wrap_script(body: &str, log: &Path) -> String {
    format!(
        "$log = {}\n\
         function Say([string]$line) {{ Add-Content -LiteralPath $log -Value $line -Encoding UTF8 }}\n\
         try {{\n{}Say 'DEVCRAFT-OK'\nexit 0\n}} catch {{\nSay ('DEVCRAFT-ERROR ' + $_.Exception.Message)\nexit 1\n}}\n",
        ps_quote(&log.to_string_lossy()),
        body
    )
}

/// Where nssm.exe is: on PATH, or the program an existing NSSM service runs.
pub fn nssm_path() -> Result<String, String> {
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("nssm.exe");
            if candidate.is_file() {
                return Ok(candidate.to_string_lossy().into_owned());
            }
        }
    }
    Err("nssm.exe is not on PATH (winget install NSSM.NSSM)".into())
}

/// Run a wrapped script elevated: one UAC prompt, then wait for it.
pub fn run_elevated(body: &str, action: &str) -> Result<(bool, Vec<String>), String> {
    if !cfg!(windows) {
        return Err("elevated service changes run on Windows only".into());
    }
    let stamp = chrono::Utc::now().format("%Y%m%d%H%M%S%3f");
    let dir = std::env::temp_dir();
    let script = dir.join(format!("devcraft-nssm-{action}-{stamp}.ps1"));
    let log: PathBuf = dir.join(format!("devcraft-nssm-{action}-{stamp}.log"));
    // Windows PowerShell 5.1 reads a script without a BOM as ANSI.
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(wrap_script(body, &log).as_bytes());
    std::fs::write(&script, bytes).map_err(|e| format!("could not write the helper: {e}"))?;
    let launcher = format!(
        "$p = Start-Process -FilePath powershell.exe -ArgumentList '-NoProfile','-NonInteractive','-ExecutionPolicy','Bypass','-WindowStyle','Hidden','-File',{} -Verb RunAs -WindowStyle Hidden -PassThru; \
         if (-not $p.WaitForExit({})) {{ 'DEVCRAFT-TIMEOUT'; exit 3 }}; exit $p.ExitCode",
        ps_quote(&format!("\"{}\"", script.to_string_lossy())),
        ELEVATED_TIMEOUT.as_millis()
    );
    let out = hidden(Command::new("powershell.exe").args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        &launcher,
    ]))
    .output()
    .map_err(|e| format!("powershell did not run: {e}"));
    let _ = std::fs::remove_file(&script);
    let out = out?;
    let mut lines: Vec<String> = std::fs::read_to_string(&log)
        .unwrap_or_default()
        .trim_start_matches('\u{feff}')
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    let _ = std::fs::remove_file(&log);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if stdout.contains("DEVCRAFT-TIMEOUT") {
        return Err(format!(
            "no answer within {} s: was the UAC prompt left open?",
            ELEVATED_TIMEOUT.as_secs()
        ));
    }
    if lines.is_empty() && !out.status.success() {
        let reason = if stderr.contains("canceled by the user") || stderr.contains("abgebrochen") {
            "the UAC prompt was declined".to_string()
        } else {
            stderr
                .trim()
                .lines()
                .next()
                .unwrap_or("unknown error")
                .to_string()
        };
        return Err(format!("the elevated helper did not run: {reason}"));
    }
    let ok = out.status.success() && lines.iter().any(|l| l == "DEVCRAFT-OK");
    lines.retain(|l| l != "DEVCRAFT-OK");
    Ok((ok, lines))
}

fn state_of(name: &str) -> String {
    find(name).map(|svc| svc.state).unwrap_or_default()
}

fn outcome(name: &str, action: &str, ok: bool, elevated: bool, log: Vec<String>) -> ActionOutcome {
    let state_after = if action == "remove" && ok {
        String::new()
    } else {
        state_of(name)
    };
    ActionOutcome {
        name: name.to_string(),
        action: action.to_string(),
        ok,
        elevated,
        log,
        state_after,
    }
}

pub fn install(spec: &ServiceSpec) -> Result<ActionOutcome, String> {
    validate(spec, true, true)?;
    let body = install_script(&nssm_path()?, spec)?;
    let (ok, log) = run_elevated(&body, "install")?;
    Ok(outcome(&spec.name, "install", ok, true, log))
}

pub fn edit(edit: &ServiceEdit, restart: bool) -> Result<ActionOutcome, String> {
    let current = find(&edit.name)?;
    // Only paths that change are checked on disk.
    let mut check = ServiceEdit {
        name: edit.name.clone(),
        ..ServiceEdit::default()
    };
    if edit
        .application
        .as_ref()
        .is_some_and(|a| a != &current.application)
    {
        check.application = edit.application.clone();
    }
    if edit
        .directory
        .as_ref()
        .is_some_and(|d| d != &current.directory)
    {
        check.directory = edit.directory.clone();
    }
    validate(&check.as_spec(), false, true)?;
    let body = edit_script(&nssm_path()?, &current, edit, restart)?;
    let (ok, log) = run_elevated(&body, "edit")?;
    Ok(outcome(&current.name, "edit", ok, true, log))
}

pub fn remove(name: &str) -> Result<ActionOutcome, String> {
    let current = find(name)?;
    let body = remove_script(&nssm_path()?, &current.name)?;
    let (ok, log) = run_elevated(&body, "remove")?;
    Ok(outcome(&current.name, "remove", ok, true, log))
}

/// Start, stop or restart. Tries sc.exe as the current user first (a
/// service can grant that); on access denied, and only with `elevate`,
/// runs NSSM elevated.
pub fn control(name: &str, action: Control, elevate: bool) -> Result<ActionOutcome, String> {
    let current = find(name)?;
    let name = current.name.as_str();
    let steps: &[&str] = match action {
        Control::Start => &["start"],
        Control::Stop => &["stop"],
        Control::Restart => {
            if current.is_running() {
                &["stop", "start"]
            } else {
                &["start"]
            }
        }
    };
    let mut log = Vec::new();
    let mut denied = false;
    for step in steps {
        let out = hidden(Command::new("sc.exe").args([*step, name]))
            .output()
            .map_err(|e| format!("sc.exe did not run: {e}"))?;
        let code = out.status.code().unwrap_or(-1);
        log.push(format!("sc.exe {step} {name}: exit {code}"));
        match code {
            0 => {
                let want = if *step == "stop" {
                    "stopped"
                } else {
                    "running"
                };
                for _ in 0..20 {
                    std::thread::sleep(Duration::from_millis(500));
                    if state_of(name).eq_ignore_ascii_case(want) {
                        break;
                    }
                }
            }
            5 => {
                denied = true;
                break;
            }
            // 1056: already running; 1062: not started.
            1056 | 1062 => {}
            _ => {
                return Ok(outcome(name, action.word(), false, false, log));
            }
        }
    }
    if denied {
        if !elevate {
            return Err(format!(
                "access denied for {name}: this needs an administrator (pass elevate to show a UAC prompt)"
            ));
        }
        let body = control_script(&nssm_path()?, name, action)?;
        let (ok, mut more) = run_elevated(&body, action.word())?;
        log.append(&mut more);
        return Ok(outcome(name, action.word(), ok, true, log));
    }
    let after = state_of(name);
    let ok = match action {
        Control::Stop => after.eq_ignore_ascii_case("stopped"),
        _ => after.eq_ignore_ascii_case("running"),
    };
    Ok(ActionOutcome {
        name: name.to_string(),
        action: action.word().to_string(),
        ok,
        elevated: false,
        log,
        state_after: after,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[{"name":"speech-mcp","display_name":"speech-mcp","description":"","state":"Running","start_mode":"Auto","account":"LocalSystem","pid":63176,"app_pids":[25056],"application":"D:\\Dev\\repos\\speech-mcp\\.venv\\Scripts\\python.exe","parameters":"-m speech_mcp.webapp","directory":"D:\\Dev\\repos\\speech-mcp","stdout":"D:\\Dev\\repos\\speech-mcp\\logs\\service-stdout.log","stderr":"","exit_action":"Restart","env_extra":[],"listening":[10770,10771]},
    {"name":"advanced-memory-mcp","display_name":"advanced-memory-mcp","description":null,"state":"Stopped","start_mode":"Disabled","account":"LocalSystem","pid":0,"app_pids":[],"application":"D:\\Dev\\repos\\advanced-memory-mcp\\.venv\\Scripts\\uvicorn.exe","parameters":"advanced_memory.server:app --host 127.0.0.1 --port 10705","directory":"D:\\Dev\\repos\\advanced-memory-mcp","stdout":null,"stderr":null,"exit_action":"Restart","env_extra":"PYTHONUTF8=1","listening":[]}]"#;

    fn running(name: &str) -> NssmService {
        NssmService {
            name: name.into(),
            state: "Running".into(),
            start_mode: "Auto".into(),
            pid: 10,
            app_pids: vec![11],
            ..NssmService::default()
        }
    }

    #[test]
    fn parses_the_list_script_output() {
        let list = parse_list(SAMPLE).unwrap();
        assert_eq!(list.len(), 2);
        // Sorted by name.
        assert_eq!(list[0].name, "advanced-memory-mcp");
        assert_eq!(list[0].configured_ports, vec![10705]);
        assert_eq!(list[0].env_extra, vec!["PYTHONUTF8=1".to_string()]);
        assert_eq!(list[0].description, "");
        assert!(!list[0].is_running());
        assert_eq!(list[1].pid, 63176);
        assert_eq!(list[1].app_pids, vec![25056]);
        assert_eq!(list[1].listening, vec![10770, 10771]);
        assert!(list[1].configured_ports.is_empty());
    }

    #[test]
    fn parses_powershell_51_shapes() {
        assert!(parse_list("").unwrap().is_empty());
        assert!(parse_list("\u{feff}  ").unwrap().is_empty());
        assert!(parse_list("null").unwrap().is_empty());
        // One service and one port come back without their arrays.
        let one =
            parse_list(r#"{"name":"x","state":"Running","pid":7,"app_pids":8,"listening":9000}"#)
                .unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].app_pids, vec![8]);
        assert_eq!(one[0].listening, vec![9000]);
        assert!(parse_list("not json").is_err());
    }

    #[test]
    fn finds_ports_in_parameters() {
        assert_eq!(
            configured_ports("-m x mcp --host 127.0.0.1 --port 10732 --rest-port 10705"),
            vec![10705, 10732]
        );
        assert_eq!(
            configured_ports("--port=8080 --webapp-port=\"8081\""),
            vec![8080, 8081]
        );
        assert_eq!(
            configured_ports("--bind localhost:9000 -r 100.118.171.110:21117"),
            vec![9000]
        );
        assert!(configured_ports("-m speech_mcp.webapp").is_empty());
        assert!(configured_ports("--port notanumber --port 0").is_empty());
        assert!(configured_ports("--config D:\\Dev\\livekit.yaml").is_empty());
    }

    #[test]
    fn reads_http_status_lines() {
        assert_eq!(http_status(b"HTTP/1.1 404 Not Found\r\n"), Some(404));
        assert_eq!(http_status(b"HTTP/1.0 200 OK"), Some(200));
        assert_eq!(http_status(b"SSH-2.0-OpenSSH"), None);
        assert_eq!(http_status(b""), None);
    }

    #[test]
    fn judges_stopped_disabled_and_running_services() {
        let mut svc = running("a");
        svc.state = "Stopped".into();
        assert_eq!(judge(&svc, &[]).0, Verdict::Down);
        assert!(judge(&svc, &[]).1[1].contains("start automatically"));
        svc.start_mode = "Disabled".into();
        assert_eq!(judge(&svc, &[]).0, Verdict::Disabled);

        let svc = running("b");
        let (verdict, notes) = judge(&svc, &[]);
        assert_eq!(verdict, Verdict::Healthy);
        assert_eq!(
            notes,
            vec!["running; it listens on no TCP port".to_string()]
        );
    }

    #[test]
    fn judges_degraded_services() {
        let mut svc = running("c");
        svc.app_pids.clear();
        assert_eq!(judge(&svc, &[]).0, Verdict::Degraded);

        let svc = running("d");
        let missing = PortProbe {
            port: 10705,
            tcp: false,
            http: None,
            configured: true,
            listening: false,
        };
        let (verdict, notes) = judge(&svc, &[missing]);
        assert_eq!(verdict, Verdict::Degraded);
        assert!(notes[0].contains("10705"));

        let failing = PortProbe {
            port: 10770,
            tcp: true,
            http: Some(503),
            configured: false,
            listening: true,
        };
        assert_eq!(judge(&svc, &[failing]).0, Verdict::Degraded);

        let fine = PortProbe {
            port: 10770,
            tcp: true,
            http: Some(404),
            configured: true,
            listening: true,
        };
        assert_eq!(judge(&svc, &[fine]).0, Verdict::Healthy);
    }

    #[test]
    fn probes_a_real_http_port_and_a_closed_one() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut buf = [0u8; 256];
            let _ = conn.read(&mut buf);
            conn.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();
        });
        assert_eq!(probe_port(port), (true, Some(204)));
        server.join().unwrap();
        // Bind and drop to get a port that is very likely closed.
        let closed = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        assert_eq!(probe_port(closed), (false, None));
    }

    #[test]
    fn tails_the_end_of_a_log() {
        let dir = std::env::temp_dir().join(format!("devcraft-nssm-tail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.log");
        let mut text = String::new();
        for i in 0..5000 {
            text.push_str(&format!("line {i}\r\n"));
        }
        std::fs::write(&path, &text).unwrap();
        let tail = tail_lines(&path, 3);
        assert_eq!(tail, vec!["line 4997", "line 4998", "line 4999"]);
        assert!(tail_lines(&dir.join("missing.log"), 3).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn validates_specs() {
        let good = ServiceSpec {
            name: "demo-mcp".into(),
            application: "D:\\Dev\\repos\\demo\\.venv\\Scripts\\python.exe".into(),
            parameters: "-m demo --config \"D:\\a b\\c.yaml\"".into(),
            env_extra: vec!["PYTHONUTF8=1".into()],
            start_mode: "delayed".into(),
            ..ServiceSpec::default()
        };
        assert!(validate(&good, true, false).is_ok());
        for (field, bad) in [
            ("name", "bad name"),
            ("name", "-x"),
            ("name", "a;b"),
            ("application", "relative\\app.exe"),
            ("application", "C:\\x\"y.exe"),
            ("parameters", "a\nb"),
            ("start", "sometimes"),
            ("env", "NOVALUE"),
        ] {
            let mut spec = good.clone();
            match field {
                "name" => spec.name = bad.into(),
                "application" => spec.application = bad.into(),
                "parameters" => spec.parameters = bad.into(),
                "start" => spec.start_mode = bad.into(),
                _ => spec.env_extra = vec![bad.into()],
            }
            assert!(validate(&spec, true, false).is_err(), "{field} {bad:?}");
        }
        let mut no_app = good.clone();
        no_app.application.clear();
        assert!(validate(&no_app, true, false).is_err());
        assert!(validate(&no_app, false, false).is_ok());
        assert!(
            validate(&good, true, true).is_err(),
            "the app path does not exist here"
        );
    }

    #[test]
    fn quotes_for_powershell() {
        assert_eq!(ps_quote("plain"), "'plain'");
        assert_eq!(ps_quote("it's"), "'it''s'");
        assert_eq!(ps_quote("a\u{2019}b"), "'a\u{2019}\u{2019}b'");
        assert_eq!(ps_quote("$env:X `n"), "'$env:X `n'");
    }

    #[test]
    fn install_script_writes_values_through_the_registry() {
        let spec = ServiceSpec {
            name: "demo-mcp".into(),
            application: "C:\\Program Files\\Demo\\demo.exe".into(),
            parameters: "--config \"D:\\a b\\c.yaml\" --name 'x'".into(),
            directory: "D:\\Dev\\repos\\demo".into(),
            description: "Sandra's demo".into(),
            ..ServiceSpec::default()
        };
        let script = install_script("C:\\tools\\nssm.exe", &spec).unwrap();
        assert!(script.contains("$nssm = 'C:\\tools\\nssm.exe'"));
        assert!(script.contains("$name = 'demo-mcp'"));
        assert!(script.contains("Nssm install $name 'C:\\Program Files\\Demo\\demo.exe'"));
        assert!(script
            .contains("-Name AppParameters -Value '--config \"D:\\a b\\c.yaml\" --name ''x'''"));
        assert!(script.contains("-Name AppDirectory -Value 'D:\\Dev\\repos\\demo'"));
        assert!(script.contains("Nssm set $name Start SERVICE_AUTO_START"));
        assert!(script.contains("-Description 'Sandra''s demo'"));
        assert!(script.contains("already exists"));
        assert!(!script.contains("AppStdout"));
    }

    #[test]
    fn edit_script_touches_only_what_changed() {
        let current = parse_list(SAMPLE).unwrap().remove(1);
        let mut edit = ServiceEdit {
            name: current.name.clone(),
            parameters: Some(current.parameters.clone()),
            ..ServiceEdit::default()
        };
        assert_eq!(
            edit_script("nssm.exe", &current, &edit, true).unwrap_err(),
            "nothing to change"
        );
        edit.parameters = Some("-m speech_mcp.webapp --port 10770".into());
        edit.start_mode = Some("manual".into());
        let script = edit_script("nssm.exe", &current, &edit, true).unwrap();
        assert!(script.contains("-Name AppParameters -Value '-m speech_mcp.webapp --port 10770'"));
        assert!(script.contains("Nssm set $name Start SERVICE_DEMAND_START"));
        assert!(!script.contains("AppDirectory"));
        assert!(
            !script.contains("AppEnvironmentExtra"),
            "unset env is left alone"
        );
        assert!(script.contains("Nssm restart $name"));
        let quiet = edit_script("nssm.exe", &current, &edit, false).unwrap();
        assert!(!quiet.contains("restart"));

        let clear = ServiceEdit {
            name: current.name.clone(),
            stdout: Some(String::new()),
            env_extra: Some(Vec::new()),
            ..ServiceEdit::default()
        };
        let script = edit_script("nssm.exe", &current, &clear, false).unwrap();
        assert!(script.contains("-Name AppStdout -Value ''"));
        // The sample service has no extra environment, so clearing it is no change.
        assert!(!script.contains("AppEnvironmentExtra"));

        let no_app = ServiceEdit {
            name: current.name.clone(),
            application: Some(String::new()),
            ..ServiceEdit::default()
        };
        assert!(edit_script("nssm.exe", &current, &no_app, false).is_err());
        let renamed = ServiceEdit {
            name: "other".into(),
            parameters: Some("x".into()),
            ..ServiceEdit::default()
        };
        assert!(edit_script("nssm.exe", &current, &renamed, false).is_err());
    }

    #[test]
    fn reads_ports_from_the_environment_and_masks_secrets() {
        let env = vec![
            "PORT=10756".to_string(),
            "SPEECH_MCP_PORT=10909".to_string(),
            "HOME=C:\\Users\\sandr".to_string(),
            "INTEL_REPORTS_HUB_PASS=intel".to_string(),
            "OPENAI_API_KEY=sk-x".to_string(),
        ];
        assert_eq!(env_ports(&env), vec![10756, 10909]);
        let shown = masked_env(&env);
        assert_eq!(shown[2], "HOME=C:\\Users\\sandr");
        assert_eq!(shown[3], "INTEL_REPORTS_HUB_PASS=***");
        assert_eq!(shown[4], "OPENAI_API_KEY=***");
        let svc = parse_list(
            r#"{"name":"x","env_extra":["PORT=9001","DB_PASSWORD=p"],"parameters":"--port 9002"}"#,
        )
        .unwrap()
        .remove(0);
        assert_eq!(svc.configured_ports, vec![9001, 9002]);
        assert_eq!(svc.redacted().env_extra[1], "DB_PASSWORD=***");
        assert_eq!(svc.env_extra[1], "DB_PASSWORD=p");
    }

    #[test]
    fn remove_and_control_scripts() {
        let script = remove_script("nssm.exe", "demo-mcp").unwrap();
        assert!(script.contains("Nssm stop $name"));
        assert!(script.contains("Nssm remove $name confirm"));
        assert!(remove_script("nssm.exe", "demo & del").is_err());
        let script = control_script("nssm.exe", "demo-mcp", Control::Restart).unwrap();
        assert!(script.ends_with("Nssm restart $name\n"));
        assert_eq!(Control::parse(" Stop ").unwrap(), Control::Stop);
        assert!(Control::parse("kill").is_err());
    }

    #[test]
    fn wrapped_script_reports_its_outcome() {
        let wrapped = wrap_script("Nssm start $name\n", Path::new("C:\\Temp\\x's.log"));
        assert!(wrapped.starts_with("$log = 'C:\\Temp\\x''s.log'\n"));
        assert!(wrapped.contains("Say 'DEVCRAFT-OK'"));
        assert!(wrapped.contains("DEVCRAFT-ERROR"));
    }

    #[cfg(not(windows))]
    #[test]
    fn says_windows_only_elsewhere() {
        assert!(list().unwrap_err().contains("Windows"));
        assert!(run_elevated("", "x").unwrap_err().contains("Windows"));
    }
}
