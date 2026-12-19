//! Claude usage pull: ask Anthropic for the plan limits on demand.
//!
//! The statusline feed in [`crate::usage`] only moves while Claude Code runs.
//! Someone who works in Claude Desktop alone never gets a reading from it, so
//! this module pulls one instead. Sandra asked for it on 2026-12-14.
//!
//! This is the one place DevCraft talks to Anthropic and touches a
//! credential, and both parts are unofficial:
//!
//! - `GET https://api.anthropic.com/api/oauth/usage` is undocumented. It can
//!   change or go away without notice.
//! - It only accepts the Claude Code sign-in, read from
//!   `{claude home}/.credentials.json`. When that access token has run out,
//!   the stored refresh token is exchanged for a new pair and the file is
//!   rewritten in place, the same way Claude Code does it.
//!
//! Tokens go to curl on stdin, never on a command line, and are never
//! logged or returned. A pull happens only when asked for: opening Today,
//! the Refresh button, or `devcraft_claude_usage` with `pull=true`.

use crate::usage::{self, Limit, UsageSnapshot};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
pub const TOKEN_URL: &str = "https://platform.claude.com/v1/oauth/token";
pub const OAUTH_BETA: &str = "oauth-2025-04-20";
/// The public OAuth client id of Claude Code. The refresh grant needs it.
pub const CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";
/// Refresh this long before the access token runs out.
const EXPIRY_MARGIN_MS: i64 = 60_000;
/// Token lifetime to assume when the reply names none (8 hours).
const DEFAULT_EXPIRES_SECS: i64 = 28_800;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PullError {
    /// No Claude Code sign-in on this machine.
    NotSignedIn,
    /// Anthropic refused the sign-in (HTTP status).
    Rejected(u16),
    /// Any other HTTP status.
    Http(u16),
    /// curl did not run or did not get an answer.
    Transport(String),
    /// A file or a reply that could not be read or written.
    Unreadable(String),
}

impl std::fmt::Display for PullError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotSignedIn => write!(
                f,
                "No Claude Code sign-in found. Run `claude` once and use /login; the usage pull needs that sign-in."
            ),
            Self::Rejected(status) => write!(
                f,
                "Anthropic did not accept the Claude Code sign-in (HTTP {status}). Sign in again with /login in `claude`."
            ),
            Self::Http(status) => write!(f, "The usage endpoint answered HTTP {status}."),
            Self::Transport(why) => write!(f, "Could not reach Anthropic: {why}"),
            Self::Unreadable(why) => write!(f, "{why}"),
        }
    }
}

/// One HTTP request, as the transport sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// A body makes it a POST.
    pub body: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub body: String,
}

struct Tokens {
    access: String,
    refresh: String,
    /// Epoch milliseconds; 0 when unknown.
    expires_at_ms: i64,
}

pub fn credentials_path(claude_home: &Path) -> PathBuf {
    claude_home.join(".credentials.json")
}

fn read_credentials(path: &Path) -> Result<(Value, Tokens), PullError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(_) => return Err(PullError::NotSignedIn),
    };
    let doc: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| {
        PullError::Unreadable(format!("The Claude credentials file is not JSON: {e}"))
    })?;
    let oauth = &doc["claudeAiOauth"];
    let text_of = |key: &str| oauth[key].as_str().unwrap_or("").trim().to_string();
    let tokens = Tokens {
        access: text_of("accessToken"),
        refresh: text_of("refreshToken"),
        expires_at_ms: oauth["expiresAt"].as_f64().unwrap_or(0.0) as i64,
    };
    Ok((doc, tokens))
}

/// Write the credentials through a temp file and a rename.
fn write_credentials(path: &Path, doc: &Value) -> Result<(), PullError> {
    let fail = |e: std::io::Error| {
        PullError::Unreadable(format!("Could not write the Claude credentials file: {e}"))
    };
    let text = serde_json::to_string(doc)
        .map_err(|e| PullError::Unreadable(format!("Could not encode the credentials: {e}")))?;
    let tmp = path.with_extension("json.devcraft-tmp");
    std::fs::write(&tmp, text).map_err(fail)?;
    std::fs::rename(&tmp, path).map_err(fail)
}

fn parse_limit(value: &Value) -> Option<Limit> {
    let used = value
        .get("utilization")
        .or_else(|| value.get("used_percentage"))?
        .as_f64()?;
    if !used.is_finite() {
        return None;
    }
    Some(Limit {
        used_pct: used.max(0.0),
        resets_at: value.get("resets_at").and_then(usage::parse_time),
    })
}

