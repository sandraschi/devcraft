//! Tailnet-only mobile companion: the full cockpit on iPad Safari.
//!
//! Opt-in and off by default. Binds localhost plus the Tailscale IPv4 only,
//! never 0.0.0.0 and never Funnel. One persistent Cockpit lives in this
//! process: a background thread runs the git scan on startup (and on demand),
//! so board and git pages are live without rescanning per request. Todos and
//! mutations go through the same `todos.json` the desktop window uses.
//!
//! Auth, in the order it is checked:
//! - `Authorization: Bearer <token>`: for scripts, no cookie is issued.
//! - Session cookie `dc_session` (HttpOnly, SameSite=Strict, plus Secure when
//!   the request came through an HTTPS proxy such as `tailscale serve`). Sign
//!   in once at `/login` with the token from `{workspace}/.devcraft/mobile.token`;
//!   the login form is a normal password field, so the iPad can save it.
//! - `?token=` on a page URL signs in once: it sets the cookie and redirects to
//!   the same URL without the token, so the token stays out of history and links.
//!   On `/api/` paths it is accepted as before and issues no cookie.
//! - Optional Tailscale identity: behind `tailscale serve`, requests from the
//!   loopback proxy carry `Tailscale-User-Login`. Logins listed in
//!   `{workspace}/.devcraft/mobile.allow` (one per line) sign in with no token.
//!   The header is ignored on every non-loopback connection, where a client
//!   could forge it. No allow file means the feature is off.
//!
//! `GET /api/health`, the PWA manifest and the icons stay public.

use devcraft_core::cockpit::Cockpit;
use devcraft_core::quiet::NoWindow;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::mobile;

static PIT: OnceLock<Mutex<Cockpit>> = OnceLock::new();
static SESSIONS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

const PORT: u16 = 11259;
const COOKIE: &str = "dc_session";
const COOKIE_MAX_AGE: u64 = 60 * 60 * 24 * 30;
const MAX_SESSIONS: usize = 64;
const MAX_REQUEST: usize = 65536;

const ICON_192: &[u8] = include_bytes!("../assets/icon-192.png");
const ICON_512: &[u8] = include_bytes!("../assets/icon-512.png");
const ICON_180: &[u8] = include_bytes!("../assets/apple-touch-icon.png");

const MANIFEST: &str = r##"{"name":"DevCraft","short_name":"DevCraft","description":"DevCraft cockpit companion","start_url":"/","scope":"/","display":"standalone","background_color":"#0b1220","theme_color":"#0b1220","icons":[{"src":"/icon-192.png","sizes":"192x192","type":"image/png"},{"src":"/icon-512.png","sizes":"512x512","type":"image/png"}]}"##;

/// Shared per-process auth state.
struct Ctx {
    token: String,
    allow: Vec<String>,
}

/// One parsed request.
struct Request<'a> {
    method: &'a str,
    path: &'a str,
    query: &'a str,
    headers: &'a HashMap<String, String>,
    body: &'a str,
    peer_loopback: bool,
}

/// How a request proved who it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Auth {
    None,
    Bearer,
    Session,
    QueryToken,
    Identity,
}

fn workspace_root() -> PathBuf {
    if Path::new("mcp-central-docs").exists() {
        PathBuf::from(".")
    } else if Path::new("../mcp-central-docs").exists() {
        PathBuf::from("..")
    } else {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    }
}

/// Run a closure against the shared Cockpit.
fn with_pit<T>(f: impl FnOnce(&mut Cockpit) -> T) -> Result<T, String> {
    let pit = PIT.get().ok_or("cockpit not started")?;
    let mut guard: MutexGuard<'_, Cockpit> = pit.lock().map_err(|e| e.to_string())?;
    // The pages draw from memory: show what the window and the IDEs wrote.
    guard.sync_from_disk();
    Ok(f(&mut guard))
}

/// Call a cockpit tool, turning every failure into an `{"error": ...}` value.
fn call_tool(tool: &str, args: &Value) -> Value {
    match with_pit(|pit| pit.call(tool, args)) {
        Ok(Ok(value)) => value,
        Ok(Err(err)) | Err(err) => json!({"error": err}),
    }
}

