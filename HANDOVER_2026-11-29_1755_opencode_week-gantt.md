---
created: 2026-11-29T17:55:00+01:00
agent: opencode
model: muse-spark
status: done
tags: [devcraft, rust, week-gantt]
pinned_head: fb5ff99
pinned_dirty: 1
---

# Week page: 7-day Gantt over dated todos

## What's happening right now

A new Week page shows open todos due in the next 7 days as milestones on a
shared Gantt widget. Dragging a diamond reschedules the todo, double-click
ticks it off, dateless todos wait in a backlog with per-day assignment, and a
quick-add row dates new todos straight onto the plan.

## Last concrete action

Commit `fb5ff99` (`feat(week): 7-day Gantt over dated todos with
drag-reschedule`), 7 files, verified: fmt clean, clippy `-D warnings` clean,
workspace 16 + 55 + 2 pass (week mapping, todo_set_due, model validation,
page count now 21).

## Next step

CI watchlist with board badges and Today KPI (per 2026-11-29 mail decision),
then the MailCraft surfacing design.

## Blockers

None.

## Open items from earlier handovers

- Bare `HANDOVER.md` (legacy, read-only): S1/S2 entries landed earlier.
- `HANDOVER_2026-11-28_1647_opencode_kanban-s3.md`: S3 done; S4 live GitHub
  landed separately via Claude (`HANDOVER_2026-11-29_1410_claude_github-activity.md`).
- Reports strip + Checkouts rename + docs sync handovers: done, no open items.

## Context the next agent needs

- New core module `crates/devcraft-core/src/week.rs`: `week_items` splits
  open todos into in-window chart rows (overdue clamped onto today) and a
  backlog; `row_id` is FNV-1a over the todo id. Pure and unit-tested.
- New tool `devcraft_todo_set_due` (+ `todos::set_due`); `--id/--due` CLI
  flags already existed.
- `GanttState` lives on `DevApp`; the model is rebuilt per frame, so drags
  and ticks refresh immediately. Widget types come from the kit re-export
  (`craft-biz_ui::gantt::egui_gantt`), using devcraft's own lockfile, so no
  cross-workspace type split; the palette mapping is local on purpose.
- Done todos are excluded from the chart (Today still owns completion).
- Intentionally no dependencies, no calendar import, no CalDAV: a planning
  view, not a calendar system.
