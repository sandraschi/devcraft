//! Claude week: how much of the weekly limit is used against how much of the
//! week has passed.
//!
//! This module never calls Anthropic and never reads credentials. Claude Code
//! hands `rate_limits` to its statusline command on stdin; `devcraft-mcp
//! statusline` is that command and stores the reading under
//! `{workspace}/.devcraft/claude_usage.json`. Everything here is a pure
//! function of that reading and the clock.
//!
//! The second feed is [`crate::usage_pull`]: it asks Anthropic on demand and
//! writes the same snapshot file, for people who work in Claude Desktop and
//! never run Claude Code.
//!
//! Usage only rises inside a week, so an old reading is a lower bound: it is
//! marked stale, never shown as current. A reading from before the current
//! week is dropped.

use chrono::{DateTime, Datelike, Duration, TimeZone, Utc, Weekday};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Fallback week end when the feed carries no `resets_at`: Saturday 10:00
/// local time.
pub const FALLBACK_RESET_WEEKDAY: Weekday = Weekday::Sat;
pub const FALLBACK_RESET_HOUR: u32 = 10;
/// A reading older than this is a lower bound, not a current value.
pub const STALE_AFTER_MINUTES: i64 = 60;
/// Points of lead or lag that still count as "on pace".
pub const PACE_BAND_PTS: f64 = 5.0;

