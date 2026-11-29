---
created: 2026-11-29T17:40:00+01:00
agent: opencode
model: muse-spark
status: done
tags: [devcraft, rust, hilltop]
pinned_head: c90f3fc
pinned_dirty: 1
---

# Hilltop mode: auto-refresh on the setup timetable

## What's happening right now

DevCraft can sit on the second screen all day and keep itself fresh. The
digest timetable from onboarding drives an in-app auto-refresh; the status
bar shows `auto 120m` (or `manual refresh` when the timetable is 0).

## Last concrete action

Commit `c90f3fc` (`feat(hilltop): auto-refresh on setup timetable + status
readout`), 3 files, verified: fmt clean, clippy `-D warnings` clean,
workspace 45 + 2 + 15 pass (new hilltop timer test), plus a HELP tip.

## Next step

S4 live GitHub via `gh` (SPEC `docs/SPEC_ONBOARDING_KANBAN.md` section 4).
Claude's `devcraft_github_activity` (this-week-vs-last-week) already landed
on main; S4 should reuse it instead of building a second gh path.

## Blockers

None.

## Open items from earlier handovers

- Bare `HANDOVER.md` (legacy, read-only): S1/S2 entries landed earlier.
- `HANDOVER_2026-11-28_1647_opencode_kanban-s3.md`: S3 done.
- `HANDOVER_2026-11-28_1655_opencode_reports-compact.md` and
  `HANDOVER_2026-11-28_1710_opencode_reports-strip.md`: Reports page done.
- `HANDOVER_2026-11-28_1725_opencode_checkouts-rename.md`: rename done.
- `HANDOVER_2026-11-28_1740_opencode_docs-sync.md`: docs done.
- `HANDOVER_2026-11-29_1410_claude_github-activity.md`: read it before S4.
  Part of this turn's work is superseded notes: no second gh module.

## Context the next agent needs

- `auto_due`/`auto_wait` in `crates/devcraft-app/src/main.rs` are pure and
  tested; the pump hook kicks `kick_scan` when due and otherwise schedules a
  capped 60 s heartbeat repaint so the timer fires while the window is idle.
- `last_auto` starts at boot (the startup scan counts). Setup card saves and
  wizard finish re-sync `auto_mins` from the draft.
- No Windows scheduled tasks were created; S6 remains a separate slice.
  In-app refresh only re-scans git + reloads on the next manual refresh;
  digest file content itself still comes from the external morning job.
