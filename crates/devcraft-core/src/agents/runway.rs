//! Runway: how much quota each coding agent has left, when it resets, and
//! when it runs out at the current burn. Read-only.
//!
//! Sources:
//! - Claude: the stored week snapshot (`.devcraft/claude_usage.json`), from
//!   the statusline feed, an on-demand pull or a manual reading.
//! - Antigravity: the cached output of `agy usage --json`
//!   (`.devcraft/agy_usage.json`). Running the CLI is the only way a reading
//!   gets there and it happens on an explicit refresh, never in the
//!   background here.
//! - OpenCode: pay-per-token, so money this week from its own database
//!   instead of a percent.
//!
//! Missing data gives `unknown`, never a guessed number. Plan:
//! `docs/PLAN_AGENTS.md` section Runway.

use super::{opencode, store, AgentPaths};
use crate::usage::{self, Pace, Verdict};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Used percent above this multiple of the elapsed percent is `ahead`.
pub const AHEAD_RATIO: f64 = 1.3;
/// A projected run-out at least this many hours before the reset is `critical`.
pub const CRITICAL_MARGIN_HOURS: i64 = 24;
/// A weekly bucket spans seven days, so its window is the reset minus a week.
const WEEK_SECS: i64 = 7 * 24 * 3600;
/// Longest a quota refresh may take before it counts as hung.
const CLI_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunwayVerdict {
    /// No usable reading: only the clock or the money is known.
    Unknown,
    Cool,
    OnPace,
    /// Used percent exceeds 1.3 times the elapsed percent.
    Ahead,
    /// The projected run-out is more than 24 hours before the reset.
    Critical,
    /// The limit is reached.
    Out,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RunwaySource {
    /// Claude Code statusline feed.
    Feed,
    /// On-demand pull from Anthropic.
    Pull,
    /// Typed in from the usage page.
    Manual,
    /// `agy usage --json` output.
    AgyCli,
    /// Pay-per-token money from OpenCode's own database.
    LocalCost,
    /// Nothing to read yet.
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolRunway {
    pub tool: String,
    pub label: String,
    pub used_pct: Option<f64>,
    pub resets_at: Option<DateTime<Utc>>,
    pub elapsed_pct: Option<f64>,
    pub runs_out_at: Option<DateTime<Utc>>,
    pub source: RunwaySource,
    pub age_minutes: Option<i64>,
    pub stale: bool,
    pub verdict: RunwayVerdict,
    /// One ASCII line saying what the numbers mean.
    pub note: String,
    /// Money spent this week for a pay-per-token tool (OpenCode).
    pub money_week: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Runway {
    pub tools: Vec<ToolRunway>,
}

/// One quota bucket of one Antigravity model group.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgyBucket {
    pub id: String,
    pub name: String,
    pub description: String,
    /// `weekly` or `5h`.
    pub window: String,
    /// Share of the quota left, 0..=1. Meaningless while `disabled`.
    pub remaining_fraction: f64,
    pub reset_time: Option<DateTime<Utc>>,
    /// When the weekly limit is exhausted the 5-hour bucket comes back
    /// disabled with a fraction of 1: `disabled` is checked first.
    pub disabled: bool,
}

/// One model group of `agy usage --json` (for example Gemini Models, or
/// Claude and GPT models).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgyGroup {
    pub name: String,
    pub description: String,
    pub buckets: Vec<AgyBucket>,
}

impl AgyBucket {
    /// Percent used out of 100, or `None` while the bucket is disabled.
    pub fn used_pct(&self) -> Option<f64> {
        if self.disabled {
            return None;
        }
        Some(((1.0 - self.remaining_fraction.clamp(0.0, 1.0)) * 100.0).clamp(0.0, 100.0))
    }
}

fn parse_rfc3339(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text.trim())
        .ok()
        .map(|at| at.with_timezone(&Utc))
}

