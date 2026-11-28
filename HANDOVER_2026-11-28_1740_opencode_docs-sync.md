---
created: 2026-11-28T17:40:00+01:00
agent: opencode
model: muse-spark
status: done
tags: [devcraft, rust, docs-sync]
pinned_head: eaf5c97
pinned_dirty: 1
---

# Docs sync for S1-S3 plus rename and Reports

## What's happening right now

README, HELP, PRD, and the tier plan now describe the setup store,
onboarding wizard, lane kanban, compact Reports, and the Checkouts name.
CHANGELOG left for release time, per the usual flow.

## Last concrete action

Commit `eaf5c97` (`docs: onboarding, kanban lanes, reports cards,
Checkouts name`), 4 files, verified: workspace 45 + 2 + 14 pass (HELP
parse test covers the rewritten tour and tool lists).

## Next step

S4 live GitHub via `gh` (SPEC `docs/SPEC_ONBOARDING_KANBAN.md` section 4).

## Blockers

None.

## Open items from earlier handovers

- Bare `HANDOVER.md` (legacy, read-only): S1/S2 entries landed earlier.
- `HANDOVER_2026-11-28_1647_opencode_kanban-s3.md`: S3 done; S4/S5/S6 open.
- `HANDOVER_2026-11-28_1655_opencode_reports-compact.md` and
  `HANDOVER_2026-11-28_1710_opencode_reports-strip.md`: Reports page done.
- `HANDOVER_2026-11-28_1725_opencode_checkouts-rename.md`: rename done.

## Context the next agent needs

-HELP tour is now 6 steps (setup wizard first); tool list, board module
note, setup module note, CLI flags sentence, CLI setup examples, and three
new tips (wizard, lane drag, reports click) are in.
- README matrix gained onboarding and Reports rows; the kanban row names
lanes, WIP caps, and batch release. Commands and Layout cover setup.
- PRD status line says code is past v0.3.1 and unreleased; done-when counts
are 45 + 14 + 2. The gh bullet now scopes `gh` to setup validation only.
- Deliberately untouched: `devcraft_board/move` tool names, `board.rs`,
mobile `/board` routes, PRD mechanism prose, CHANGELOG (release time).
