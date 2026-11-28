# SPEC: DevCraft kanban upgrade + first-run onboarding + live GitHub + auto scans

Status: draft 2026-11-28. Decisions locked with Sandra 2026-11-28:
kanban = kit features on + richer cards + batch ops; gh = live queries now;
auto scans = real Windows scheduled tasks.

## 1. Goal

A first-time user opens DevCraft and is asked the two questions that matter
(where are the repos, what is the gh account), then ticks functionality
checkboxes. The board becomes a real kanban (lanes, keyboard, collapse, WIP,
rich cards, batch ops). The GitHub page goes live via `gh`. Timetabled scans
write real scheduled tasks that refresh the scan and drop prettified HTML.

## 2. Slices (ship in order, each gated separately)

- **S1 - Setup store (foundation).** `crates/devcraft-core/src/setup.rs`:
  `Setup` struct persisted to `{workspace}/.devcraft/setup.json`.
  Fields: `gh_account`, seven scan flags
  (git, digest, docker, upstream, ports, telemetry, adn),
  `sched_digest_mins` / `sched_html_mins` (0 = off),
  `staleness_hours` (default 26).
  Tools: `devcraft_setup_get` (read-only, returns defaults + `present`),
  `devcraft_setup_set` (per-field args, validates root and gh account).
  Tests: roundtrip in temp dir, defaults, unknown-field tolerance.
- **S2 - Onboarding wizard + settings.** New `onboard.rs` UI state in
  `devcraft-app`: shown on first run (no `setup.json`), three steps
  (repos root with Detect + validate; gh account with Validate via
  `gh api user`; functionality checkboxes incl. timetables).
  Finish writes `setup.json`. A Setup card on the settings page re-edits
  everything. Welcome screen stays for later runs.
- **S3 - Kanban upgrade.** Lanes per holder (+ Unclaimed), `.keyboard(true)`
  (already default-on, verify), collapsible columns (kit-native, keep),
  WIP limits on Inbox (cap 20?) and Review (cap 10?) plus existing Active(3),
  richer `to_card` (next-step in meta, age pill, task key tag, dirty-count
  badge), batch bar (release-all-visible, snooze-visible).
  `devcraft_move` already handles lane moves (holder arg); lane drag maps to
  claim/release.
- **S4 - Live GitHub.** New `crates/devcraft-core/src/github.rs` (read-only):
  `gh pr list --search`, `gh issue list`, `gh api notifications`? Keep to
  `pr list` + `issue list` with `--limit`, 15 s timeout, run off the UI thread
  like the git scan, cached with timestamp, digest file as offline fallback.
  Tool: `devcraft_github_live`. GitHub page gains a Live section with age note.
  Never writes (no comment/merge/close).
- **S5 - HTML export.** New `export.rs`: self-contained Today + Board HTML
  (inline CSS, no external assets) to `{workspace}/.devcraft/exports/`,
  opened via `devcraft_reveal`. Tool: `devcraft_export_html {page}`.
  Shared renderer used by S6 (scheduled export writes the same files).
- **S6 - Scheduler.** New `schedule.rs`: install/list/remove Windows tasks
  (`schtasks /Create` running
  `devcraft-mcp tool devcraft_refresh` / `devcraft_export_html`),
  names `DevCraft-Refresh` and `DevCraft-Export`, intervals from
  `sched_digest_mins` / `sched_html_mins`. Tools:
  `devcraft_schedule_list/install/remove`. Tasks page shows owned tasks.
  Confirm-gated like sandbox/build (writes to the OS scheduler).

## 3. Data model (`setup.json`, versioned, unknown-field tolerant)

```json
{
  "version": 1,
  "gh_account": "sandraschi",
  "scans": {"git": true, "digest": true, "docker": true, "upstream": true,
            "ports": true, "telemetry": false, "adn": true},
  "sched_digest_mins": 120,
  "sched_html_mins": 0,
  "staleness_hours": 26
}
```

Workspace root is NOT stored here (it is where the file lives). Machine-level
fallbacks stay in `%LOCALAPPDATA%\devcraft\` as today.

## 4. gh usage (new surface, read-only)

- Validate: `gh api user --jq .login` (10 s timeout), compare to typed handle.
- Live page: `gh pr list --limit 30 --json number,title,author,updatedAt,...`,
  `gh issue list --limit 30 ...`. No scopes beyond read. Offline or
  rate-limited: show digest rows with a stale note, never blank the page.

## 5. Test plan per slice

S1: roundtrip/defaults/validation unit tests. S2: wizard state machine test
(steps advance only when valid) + goldens unchanged. S3: rule tests for lane
moves (claim/release mapping). S4: recorded `gh` JSON fixtures, never live
network. S5: export writes valid file, contains repo names. S6: dry-run task
XML rendering test (no real `schtasks` writes in tests).

## 6. Non-goals (still deliberately not done)

TaskCraft create/edit, `gh` writes, fetch/merge/push, funnel/exposed ports,
model calls for analysis, touching `_upstream`.