/// Parse the JSON printed by `agy usage --json` (v1.5.22 and later). The
/// fixture in `agents/fixtures/agy_usage_1.5.30.json` is a real output and
/// wins where docs disagree.
pub fn parse_agy_usage(text: &str) -> Result<Vec<AgyGroup>, String> {
    let text = text.trim_start_matches('\u{feff}');
    let root: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("agy usage output is not JSON: {e}"))?;
    if let Some(status) = root.get("status").and_then(|v| v.as_str()) {
        if !status.eq_ignore_ascii_case("SUCCESS") {
            return Err(format!("agy usage reported {status}"));
        }
    }
    let data = root
        .pointer("/command/data")
        .ok_or("agy usage output has no command.data")?;
    let groups = data
        .get("groups")
        .and_then(|g| g.as_array())
        .ok_or("agy usage output has no groups")?;
    let mut out = Vec::new();
    for group in groups {
        let name = group
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let description = group
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let mut buckets = Vec::new();
        for bucket in group
            .get("buckets")
            .and_then(|b| b.as_array())
            .map(Vec::as_slice)
            .unwrap_or(&[])
        {
            let id = bucket
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let window = bucket
                .get("window")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string();
            let Some(remaining) = bucket.get("remaining_fraction").and_then(|v| v.as_f64()) else {
                continue;
            };
            if !remaining.is_finite() || window.is_empty() {
                continue;
            }
            buckets.push(AgyBucket {
                id,
                name: bucket
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                description: bucket
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                window,
                remaining_fraction: remaining,
                reset_time: bucket
                    .get("reset_time")
                    .and_then(|v| v.as_str())
                    .and_then(parse_rfc3339),
                disabled: bucket
                    .get("disabled")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            });
        }
        out.push(AgyGroup {
            name,
            description,
            buckets,
        });
    }
    if out.is_empty() {
        return Err("agy usage output names no model groups".into());
    }
    Ok(out)
}