/// The 5-hour and 7-day limits out of a usage reply. `None` when it holds
/// neither.
pub fn parse_usage(body: &Value, now: DateTime<Utc>) -> Option<UsageSnapshot> {
    let seven_day = body.get("seven_day").and_then(parse_limit);
    let five_hour = body.get("five_hour").and_then(parse_limit);
    if seven_day.is_none() && five_hour.is_none() {
        return None;
    }
    Some(UsageSnapshot {
        captured_at: now,
        seven_day,
        five_hour,
        source: Some(usage::SOURCE_PULL.to_string()),
    })
}

fn user_agent() -> String {
    format!("devcraft/{} (usage read)", crate::APP_VERSION)
}

fn usage_request(access: &str) -> Request {
    Request {
        url: USAGE_URL.to_string(),
        headers: vec![
            ("Authorization".to_string(), format!("Bearer {access}")),
            ("anthropic-beta".to_string(), OAUTH_BETA.to_string()),
            ("Accept".to_string(), "application/json".to_string()),
        ],
        body: None,
    }
}

fn refresh_request(refresh: &str) -> Request {
    let body = json!({
        "grant_type": "refresh_token",
        "refresh_token": refresh,
        "client_id": CLIENT_ID,
    });
    Request {
        url: TOKEN_URL.to_string(),
        headers: vec![
            ("Content-Type".to_string(), "application/json".to_string()),
            ("Accept".to_string(), "application/json".to_string()),
        ],
        body: Some(body.to_string()),
    }
}

/// Trade the refresh token for a new pair and store it before anything else
/// uses it: the old refresh token is dead once Anthropic has answered.
fn refresh(
    path: &Path,
    doc: &mut Value,
    old: &Tokens,
    now: DateTime<Utc>,
    send: &mut dyn FnMut(&Request) -> Result<Reply, PullError>,
) -> Result<Tokens, PullError> {
    let reply = send(&refresh_request(&old.refresh))?;
    match reply.status {
        200 => {}
        400 | 401 | 403 => return Err(PullError::Rejected(reply.status)),
        other => return Err(PullError::Http(other)),
    }
    let body: Value = serde_json::from_str(&reply.body)
        .map_err(|e| PullError::Unreadable(format!("The token reply is not JSON: {e}")))?;
    let access = body["access_token"].as_str().unwrap_or("").to_string();
    if access.is_empty() {
        return Err(PullError::Unreadable(
            "The token reply held no access token.".to_string(),
        ));
    }
    let fresh = Tokens {
        access,
        refresh: body["refresh_token"]
            .as_str()
            .filter(|token| !token.is_empty())
            .unwrap_or(&old.refresh)
            .to_string(),
        expires_at_ms: now.timestamp_millis()
            + body["expires_in"].as_i64().unwrap_or(DEFAULT_EXPIRES_SECS) * 1000,
    };
    if !doc["claudeAiOauth"].is_object() {
        doc["claudeAiOauth"] = json!({});
    }
    doc["claudeAiOauth"]["accessToken"] = json!(fresh.access);
    doc["claudeAiOauth"]["refreshToken"] = json!(fresh.refresh);
    doc["claudeAiOauth"]["expiresAt"] = json!(fresh.expires_at_ms);
    write_credentials(path, doc)?;
    Ok(fresh)
}

/// Pull the limits through `send` and store them as the usage snapshot.
pub fn pull_via(
    root: &Path,
    claude_home: &Path,
    now: DateTime<Utc>,
    send: &mut dyn FnMut(&Request) -> Result<Reply, PullError>,
) -> Result<UsageSnapshot, PullError> {
    let path = credentials_path(claude_home);
    let (mut doc, mut tokens) = read_credentials(&path)?;
    let expired = tokens.expires_at_ms > 0
        && tokens.expires_at_ms <= now.timestamp_millis() + EXPIRY_MARGIN_MS;
    let mut refreshed = false;
    if tokens.access.is_empty() || expired {
        if tokens.refresh.is_empty() {
            return Err(PullError::NotSignedIn);
        }
        tokens = refresh(&path, &mut doc, &tokens, now, send)?;
        refreshed = true;
    }
    let mut reply = send(&usage_request(&tokens.access))?;
    if reply.status == 401 && !refreshed && !tokens.refresh.is_empty() {
        tokens = refresh(&path, &mut doc, &tokens, now, send)?;
        reply = send(&usage_request(&tokens.access))?;
    }
    match reply.status {
        200 => {}
        401 | 403 => return Err(PullError::Rejected(reply.status)),
        other => return Err(PullError::Http(other)),
    }
    let body: Value = serde_json::from_str(&reply.body)
        .map_err(|e| PullError::Unreadable(format!("The usage reply is not JSON: {e}")))?;
    let mut snapshot = parse_usage(&body, now)
        .ok_or_else(|| PullError::Unreadable("The usage reply held no limits.".to_string()))?;
    // A reply with only the 5-hour limit must not erase a weekly reading
    // that is still on file.
    if snapshot.seven_day.is_none() {
        if let Some(old) = usage::load_cached(root) {
            snapshot.seven_day = old.seven_day;
            snapshot.captured_at = old.captured_at;
        }
    }
    usage::save(root, &snapshot)
        .map_err(|e| PullError::Unreadable(format!("Could not store the usage reading: {e}")))?;
    Ok(snapshot)
}