/// Kick a fleet rescan off the async runtime.
fn kick_refresh() {
    std::thread::spawn(|| {
        let _ = with_pit(|pit| pit.refresh());
    });
}

/// Lowercase hex of `bytes` random bytes from the operating system.
fn random_hex(bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| format!("random: {e}"))?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

/// Read the mobile token, creating it on first run. An existing token file is
/// never rotated here; delete `.devcraft/mobile.token` to get a fresh one.
fn mobile_token(root: &Path) -> Result<String, String> {
    let dir = root.join(".devcraft");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("mobile.token");
    if let Ok(text) = std::fs::read_to_string(&path) {
        let token = text.trim().to_string();
        if !token.is_empty() {
            return Ok(token);
        }
    }
    let token = match random_hex(32) {
        Ok(token) => token,
        Err(_) => {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            format!("{:x}{:x}", nanos, std::process::id())
        }
    };
    std::fs::write(&path, &token).map_err(|e| e.to_string())?;
    Ok(token)
}

/// Tailscale logins allowed to sign in by identity, from `.devcraft/mobile.allow`.
fn load_allow(root: &Path) -> Vec<String> {
    let text =
        std::fs::read_to_string(root.join(".devcraft").join("mobile.allow")).unwrap_or_default();
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect()
}

/// Tailscale IPv4 from `tailscale ip -4`, empty when Tailscale is down.
fn tailscale_ip() -> String {
    let output = std::process::Command::new("tailscale")
        .no_window()
        .arg("ip")
        .arg("-4")
        .output();
    match output {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        _ => String::new(),
    }
}

/// Constant-time string equality, so a token check does not leak how much matched.
fn ct_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn sessions() -> &'static Mutex<Vec<String>> {
    SESSIONS.get_or_init(|| Mutex::new(Vec::new()))
}

/// Create a session id and remember it; the oldest goes when the list is full.
fn new_session() -> Result<String, String> {
    let id = random_hex(24)?;
    let mut list = sessions().lock().map_err(|e| e.to_string())?;
    if list.len() >= MAX_SESSIONS {
        list.remove(0);
    }
    list.push(id.clone());
    Ok(id)
}

fn session_valid(id: &str) -> bool {
    sessions()
        .lock()
        .is_ok_and(|list| list.iter().any(|s| ct_eq(s, id)))
}

fn session_cookie(id: &str, secure: bool) -> String {
    let flag = if secure { "; Secure" } else { "" };
    format!("{COOKIE}={id}; Path=/; Max-Age={COOKIE_MAX_AGE}; HttpOnly; SameSite=Strict{flag}")
}

/// Value of the named cookie in the `Cookie` request header.
fn cookie_value(headers: &HashMap<String, String>, name: &str) -> Option<String> {
    let raw = headers.get("cookie")?;
    for part in raw.split(';') {
        if let Some((k, v)) = part.trim().split_once('=') {
            if k == name {
                return Some(v.to_string());
            }
        }
    }
    None
}

/// `path` plus the query with any `token=` pair removed.
fn clean_target(path: &str, query: &str) -> String {
    let rest: Vec<&str> = query
        .split('&')
        .filter(|p| !p.is_empty() && !p.starts_with("token="))
        .collect();
    if rest.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{}", rest.join("&"))
    }
}

/// Reject cross-site form posts. Fetch metadata is trusted when the browser
/// sends it; otherwise the Origin host must match Host or X-Forwarded-Host.
/// Requests with neither header (curl, scripts) pass.
fn same_origin(headers: &HashMap<String, String>) -> bool {
    if let Some(site) = headers.get("sec-fetch-site") {
        return site == "same-origin" || site == "none";
    }
    if let Some(origin) = headers.get("origin") {
        let host = origin.split("://").nth(1).unwrap_or(origin.as_str());
        let matches = |name: &str| {
            headers
                .get(name)
                .is_some_and(|h| h.eq_ignore_ascii_case(host))
        };
        return matches("host") || matches("x-forwarded-host");
    }
    true
}

