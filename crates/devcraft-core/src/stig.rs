//! Stigmergy claims: devcraft's repo claims written as `.stig/claims/` files.
//!
//! The fleet standard (`mcp-central-docs/standards/STIGMERGY_STANDARD.md`) has agents
//! claim work by creating a JSON file in `<repo>/.stig/claims/` with an exclusive create.
//! `scripts/stig.ps1` is the reference tool. A devcraft claim holds a whole checkout, so
//! here it is a claim with scope `*` in that repo's board: it overlaps every other scope,
//! and any live claim by another agent in the repo refuses it.
//!
//! Rules kept from the standard: the exclusive create is the only lock, a claim past its
//! ttl is dead and gets moved to `evaporated/`, releasing deposits a `done` trace, and a
//! claim is never released by anyone but its author. On top of that, devcraft only
//! releases claims it made itself (`source: "devcraft"`), so a claim an agent took with
//! stig.ps1 is never touched from the cockpit.
//!
//! Resume safety (Sandra, 2026-12-14): a claim records `head`, the commit the holder's
//! plan is built on, so `stig.ps1 resume` and the commit-msg stale-base guard can tell
//! whether the repo moved under an agent that was away. Taking over another agent's
//! dead claim marks it `taken_over_by` and leaves a `warning` trace for the old holder.

use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The `source` value on claims devcraft writes.
pub const SOURCE: &str = "devcraft";
const WHOLE_REPO: &str = "*";
const DONE_TTL_HOURS: f64 = 168.0;
const DONE_HALF_LIFE_HOURS: f64 = 24.0;
const WARNING_TTL_HOURS: f64 = 168.0;
const WARNING_HALF_LIFE_HOURS: f64 = 48.0;

#[cfg(windows)]
fn quiet(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    // CREATE_NO_WINDOW: no console flashes from the GUI.
    command.creation_flags(0x0800_0000);
}

#[cfg(not(windows))]
fn quiet(_command: &mut std::process::Command) {}

/// HEAD sha of the checkout, or `None` (not a repo, no commits, no git).
fn git_head(repo_dir: &Path) -> Option<String> {
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C").arg(repo_dir).args(["rev-parse", "HEAD"]);
    quiet(&mut cmd);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!sha.is_empty()).then_some(sha)
}

fn short(sha: Option<&str>) -> String {
    sha.map_or_else(|| "?".to_string(), |s| s.chars().take(8).collect())
}

/// A live claim on a repo's board.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveClaim {
    pub id: String,
    pub scope: String,
    pub author: String,
    pub summary: String,
    pub source: String,
}

fn board(repo_dir: &Path) -> PathBuf {
    repo_dir.join(".stig")
}

fn ensure_board(root: &Path) -> Result<(), String> {
    for d in ["traces", "reinforce", "claims", "evaporated"] {
        fs::create_dir_all(root.join(d)).map_err(|e| format!("stig board: {e}"))?;
    }
    let gi = root.join(".gitignore");
    if !gi.exists() {
        // The board is live working state and never goes into git.
        fs::write(&gi, "*\n").map_err(|e| format!("stig board: {e}"))?;
    }
    Ok(())
}

fn scope_key(scope: &str) -> String {
    let safe: String = scope
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{safe}.json")
}

fn iso(now: chrono::DateTime<chrono::Utc>) -> String {
    now.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn parse_time(v: &Value) -> Option<chrono::DateTime<chrono::Utc>> {
    let s = v.as_str()?;
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&chrono::Utc))
}

