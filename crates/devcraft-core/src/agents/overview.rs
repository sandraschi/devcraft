//! The Agents Overview: per-agent activity over the last 14 days, busy-now
//! lists and the newest session per checkout directory. Read-only, built
//! from the three readers; a missing store reads as an empty agent, never
//! an error.
//!
//! "Busy now" means touched in the last 15 minutes (OpenCode and Claude
//! track no busy flag; Antigravity's `not_fully_idle` flag counts at any
//! age). Days are UTC `YYYY-MM-DD`; index 0 is 13 days ago.

use super::{antigravity, claude, opencode, store, AgentPaths};
use serde::{Deserialize, Serialize};

/// Days of history on the Overview strip.
pub const DAYS: usize = 14;
/// Touched within this long ago counts as busy now.
pub const BUSY_MS: i64 = 15 * 60_000;
/// Session lists are capped per agent; only the newest rows matter here.
const LIST_CAP: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DayPoint {
    pub day: String,
    pub opencode: i64,
    pub agy: i64,
    pub claude: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentKpi {
    pub agent: String,
    pub present: bool,
    pub today: i64,
    pub week: i64,
    pub last_ms: i64,
    pub cost_week: f64,
    pub busy: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DirActivity {
    pub dir: String,
    pub agent: String,
    pub last_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Overview {
    pub days: Vec<DayPoint>,
    pub agents: Vec<AgentKpi>,
    pub newest: Vec<DirActivity>,
}

/// Milliseconds to a UTC `YYYY-MM-DD` day key.
fn day_key(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map(|at| at.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// Normalize a checkout or session directory for matching: slashes forward,
/// lower case, no trailing separator.
pub fn norm_dir(path: &str) -> String {
    let mut out = path.replace('\\', "/").to_lowercase();
    while out.ends_with('/') && out.len() > 1 {
        out.pop();
    }
    out
}

/// `91` minutes to "1h 31m", `20` minutes to "20m", under a minute to "now".
pub fn ago_label(last_ms: i64, now_ms: i64) -> String {
    let mins = (now_ms - last_ms).max(0) / 60_000;
    if mins < 1 {
        "now".to_string()
    } else if mins < 60 {
        format!("{mins}m")
    } else if mins < 24 * 60 {
        format!("{}h {}m", mins / 60, mins % 60)
    } else {
        format!("{}d", mins / (24 * 60))
    }
}

/// Strip a `file://` URI to a path; anything else passes through.
fn uri_to_path(uri: &str) -> String {
    let text = uri.trim().trim_matches('"');
    text.strip_prefix("file://")
        .map(|p| {
            // `file:///D:/x` and `file:///home/x` both start with a third
            // slash; a drive letter keeps its colon.
            let p = p.strip_prefix('/').unwrap_or(p);
            if p.len() > 2 && p.as_bytes()[1] == b':' {
                p.to_string()
            } else {
                format!("/{p}")
            }
        })
        .unwrap_or_else(|| text.to_string())
}

/// Parse a JSON array of workspace URIs to directories. A bare string reads
/// as one workspace.
fn workspaces(raw: &str) -> Vec<String> {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) {
        if let Some(items) = value.as_array() {
            return items
                .iter()
                .filter_map(|i| i.as_str())
                .map(uri_to_path)
                .filter(|d| !d.is_empty())
                .collect();
        }
    }
    if raw.trim().is_empty() {
        Vec::new()
    } else {
        vec![uri_to_path(raw)]
    }
}

struct DayCounts {
    days: Vec<(String, i64, i64, i64)>,
}

impl DayCounts {
    fn new(now_ms: i64) -> Self {
        let mut days = Vec::with_capacity(DAYS);
        for back in (0..DAYS as i64).rev() {
            let ms = now_ms - back * 86_400_000;
            days.push((day_key(ms), 0, 0, 0));
        }
        Self { days }
    }

    fn add(&mut self, ms: i64, agent: usize) {
        let key = day_key(ms);
        if let Some(row) = self.days.iter_mut().find(|row| row.0 == key) {
            match agent {
                0 => row.1 += 1,
                1 => row.2 += 1,
                _ => row.3 += 1,
            }
        }
    }

    fn points(self) -> Vec<DayPoint> {
        self.days
            .into_iter()
            .map(|(day, opencode, agy, claude)| DayPoint {
                day,
                opencode,
                agy,
                claude,
            })
            .collect()
    }
}

/// Build the overview. Missing stores read as absent agents; nothing here
/// writes, fetches or reads credentials.
pub fn build(paths: &AgentPaths, now_ms: i64) -> Overview {
    let mut counts = DayCounts::new(now_ms);
    let mut newest: Vec<DirActivity> = Vec::new();

    let mut push_newest = |dir: String, agent: &str, last_ms: i64| {
        if dir.trim().is_empty() || last_ms <= 0 {
            return;
        }
        newest.push(DirActivity {
            dir: norm_dir(&dir),
            agent: agent.to_string(),
            last_ms,
        });
    };

    // OpenCode.
    let mut oc = AgentKpi::blank("opencode");
    if let Ok(conn) = store::open_ro(&paths.opencode_db) {
        // One bounded window read; the week numbers come out of it too.
        let week_days: std::collections::HashSet<String> = (0..7)
            .map(|back| day_key(now_ms - back * 86_400_000))
            .collect();
        if let Ok(stats) = opencode::stats(&conn, DAYS as u32, now_ms) {
            oc.present = true;
            oc.cost_week = stats
                .days
                .iter()
                .filter(|d| week_days.contains(&d.day))
                .map(|d| d.cost)
                .sum();
        }
        if let Ok(rows) = opencode::list_sessions(
            &conn,
            &opencode::Filter {
                limit: LIST_CAP,
                ..Default::default()
            },
        ) {
            oc.present = true;
            for row in &rows {
                if row.time_updated <= 0 {
                    continue;
                }
                counts.add(row.time_updated, 0);
                if now_ms - row.time_updated < 7 * 86_400_000 {
                    oc.week += 1;
                }
                if day_key(row.time_updated) == day_key(now_ms) {
                    oc.today += 1;
                }
                oc.last_ms = oc.last_ms.max(row.time_updated);
                if now_ms - row.time_updated < BUSY_MS {
                    oc.busy.push(row.title.clone());
                }
                push_newest(row.directory.clone(), "opencode", row.time_updated);
            }
        }
    }

    // Antigravity.
    let mut ag = AgentKpi::blank("antigravity");
    if let Ok(conn) = store::open_ro(&paths.agy_summaries_db()) {
        if let Ok(rows) = antigravity::list_conversations(&conn, None, LIST_CAP) {
            ag.present = true;
            for row in &rows {
                if row.last_ms <= 0 {
                    continue;
                }
                counts.add(row.last_ms, 1);
                if now_ms - row.last_ms < 7 * 86_400_000 {
                    ag.week += 1;
                }
                if day_key(row.last_ms) == day_key(now_ms) {
                    ag.today += 1;
                }
                ag.last_ms = ag.last_ms.max(row.last_ms);
                if row.busy {
                    ag.busy.push(row.title.clone());
                }
                for workspace in workspaces(&row.workspace) {
                    push_newest(workspace, "agy", row.last_ms);
                }
            }
        }
    }

    // Claude.
    let mut cl = AgentKpi::blank("claude");
    if paths.claude_projects().is_dir() {
        if let Ok(rows) = claude::list_sessions(&paths.claude_projects(), None, LIST_CAP) {
            cl.present = true;
            for row in &rows {
                if row.last_ms <= 0 {
                    continue;
                }
                counts.add(row.last_ms, 2);
                if now_ms - row.last_ms < 7 * 86_400_000 {
                    cl.week += 1;
                }
                if day_key(row.last_ms) == day_key(now_ms) {
                    cl.today += 1;
                }
                cl.last_ms = cl.last_ms.max(row.last_ms);
                if now_ms - row.last_ms < BUSY_MS {
                    cl.busy.push(row.title.clone());
                }
                push_newest(row.directory.clone(), "claude", row.last_ms);
            }
        }
    }

    // Newest session per directory wins.
    newest.sort_by_key(|n| std::cmp::Reverse(n.last_ms));
    let mut seen = std::collections::HashSet::new();
    newest.retain(|n| seen.insert(n.dir.clone()));

    Overview {
        days: counts.points(),
        agents: vec![oc, ag, cl],
        newest,
    }
}

impl AgentKpi {
    fn blank(agent: &str) -> Self {
        Self {
            agent: agent.to_string(),
            present: false,
            today: 0,
            week: 0,
            last_ms: 0,
            cost_week: 0.0,
            busy: Vec::new(),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn dirs_normalize_and_uris_decode() {
        assert_eq!(norm_dir("C:\\Work\\Repos\\X\\"), "c:/work/repos/x");
        assert_eq!(uri_to_path("\"file:///repos/splat\""), "/repos/splat");
        assert_eq!(uri_to_path("file:///D:/Dev/x"), "D:/Dev/x");
        assert_eq!(
            workspaces("[\"file:///a\", \"file:///b\"]"),
            vec!["/a", "/b"]
        );
        assert!(workspaces("").is_empty());
        assert_eq!(ago_label(1000, 1000 + 90 * 60_000), "1h 30m");
        assert_eq!(ago_label(1000, 1000 + 20 * 60_000), "20m");
    }

    #[test]
    fn missing_stores_read_as_absent() {
        let paths = AgentPaths::from_env(|k: &str| match k {
            "HOME" => Some("/nonexistent-home".to_string()),
            _ => None,
        });
        let over = build(&paths, 1_796_000_000_000);
        assert_eq!(over.days.len(), DAYS);
        assert!(over.agents.iter().all(|a| !a.present));
        assert!(over.newest.is_empty());
        assert!(over.days.iter().all(|d| d.opencode == 0));
    }

    #[test]
    fn open_sessions_feed_days_and_dirs() {
        let dir = std::env::temp_dir().join(format!("devcraft-overview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("opencode.db");
        // Midday UTC: an hour-earlier session stays on the same day.
        let now_ms: i64 = 1_796_126_400_000;
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE session_v2 (id text PRIMARY KEY, title text, directory text,
              project_id text, agent text, model text, cost real, tokens_input integer,
              tokens_output integer, tokens_reasoning integer, tokens_cache_read integer,
              time_created integer, time_updated integer, time_archived integer);",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session_v2 VALUES ('s1', 'Build x', '/repos/x', 'p', 'a', 'm',
              1.5, 10, 5, 0, 0, ?1, ?1, NULL)",
            rusqlite::params![now_ms - 300_000],
        )
        .unwrap();
        drop(conn);
        let db_s = db.display().to_string();
        let paths = AgentPaths::from_env(|k: &str| match k {
            "HOME" => Some("/nonexistent-home".to_string()),
            "DEVCRAFT_OPENCODE_DB" => Some(db_s.clone()),
            _ => None,
        });
        let over = build(&paths, now_ms);
        let oc = over.agents.iter().find(|a| a.agent == "opencode").unwrap();
        assert!(oc.present);
        assert_eq!(oc.week, 1);
        assert_eq!(oc.today, 1);
        assert_eq!(oc.cost_week, 0.0);
        assert_eq!(oc.busy.len(), 1);
        assert_eq!(over.newest.len(), 1);
        assert_eq!(over.newest[0].dir, "/repos/x");
        assert_eq!(over.newest[0].agent, "opencode");
        assert!(over.days.iter().any(|d| d.opencode == 1));
        assert_eq!(over.days.len(), DAYS);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