const WEEK_SECS: i64 = 7 * 24 * 3600;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Limit {
    /// Percent of the limit used, 0 and up (can exceed 100 with extra usage).
    pub used_pct: f64,
    pub resets_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UsageSnapshot {
    pub captured_at: DateTime<Utc>,
    pub seven_day: Option<Limit>,
    pub five_hour: Option<Limit>,
    /// Where the reading came from: [`SOURCE_STATUSLINE`], [`SOURCE_PULL`] or
    /// [`SOURCE_MANUAL`]. Absent on files written before the marker existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// The Claude Code statusline command wrote the reading.
pub const SOURCE_STATUSLINE: &str = "statusline";
/// The on-demand pull (`usage_pull`) wrote the reading.
pub const SOURCE_PULL: &str = "pull";
/// The person typed it from the usage page.
pub const SOURCE_MANUAL: &str = "manual";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// No usable reading: only the clock is known.
    TimeOnly,
    Cool,
    OnPace,
    Hot,
    /// Weekly limit reached.
    Out,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Pace {
    pub week_start: DateTime<Utc>,
    pub reset_at: DateTime<Utc>,
    /// Percent of the week that has passed, 0..=100.
    pub elapsed_pct: f64,
    pub remaining_secs: i64,
    pub used_pct: Option<f64>,
    /// `used - elapsed` in percentage points; positive is ahead of an even burn.
    pub delta_pts: Option<f64>,
    /// Percent of the weekly limit left per remaining day (all of it when
    /// less than a day is left).
    pub per_day_left_pct: Option<f64>,
    /// When the limit runs out at the burn rate up to the reading, if that
    /// is before the reset.
    pub runs_out_at: Option<DateTime<Utc>>,
    pub age_minutes: Option<i64>,
    pub stale: bool,
    /// Where the current reading came from: `statusline`, `pull` or `manual`.
    pub source: Option<String>,
    /// True when the week end came from the feed, false for the fallback.
    pub from_feed: bool,
    pub five_hour_pct: Option<f64>,
    pub verdict: Verdict,
}

pub(crate) fn parse_time(value: &Value) -> Option<DateTime<Utc>> {
    if let Some(number) = value.as_f64() {
        if !number.is_finite() || number <= 0.0 {
            return None;
        }
        // Epoch seconds; tolerate milliseconds.
        let secs = if number > 1.0e12 {
            number / 1000.0
        } else {
            number
        };
        return Utc.timestamp_opt(secs as i64, 0).single();
    }
    let text = value.as_str()?;
    DateTime::parse_from_rfc3339(text.trim())
        .ok()
        .map(|at| at.with_timezone(&Utc))
}

fn parse_limit(value: &Value) -> Option<Limit> {
    let used = value.get("used_percentage")?.as_f64()?;
    if !used.is_finite() {
        return None;
    }
    Some(Limit {
        used_pct: used.max(0.0),
        resets_at: value.get("resets_at").and_then(parse_time),
    })
}

/// Pull the rate limits out of the JSON Claude Code passes to a statusline
/// command. `None` when there is no reading in it (session start, API key).
pub fn parse_statusline(input: &Value, now: DateTime<Utc>) -> Option<UsageSnapshot> {
    let limits = input.get("rate_limits")?;
    let seven_day = limits.get("seven_day").and_then(parse_limit);
    let five_hour = limits.get("five_hour").and_then(parse_limit);
    if seven_day.is_none() && five_hour.is_none() {
        return None;
    }
    Some(UsageSnapshot {
        captured_at: now,
        seven_day,
        five_hour,
        source: Some(SOURCE_STATUSLINE.to_string()),
    })
}

pub fn cache_path(root: &Path) -> PathBuf {
    root.join(".devcraft").join("claude_usage.json")
}

pub fn load_cached(root: &Path) -> Option<UsageSnapshot> {
    let text = std::fs::read_to_string(cache_path(root)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Write the snapshot through a temp file and a rename, so a reader never
/// sees half a file.
pub fn save(root: &Path, snap: &UsageSnapshot) -> Result<(), String> {
    let path = cache_path(root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(snap).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

/// A manual reading from the usage page: the percent shown there, read at
/// `read_at`. It carries no reset time, so the week end falls back to
/// [`fallback_reset`] like any reading without one.
pub fn manual_snapshot(used_pct: f64, read_at: DateTime<Utc>) -> Option<UsageSnapshot> {
    if !used_pct.is_finite() || used_pct < 0.0 {
        return None;
    }
    Some(UsageSnapshot {
        captured_at: read_at,
        seven_day: Some(Limit {
            used_pct,
            resets_at: None,
        }),
        five_hour: None,
        source: Some(SOURCE_MANUAL.to_string()),
    })
}

/// Store a manual reading for the Claude week. A feed or pull reading newer
/// than `read_at` wins: the manual one is not written and `Ok(false)` comes
/// back. `Ok(true)` means the manual reading is on file. A later statusline
/// or pull reading replaces it as usual, because it is newer.
pub fn save_manual(root: &Path, used_pct: f64, read_at: DateTime<Utc>) -> Result<bool, String> {
    let snapshot = manual_snapshot(used_pct, read_at)
        .ok_or("used percent must be a number from 0 up")?;
    if let Some(old) = load_cached(root) {
        let old_is_manual = old.source.as_deref() == Some(SOURCE_MANUAL);
        if !old_is_manual && old.captured_at > read_at {
            return Ok(false);
        }
    }
    save(root, &snapshot)?;
    Ok(true)
}

/// Next Saturday 10:00 in `now`'s time zone, strictly after `now`.
pub fn fallback_reset<Tz: TimeZone>(now: DateTime<Tz>) -> DateTime<Utc> {
    let now_utc = now.with_timezone(&Utc);
    let today = now.date_naive();
    for offset in 0..=7 {
        let day = today + Duration::days(offset);
        if day.weekday() != FALLBACK_RESET_WEEKDAY {
            continue;
        }
        let Some(naive) = day.and_hms_opt(FALLBACK_RESET_HOUR, 0, 0) else {
            continue;
        };
        let Some(local) = naive.and_local_timezone(now.timezone()).earliest() else {
            continue;
        };
        let at = local.with_timezone(&Utc);
        if at > now_utc {
            return at;
        }
    }
    now_utc + Duration::seconds(WEEK_SECS)
}

/// Roll a week end forward in 7-day steps until it is after `now`.
fn roll_forward(end: DateTime<Utc>, now: DateTime<Utc>) -> DateTime<Utc> {
    if end > now {
        return end;
    }
    let behind = now.signed_duration_since(end).num_seconds();
    let steps = behind / WEEK_SECS + 1;
    end + Duration::seconds(steps * WEEK_SECS)
}

/// The pace for `now`. `fallback` is the week end to use when the reading
/// carries none (see [`fallback_reset`]).
pub fn pace(snap: Option<&UsageSnapshot>, now: DateTime<Utc>, fallback: DateTime<Utc>) -> Pace {
    let weekly = snap.and_then(|s| s.seven_day.as_ref());
    let feed_end = weekly.and_then(|limit| limit.resets_at);
    let reset_at = roll_forward(feed_end.unwrap_or(fallback), now);
    let week_start = reset_at - Duration::seconds(WEEK_SECS);
    let remaining_secs = reset_at.signed_duration_since(now).num_seconds().max(0);
    let elapsed_secs = (WEEK_SECS - remaining_secs).clamp(0, WEEK_SECS);
    let elapsed_pct = elapsed_secs as f64 / WEEK_SECS as f64 * 100.0;

    // A reading from before this week says nothing about this week.
    let current = snap.filter(|s| s.captured_at >= week_start);
    let reading = current.and_then(|s| s.seven_day.as_ref().map(|limit| (s, limit)));

    let mut out = Pace {
        week_start,
        reset_at,
        elapsed_pct,
        remaining_secs,
        used_pct: None,
        delta_pts: None,
        per_day_left_pct: None,
        runs_out_at: None,
        age_minutes: None,
        stale: false,
        source: None,
        from_feed: feed_end.is_some(),
        five_hour_pct: None,
        verdict: Verdict::TimeOnly,
    };
    let Some((snapshot, limit)) = reading else {
        return out;
    };

    out.source = snapshot.source.clone();
    let used = limit.used_pct;
    let age = now
        .signed_duration_since(snapshot.captured_at)
        .num_minutes()
        .max(0);
    let delta = used - elapsed_pct;
    let left = (100.0 - used).max(0.0);
    let days_left = remaining_secs as f64 / 86_400.0;

    out.used_pct = Some(used);
    out.delta_pts = Some(delta);
    out.per_day_left_pct = Some(if days_left >= 1.0 {
        left / days_left
    } else {
        left
    });
    out.age_minutes = Some(age);
    out.stale = age > STALE_AFTER_MINUTES;

    // Burn rate up to the moment of the reading, not up to now: a stale
    // reading must not look slower than it was.
    let burned_secs = snapshot
        .captured_at
        .signed_duration_since(week_start)
        .num_seconds();
    if used > 0.0 && used < 100.0 && burned_secs > 0 {
        let full_secs = burned_secs as f64 * 100.0 / used;
        if full_secs < WEEK_SECS as f64 {
            out.runs_out_at = Some(week_start + Duration::seconds(full_secs as i64));
        }
    }

    if !out.stale {
        out.five_hour_pct = snapshot
            .five_hour
            .as_ref()
            .filter(|five| five.resets_at.is_none_or(|at| at > now))
            .map(|five| five.used_pct);
    }

    out.verdict = if used >= 100.0 {
        Verdict::Out
    } else if delta > PACE_BAND_PTS {
        Verdict::Hot
    } else if delta < -PACE_BAND_PTS {
        Verdict::Cool
    } else {
        Verdict::OnPace
    };
    out
}

/// `3d 21h`, `5h 12m`, `42m`.
pub fn format_remaining(secs: i64) -> String {
    let secs = secs.max(0);
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3600;
    let minutes = (secs % 3600) / 60;
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    }
}

/// The verdict as words: `16 pts hot`, `on pace`, `12 pts under pace`,
/// `limit reached`.
pub fn verdict_text(p: &Pace) -> String {
    let pts = p.delta_pts.unwrap_or(0.0).abs().round() as i64;
    match p.verdict {
        Verdict::TimeOnly => "no usage reading".to_string(),
        Verdict::Out => "limit reached".to_string(),
        Verdict::Hot => format!("{pts} pts hot"),
        Verdict::Cool => format!("{pts} pts under pace"),
        Verdict::OnPace => "on pace".to_string(),
    }
}

/// One ASCII line for a status bar or a tile.
pub fn summary_line(p: &Pace) -> String {
    let left = format_remaining(p.remaining_secs);
    let elapsed = p.elapsed_pct.round() as i64;
    let Some(used) = p.used_pct else {
        return format!("Claude week {elapsed}% elapsed, {left} left (no usage reading)");
    };
    let used = used.round() as i64;
    let bound = if p.stale { ">=" } else { "" };
    let mut line = format!(
        "Claude week {bound}{used}% used / {elapsed}% elapsed, {}, {left} left",
        verdict_text(p)
    );
    if p.stale {
        let age = format_remaining(p.age_minutes.unwrap_or(0) * 60);
        line.push_str(&format!(" (reading {age} old)"));
    }
    if let Some(five) = p.five_hour_pct {
        line.push_str(&format!(", 5h {}%", five.round() as i64));
    }
    line
}

/// The statusline command: store the reading if there is one, then return
/// the line to print. Never fails: bad input or an unwritable folder still
/// yields a line, so the Claude Code status line does not break.
pub fn ingest_statusline(
    root: &Path,
    stdin: &str,
    now: DateTime<Utc>,
    fallback: DateTime<Utc>,
) -> String {
    // A UTF-8 byte order mark is not JSON. Windows PowerShell 5.1 prepends one
    // when it pipes a string to a program, which made a piped test reading
    // vanish; Claude Code itself sends none.
    let text = stdin.trim_start_matches('\u{feff}');
    let input: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let snapshot = match parse_statusline(&input, now) {
        Some(fresh) => {
            // A blob with only the 5-hour limit must not erase a weekly
            // reading that is still on file.
            if fresh.seven_day.is_none() {
                if let Some(old) = load_cached(root) {
                    return summary_line(&pace(Some(&old), now, fallback));
                }
            }
            // Best effort: the line is still right when the write fails.
            let _ = save(root, &fresh);
            Some(fresh)
        }
        None => load_cached(root),
    };
    summary_line(&pace(snapshot.as_ref(), now, fallback))
}

/// The pace right now, from the stored snapshot and the system clock.
pub fn pace_now(root: &Path) -> Pace {
    pace(
        load_cached(root).as_ref(),
        Utc::now(),
        fallback_reset(chrono::Local::now()),
    )
}

/// [`ingest_statusline`] against the system clock.
pub fn statusline_now(root: &Path, stdin: &str) -> String {
    ingest_statusline(
        root,
        stdin,
        Utc::now(),
        fallback_reset(chrono::Local::now()),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use chrono::FixedOffset;
    use serde_json::json;

    fn vienna(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(3600)
            .unwrap()
            .with_ymd_and_hms(y, mo, d, h, mi, 0)
            .unwrap()
    }

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        vienna(y, mo, d, h, mi).with_timezone(&Utc)
    }

    /// Tue 2026-12-01 12:34 Vienna; the week ends Sat 2026-12-05 10:00.
    fn now() -> DateTime<Utc> {
        utc(2026, 12, 1, 12, 34)
    }

    fn reset() -> DateTime<Utc> {
        utc(2026, 12, 5, 10, 0)
    }

    fn snap(used: f64, captured: DateTime<Utc>, resets: Option<DateTime<Utc>>) -> UsageSnapshot {
        UsageSnapshot {
            captured_at: captured,
            seven_day: Some(Limit {
                used_pct: used,
                resets_at: resets,
            }),
            five_hour: None,
            source: None,
        }
    }

    #[test]
    fn fallback_is_next_saturday_ten_local() {
        assert_eq!(fallback_reset(vienna(2026, 12, 1, 12, 34)), reset());
    }

    #[test]
    fn fallback_on_saturday_before_and_at_ten() {
        assert_eq!(fallback_reset(vienna(2026, 12, 5, 9, 59)), reset());
        // Exactly at the reset the next week has begun.
        assert_eq!(
            fallback_reset(vienna(2026, 12, 5, 10, 0)),
            utc(2026, 12, 12, 10, 0)
        );
    }

    #[test]
    fn time_only_without_a_reading() {
        let p = pace(None, now(), reset());
        assert_eq!(p.verdict, Verdict::TimeOnly);
        assert!(!p.from_feed);
        assert_eq!(p.week_start, utc(2026, 11, 28, 10, 0));
        // 74h34m of 168h.
        assert!((p.elapsed_pct - 44.385).abs() < 0.01);
        assert_eq!(format_remaining(p.remaining_secs), "3d 21h");
        assert_eq!(
            summary_line(&p),
            "Claude week 44% elapsed, 3d 21h left (no usage reading)"
        );
    }

    #[test]
    fn sixty_used_at_forty_four_elapsed_is_hot() {
        let s = snap(60.0, now(), Some(reset()));
        let p = pace(Some(&s), now(), reset());
        assert_eq!(p.verdict, Verdict::Hot);
        assert!(p.from_feed);
        assert!((p.delta_pts.unwrap() - 15.615).abs() < 0.01);
        // 40 points over 3.893 days.
        assert!((p.per_day_left_pct.unwrap() - 10.27).abs() < 0.01);
        // 74h34m * 100 / 60 = 124h16m40s after Sat 10:00 = Thu 14:16.
        assert_eq!(
            p.runs_out_at.unwrap(),
            utc(2026, 12, 3, 14, 16) + Duration::seconds(40)
        );
        assert_eq!(
            summary_line(&p),
            "Claude week 60% used / 44% elapsed, 16 pts hot, 3d 21h left"
        );
    }

    #[test]
    fn verdict_bands() {
        let at = |used: f64| pace(Some(&snap(used, now(), Some(reset()))), now(), reset()).verdict;
        assert_eq!(at(30.0), Verdict::Cool);
        assert_eq!(at(40.0), Verdict::OnPace);
        assert_eq!(at(49.0), Verdict::OnPace);
        assert_eq!(at(50.0), Verdict::Hot);
        assert_eq!(at(100.0), Verdict::Out);
        assert_eq!(at(140.0), Verdict::Out);
    }

    #[test]
    fn under_pace_never_projects_a_run_out() {
        let p = pace(Some(&snap(30.0, now(), Some(reset()))), now(), reset());
        assert_eq!(p.runs_out_at, None);
        assert_eq!(verdict_text(&p), "14 pts under pace");
    }

    #[test]
    fn zero_and_over_limit_do_not_divide_by_zero() {
        let zero = pace(Some(&snap(0.0, now(), Some(reset()))), now(), reset());
        assert_eq!(zero.runs_out_at, None);
        assert_eq!(zero.verdict, Verdict::Cool);
        let over = pace(Some(&snap(140.0, now(), Some(reset()))), now(), reset());
        assert_eq!(over.per_day_left_pct, Some(0.0));
        assert_eq!(over.runs_out_at, None);
        assert_eq!(verdict_text(&over), "limit reached");
    }

    #[test]
    fn old_reading_is_a_lower_bound() {
        let captured = now() - Duration::minutes(61);
        let p = pace(Some(&snap(60.0, captured, Some(reset()))), now(), reset());
        assert!(p.stale);
        assert_eq!(p.age_minutes, Some(61));
        assert_eq!(
            summary_line(&p),
            "Claude week >=60% used / 44% elapsed, 16 pts hot, 3d 21h left (reading 1h 1m old)"
        );
        let fresh = now() - Duration::minutes(60);
        assert!(!pace(Some(&snap(60.0, fresh, Some(reset()))), now(), reset()).stale);
    }

    #[test]
    fn reading_from_last_week_is_dropped_and_window_rolls() {
        // File written last Friday; its reset was Sat 2026-11-28 10:00.
        let last_reset = utc(2026, 11, 28, 10, 0);
        let s = snap(92.0, utc(2026, 11, 27, 18, 0), Some(last_reset));
        // The fallback is deliberately wrong here: the feed's reset wins.
        let p = pace(Some(&s), now(), utc(2026, 12, 6, 0, 0));
        assert_eq!(p.reset_at, reset());
        assert_eq!(p.verdict, Verdict::TimeOnly);
        assert_eq!(p.used_pct, None);
        assert!(p.from_feed);
    }

    #[test]
    fn reset_far_in_the_past_rolls_several_weeks() {
        let s = snap(10.0, utc(2026, 11, 1, 9, 0), Some(utc(2026, 11, 7, 10, 0)));
        assert_eq!(pace(Some(&s), now(), reset()).reset_at, reset());
    }

    #[test]
    fn last_day_budget_is_everything_left() {
        let late = utc(2026, 12, 5, 4, 0);
        let p = pace(Some(&snap(70.0, late, Some(reset()))), late, reset());
        assert_eq!(p.per_day_left_pct, Some(30.0));
        assert_eq!(format_remaining(p.remaining_secs), "6h 0m");
    }

    #[test]
    fn parses_epoch_seconds_and_rfc3339() {
        let epoch = reset().timestamp();
        let a = parse_statusline(
            &json!({"rate_limits": {
                "five_hour": {"used_percentage": 20, "resets_at": epoch - 3600},
                "seven_day": {"used_percentage": 22.5, "resets_at": epoch}
            }}),
            now(),
        )
        .unwrap();
        assert_eq!(a.seven_day.as_ref().unwrap().used_pct, 22.5);
        assert_eq!(a.seven_day.as_ref().unwrap().resets_at, Some(reset()));
        assert_eq!(a.five_hour.as_ref().unwrap().used_pct, 20.0);

        let b = parse_statusline(
            &json!({"rate_limits": {"seven_day": {
                "used_percentage": 81, "resets_at": "2026-12-05T10:00:00+01:00"
            }}}),
            now(),
        )
        .unwrap();
        assert_eq!(b.seven_day.unwrap().resets_at, Some(reset()));

        let ms = parse_statusline(
            &json!({"rate_limits": {"seven_day": {
                "used_percentage": 1, "resets_at": epoch * 1000
            }}}),
            now(),
        )
        .unwrap();
        assert_eq!(ms.seven_day.unwrap().resets_at, Some(reset()));
    }

    #[test]
    fn no_rate_limits_is_no_reading() {
        assert_eq!(parse_statusline(&json!({"model": {}}), now()), None);
        assert_eq!(parse_statusline(&json!({"rate_limits": null}), now()), None);
        assert_eq!(parse_statusline(&json!({"rate_limits": {}}), now()), None);
        assert_eq!(
            parse_statusline(
                &json!({"rate_limits": {"seven_day": {"used_percentage": "lots"}}}),
                now()
            ),
            None
        );
    }

    #[test]
    fn five_hour_shows_only_while_fresh_and_unexpired() {
        let mut s = snap(40.0, now(), Some(reset()));
        s.five_hour = Some(Limit {
            used_pct: 20.4,
            resets_at: Some(now() + Duration::hours(2)),
        });
        let p = pace(Some(&s), now(), reset());
        assert_eq!(p.five_hour_pct, Some(20.4));
        assert!(summary_line(&p).ends_with(", 5h 20%"));
        let later = now() + Duration::hours(3);
        assert_eq!(pace(Some(&s), later, reset()).five_hour_pct, None);
    }

    #[test]
    fn ingest_stores_then_keeps_the_reading() {
        let dir = tempdir("ingest");
        let blob = json!({"rate_limits": {"seven_day": {
            "used_percentage": 60, "resets_at": reset().timestamp()
        }}})
        .to_string();
        let line = ingest_statusline(&dir, &blob, now(), reset());
        assert_eq!(
            line,
            "Claude week 60% used / 44% elapsed, 16 pts hot, 3d 21h left"
        );
        assert_eq!(load_cached(&dir).unwrap().captured_at, now());
        assert!(!cache_path(&dir).with_extension("json.tmp").exists());

        // Session start: no rate_limits yet. The stored reading survives.
        let later = now() + Duration::minutes(10);
        let line = ingest_statusline(&dir, r#"{"model":{"display_name":"x"}}"#, later, reset());
        assert!(line.starts_with("Claude week 60% used"));
        assert_eq!(load_cached(&dir).unwrap().captured_at, now());

        // A blob with only the 5-hour limit does not erase the weekly one.
        let five = json!({"rate_limits": {"five_hour": {"used_percentage": 5}}}).to_string();
        ingest_statusline(&dir, &five, later, reset());
        assert!(load_cached(&dir).unwrap().seven_day.is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn ingest_ignores_a_byte_order_mark() {
        let dir = tempdir("bom");
        let blob = format!(
            "\u{feff}{}\r\n",
            json!({"rate_limits": {"seven_day": {
                "used_percentage": 60, "resets_at": reset().timestamp()
            }}})
        );
        let line = ingest_statusline(&dir, &blob, now(), reset());
        assert!(line.starts_with("Claude week 60% used"), "{line}");
        assert!(load_cached(&dir).is_some());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn ingest_survives_garbage_and_an_unwritable_root() {
        let dir = tempdir("garbage");
        for bad in ["", "not json", "[1,2", "null", "42"] {
            let line = ingest_statusline(&dir, bad, now(), reset());
            assert!(line.starts_with("Claude week 44% elapsed"), "{bad}: {line}");
        }
        assert!(!cache_path(&dir).exists());

        // `.devcraft` is a file, so the snapshot cannot be written.
        std::fs::write(dir.join(".devcraft"), "in the way").unwrap();
        let blob = json!({"rate_limits": {"seven_day": {"used_percentage": 60}}}).to_string();
        let line = ingest_statusline(&dir, &blob, now(), reset());
        assert!(line.starts_with("Claude week 60% used"));
        std::fs::remove_dir_all(&dir).ok();
    }

    fn tempdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "devcraft-usage-{tag}-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn manual_reading_is_marked_and_ages_as_a_lower_bound() {
        let dir = tempdir("manual");
        let read_at = now() - Duration::minutes(20);
        assert!(save_manual(&dir, 55.0, read_at).unwrap());
        let stored = load_cached(&dir).unwrap();
        assert_eq!(stored.source.as_deref(), Some(SOURCE_MANUAL));
        assert_eq!(stored.seven_day.as_ref().unwrap().used_pct, 55.0);
        // No reset time on a manual reading: the fallback week end applies.
        let p = pace(Some(&stored), now(), reset());
        assert_eq!(p.source.as_deref(), Some(SOURCE_MANUAL));
        assert_eq!(p.age_minutes, Some(20));
        assert!(!p.stale);
        assert!(!p.from_feed);
        // After 60 minutes the same reading is a lower bound.
        let later = now() + Duration::minutes(41);
        assert!(pace(Some(&stored), later, reset()).stale);
        // Bad input is refused, never stored.
        assert!(save_manual(&dir, f64::NAN, now()).is_err());
        assert!(save_manual(&dir, -1.0, now()).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn newer_feed_wins_over_an_older_manual_reading() {
        let dir = tempdir("manual-wins");
        let feed_at = now();
        save(&dir, &snap(60.0, feed_at, Some(reset()))).unwrap();
        // A manual reading from before the feed reading is refused.
        assert!(!save_manual(&dir, 30.0, feed_at - Duration::minutes(5)).unwrap());
        assert_eq!(load_cached(&dir).unwrap().seven_day.unwrap().used_pct, 60.0);
        // One read after the feed replaces it and carries the manual marker.
        assert!(save_manual(&dir, 70.0, feed_at + Duration::minutes(1)).unwrap());
        let stored = load_cached(&dir).unwrap();
        assert_eq!(stored.source.as_deref(), Some(SOURCE_MANUAL));
        assert_eq!(stored.seven_day.unwrap().used_pct, 70.0);
        // A statusline reading after the manual one wins again.
        let blob = json!({"rate_limits": {"seven_day": {
            "used_percentage": 75, "resets_at": reset().timestamp()
        }}})
        .to_string();
        ingest_statusline(&dir, &blob, feed_at + Duration::minutes(2), reset());
        let stored = load_cached(&dir).unwrap();
        assert_eq!(stored.source.as_deref(), Some(SOURCE_STATUSLINE));
        assert_eq!(stored.seven_day.unwrap().used_pct, 75.0);
        std::fs::remove_dir_all(&dir).ok();
    }
}