/// Where the last `agy usage --json` reading is cached.
pub fn agy_cache_path(root: &Path) -> PathBuf {
    root.join(".devcraft").join("agy_usage.json")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AgyCache {
    captured_at: DateTime<Utc>,
    /// The CLI's stdout, verbatim.
    output: String,
}

/// Store one `agy usage --json` output as the current reading. Fails without
/// writing when the output does not parse.
pub fn save_agy_usage(
    root: &Path,
    output: &str,
    captured_at: DateTime<Utc>,
) -> Result<usize, String> {
    let groups = parse_agy_usage(output)?;
    let path = agy_cache_path(root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let cache = AgyCache {
        captured_at,
        output: output.to_string(),
    };
    let text = serde_json::to_string_pretty(&cache).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(groups.len())
}

/// The cached Antigravity reading: when it was taken and its groups.
pub fn load_agy_usage(root: &Path) -> Option<(DateTime<Utc>, Vec<AgyGroup>)> {
    let text = std::fs::read_to_string(agy_cache_path(root)).ok()?;
    let cache: AgyCache = serde_json::from_str(&text).ok()?;
    let groups = parse_agy_usage(&cache.output).ok()?;
    Some((cache.captured_at, groups))
}

/// Where the `agy` command lives: `DEVCRAFT_AGY_BIN` when set, else `agy` on
/// `PATH`.
fn agy_bin() -> String {
    std::env::var("DEVCRAFT_AGY_BIN")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "agy".to_string())
}

/// Run `agy usage --json` and store what it printed as the current reading.
/// The CLI makes its own network call with its own sign-in, the same way
/// `gh` does. Only an explicit refresh calls this: nothing here polls.
pub fn refresh_agy(root: &Path, now: DateTime<Utc>) -> Result<String, String> {
    let bin = agy_bin();
    let (tx, rx) = std::sync::mpsc::channel();
    let bin_for_thread = bin.clone();
    std::thread::spawn(move || {
        let mut cmd = std::process::Command::new(&bin_for_thread);
        cmd.args(["usage", "--json"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let _ = tx.send(cmd.output());
    });
    let output = match rx.recv_timeout(CLI_TIMEOUT) {
        Ok(Ok(output)) => output,
        Ok(Err(e)) => {
            return Err(format!(
                "{bin} did not run ({e}). Install the Antigravity CLI or set DEVCRAFT_AGY_BIN."
            ))
        }
        Err(_) => return Err(format!("{bin} usage took over 60 seconds and was dropped")),
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        let detail: String = stderr.trim().chars().take(300).collect();
        return Err(if detail.is_empty() {
            format!("{bin} usage exited with {}", output.status)
        } else {
            detail
        });
    }
    let groups = save_agy_usage(root, &stdout, now)?;
    Ok(format!("{groups} model groups recorded"))
}

/// The runway verdict for one reading.
///
/// `out` when the limit is reached, `critical` when the projected run-out is
/// more than 24 hours before the reset, `ahead` when the used percent
/// exceeds 1.3 times the elapsed percent, `cool` when it trails the elapsed
/// percent by more than the Claude week's pace band, `on_pace` otherwise,
/// and `unknown` without a used percent and an elapsed percent.
pub fn verdict(
    used_pct: Option<f64>,
    elapsed_pct: Option<f64>,
    runs_out_at: Option<DateTime<Utc>>,
    resets_at: Option<DateTime<Utc>>,
) -> RunwayVerdict {
    let (Some(used), Some(elapsed)) = (used_pct, elapsed_pct) else {
        return RunwayVerdict::Unknown;
    };
    if used >= 100.0 {
        return RunwayVerdict::Out;
    }
    if let (Some(out), Some(reset)) = (runs_out_at, resets_at) {
        if reset.signed_duration_since(out) > Duration::hours(CRITICAL_MARGIN_HOURS) {
            return RunwayVerdict::Critical;
        }
    }
    if used > AHEAD_RATIO * elapsed {
        return RunwayVerdict::Ahead;
    }
    if used < elapsed - usage::PACE_BAND_PTS {
        return RunwayVerdict::Cool;
    }
    RunwayVerdict::OnPace
}

/// The runway verdict as one word.
pub fn verdict_text(v: RunwayVerdict) -> &'static str {
    match v {
        RunwayVerdict::Unknown => "unknown",
        RunwayVerdict::Cool => "cool",
        RunwayVerdict::OnPace => "on pace",
        RunwayVerdict::Ahead => "ahead",
        RunwayVerdict::Critical => "critical",
        RunwayVerdict::Out => "limit reached",
    }
}

/// The source as one word for a row.
pub fn source_text(s: RunwaySource) -> &'static str {
    match s {
        RunwaySource::Feed => "statusline feed",
        RunwaySource::Pull => "pull",
        RunwaySource::Manual => "manual",
        RunwaySource::AgyCli => "agy usage",
        RunwaySource::LocalCost => "local cost",
        RunwaySource::None => "none",
    }
}

fn blank(tool: &str, label: &str) -> ToolRunway {
    ToolRunway {
        tool: tool.to_string(),
        label: label.to_string(),
        used_pct: None,
        resets_at: None,
        elapsed_pct: None,
        runs_out_at: None,
        source: RunwaySource::None,
        age_minutes: None,
        stale: false,
        verdict: RunwayVerdict::Unknown,
        note: String::new(),
        money_week: None,
    }
}

/// When the limit runs out at the burn rate up to the reading: `used`
/// percent of the window burned in `burned_secs`. `None` when it does not
/// run out inside the window.
fn projected_run_out(
    week_start: DateTime<Utc>,
    burned_secs: i64,
    used: f64,
) -> Option<DateTime<Utc>> {
    if used <= 0.0 || used >= 100.0 || burned_secs <= 0 {
        return None;
    }
    let full_secs = burned_secs as f64 * 100.0 / used;
    if full_secs < WEEK_SECS as f64 {
        Some(week_start + Duration::seconds(full_secs as i64))
    } else {
        None
    }
}

/// The Claude row from the week pace (the same maths as the Today card).
pub fn claude_row(pace: &Pace) -> ToolRunway {
    let mut row = blank("claude", "Claude week");
    row.source = match pace.source.as_deref() {
        Some(usage::SOURCE_STATUSLINE) => RunwaySource::Feed,
        Some(usage::SOURCE_PULL) => RunwaySource::Pull,
        Some(usage::SOURCE_MANUAL) => RunwaySource::Manual,
        _ => RunwaySource::None,
    };
    row.resets_at = Some(pace.reset_at);
    row.elapsed_pct = Some(pace.elapsed_pct);
    row.used_pct = pace.used_pct;
    row.runs_out_at = pace.runs_out_at;
    row.age_minutes = pace.age_minutes;
    row.stale = pace.stale;
    row.verdict = if pace.used_pct.is_none() {
        RunwayVerdict::Unknown
    } else {
        verdict(
            pace.used_pct,
            Some(pace.elapsed_pct),
            pace.runs_out_at,
            Some(pace.reset_at),
        )
    };
    row.note = match pace.used_pct {
        None => match pace.verdict {
            Verdict::TimeOnly => {
                "no reading this week: refresh, or set it from the usage page".to_string()
            }
            _ => usage::verdict_text(pace),
        },
        Some(_) => usage::verdict_text(pace),
    };
    row
}

/// The Antigravity row from parsed groups and when the reading was taken.
/// One row per tool: the tightest enabled weekly bucket is the headline and
/// every group is listed in `note`.
pub fn agy_row(
    groups: Option<&[AgyGroup]>,
    captured_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> ToolRunway {
    let mut row = blank("antigravity", "Antigravity (agy)");
    let Some(groups) = groups else {
        row.note = "no quota reading yet: Refresh quota runs agy usage --json once".to_string();
        return row;
    };
    let Some(captured_at) = captured_at else {
        return row;
    };
    row.source = RunwaySource::AgyCli;
    let age = now.signed_duration_since(captured_at).num_minutes().max(0);
    row.age_minutes = Some(age);
    row.stale = age > usage::STALE_AFTER_MINUTES;

    // Every group's weekly bucket, for the note and for the tightest pick.
    let mut parts: Vec<String> = Vec::new();
    let mut tightest: Option<(&AgyGroup, &AgyBucket, f64)> = None;
    for group in groups {
        let weekly = group.buckets.iter().find(|b| b.window == "weekly");
        let Some(bucket) = weekly else { continue };
        // A new week began after the reading: it says nothing about this one.
        if bucket.reset_time.is_some_and(|reset| reset <= now) {
            parts.push(format!("{} reset since the reading", group.name));
            continue;
        }
        match bucket.used_pct() {
            Some(used) => {
                parts.push(format!("{} {}% used", group.name, used.round() as i64));
                if tightest.as_ref().is_none_or(|(_, _, top)| used > *top) {
                    tightest = Some((group, bucket, used));
                }
            }
            None => parts.push(format!("{} disabled", group.name)),
        }
    }
    row.note = if parts.is_empty() {
        "agy usage listed no weekly bucket".to_string()
    } else {
        parts.join("; ")
    };
    let Some((_, bucket, used)) = tightest else {
        return row;
    };
    row.used_pct = Some(used);
    let reset = bucket.reset_time;
    row.resets_at = reset;
    if let Some(reset) = reset {
        let week_start = reset - Duration::seconds(WEEK_SECS);
        let elapsed_secs = now
            .signed_duration_since(week_start)
            .num_seconds()
            .clamp(0, WEEK_SECS);
        let elapsed_pct = elapsed_secs as f64 / WEEK_SECS as f64 * 100.0;
        row.elapsed_pct = Some(elapsed_pct);
        // Burn rate up to the reading, not up to now.
        let burned_secs = captured_at
            .signed_duration_since(week_start)
            .num_seconds()
            .clamp(0, WEEK_SECS);
        row.runs_out_at = projected_run_out(week_start, burned_secs, used);
    }
    row.verdict = verdict(
        row.used_pct,
        row.elapsed_pct,
        row.runs_out_at,
        row.resets_at,
    );
    row
}

/// The OpenCode row: pay-per-token, so money this week instead of a percent.
/// `None` means its database could not be read, which is not zero dollars.
pub fn opencode_row(cost_week: Option<f64>) -> ToolRunway {
    let mut row = blank("opencode", "OpenCode");
    let Some(cost_week) = cost_week else {
        row.note = "no OpenCode database to read".to_string();
        return row;
    };
    row.source = RunwaySource::LocalCost;
    row.money_week = Some(cost_week);
    row.note = format!("${cost_week:.2} this week; pay per token, no quota");
    row
}

/// Build the runway table: Claude from the stored snapshot, Antigravity from
/// the cached `agy usage --json` reading, OpenCode from its own database.
/// Nothing here makes a network call: a fresh Antigravity reading comes from
/// [`refresh_agy`] on an explicit action.
pub fn build(root: &Path, paths: &AgentPaths, now: DateTime<Utc>) -> Runway {
    let fallback = usage::fallback_reset(now.with_timezone(&chrono::Local));
    let snapshot = usage::load_cached(root);
    let pace = usage::pace(snapshot.as_ref(), now, fallback);

    let (captured, groups) = match load_agy_usage(root) {
        Some((captured, groups)) => (Some(captured), Some(groups)),
        None => (None, None),
    };

    let now_ms = now.timestamp_millis();
    let cost_week = store::open_ro(&paths.opencode_db)
        .ok()
        .and_then(|conn| opencode::stats(&conn, 7, now_ms).ok())
        .map(|stats| stats.days.iter().map(|d| d.cost).sum());

    Runway {
        tools: vec![
            claude_row(&pace),
            agy_row(groups.as_deref(), captured, now),
            opencode_row(cost_week),
        ],
    }
}

impl Runway {
    /// The agents to warn about: ahead of the week, running out well before
    /// the reset, or already out.
    pub fn warnings(&self) -> impl Iterator<Item = &ToolRunway> {
        self.tools.iter().filter(|t| {
            matches!(
                t.verdict,
                RunwayVerdict::Ahead | RunwayVerdict::Critical | RunwayVerdict::Out
            )
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::usage::{Limit, UsageSnapshot};
    use chrono::TimeZone;

    const FIXTURE: &str = include_str!("fixtures/agy_usage_1.5.30.json");

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
    }

    fn pace_at(
        used: Option<f64>,
        captured: DateTime<Utc>,
        source: Option<&str>,
        now: DateTime<Utc>,
    ) -> Pace {
        let reset = utc(2026, 12, 21, 0, 24);
        let snap = used.map(|pct| UsageSnapshot {
            captured_at: captured,
            seven_day: Some(Limit {
                used_pct: pct,
                resets_at: Some(reset),
            }),
            five_hour: None,
            source: source.map(str::to_string),
        });
        usage::pace(snap.as_ref(), now, reset)
    }

    #[test]
    fn agy_fixture_parses_every_group_and_bucket() {
        let groups = parse_agy_usage(FIXTURE).unwrap();
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].name, "Gemini Models");
        assert_eq!(groups[1].name, "Claude and GPT models");
        let gemini_weekly = &groups[0].buckets[0];
        assert_eq!(gemini_weekly.id, "gemini-weekly");
        assert_eq!(gemini_weekly.window, "weekly");
        assert!(!gemini_weekly.disabled);
        assert!((gemini_weekly.used_pct().unwrap() - 99.32).abs() < 0.01);
        assert_eq!(
            gemini_weekly.reset_time,
            Some(utc(2026, 12, 21, 0, 24) + Duration::seconds(24))
        );
        let claude_weekly = &groups[1].buckets[0];
        assert_eq!(claude_weekly.id, "3p-weekly");
        assert_eq!(claude_weekly.used_pct(), Some(100.0));
        // The 5-hour bucket is disabled on an exhausted account and must not
        // read as a full bucket.
        let five = &groups[1].buckets[1];
        assert_eq!(five.window, "5h");
        assert!(five.disabled);
        assert_eq!(five.used_pct(), None);
        assert_eq!(five.remaining_fraction, 1.0);
    }

    #[test]
    fn agy_parse_refuses_garbage_and_failed_status() {
        assert!(parse_agy_usage("not json").is_err());
        assert!(parse_agy_usage(r#"{"status":"ERROR","command":{"data":{"groups":[]}}}"#).is_err());
        assert!(
            parse_agy_usage(r#"{"status":"SUCCESS","command":{"data":{"groups":[]}}}"#).is_err()
        );
        assert!(parse_agy_usage(r#"{"status":"SUCCESS"}"#).is_err());
        // A byte order mark (PowerShell 5.1 piping) is skipped.
        let with_bom = format!("\u{feff}{FIXTURE}");
        assert_eq!(parse_agy_usage(&with_bom).unwrap().len(), 2);
    }

    #[test]
    fn agy_row_picks_the_tightest_weekly_group_and_says_so() {
        let groups = parse_agy_usage(FIXTURE).unwrap();
        // Reading taken 2026-12-17 12:00 UTC; Claude/GPT weekly 0% left,
        // reset 2026-12-22 11:12:42 UTC.
        let captured = utc(2026, 12, 17, 12, 0);
        let now = utc(2026, 12, 17, 13, 0);
        let row = agy_row(Some(&groups), Some(captured), now);
        assert_eq!(row.source, RunwaySource::AgyCli);
        assert_eq!(row.used_pct, Some(100.0));
        assert_eq!(row.verdict, RunwayVerdict::Out);
        assert_eq!(
            row.resets_at,
            Some(utc(2026, 12, 22, 11, 12) + Duration::seconds(42))
        );
        assert_eq!(row.age_minutes, Some(60));
        assert!(!row.stale);
        assert!(row.note.contains("Gemini Models 99% used"), "{}", row.note);
        assert!(
            row.note.contains("Claude and GPT models 100% used"),
            "{}",
            row.note
        );
        // An hour later the same reading is a lower bound.
        let later = utc(2026, 12, 17, 13, 1);
        assert!(agy_row(Some(&groups), Some(captured), later).stale);
    }

    #[test]
    fn agy_row_without_a_reading_is_unknown_never_zero() {
        let now = utc(2026, 12, 17, 13, 0);
        let row = agy_row(None, None, now);
        assert_eq!(row.verdict, RunwayVerdict::Unknown);
        assert_eq!(row.used_pct, None);
        assert_eq!(row.source, RunwaySource::None);
        // Groups without a weekly bucket leave the row unknown too.
        let odd = vec![AgyGroup {
            name: "Gemini Models".into(),
            description: String::new(),
            buckets: vec![AgyBucket {
                id: "x".into(),
                name: "Five Hour Limit Remaining".into(),
                description: String::new(),
                window: "5h".into(),
                remaining_fraction: 1.0,
                reset_time: None,
                disabled: false,
            }],
        }];
        let row = agy_row(Some(&odd), Some(now), now);
        assert_eq!(row.verdict, RunwayVerdict::Unknown);
        assert_eq!(row.used_pct, None);
        assert!(row.note.contains("no weekly bucket"), "{}", row.note);
    }

    #[test]
    fn ahead_boundary_is_strictly_above_1_3_times_elapsed() {
        // 30% elapsed: 39% used is exactly 1.3 times and stays on pace with
        // the critical margin out of the picture; 39.1% is ahead.
        let resets = Some(utc(2026, 12, 21, 0, 0));
        assert_eq!(
            verdict(Some(39.0), Some(30.0), None, resets),
            RunwayVerdict::OnPace
        );
        assert_eq!(
            verdict(Some(39.1), Some(30.0), None, resets),
            RunwayVerdict::Ahead
        );
        assert_eq!(
            verdict(Some(30.0), Some(30.0), None, resets),
            RunwayVerdict::OnPace
        );
        assert_eq!(
            verdict(Some(24.0), Some(30.0), None, resets),
            RunwayVerdict::Cool
        );
        assert_eq!(
            verdict(Some(25.0), Some(30.0), None, resets),
            RunwayVerdict::OnPace
        );
        assert_eq!(
            verdict(Some(100.0), Some(30.0), None, resets),
            RunwayVerdict::Out
        );
        assert_eq!(
            verdict(None, Some(30.0), None, resets),
            RunwayVerdict::Unknown
        );
        assert_eq!(
            verdict(Some(30.0), None, None, resets),
            RunwayVerdict::Unknown
        );
    }

    #[test]
    fn critical_is_a_run_out_more_than_24_hours_before_reset() {
        let reset = utc(2026, 12, 21, 0, 0);
        // Exactly 24 hours before the reset: not critical yet.
        let at_margin = reset - Duration::hours(24);
        assert_eq!(
            verdict(Some(20.0), Some(20.0), Some(at_margin), Some(reset)),
            RunwayVerdict::OnPace
        );
        // One second earlier: critical.
        let past_margin = at_margin - Duration::seconds(1);
        assert_eq!(
            verdict(Some(20.0), Some(20.0), Some(past_margin), Some(reset)),
            RunwayVerdict::Critical
        );
        // The Monday 2026-12-07 case: 60% used with 30% of the week gone.
        // The pace projects a run-out two days before the reset.
        let captured = utc(2026, 12, 7, 9, 0);
        let reset = utc(2026, 12, 12, 9, 0);
        let week_start = reset - Duration::seconds(WEEK_SECS);
        let burned = captured.signed_duration_since(week_start).num_seconds();
        let run_out = projected_run_out(week_start, burned, 60.0).unwrap();
        assert!(reset.signed_duration_since(run_out) > Duration::hours(24));
        assert_eq!(
            verdict(
                Some(60.0),
                Some(burned as f64 / WEEK_SECS as f64 * 100.0),
                Some(run_out),
                Some(reset)
            ),
            RunwayVerdict::Critical
        );
    }

    #[test]
    fn claude_row_carries_the_source_and_stale_flag() {
        let now = utc(2026, 12, 17, 12, 0);
        let fresh = pace_at(
            Some(50.0),
            now - Duration::minutes(10),
            Some(usage::SOURCE_STATUSLINE),
            now,
        );
        let row = claude_row(&fresh);
        assert_eq!(row.source, RunwaySource::Feed);
        assert_eq!(row.used_pct, Some(50.0));
        assert_eq!(row.age_minutes, Some(10));
        assert!(!row.stale);
        assert!(row.runs_out_at.is_some());
        assert_eq!(row.resets_at, Some(utc(2026, 12, 21, 0, 24)));

        // A manual reading two hours old is a lower bound.
        let old_manual = pace_at(
            Some(60.0),
            now - Duration::minutes(120),
            Some(usage::SOURCE_MANUAL),
            now,
        );
        let row = claude_row(&old_manual);
        assert_eq!(row.source, RunwaySource::Manual);
        assert!(row.stale);
        assert_eq!(row.age_minutes, Some(120));

        // No reading: unknown, never a guessed number.
        let none = pace_at(None, now, None, now);
        let row = claude_row(&none);
        assert_eq!(row.verdict, RunwayVerdict::Unknown);
        assert_eq!(row.source, RunwaySource::None);
        assert_eq!(row.used_pct, None);
        assert!(row.note.contains("no reading"), "{}", row.note);
    }

    #[test]
    fn opencode_row_shows_money_not_a_percent() {
        let row = opencode_row(Some(3.21));
        assert_eq!(row.source, RunwaySource::LocalCost);
        assert_eq!(row.money_week, Some(3.21));
        assert_eq!(row.used_pct, None);
        assert_eq!(row.verdict, RunwayVerdict::Unknown);
        assert!(row.note.contains("$3.21 this week"), "{}", row.note);
    }

    #[test]
    fn agy_cache_round_trips_and_refuses_garbage() {
        let dir = std::env::temp_dir().join(format!(
            "devcraft-runway-agy-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let at = utc(2026, 12, 17, 12, 0);
        assert_eq!(save_agy_usage(&dir, FIXTURE, at).unwrap(), 2);
        let (captured, groups) = load_agy_usage(&dir).unwrap();
        assert_eq!(captured, at);
        assert_eq!(groups.len(), 2);
        // Garbage is refused and leaves the good reading in place.
        assert!(save_agy_usage(&dir, "nope", at).is_err());
        assert!(load_agy_usage(&dir).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_ahead_critical_and_out_are_warnings() {
        use RunwayVerdict::{Ahead, Cool, Critical, OnPace, Out, Unknown};
        let tools = [Unknown, Cool, OnPace, Ahead, Critical, Out]
            .into_iter()
            .map(|verdict| ToolRunway {
                verdict,
                ..blank("t", "T")
            })
            .collect();
        let runway = Runway { tools };
        let warned: Vec<_> = runway.warnings().map(|t| t.verdict).collect();
        assert_eq!(warned, [Ahead, Critical, Out]);
    }

    #[test]
    fn build_with_empty_stores_still_has_three_rows() {
        let dir = std::env::temp_dir().join(format!(
            "devcraft-runway-build-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let paths = AgentPaths::from_env(|k: &str| match k {
            "HOME" => Some("/nonexistent-home".to_string()),
            _ => None,
        });
        let now = utc(2026, 12, 17, 12, 0);
        let runway = build(&dir, &paths, now);
        let names: Vec<&str> = runway.tools.iter().map(|t| t.tool.as_str()).collect();
        assert_eq!(names, vec!["claude", "antigravity", "opencode"]);
        assert_eq!(runway.tools[0].verdict, RunwayVerdict::Unknown);
        assert_eq!(runway.tools[1].verdict, RunwayVerdict::Unknown);
        assert_eq!(runway.tools[2].money_week, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_agy_reading_from_before_the_reset_says_nothing_about_this_week() {
        let groups = parse_agy_usage(FIXTURE).unwrap();
        let captured = utc(2026, 12, 17, 12, 0);
        // Gemini reset on the 21st: only the other group still counts.
        let row = agy_row(Some(&groups), Some(captured), utc(2026, 12, 21, 12, 0));
        assert_eq!(row.used_pct, Some(100.0));
        assert!(
            row.note.contains("Gemini Models reset since the reading"),
            "{}",
            row.note
        );
        // Both weeks are over: unknown, not "limit reached".
        let row = agy_row(Some(&groups), Some(captured), utc(2026, 12, 23, 0, 0));
        assert_eq!(row.used_pct, None);
        assert_eq!(row.verdict, RunwayVerdict::Unknown);
    }
}
