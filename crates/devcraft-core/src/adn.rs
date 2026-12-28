//! Read-only connector to the note store's MCP endpoint: advanced-memory-mcp (memops) by
//! default, or WikiCraft's vault tools (`wikicraft-mcp --adn-aliases serve`) when
//! `DEVCRAFT_ADN_URL` points there, e.g. `http://127.0.0.1:11261`.
//!
//! The daemon owns its database. DevCraft never opens the DB file.
//! It probes `<endpoint>/health` over a plain TCP socket
//! (no new deps) and reports service state + workspace file sizes.
//! Search does the MCP streamable-HTTP handshake (initialize,
//! notifications/initialized, tools/call) for `adn_search` and returns
//! the daemon JSON. When the daemon is down it returns `up: false`.

use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::time::Duration;

pub const ADN_HOST: &str = "127.0.0.1";
pub const ADN_PORT: u16 = 10732;
/// Overrides the endpoint: `http://host:port[/path]` or `host:port`.
pub const ADN_URL_ENV: &str = "DEVCRAFT_ADN_URL";
const TIMEOUT_MS: u64 = 2500;

/// Where the note store's MCP server listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
}

impl Endpoint {
    fn label(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

fn default_endpoint() -> Endpoint {
    Endpoint {
        host: ADN_HOST.to_string(),
        port: ADN_PORT,
    }
}

/// Parse `http://host:port[/path]` or `host:port`; anything unusable gives the default.
pub fn parse_endpoint(raw: Option<&str>) -> Endpoint {
    let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return default_endpoint();
    };
    let rest = raw
        .strip_prefix("http://")
        .or_else(|| raw.strip_prefix("https://"))
        .unwrap_or(raw);
    let authority = rest.split('/').next().unwrap_or(rest);
    match authority.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() => match port.parse::<u16>() {
            Ok(port) => Endpoint {
                host: host.to_string(),
                port,
            },
            Err(_) => default_endpoint(),
        },
        _ => default_endpoint(),
    }
}

/// The endpoint in use: `DEVCRAFT_ADN_URL` if set, else the memops daemon.
pub fn endpoint() -> Endpoint {
    parse_endpoint(std::env::var(ADN_URL_ENV).ok().as_deref())
}

fn addr(ep: &Endpoint) -> Option<SocketAddr> {
    use std::net::ToSocketAddrs;
    (ep.host.as_str(), ep.port).to_socket_addrs().ok()?.next()
}

fn raw_post(
    ep: &Endpoint,
    path: &str,
    session: Option<&str>,
    body: &str,
) -> Option<(u16, Vec<String>, String)> {
    let sock = addr(ep)?;
    let timeout = Duration::from_millis(TIMEOUT_MS);
    let mut stream = TcpStream::connect_timeout(&sock, timeout).ok()?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let mut head = format!(
        "POST {path} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMCP-Protocol-Version: 2025-11-25\r\nContent-Length: {}\r\nConnection: close\r\n",
        ep.label(),
        body.len()
    );
    if let Some(s) = session {
        let clean: String = s
            .chars()
            .filter(|c| !c.is_control() && *c != '\r' && *c != '\n')
            .collect();
        if !clean.is_empty() {
            head.push_str(&format!("Mcp-Session-Id: {clean}\r\n"));
        }
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).ok()?;
    stream.write_all(body.as_bytes()).ok()?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).ok()?;
    let mut parts = raw.splitn(2, "\r\n\r\n");
    let header_text = parts.next().unwrap_or("");
    let body_text = parts.next().unwrap_or("").to_string();
    let status = header_text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    let headers = header_text.lines().skip(1).map(|l| l.to_string()).collect();
    Some((status, headers, body_text))
}

fn probe_tcp(ep: &Endpoint, path: &str, method: &str, body: Option<&str>) -> Option<(u16, String)> {
    if method == "POST" {
        return raw_post(ep, path, None, body.unwrap_or("")).map(|(c, _, b)| (c, b));
    }
    let sock = addr(ep)?;
    let timeout = Duration::from_millis(TIMEOUT_MS);
    let mut stream = TcpStream::connect_timeout(&sock, timeout).ok()?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
        ep.label()
    );
    stream.write_all(request.as_bytes()).ok()?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).ok()?;
    let status = raw
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    let body_text = raw.split("\r\n\r\n").last().unwrap_or("").to_string();
    Some((status, body_text))
}