fn authenticate(req: &Request<'_>, ctx: &Ctx) -> Auth {
    if let Some(auth) = req.headers.get("authorization") {
        if let Some(bearer) = auth.strip_prefix("Bearer ") {
            if ct_eq(bearer.trim(), &ctx.token) {
                return Auth::Bearer;
            }
        }
    }
    if let Some(id) = cookie_value(req.headers, COOKIE) {
        if session_valid(&id) {
            return Auth::Session;
        }
    }
    for pair in req.query.split('&') {
        if let Some(value) = pair.strip_prefix("token=") {
            if ct_eq(value, &ctx.token) {
                return Auth::QueryToken;
            }
        }
    }
    if req.peer_loopback {
        if let Some(login) = req.headers.get("tailscale-user-login") {
            let login = login.trim();
            if !login.is_empty() && ctx.allow.iter().any(|a| a.eq_ignore_ascii_case(login)) {
                return Auth::Identity;
            }
        }
    }
    Auth::None
}

/// Build a response with the standard hardening headers plus `extra`.
fn reply(status: u16, content_type: &str, body: &[u8], extra: &[(&str, String)]) -> Vec<u8> {
    let reason = match status {
        200 => "OK",
        303 => "See Other",
        400 => "Bad request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not found",
        _ => "Error",
    };
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\n",
        body.len()
    );
    for (name, value) in extra {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let mut out = head.into_bytes();
    out.extend_from_slice(body);
    out
}

fn response(status: u16, content_type: &str, body: &str) -> Vec<u8> {
    reply(
        status,
        &format!("{content_type}; charset=utf-8"),
        body.as_bytes(),
        &[("Cache-Control", "no-store".to_string())],
    )
}

fn asset(content_type: &str, body: &[u8]) -> Vec<u8> {
    reply(
        200,
        content_type,
        body,
        &[("Cache-Control", "public, max-age=86400".to_string())],
    )
}

fn redirect(location: &str, cookie: Option<String>) -> Vec<u8> {
    let mut extra = vec![
        ("Location", location.to_string()),
        ("Cache-Control", "no-store".to_string()),
    ];
    if let Some(cookie) = cookie {
        extra.push(("Set-Cookie", cookie));
    }
    reply(303, "text/plain; charset=utf-8", b"", &extra)
}

fn unauthorized(req: &Request<'_>) -> Vec<u8> {
    if req.method == "GET" && !req.path.starts_with("/api/") {
        let vars = mobile::vars_for(&form_field(req.query, "skin"));
        return response(401, "text/html", &mobile::login_page(&vars, false));
    }
    response(401, "text/plain", "bad or missing token")
}

fn form_field(body: &str, name: &str) -> String {
    for pair in body.split('&') {
        if let Some(value) = pair.strip_prefix(&format!("{name}=")) {
            return form_decode(value);
        }
    }
    String::new()
}

/// Undo form encoding: `+` is a space and `%XX` is one byte of UTF-8. A `%`
/// without two hex digits stays as it is.
fn form_decode(value: &str) -> String {
    let hex = |b: Option<&u8>| b.and_then(|b| (*b as char).to_digit(16));
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (bytes[i], hex(bytes.get(i + 1)), hex(bytes.get(i + 2))) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
                continue;
            }
            (b'+', _, _) => out.push(b' '),
            (byte, _, _) => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn is_json(body: &str) -> bool {
    body.trim_start().starts_with('{')
}

fn json_body(body: &str) -> Value {
    serde_json::from_str(body).unwrap_or(json!({}))
}

/// Render the todos page from the shared cockpit.
fn todos_html(vars: &str) -> Vec<u8> {
    match with_pit(|pit| mobile::todos(pit, vars)) {
        Ok(html) => response(200, "text/html", &html),
        Err(err) => response(500, "text/plain", &err),
    }
}

/// Render the today page from the shared cockpit.
fn today_html(vars: &str) -> Vec<u8> {
    match with_pit(|pit| {
        let open = pit.todos().iter().filter(|t| !t.done).count();
        mobile::today(pit, open, vars)
    }) {
        Ok(html) => response(200, "text/html", &html),
        Err(err) => response(500, "text/plain", &err),
    }
}

