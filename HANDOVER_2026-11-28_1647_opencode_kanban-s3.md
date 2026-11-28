---
created: 2026-11-28T16:47:00+01:00
agent: opencode
model: muse-spark
status: done
tags: [devcraft, rust, kanban-s3]
pinned_head: d8f92c2
pinned_dirty: 1
---

# S3 kanban upgrade

## What's happening right now

Holder swimlanes, richer cards, WIP caps, and batch release are on `main`.
The board is a real kanban now; lanes drive claims and releases.

## Last concrete action

Commit `d8f92c2` (`feat(board): S3 kanban - holder lanes, rich cards, WIP
caps, batch release`), 3 files, verified: fmt clean, clippy `-D warnings`
clean, core 45 + mcp 2 + app 12 pass (3 new: lanes/meta mapping, lane-op
mapping, age labels). Lane drops run `devcraft_claim`/`devcraft_release`;
column moves keep the old `devcraft_move` rule path with the lane holder.

## Next step

S4 live GitHub via `gh` (SPEC `docs/SPEC_ONBOARDING_KANBAN.md` section 4).

## Blockers

None.

## Open items from earlier handovers

- Bare `HANDOVER.md` (legacy, read-only): its last "Next step" was S3, closed
  by `d8f92c2`. SPEC slices S4/S5/S6 remain open.
- `HANDOVER_2026-11-27_0105_unknown_backdrop-scoped-to-central-panel.md`:
  nothing open; the freeze toggle and regression test from that session are
  untouched by this change.

## Context the next agent needs

- `CardView` gained `age_hours`/`changes`; `cards()` and `cards_for_column()`
  populate them. `devcraft_board` JSON now carries both fields.
- Lane ids are `unclaimed`, `cursor`, `opencode`, `agy`, `claude`; child
  (`#`) and `gh:` cards are lane-immune by design in `lane_op()`.
- Keyboard nav and collapsible columns needed no code: kit defaults already
  on. WIP caps: Inbox 20, Active 3, Review 10.
- No new MCP tools in S3; `devcraft_move`/`devcraft_claim`/`devcraft_release`
  cover the new gestures. The `every_tool_has_a_place` coverage test is
  untouched and green.