fn read(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

/// A claim is live while its age (from `renewed`, else `created`) is within `ttl_hours`.
/// Claims do not fade, so strength plays no part.
fn is_live(t: &Value, now: chrono::DateTime<chrono::Utc>) -> bool {
    let start = t
        .get("renewed")
        .and_then(parse_time)
        .or_else(|| t.get("created").and_then(parse_time));
    let Some(start) = start else { return false };
    let ttl = t.get("ttl_hours").and_then(Value::as_f64).unwrap_or(0.0);
    let age_hours = now.signed_duration_since(start).num_seconds() as f64 / 3600.0;
    age_hours <= ttl
}

fn new_id(now: chrono::DateTime<chrono::Utc>, agent: &str, kind: &str) -> String {
    let nanos = now.timestamp_subsec_nanos() ^ std::process::id().rotate_left(16);
    format!(
        "{}-{agent}-{kind}-{:04x}",
        now.format("%Y%m%dT%H%M%SZ"),
        nanos & 0xffff
    )
}

/// Live claims on a repo's board, every scope and author.
pub fn live_claims(repo_dir: &Path) -> Vec<LiveClaim> {
    let now = chrono::Utc::now();
    let Ok(entries) = fs::read_dir(board(repo_dir).join("claims")) else {
        return Vec::new();
    };
    let mut out: Vec<LiveClaim> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| read(&e.path()))
        .filter(|t| is_live(t, now))
        .map(|t| LiveClaim {
            id: text(&t, "id"),
            scope: text(&t, "scope"),
            author: text(&t, "author"),
            summary: text(&t, "summary"),
            source: text(&t, "source"),
        })
        .collect();
    out.sort_by(|a, b| a.scope.cmp(&b.scope));
    out
}

/// Claim the whole checkout for `agent`. Refused when another agent holds a live claim
/// anywhere in the repo, or wins the exclusive create first. Returns the claim id; if
/// `agent` already holds the whole repo, that claim is kept (renewed when devcraft made it).
pub fn claim_repo(
    repo_dir: &Path,
    agent: &str,
    summary: &str,
    ttl_hours: f64,
) -> Result<String, String> {
    let root = board(repo_dir);
    ensure_board(&root)?;
    let held: Vec<LiveClaim> = live_claims(repo_dir)
        .into_iter()
        .filter(|c| c.author != agent)
        .collect();
    if let Some(c) = held.first() {
        return Err(format!(
            "stig: {} holds '{}' ({}); a whole-repo claim overlaps it",
            c.author, c.scope, c.summary
        ));
    }
    let now = chrono::Utc::now();
    let head = git_head(repo_dir);
    let path = root.join("claims").join(scope_key(WHOLE_REPO));
    if let Some(old) = read(&path) {
        if !is_live(&old, now) {
            let old_author = text(&old, "author");
            let dest = root
                .join("evaporated")
                .join(format!("{}.json", text(&old, "id")));
            if old_author != agent {
                take_over(&root, &old, &dest, agent, head.as_deref(), now)?;
            }
            if path.exists() {
                fs::rename(&path, &dest).map_err(|e| format!("stig: {e}"))?;
            }
        } else if text(&old, "author") == agent {
            if text(&old, "source") == SOURCE {
                let mut renewed = old.clone();
                renewed["renewed"] = json!(iso(now));
                let tmp = path.with_extension(format!("json.tmp-{}", std::process::id()));
                fs::write(
                    &tmp,
                    serde_json::to_string_pretty(&renewed).map_err(|e| e.to_string())?,
                )
                .map_err(|e| format!("stig: {e}"))?;
                fs::rename(&tmp, &path).map_err(|e| format!("stig: {e}"))?;
            }
            return Ok(text(&old, "id"));
        }
    }
    let id = new_id(now, agent, "claim");
    let trace = json!({
        "id": id,
        "kind": "claim",
        "scope": WHOLE_REPO,
        "summary": summary,
        "detail": Value::Null,
        "author": agent,
        "created": iso(now),
        "ttl_hours": ttl_hours,
        "half_life_hours": 0,
        "strength": 1,
        "refs": [],
        "source": SOURCE,
        "applies_to": [],
        "head": head,
    });
    let body = serde_json::to_string_pretty(&trace).map_err(|e| e.to_string())?;
    // create_new is the only lock, as in stig.ps1: a second writer gets an error.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|_| {
            "stig: lost the race for the repo to another agent; sense again".to_string()
        })?;
    file.write_all(body.as_bytes())
        .map_err(|e| format!("stig: {e}"))?;
    Ok(id)
}