/// Public routes: liveness probe and PWA assets. None of them reveal data.
fn public_route(req: &Request<'_>) -> Option<Vec<u8>> {
    if req.method != "GET" {
        return None;
    }
    match req.path {
        "/api/health" | "/health" => {
            let body = format!(
                r#"{{"service":"devcraft-mcp-serve","version":"{}","ok":true}}"#,
                env!("CARGO_PKG_VERSION")
            );
            Some(response(200, "application/json", &body))
        }
        "/manifest.webmanifest" | "/manifest.json" => Some(reply(
            200,
            "application/manifest+json; charset=utf-8",
            MANIFEST.as_bytes(),
            &[("Cache-Control", "no-cache".to_string())],
        )),
        "/icon-192.png" => Some(asset("image/png", ICON_192)),
        "/icon-512.png" => Some(asset("image/png", ICON_512)),
        "/apple-touch-icon.png" | "/apple-touch-icon-precomposed.png" => {
            Some(asset("image/png", ICON_180))
        }
        _ => None,
    }
}

fn handle(req: &Request<'_>, ctx: &Ctx) -> Vec<u8> {
    if let Some(out) = public_route(req) {
        return out;
    }
    let secure = req.peer_loopback
        && req
            .headers
            .get("x-forwarded-proto")
            .is_some_and(|p| p.eq_ignore_ascii_case("https"));

    // Sign-in form. Needs no auth; a correct token starts a session.
    if req.path == "/login" {
        let vars = mobile::vars_for(&form_field(req.query, "skin"));
        return match req.method {
            "GET" => response(200, "text/html", &mobile::login_page(&vars, false)),
            "POST" => {
                if !same_origin(req.headers) {
                    return response(403, "text/plain", "cross-site request refused");
                }
                let supplied = form_field(req.body, "token");
                if ct_eq(supplied.trim(), &ctx.token) {
                    match new_session() {
                        Ok(id) => redirect("/", Some(session_cookie(&id, secure))),
                        Err(err) => response(500, "text/plain", &err),
                    }
                } else {
                    response(401, "text/html", &mobile::login_page(&vars, true))
                }
            }
            _ => response(404, "text/plain", "unknown route"),
        };
    }

    let auth = authenticate(req, ctx);
    if auth == Auth::None {
        return unauthorized(req);
    }
    // A cookie is sent by the browser on its own, so a post that relies on it
    // must come from this site. Bearer and `?token=` callers are not exposed.
    let cookie_auth = matches!(auth, Auth::Session | Auth::Identity);
    if req.method == "POST" && cookie_auth && !same_origin(req.headers) {
        return response(403, "text/plain", "cross-site request refused");
    }
    // First sight of a page URL carrying the token or a trusted identity:
    // start a session and land on the clean URL.
    if matches!(auth, Auth::QueryToken | Auth::Identity)
        && req.method == "GET"
        && !req.path.starts_with("/api/")
    {
        return match new_session() {
            Ok(id) => redirect(
                &clean_target(req.path, req.query),
                Some(session_cookie(&id, secure)),
            ),
            Err(err) => response(500, "text/plain", &err),
        };
    }

    let skin = form_field(req.query, "skin");
    let vars = mobile::vars_for(&skin);
    let body = req.body;
    match (req.method, req.path) {
        ("GET", "/") => today_html(&vars),
        ("GET", "/board") => match with_pit(|pit| mobile::board(pit, &vars)) {
            Ok(html) => response(200, "text/html", &html),
            Err(err) => response(500, "text/plain", &err),
        },
        ("GET", "/todos") => todos_html(&vars),
        ("GET", "/git") => match with_pit(|pit| mobile::git(pit, &vars)) {
            Ok(html) => response(200, "text/html", &html),
            Err(err) => response(500, "text/plain", &err),
        },
        ("GET", "/more") => match with_pit(|pit| mobile::more(pit, &vars)) {
            Ok(html) => response(200, "text/html", &html),
            Err(err) => response(500, "text/plain", &err),
        },
        ("GET", "/github") => match with_pit(|pit| mobile::github(pit, &vars)) {
            Ok(html) => response(200, "text/html", &html),
            Err(err) => response(500, "text/plain", &err),
        },
        ("GET", "/crafts") => match with_pit(|pit| mobile::crafts(pit, &vars)) {
            Ok(html) => response(200, "text/html", &html),
            Err(err) => response(500, "text/plain", &err),
        },
        ("GET", "/tasks") => {
            let value = call_tool("devcraft_tasks", &json!({}));
            response(200, "text/html", &mobile::tasks(&value, &vars))
        }
        ("GET", "/reports") => match with_pit(|pit| mobile::reports(pit, &vars)) {
            Ok(html) => response(200, "text/html", &html),
            Err(err) => response(500, "text/plain", &err),
        },
        ("GET", "/api/status") => {
            let value = call_tool("devcraft_status", &json!({}));
            response(200, "application/json", &value.to_string())
        }
        ("GET", "/api/digest") => {
            let value = call_tool("devcraft_digest", &json!({}));
            response(200, "application/json", &value.to_string())
        }
        ("GET", "/api/board") => {
            let value = call_tool("devcraft_board", &json!({}));
            response(200, "application/json", &value.to_string())
        }
        ("GET", "/api/git") => {
            let value = call_tool("devcraft_git", &json!({}));
            response(200, "application/json", &value.to_string())
        }
        ("GET", "/api/crafts") => {
            let value = call_tool("devcraft_crafts", &json!({}));
            response(200, "application/json", &value.to_string())
        }
        ("POST", "/api/refresh") => {
            kick_refresh();
            if is_json(body) {
                response(200, "application/json", r#"{"refresh":"started"}"#)
            } else {
                today_html(&vars)
            }
        }
        ("GET", "/api/todos") => {
            let value = call_tool("devcraft_todo_list", &json!({}));
            response(200, "application/json", &value.to_string())
        }
        ("POST", "/api/todos") => {
            let (title, due) = if is_json(body) {
                let value = json_body(body);
                (
                    value
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    value
                        .get("due")
                        .and_then(Value::as_str)
                        .unwrap_or("today")
                        .to_string(),
                )
            } else {
                (form_field(body, "title"), {
                    let due = form_field(body, "due");
                    if due.is_empty() {
                        "today".into()
                    } else {
                        due
                    }
                })
            };
            let value = call_tool(
                "devcraft_todo_add",
                &json!({"title": title, "due": due, "source": "ipad"}),
            );
            if !is_json(body) {
                return todos_html(&vars);
            }
            response(200, "application/json", &value.to_string())
        }
        ("POST", "/api/todos/done") => {
            let id = if is_json(body) {
                json_body(body)
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            } else {
                form_field(body, "id")
            };
            let value = call_tool("devcraft_todo_done", &json!({"id": id}));
            if !is_json(body) {
                return todos_html(&vars);
            }
            response(200, "application/json", &value.to_string())
        }
        ("POST", "/api/todos/clear") => {
            let value = call_tool("devcraft_todo_clear", &json!({}));
            if !is_json(body) {
                return todos_html(&vars);
            }
            response(200, "application/json", &value.to_string())
        }
        _ => response(404, "text/plain", "unknown route"),
    }
}

/// Parse a raw request head and body, then route it.
fn handle_raw(head: &str, body: &str, peer_loopback: bool, ctx: &Ctx) -> Vec<u8> {
    let mut lines = head.lines();
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_lowercase(), v.trim().to_string());
        }
    }
    let req = Request {
        method,
        path,
        query,
        headers: &headers,
        body,
        peer_loopback,
    };
    handle(&req, ctx)
}

