---
created: 2026-11-28T16:55:00+01:00
agent: opencode
model: muse-spark
status: done
tags: [devcraft, rust, reports-compact]
pinned_head: b684870
pinned_dirty: 1
---

# Reports page compact cards

## What's happening right now

The Reports page shows compact clickable cards instead of the wide table.
Click a card to open the report; missing reports toast instead.

## Last concrete action

Commit `b684870` (`feat(reports): compact cards, click-to-open, short
paths`), 1 file, verified: fmt clean, clippy `-D warnings` clean, workspace
45 + 2 + 13 pass (1 new: `report_paths_stay_compact`).

## Next step

S4 live GitHub via `gh` (SPEC `docs/SPEC_ONBOARDING_KANBAN.md` section 4).

## Blockers

None.

## Open items from earlier handovers

- Bare `HANDOVER.md` (legacy, read-only): S1/S2 entries already landed via
  earlier commits; S3 is recorded in
  `HANDOVER_2026-11-28_1647_opencode_kanban-s3.md`.
- `HANDOVER_2026-11-28_1647_opencode_kanban-s3.md`: nothing open; S4/S5/S6
  from the SPEC remain the queue.

## Context the next agent needs

- `view_reports` renders a `horizontal_wrapped` grid of `skins::skin_card`
  cards (250-300pt wide): title + state pill, age line, last-two-segments
  path (`short_path`). Clicking runs `devcraft_reveal` on present reports.
- The old wide table and the separate Open button are gone. `show_table` is
  still used by every other list page.
- Card click uses `egui::Id::unique` (0.37 deprecates `Id::new`); the
  deprecation is deny-level under `-D warnings`.