/// Mark a dead claim of another agent as taken over (written to `dest` in
/// `evaporated/`) and leave a `warning` trace, so the old holder's `stig.ps1 resume`
/// and the commit-msg guard both know its plan is stale.
fn take_over(
    root: &Path,
    old: &Value,
    dest: &Path,
    agent: &str,
    head: Option<&str>,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(), String> {
    let old_author = text(old, "author");
    let mut marked = old.clone();
    marked["taken_over_by"] = json!(agent);
    marked["taken_over_at"] = json!(iso(now));
    marked["taken_over_head"] = json!(head);
    fs::write(
        dest,
        serde_json::to_string_pretty(&marked).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("stig: {e}"))?;
    let src = root.join("claims").join(scope_key(WHOLE_REPO));
    let _ = fs::remove_file(&src);
    let id = new_id(now, agent, "warning");
    let warning = json!({
        "id": id,
        "kind": "warning",
        "scope": WHOLE_REPO,
        "summary": format!(
            "took over '*' from {old_author}: their claim expired. Their base {}, HEAD now {}. {old_author}: run stig.ps1 resume before writing.",
            short(old.get("head").and_then(Value::as_str)),
            short(head)
        ),
        "detail": Value::Null,
        "author": agent,
        "created": iso(now),
        "ttl_hours": WARNING_TTL_HOURS,
        "half_life_hours": WARNING_HALF_LIFE_HOURS,
        "strength": 1,
        "refs": [text(old, "id")],
        "source": SOURCE,
        "applies_to": [],
    });
    let body = serde_json::to_string_pretty(&warning).map_err(|e| e.to_string())?;
    fs::write(root.join("traces").join(format!("{id}.json")), body)
        .map_err(|e| format!("stig: {e}"))
}

/// Release the whole-repo claim devcraft made for `agent`. Leaves any other claim alone
/// (another author, or one taken outside devcraft) and returns `Ok(false)` for it.
pub fn release_repo(repo_dir: &Path, agent: &str, summary: &str) -> Result<bool, String> {
    let root = board(repo_dir);
    let path = root.join("claims").join(scope_key(WHOLE_REPO));
    let Some(t) = read(&path) else {
        return Ok(false);
    };
    if text(&t, "author") != agent || text(&t, "source") != SOURCE {
        return Ok(false);
    }
    ensure_board(&root)?;
    let claim_id = text(&t, "id");
    fs::rename(
        &path,
        root.join("evaporated").join(format!("{claim_id}.json")),
    )
    .map_err(|e| format!("stig: {e}"))?;
    let now = chrono::Utc::now();
    let id = new_id(now, agent, "done");
    let done = json!({
        "id": id,
        "kind": "done",
        "scope": WHOLE_REPO,
        "summary": summary,
        "detail": Value::Null,
        "author": agent,
        "created": iso(now),
        "ttl_hours": DONE_TTL_HOURS,
        "half_life_hours": DONE_HALF_LIFE_HOURS,
        "strength": 1,
        "refs": [claim_id],
        "source": SOURCE,
        "applies_to": [],
    });
    let body = serde_json::to_string_pretty(&done).map_err(|e| e.to_string())?;
    fs::write(root.join("traces").join(format!("{id}.json")), body)
        .map_err(|e| format!("stig: {e}"))?;
    Ok(true)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "devcraft-stig-{name}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A claim as stig.ps1 writes it (PowerShell ConvertTo-Json, no `source`).
    fn ps_claim(repo: &Path, scope: &str, author: &str, created: &str, ttl: f64) {
        ensure_board(&board(repo)).unwrap();
        let t = json!({
            "id": format!("20261207T100000Z-{author}-claim-ab12"),
            "kind": "claim", "scope": scope, "summary": "manual work",
            "detail": null, "author": author, "created": created,
            "ttl_hours": ttl, "half_life_hours": 0, "strength": 1,
            "refs": [], "source": null, "applies_to": []
        });
        fs::write(
            board(repo).join("claims").join(scope_key(scope)),
            format!("\u{feff}{}", serde_json::to_string_pretty(&t).unwrap()),
        )
        .unwrap();
    }

    #[test]
    fn whole_repo_claim_blocks_other_agents_until_released() {
        let repo = scratch("block");
        let id = claim_repo(&repo, "claude", "devcraft checkout claim", 72.0).unwrap();
        assert!(repo.join(".stig").join("claims").join("_.json").is_file());
        assert_eq!(
            fs::read_to_string(repo.join(".stig/.gitignore")).unwrap(),
            "*\n"
        );
        let err = claim_repo(&repo, "agy", "x", 72.0).unwrap_err();
        assert!(err.contains("claude"), "{err}");
        // The holder claiming again keeps the same claim.
        assert_eq!(claim_repo(&repo, "claude", "again", 72.0).unwrap(), id);
        assert!(release_repo(&repo, "claude", "released").unwrap());
        assert!(live_claims(&repo).is_empty());
        assert!(repo
            .join(".stig/evaporated")
            .join(format!("{id}.json"))
            .is_file());
        let done = fs::read_dir(repo.join(".stig/traces")).unwrap().count();
        assert_eq!(done, 1);
        claim_repo(&repo, "agy", "now free", 72.0).unwrap();
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn a_narrow_stig_ps1_claim_by_another_agent_refuses_the_repo_claim() {
        let repo = scratch("narrow");
        let created = iso(chrono::Utc::now());
        ps_claim(&repo, "crates/devcraft-core", "opencode", &created, 4.0);
        assert_eq!(live_claims(&repo).len(), 1);
        let err = claim_repo(&repo, "claude", "x", 72.0).unwrap_err();
        assert!(
            err.contains("opencode") && err.contains("crates/devcraft-core"),
            "{err}"
        );
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn an_expired_claim_is_evaporated_and_does_not_block() {
        let repo = scratch("expired");
        ps_claim(&repo, "*", "agy", "2026-01-01T00:00:00Z", 4.0);
        assert!(live_claims(&repo).is_empty());
        claim_repo(&repo, "claude", "x", 72.0).unwrap();
        let gone = repo.join(".stig/evaporated/20261207T100000Z-agy-claim-ab12.json");
        assert!(gone.is_file());
        // Another agent's dead claim is marked as taken over, with a warning for it.
        assert_eq!(text(&read(&gone).unwrap(), "taken_over_by"), "claude");
        let warnings: Vec<Value> = fs::read_dir(repo.join(".stig/traces"))
            .unwrap()
            .flatten()
            .filter_map(|e| read(&e.path()))
            .filter(|t| text(t, "kind") == "warning")
            .collect();
        assert_eq!(warnings.len(), 1);
        assert!(text(&warnings[0], "summary").contains("from agy"));
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn an_own_expired_claim_is_not_a_takeover() {
        let repo = scratch("own-expired");
        ps_claim(&repo, "*", "claude", "2026-01-01T00:00:00Z", 4.0);
        claim_repo(&repo, "claude", "x", 12.0).unwrap();
        let gone = repo.join(".stig/evaporated/20261207T100000Z-claude-claim-ab12.json");
        assert!(gone.is_file());
        assert_eq!(text(&read(&gone).unwrap(), "taken_over_by"), "");
        assert_eq!(fs::read_dir(repo.join(".stig/traces")).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn a_claim_in_a_git_repo_records_head() {
        let repo = scratch("head");
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .output()
                .unwrap()
        };
        git(&["init", "-q"]);
        fs::write(repo.join("a.txt"), "a\n").unwrap();
        git(&["add", "a.txt"]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t.invalid",
            "-c",
            "core.hooksPath=",
            "commit",
            "-qm",
            "init",
        ]);
        let Some(head) = git_head(&repo) else {
            // No git on this machine: nothing to check.
            let _ = fs::remove_dir_all(&repo);
            return;
        };
        claim_repo(&repo, "claude", "x", 12.0).unwrap();
        let c = read(&repo.join(".stig/claims/_.json")).unwrap();
        assert_eq!(text(&c, "head"), head);
        let _ = fs::remove_dir_all(&repo);
    }

    #[test]
    fn release_never_touches_a_claim_devcraft_did_not_make() {
        let repo = scratch("foreign");
        let created = iso(chrono::Utc::now());
        ps_claim(&repo, "*", "claude", &created, 4.0);
        // Same author, but taken with stig.ps1: devcraft leaves it.
        assert!(!release_repo(&repo, "claude", "x").unwrap());
        assert!(!release_repo(&repo, "agy", "x").unwrap());
        assert_eq!(live_claims(&repo).len(), 1);
        let _ = fs::remove_dir_all(&repo);
    }
}