fn find_header_end(data: &[u8]) -> Option<usize> {
    data.windows(4).position(|w| w == b"\r\n\r\n")
}

fn content_length(head: &str) -> usize {
    head.lines()
        .skip(1)
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            if k.trim().eq_ignore_ascii_case("content-length") {
                v.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0)
        .min(MAX_REQUEST)
}

/// Read one request: the head, then as much body as Content-Length announces.
async fn read_request(socket: &mut TcpStream) -> Option<(String, String)> {
    let mut data: Vec<u8> = Vec::new();
    let mut buf = vec![0u8; 8192];
    let mut split: Option<(usize, usize)> = None;
    loop {
        if let Some((end, want)) = split {
            if data.len() >= end + 4 + want {
                break;
            }
        }
        let n = socket.read(&mut buf).await.ok()?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        if data.len() > MAX_REQUEST {
            return None;
        }
        if split.is_none() {
            if let Some(end) = find_header_end(&data) {
                let head = String::from_utf8_lossy(&data[..end]);
                split = Some((end, content_length(&head)));
            }
        }
    }
    Some(match split {
        Some((end, want)) => {
            let head = String::from_utf8_lossy(&data[..end]).to_string();
            let stop = data.len().min(end + 4 + want);
            let start = (end + 4).min(stop);
            let body = String::from_utf8_lossy(&data[start..stop]).to_string();
            (head, body)
        }
        None => (String::from_utf8_lossy(&data).to_string(), String::new()),
    })
}

