# Claude week Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show how far through the Claude week Sandra is next to how much of the weekly limit is used, with a pace verdict.

**Architecture:** Claude Code's statusline command (`devcraft-mcp statusline`) stores the `rate_limits` reading in `{workspace}/.devcraft/claude_usage.json`. A pure `usage` module in `devcraft-core` turns that reading and the clock into a `Pace`. The cockpit serves it as `devcraft_claude_usage`; the Today page draws it.

**Tech Stack:** Rust, chrono, serde_json, clap, egui 0.37 (craft-biz-ui kit).

**Spec:** `docs/SPEC_CLAUDE_WEEK.md`

## Global Constraints

- No new dependencies. No network call, no credential read, no listening port.
- Clippy denies `unwrap`, `expect`, `panic`, `todo`, `unimplemented` outside tests.
- ASCII punctuation only in code, docs and output (no em dash). LF line endings.
- Trunk only: commits go on `main`, no agent branches.
- Fallback reset: Saturday 10:00 local time. Stale after 60 minutes. Verdict bands: `out` >= 100 used, `hot` delta > +5, `cool` delta < -5, else `on pace`.
- Docs are added to, never removed (commit-msg hook enforces this).

## Review Focus

- `resets_at` arrives as epoch seconds (number) or as an RFC 3339 string: both parse.
- `rate_limits` missing or null (session start, API-key auth): the stored snapshot is kept, a line is still printed, exit code 0.
- `resets_at` already in the past (file from last week, PC was off): the window rolls forward and the old reading is dropped, not shown as current.
- `used_percentage` of 0 or above 100: no division by zero, bars clamp, verdict `out`.
- Garbage on stdin or an unwritable `.devcraft`: a line is printed and nothing panics, so the Claude Code status line never breaks.

---

### Task 1: Core `usage` module

**Files:**
- Create: `crates/devcraft-core/src/usage.rs`
- Modify: `crates/devcraft-core/src/lib.rs` (add `pub mod usage;`)

**Interfaces (produces):**
- `pub struct Limit { pub used_pct: f64, pub resets_at: Option<DateTime<Utc>> }`
- `pub struct UsageSnapshot { pub captured_at: DateTime<Utc>, pub seven_day: Option<Limit>, pub five_hour: Option<Limit> }`
- `pub fn parse_statusline(input: &Value, now: DateTime<Utc>) -> Option<UsageSnapshot>`
- `pub fn cache_path(root: &Path) -> PathBuf`, `pub fn load_cached(root: &Path) -> Option<UsageSnapshot>`, `pub fn save(root: &Path, snap: &UsageSnapshot) -> Result<(), String>`
- `pub fn fallback_reset<Tz: TimeZone>(now: DateTime<Tz>) -> DateTime<Utc>`
- `pub enum Verdict { TimeOnly, Cool, OnPace, Hot, Out }`
- `pub struct Pace { week_start, reset_at, elapsed_pct, remaining_secs, used_pct: Option<f64>, delta_pts: Option<f64>, per_day_left_pct: Option<f64>, runs_out_at: Option<DateTime<Utc>>, age_minutes: Option<i64>, stale: bool, from_feed: bool, five_hour_pct: Option<f64>, verdict }`
- `pub fn pace(snap: Option<&UsageSnapshot>, now: DateTime<Utc>, fallback: DateTime<Utc>) -> Pace`
- `pub fn summary_line(p: &Pace) -> String`
- `pub fn ingest_statusline(root: &Path, stdin: &str, now: DateTime<Utc>, fallback: DateTime<Utc>) -> String`

- [ ] Tests first (in-file `mod tests`): the spec example (60% used at 44.4% elapsed is hot by 15.6 points), both `resets_at` encodings, fallback reset on Tue 2026-12-01 12:34 +01:00 is Sat 2026-12-05 10:00 +01:00, fallback exactly at Saturday 10:00 gives the following Saturday, past `resets_at` rolls forward and drops the reading, stale after 61 minutes, 0% and 140% used, run-out moment only when before reset, ingest keeps the old snapshot when `rate_limits` is absent, ingest of garbage returns a line.
- [ ] Run `cargo test -p devcraft-core usage` and see them fail to compile.
- [ ] Implement, run again, all pass.
- [ ] `cargo fmt --all`, `cargo clippy -p devcraft-core --all-targets -- -D warnings`.

### Task 2: Cockpit tool and CLI feed

**Files:**
- Modify: `crates/devcraft-core/src/cockpit.rs` (dispatch arm, read-only list, `tool_specs`)
- Modify: `crates/devcraft-mcp/src/main.rs` (`Commands::Statusline`)
- Modify: `mcpb/manifest.json`, `HELP.md`, `README.md`, `docs/PRD.md`, `docs/TIERED_PLAN.md`, `CHANGELOG.md`

**Interfaces (consumes):** Task 1. **Produces:** tool `devcraft_claude_usage` (no arguments, read-only) returning `Pace` as JSON plus `"line"`; `devcraft-mcp statusline` reading stdin and printing `ingest_statusline`.

- [ ] Cockpit test: `call("devcraft_claude_usage")` on a temp root with a saved snapshot returns `used_pct` and a `line`; on an empty root returns `verdict: "time_only"`.
- [ ] Implement; `Statusline` must not start the tokio MCP loop and must exit 0 on any input.
- [ ] Manual check: pipe a sample JSON into `cargo run -p devcraft-mcp -- --root <tmp> statusline`, then run `tool devcraft_claude_usage`.
- [ ] Docs: add the tool, the statusline setup snippet for `~/.claude/settings.json`, and the three limits from the spec.

### Task 3: Today tile

**Files:**
- Modify: `crates/devcraft-app/src/main.rs` (Today page), golden snapshots under `crates/devcraft-app/tests/snapshots/`

**Interfaces (consumes):** `usage::load_cached`, `usage::pace`, `usage::fallback_reset`, `usage::summary_line`.

- [ ] A "Claude week" tile on Today: a time bar, a usage bar, the verdict line, the reading's age. It must wrap inside the available width (see the overflow note in the handover).
- [ ] Reload the snapshot file and recompute at most every 30 seconds (a few hundred bytes, read inline).
- [ ] The golden PNGs are stale (they predate the skin engine) and CI skips `today_golden_light_and_dark`; regenerating them is a separate decision for Sandra.
- [ ] `cargo run -p devcraft-app -- --smoke`.
