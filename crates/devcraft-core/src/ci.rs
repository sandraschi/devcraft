//! Failed GitHub Actions runs for a CI watchlist.
//!
//! Read-only against GitHub: one `gh run list` per watched repo, cached under
//! `{workspace}/.devcraft/ci.json`. A workflow is red on a branch when its
//! newest decided run failed; a later green run clears it. DevCraft never
//! retries, reruns, or cancels anything; it only surfaces red runs.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CiRun {
    /// `owner/repo`, as watched.
    pub repo: String,
    pub name: String,
    pub head_branch: String,
    pub conclusion: String,
    pub created_at: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct CiSnapshot {
    pub fetched_at: String,
    pub runs: Vec<CiRun>,
}

impl CiSnapshot {
    pub fn empty() -> Self {
        Self {
            fetched_at: String::new(),
            runs: Vec::new(),
        }
    }

    pub fn age_hours(&self, now: DateTime<Utc>) -> Option<i64> {
        let at = DateTime::parse_from_rfc3339(&self.fetched_at).ok()?;
        Some(
            now.signed_duration_since(at.with_timezone(&Utc))
                .num_hours(),
        )
    }
}

pub fn cache_path(root: &Path) -> std::path::PathBuf {
    root.join(".devcraft").join("ci.json")
}

pub fn load_cached(root: &Path) -> Option<CiSnapshot> {
    let text = std::fs::read_to_string(cache_path(root)).ok()?;
    serde_json::from_str(&text).ok()
}

/// The cached snapshot, only for repos still on the Setup watchlist. With an
/// empty watchlist there is no snapshot: nothing refreshes it any more.
pub fn load_watched(root: &Path) -> Option<CiSnapshot> {
    let watch = crate::setup::load(root).0.ci_watch;
    let mut snap = load_cached(root)?;
    snap.runs
        .retain(|run| watch.iter().any(|w| w.trim() == run.repo));
    (!watch.is_empty()).then_some(snap)
}

fn save_cached(root: &Path, snap: &CiSnapshot) -> Result<(), String> {
    if let Some(parent) = cache_path(root).parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(snap).map_err(|e| e.to_string())?;
    std::fs::write(cache_path(root), text).map_err(|e| e.to_string())
}

fn gh_runs(repo: &str, limit: usize) -> Result<serde_json::Value, String> {
    let mut cmd = std::process::Command::new("gh");
    cmd.args([
        "run",
        "list",
        "-R",
        repo,
        "--limit",
        &limit.to_string(),
        "--json",
        "databaseId,name,headBranch,conclusion,createdAt,url",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("gh did not run: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("gh refused for {repo}: {}", err.trim()));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("gh output is not JSON: {e}"))
}

/// The red runs in `gh run list` output, which is newest first: per workflow
/// and branch only the newest run that passed or failed counts. Cancelled,
/// skipped and running builds decide nothing.
fn parse_runs(repo: &str, value: &serde_json::Value) -> Vec<CiRun> {
    let mut runs = Vec::new();
    let mut decided = std::collections::HashSet::new();
    let arr = match value.as_array() {
        Some(a) => a,
        None => return runs,
    };
    for run in arr {
        let s = |k: &str| {
            run.get(k)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
        let url = s("url");
        let red = match s("conclusion").as_str() {
            "success" => false,
            "failure" | "timed_out" | "startup_failure" => true,
            _ => continue,
        };
        if url.is_empty() || !decided.insert((s("name"), s("headBranch"))) || !red {
            continue;
        }
        runs.push(CiRun {
            repo: repo.to_string(),
            name: s("name"),
            head_branch: s("headBranch"),
            conclusion: s("conclusion"),
            created_at: s("createdAt"),
            url,
        });
    }
    runs
}

/// Read failed runs for every watched repo and refresh the cache.
/// Slow when the watchlist is long: run it off the UI thread.
pub fn collect(root: &Path, repos: &[String]) -> Result<CiSnapshot, String> {
    let watching: Vec<&str> = repos
        .iter()
        .map(|r| r.trim())
        .filter(|r| !r.is_empty())
        .collect();
    if watching.is_empty() {
        return Err("CI watchlist is empty: add owner/repo names in Setup".into());
    }
    let mut runs = Vec::new();
    for repo in watching {
        if !repo.contains('/') {
            return Err(format!("CI watch entry is not owner/repo: {repo}"));
        }
        runs.extend(parse_runs(repo, &gh_runs(repo, 40)?));
    }
    let snap = CiSnapshot {
        fetched_at: Utc::now().to_rfc3339(),
        runs,
    };
    save_cached(root, &snap)?;
    Ok(snap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_skips_rows_without_url() {
        let v: serde_json::Value = serde_json::from_str(
            r#"[{"databaseId": 3, "name": "CI", "headBranch": "main",
                 "conclusion": "failure", "createdAt": "2026-11-29T10:00:00Z",
                 "url": "https://github.com/o/r/actions/runs/3"},
                {"databaseId": 4, "name": "CI"}]"#,
        )
        .unwrap();
        let runs = parse_runs("o/r", &v);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].repo, "o/r");
        assert_eq!(runs[0].head_branch, "main");
        assert_eq!(runs[0].url, "https://github.com/o/r/actions/runs/3");
    }

    #[test]
    fn parse_rejects_non_arrays() {
        assert!(parse_runs("o/r", &serde_json::json!({})).is_empty());
    }

    #[test]
    fn empty_snapshot_has_no_age() {
        assert_eq!(CiSnapshot::empty().age_hours(Utc::now()), None);
    }

    #[test]
    fn a_later_green_run_clears_the_failure() {
        // Newest first, the order `gh run list` prints.
        let row = |branch: &str, conclusion: &str, n: u32| {
            serde_json::json!({"name": "CI", "headBranch": branch, "conclusion": conclusion,
                "createdAt": "2026-12-14T10:00:00Z", "url": format!("https://x/{n}")})
        };
        let green = serde_json::json!([row("main", "success", 3), row("main", "failure", 2)]);
        assert!(parse_runs("o/r", &green).is_empty());
        // A cancelled or running build decides nothing; repeats list once.
        let red = serde_json::json!([
            row("main", "", 9),
            row("main", "cancelled", 8),
            row("main", "timed_out", 7),
            row("main", "failure", 6),
            row("dev", "success", 5)
        ]);
        let runs = parse_runs("o/r", &red);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].url, "https://x/7");
    }
}