fn curl() -> &'static str {
    if cfg!(windows) {
        "curl.exe"
    } else {
        "curl"
    }
}

/// A value inside double quotes in a curl config file.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// The request as a curl config. curl reads it from stdin, so no token ever
/// shows up in a process list.
fn curl_config(request: &Request) -> String {
    let mut lines = vec![
        format!("url = {}", quoted(&request.url)),
        format!("user-agent = {}", quoted(&user_agent())),
    ];
    for (name, value) in &request.headers {
        lines.push(format!("header = {}", quoted(&format!("{name}: {value}"))));
    }
    if let Some(body) = &request.body {
        lines.push(format!("data = {}", quoted(body)));
    }
    lines.join("\n") + "\n"
}

/// Send one request with curl.
pub fn send_with_curl(request: &Request) -> Result<Reply, PullError> {
    let mut cmd = Command::new(curl());
    cmd.args(["-sS", "--max-time", "20", "-K", "-", "-w", "\n%{http_code}"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| PullError::Transport(format!("curl did not run: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(curl_config(request).as_bytes())
            .map_err(|e| PullError::Transport(format!("curl did not take the request: {e}")))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| PullError::Transport(format!("curl did not finish: {e}")))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (body, code) = text.rsplit_once('\n').unwrap_or(("", text.as_ref()));
    let status: u16 = code.trim().parse().unwrap_or(0);
    if status == 0 {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(PullError::Transport(err.trim().to_string()));
    }
    Ok(Reply {
        status,
        body: body.to_string(),
    })
}

/// Pull now, with curl and the Claude home this machine uses.
pub fn pull_now(root: &Path) -> Result<UsageSnapshot, PullError> {
    let home = crate::agents::AgentPaths::discover().claude_home;
    pull_via(root, &home, Utc::now(), &mut send_with_curl)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("devcraft-usage-pull-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 14, 2, 0, 0).unwrap()
    }

    fn write_creds(home: &Path, access: &str, refresh: &str, expires_at_ms: i64) {
        let doc = json!({"claudeAiOauth": {
            "accessToken": access,
            "refreshToken": refresh,
            "expiresAt": expires_at_ms,
            "scopes": ["user:inference", "user:profile"],
            "subscriptionType": "max",
        }});
        std::fs::write(credentials_path(home), doc.to_string()).unwrap();
    }

    fn usage_body() -> String {
        json!({
            "five_hour": {"utilization": 12.0, "resets_at": "2026-12-14T06:00:00+00:00"},
            "seven_day": {"utilization": 41.5, "resets_at": "2026-12-19T09:00:00+00:00"},
            "seven_day_opus": null,
        })
        .to_string()
    }

    #[test]
    fn usage_reply_parses_both_windows() {
        let body: Value = serde_json::from_str(&usage_body()).unwrap();
        let snap = parse_usage(&body, now()).unwrap();
        let week = snap.seven_day.unwrap();
        assert_eq!(week.used_pct, 41.5);
        assert_eq!(
            week.resets_at,
            Some(Utc.with_ymd_and_hms(2026, 12, 19, 9, 0, 0).unwrap())
        );
        assert_eq!(snap.five_hour.unwrap().used_pct, 12.0);
        assert!(parse_usage(&json!({"seven_day": null}), now()).is_none());
    }

    #[test]
    fn no_file_and_empty_tokens_are_not_signed_in() {
        let dir = scratch("signed-out");
        let mut calls = 0;
        let mut send = |_: &Request| -> Result<Reply, PullError> {
            calls += 1;
            Err(PullError::Transport("must not be called".into()))
        };
        assert_eq!(
            pull_via(&dir, &dir, now(), &mut send),
            Err(PullError::NotSignedIn)
        );
        write_creds(&dir, "", "", 0);
        assert_eq!(
            pull_via(&dir, &dir, now(), &mut send),
            Err(PullError::NotSignedIn)
        );
        assert_eq!(calls, 0);
    }

    #[test]
    fn a_live_token_pulls_and_stores_the_reading() {
        let dir = scratch("live");
        write_creds(
            &dir,
            "access-1",
            "refresh-1",
            now().timestamp_millis() + 3_600_000,
        );
        let mut seen = Vec::new();
        let mut send = |request: &Request| -> Result<Reply, PullError> {
            seen.push(request.clone());
            Ok(Reply {
                status: 200,
                body: usage_body(),
            })
        };
        let snap = pull_via(&dir, &dir, now(), &mut send).unwrap();
        assert_eq!(snap.seven_day.as_ref().unwrap().used_pct, 41.5);
        assert_eq!(usage::load_cached(&dir), Some(snap));
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].url, USAGE_URL);
        assert!(seen[0]
            .headers
            .contains(&("Authorization".to_string(), "Bearer access-1".to_string())));
    }

    #[test]
    fn an_expired_token_is_refreshed_and_written_back() {
        let dir = scratch("expired");
        write_creds(
            &dir,
            "access-old",
            "refresh-old",
            now().timestamp_millis() - 1,
        );
        let mut urls = Vec::new();
        let mut send = |request: &Request| -> Result<Reply, PullError> {
            urls.push(request.url.clone());
            if request.url == TOKEN_URL {
                let body = request.body.clone().unwrap();
                assert!(body.contains("refresh-old"));
                assert!(body.contains(CLIENT_ID));
                return Ok(Reply {
                    status: 200,
                    body: json!({"access_token": "access-new", "refresh_token": "refresh-new", "expires_in": 3600}).to_string(),
                });
            }
            assert!(request
                .headers
                .contains(&("Authorization".to_string(), "Bearer access-new".to_string())));
            Ok(Reply {
                status: 200,
                body: usage_body(),
            })
        };
        pull_via(&dir, &dir, now(), &mut send).unwrap();
        assert_eq!(urls, vec![TOKEN_URL.to_string(), USAGE_URL.to_string()]);
        let (doc, tokens) = read_credentials(&credentials_path(&dir)).unwrap();
        assert_eq!(tokens.access, "access-new");
        assert_eq!(tokens.refresh, "refresh-new");
        assert_eq!(tokens.expires_at_ms, now().timestamp_millis() + 3_600_000);
        // Fields the token reply does not carry survive the rewrite.
        assert_eq!(doc["claudeAiOauth"]["subscriptionType"], "max");
    }

    #[test]
    fn a_401_refreshes_once_then_gives_up() {
        let dir = scratch("rejected");
        write_creds(&dir, "access-1", "refresh-1", 0);
        let mut calls = 0;
        let mut send = |request: &Request| -> Result<Reply, PullError> {
            calls += 1;
            if request.url == TOKEN_URL {
                return Ok(Reply {
                    status: 200,
                    body: json!({"access_token": "access-2"}).to_string(),
                });
            }
            Ok(Reply {
                status: 401,
                body: String::new(),
            })
        };
        assert_eq!(
            pull_via(&dir, &dir, now(), &mut send),
            Err(PullError::Rejected(401))
        );
        assert_eq!(calls, 3);
        // The reply named no new refresh token, so the old one stays.
        let (_, tokens) = read_credentials(&credentials_path(&dir)).unwrap();
        assert_eq!(tokens.refresh, "refresh-1");
    }

    #[test]
    fn a_refused_refresh_reports_the_sign_in() {
        let dir = scratch("refused");
        write_creds(&dir, "", "refresh-dead", 0);
        let mut send = |_: &Request| -> Result<Reply, PullError> {
            Ok(Reply {
                status: 400,
                body: "{\"error\":\"invalid_grant\"}".to_string(),
            })
        };
        let err = pull_via(&dir, &dir, now(), &mut send).unwrap_err();
        assert_eq!(err, PullError::Rejected(400));
        assert!(err.to_string().contains("/login"));
    }

    #[test]
    fn curl_config_escapes_and_keeps_tokens_off_the_command_line() {
        let config = curl_config(&refresh_request("a\"b\\c"));
        assert!(config.contains("url = \"https://platform.claude.com/v1/oauth/token\""));
        assert!(config.contains("header = \"Content-Type: application/json\""));
        // The JSON body escapes the quote and backslash once, the config again.
        assert!(config.contains("a\\\\\\\"b\\\\\\\\c"));
        assert!(config.ends_with('\n'));
    }
}