/// Run the companion. `bind` is `tailscale` (default), `localhost`, or an IP.
pub async fn run(bind: &str) -> Result<(), String> {
    let root = workspace_root()
        .canonicalize()
        .unwrap_or_else(|_| workspace_root());
    let token = mobile_token(&root)?;
    let allow = load_allow(&root);
    let pit = Cockpit::from_env()?;
    let _ = PIT.set(Mutex::new(pit));
    // First scan runs off the async runtime so the server answers immediately.
    kick_refresh();
    let tip = tailscale_ip();
    let mut targets = vec!["127.0.0.1".to_string()];
    if bind == "tailscale" {
        if tip.is_empty() {
            return Err("tailscale ip -4 found no address; is Tailscale running?".into());
        }
        if tip != "127.0.0.1" {
            targets.push(tip.clone());
        }
    } else if bind != "localhost" {
        targets = vec![bind.to_string()];
    }
    let mut listeners = Vec::new();
    for addr in &targets {
        let listener = TcpListener::bind(format!("{addr}:{PORT}"))
            .await
            .map_err(|e| format!("cannot bind {addr}:{PORT}: {e}"))?;
        listeners.push(listener);
    }
    eprintln!("devcraft serve on port {PORT} (Tailnet-only)");
    eprintln!(
        "  sign in at /login with the token in {}",
        root.join(".devcraft").join("mobile.token").display()
    );
    for addr in &targets {
        eprintln!("  http://{addr}:{PORT}/");
    }
    if allow.is_empty() {
        eprintln!("  tailscale identity login: off (no .devcraft/mobile.allow)");
    } else {
        eprintln!(
            "  tailscale identity login: {} allowed login(s)",
            allow.len()
        );
    }
    eprintln!("  for HTTPS: tailscale serve --bg --https={PORT} http://127.0.0.1:{PORT}");
    let ctx = std::sync::Arc::new(Ctx { token, allow });
    let acceptors = listeners.into_iter().map(|listener| {
        let ctx = ctx.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, peer)) = listener.accept().await else {
                    continue;
                };
                let ctx = ctx.clone();
                tokio::spawn(async move {
                    let read =
                        tokio::time::timeout(Duration::from_secs(10), read_request(&mut socket))
                            .await;
                    let Ok(Some((head, body))) = read else {
                        return;
                    };
                    let out = handle_raw(&head, &body, peer.ip().is_loopback(), &ctx);
                    let _ = socket.write_all(&out).await;
                });
            }
        })
    });
    for task in acceptors {
        let _ = task.await;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const TOKEN: &str = "t0k3n";

    fn ctx() -> Ctx {
        Ctx {
            token: TOKEN.to_string(),
            allow: vec!["sandra@example.com".to_string()],
        }
    }

    fn text(out: &[u8]) -> String {
        String::from_utf8_lossy(out).to_string()
    }

    fn get(path: &str, extra: &str, loopback: bool) -> String {
        let head = format!("GET {path} HTTP/1.1\r\nHost: goliath\r\n{extra}");
        text(&handle_raw(&head, "", loopback, &ctx()))
    }

    fn post(path: &str, extra: &str, body: &str) -> String {
        let head = format!("POST {path} HTTP/1.1\r\nHost: goliath\r\n{extra}");
        text(&handle_raw(&head, body, false, &ctx()))
    }

    #[test]
    fn constant_time_compare() {
        assert!(ct_eq("abc", "abc"));
        assert!(!ct_eq("abc", "abd"));
        assert!(!ct_eq("abc", "abcd"));
        assert!(!ct_eq("", "x"));
    }

    #[test]
    fn cookie_parsing() {
        let mut h = HashMap::new();
        h.insert("cookie".to_string(), "a=1; dc_session=xyz; b=2".to_string());
        assert_eq!(cookie_value(&h, "dc_session").as_deref(), Some("xyz"));
        assert_eq!(cookie_value(&h, "missing"), None);
    }

    #[test]
    fn token_is_stripped_from_redirect_target() {
        assert_eq!(clean_target("/board", "token=abc"), "/board");
        assert_eq!(clean_target("/", "token=abc&skin=dark"), "/?skin=dark");
        assert_eq!(clean_target("/todos", ""), "/todos");
    }

    #[test]
    fn origin_rules() {
        let mut h = HashMap::new();
        assert!(same_origin(&h));
        h.insert("sec-fetch-site".to_string(), "cross-site".to_string());
        assert!(!same_origin(&h));
        h.insert("sec-fetch-site".to_string(), "same-origin".to_string());
        assert!(same_origin(&h));
        let mut o = HashMap::new();
        o.insert("origin".to_string(), "https://evil.example".to_string());
        o.insert("host".to_string(), "goliath".to_string());
        assert!(!same_origin(&o));
        o.insert("origin".to_string(), "https://goliath".to_string());
        assert!(same_origin(&o));
    }

    #[test]
    fn health_and_pwa_assets_are_public() {
        assert!(get("/api/health", "\r\n", false).starts_with("HTTP/1.1 200"));
        let manifest = get("/manifest.webmanifest", "\r\n", false);
        assert!(manifest.contains("standalone"));
        assert!(manifest.contains("application/manifest+json"));
        assert!(get("/icon-192.png", "\r\n", false).starts_with("HTTP/1.1 200"));
        assert!(get("/apple-touch-icon.png", "\r\n", false).starts_with("HTTP/1.1 200"));
    }

    #[test]
    fn icons_are_png() {
        for icon in [ICON_192, ICON_512, ICON_180] {
            assert_eq!(&icon[..8], b"\x89PNG\r\n\x1a\n");
        }
    }

    #[test]
    fn page_without_auth_shows_login_form() {
        let out = get("/", "\r\n", false);
        assert!(out.starts_with("HTTP/1.1 401"));
        assert!(out.contains("name=\"token\""));
        let api = get("/api/todos", "\r\n", false);
        assert!(api.starts_with("HTTP/1.1 401"));
        assert!(!api.contains("<form"));
    }

    #[test]
    fn query_token_sets_cookie_and_redirects_clean() {
        let out = get("/board?token=t0k3n", "\r\n", false);
        assert!(out.starts_with("HTTP/1.1 303"));
        assert!(out.contains("Location: /board\r\n"));
        assert!(out.contains("Set-Cookie: dc_session="));
        assert!(out.contains("HttpOnly"));
        assert!(out.contains("SameSite=Strict"));
        assert!(!out.contains("; Secure"));
        assert!(!out.contains("t0k3n"));
    }

    #[test]
    fn wrong_query_token_is_refused() {
        assert!(get("/board?token=nope", "\r\n", false).starts_with("HTTP/1.1 401"));
    }

    #[test]
    fn secure_flag_only_behind_a_loopback_https_proxy() {
        let proxied = get("/?token=t0k3n", "X-Forwarded-Proto: https\r\n\r\n", true);
        assert!(proxied.contains("; Secure"));
        let spoofed = get("/?token=t0k3n", "X-Forwarded-Proto: https\r\n\r\n", false);
        assert!(!spoofed.contains("; Secure"));
    }

    #[test]
    fn login_post_starts_a_session() {
        let ok = post("/login", "\r\n", "token=t0k3n");
        assert!(ok.starts_with("HTTP/1.1 303"));
        assert!(ok.contains("Location: /\r\n"));
        assert!(ok.contains("Set-Cookie: dc_session="));
        let bad = post("/login", "\r\n", "token=wrong");
        assert!(bad.starts_with("HTTP/1.1 401"));
        assert!(!bad.contains("Set-Cookie"));
    }

    #[test]
    fn cross_site_login_post_is_refused() {
        let out = post(
            "/login",
            "Sec-Fetch-Site: cross-site\r\n\r\n",
            "token=t0k3n",
        );
        assert!(out.starts_with("HTTP/1.1 403"));
    }

    #[test]
    fn session_cookie_authenticates_and_blocks_cross_site_posts() {
        let id = new_session().unwrap();
        let cookie = format!("Cookie: dc_session={id}\r\n");
        let cross = post(
            "/api/todos",
            &format!("{cookie}Sec-Fetch-Site: cross-site\r\n\r\n"),
            "title=x",
        );
        assert!(cross.starts_with("HTTP/1.1 403"));
        let unknown = get("/nope", &format!("{cookie}\r\n"), false);
        assert!(unknown.starts_with("HTTP/1.1 404"));
        let forged = get("/nope", "Cookie: dc_session=forged\r\n\r\n", false);
        assert!(forged.starts_with("HTTP/1.1 401"));
    }

    #[test]
    fn bearer_works_without_a_cookie() {
        let out = get("/nope", "Authorization: Bearer t0k3n\r\n\r\n", false);
        assert!(out.starts_with("HTTP/1.1 404"));
        assert!(!out.contains("Set-Cookie"));
    }

    #[test]
    fn tailscale_identity_needs_loopback_and_allow_list() {
        let hdr = "Tailscale-User-Login: sandra@example.com\r\n\r\n";
        let ok = get("/board", hdr, true);
        assert!(ok.starts_with("HTTP/1.1 303"));
        assert!(ok.contains("Set-Cookie: dc_session="));
        // The same header from a non-loopback peer is client-controlled: ignored.
        assert!(get("/board", hdr, false).starts_with("HTTP/1.1 401"));
        let other = get(
            "/board",
            "Tailscale-User-Login: eve@example.com\r\n\r\n",
            true,
        );
        assert!(other.starts_with("HTTP/1.1 401"));
    }

    #[test]
    fn content_length_is_parsed_and_capped() {
        assert_eq!(content_length("POST / HTTP/1.1\r\nContent-Length: 12"), 12);
        assert_eq!(content_length("POST / HTTP/1.1\r\ncontent-length: x"), 0);
        assert_eq!(
            content_length("POST / HTTP/1.1\r\nContent-Length: 99999999"),
            MAX_REQUEST
        );
    }

    #[test]
    fn allow_file_ignores_comments_and_blanks() {
        let dir = std::env::temp_dir().join(format!("dc_allow_{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".devcraft")).unwrap();
        std::fs::write(
            dir.join(".devcraft").join("mobile.allow"),
            "# who\n\nsandra@example.com\n  other@example.com  \n",
        )
        .unwrap();
        assert_eq!(
            load_allow(&dir),
            vec![
                "sandra@example.com".to_string(),
                "other@example.com".to_string()
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn form_fields_decode_utf8_and_survive_bad_escapes() {
        assert_eq!(
            form_field("title=M%C3%BCll+raus", "title"),
            "M\u{fc}ll raus"
        );
        assert_eq!(
            form_field("a=1&title=%E2%82%AC+5%2B1", "title"),
            "\u{20ac} 5+1"
        );
        assert_eq!(form_field("title=100%", "title"), "100%");
        assert_eq!(form_field("title=%+f", "title"), "% f");
        assert_eq!(form_field("title=%\u{20ac}", "title"), "%\u{20ac}");
    }
}