fn session_id(headers: &[String]) -> String {
    for line in headers {
        let lower = line.to_lowercase();
        if let Some(rest) = lower.strip_prefix("mcp-session-id:") {
            return rest.trim().to_string();
        }
    }
    String::new()
}

/// Unwrap a streamable-HTTP SSE body (`data: {...}` lines) into JSON.
fn sse_json(body: &str) -> Value {
    let mut last = Value::Null;
    for line in body.lines() {
        let t = line.trim();
        let data = if let Some(rest) = t.strip_prefix("data:") {
            rest.trim()
        } else if t.starts_with('{') {
            t
        } else {
            continue;
        };
        if let Ok(v) = serde_json::from_str::<Value>(data) {
            last = v;
        }
    }
    if last.is_null() {
        serde_json::from_str::<Value>(body).unwrap_or(json!({"raw": body}))
    } else {
        last
    }
}

fn service_state() -> Value {
    #[cfg(target_os = "windows")]
    {
        use crate::quiet::NoWindow;
        let out = std::process::Command::new("sc.exe")
            .no_window()
            .args(["query", "advanced-memory-mcp-daemon"])
            .output();
        match out {
            Ok(o) => {
                let text = String::from_utf8_lossy(&o.stdout).to_string();
                let running = text.contains("RUNNING");
                let stopped = text.contains("STOPPED");
                let state = if running {
                    "RUNNING"
                } else if stopped {
                    "STOPPED"
                } else if text.trim().is_empty() {
                    "NOT_INSTALLED"
                } else {
                    "UNKNOWN"
                };
                json!({"service": "advanced-memory-mcp-daemon", "state": state})
            }
            Err(e) => {
                json!({"service": "advanced-memory-mcp-daemon", "state": "QUERY_FAILED", "note": e.to_string()})
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        json!({"service": "advanced-memory-mcp-daemon", "state": "NON_WINDOWS_HOST"})
    }
}

fn workspace_files(root: &Path) -> Value {
    let adv = root.join("advanced-memory-mcp");
    let memory_json = adv.join("memory.json");
    let data_dir = adv.join("data");
    let mem_size = fs::metadata(&memory_json).map(|m| m.len()).unwrap_or(0);
    let data_files = fs::read_dir(&data_dir).map(|it| it.count()).unwrap_or(0);
    json!({
        "adv_path": adv.display().to_string(),
        "memory_json_bytes": mem_size,
        "data_files": data_files,
        "memory_json_present": memory_json.is_file(),
    })
}

/// `devcraft_adn_status` payload. Read-only, never touches the DB.
pub fn status(root: &Path) -> Value {
    let ep = endpoint();
    let svc = service_state();
    let files = workspace_files(root);
    let url = format!("http://{}/mcp", ep.label());
    match probe_tcp(&ep, "/health", "GET", None) {
        Some((code, body)) => {
            let parsed: Value = serde_json::from_str(&body).unwrap_or(json!({"raw": body}));
            json!({
                "up": (200..300).contains(&code),
                "http_code": code,
                "health": parsed,
                "service": svc,
                "files": files,
                "endpoint": url,
            })
        }
        None => json!({
            "up": false,
            "http_code": 0,
            "note": format!(
                "note store not reachable on {}. For memops start the NSSM service advanced-memory-mcp-daemon; for WikiCraft run wikicraft-mcp --adn-aliases serve and set {ADN_URL_ENV}.",
                ep.label()
            ),
            "service": svc,
            "files": files,
            "endpoint": url,
        }),
    }
}

/// `devcraft_adn_search` payload. Handshake + `adn_search` tools/call.
pub fn search(query: &str, limit: usize) -> Value {
    search_at(&endpoint(), query, limit)
}

/// `search` against a given endpoint. A server that issues no session id (WikiCraft's
/// `serve` is stateless) is searched without one.
pub fn search_at(ep: &Endpoint, query: &str, limit: usize) -> Value {
    let q = query.trim();
    if q.is_empty() {
        return json!({"up": false, "error": "give a search query"});
    }
    let init = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {"name": "devcraft", "version": crate::APP_VERSION}
        }
    })
    .to_string();
    let (code, headers, body) = match raw_post(ep, "/mcp", None, &init) {
        Some(v) => v,
        None => {
            return json!({"up": false, "query": q, "note": format!("note store not reachable on {}", ep.label())})
        }
    };
    if !(200..300).contains(&code) {
        return json!({"up": false, "http_code": code, "query": q, "result": sse_json(&body)});
    }
    let sid = session_id(&headers);
    let session = (!sid.is_empty()).then_some(sid.as_str());
    let ack = json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string();
    let _ = raw_post(ep, "/mcp", session, &ack);
    let rpc = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {"name": "adn_search", "arguments": {"op": {"operation": "query", "text": q, "page_size": limit}}}
    })
    .to_string();
    match raw_post(ep, "/mcp", session, &rpc) {
        Some((call_code, _, call_body)) => {
            let parsed = sse_json(&call_body);
            json!({"up": (200..300).contains(&call_code), "http_code": call_code, "query": q, "result": parsed})
        }
        None => json!({"up": false, "query": q, "note": "daemon dropped the search call"}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn endpoint_defaults_to_the_memops_daemon() {
        let ep = parse_endpoint(None);
        assert_eq!((ep.host.as_str(), ep.port), ("127.0.0.1", 10732));
        assert_eq!(parse_endpoint(Some("  ")).port, 10732);
    }

    #[test]
    fn endpoint_accepts_url_or_host_port() {
        let a = parse_endpoint(Some("http://127.0.0.1:11261/mcp"));
        assert_eq!((a.host.as_str(), a.port), ("127.0.0.1", 11261));
        let b = parse_endpoint(Some("localhost:9000"));
        assert_eq!((b.host.as_str(), b.port), ("localhost", 9000));
        let bad = parse_endpoint(Some("http://no-port-here"));
        assert_eq!(
            bad.port, 10732,
            "an unusable value falls back to the default"
        );
    }

    /// A server that answers every POST with one JSON body and no Mcp-Session-Id header,
    /// as WikiCraft's `serve` does.
    fn stateless_server(reply: &'static str) -> (Endpoint, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            // Never wait forever: a client that gives up early must fail the test, not hang it.
            listener.set_nonblocking(true).unwrap();
            let deadline = std::time::Instant::now() + Duration::from_secs(20);
            for _ in 0..3 {
                let mut s = loop {
                    match listener.accept() {
                        Ok((s, _)) => break s,
                        Err(_) if std::time::Instant::now() < deadline => {
                            std::thread::sleep(Duration::from_millis(10))
                        }
                        Err(_) => return seen,
                    }
                };
                s.set_nonblocking(false).unwrap();
                s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                // Read the whole request (headers, then Content-Length bytes of body). Closing
                // with unread bytes makes Windows reset the connection under the client.
                let mut req = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = s.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    req.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&req);
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let want = head
                            .lines()
                            .find_map(|l| {
                                l.to_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if body.len() >= want {
                            break;
                        }
                    }
                }
                seen.push(String::from_utf8_lossy(&req).into_owned());
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    reply.len(),
                    reply
                );
                s.write_all(resp.as_bytes()).unwrap();
            }
            seen
        });
        (
            Endpoint {
                host: "127.0.0.1".into(),
                port,
            },
            handle,
        )
    }

    #[test]
    fn search_works_against_a_server_without_sessions() {
        let (ep, h) = stateless_server(r#"{"jsonrpc":"2.0","id":2,"result":{"ok":true}}"#);
        let r = search_at(&ep, "wikicraft", 3);
        let seen = h.join().unwrap();
        assert_eq!(seen.len(), 3, "initialize, initialized, tools/call: {r}");
        assert_eq!(r["up"], true, "{r}");
        assert_eq!(r["result"]["result"]["ok"], true);
        assert!(seen[2].contains("\"adn_search\""));
        assert!(!seen[2].to_lowercase().contains("mcp-session-id"));
    }
}
