---
created: 2026-11-29T18:10:00+01:00
agent: opencode
model: muse-spark
status: done
tags: [devcraft, rust, nav-ids]
pinned_head: 6444703
pinned_dirty: 1
---

# Week button opens Week again

## What's happening right now

Every rail entry carries its explicit view id, so clicking Week opens Week
wherever it sits in the rail. Fixed a shared-shell assumption (position =
view) instead of renumbering 20 views.

## Last concrete action

Commit `6444703` (`fix(nav): explicit view ids per rail entry, Week lands
on Week`), 1 file, verified: fmt clean, clippy `-D warnings` clean,
workspace 17 + 55 + 2 pass (new `nav_entries_carry_exact_view_ids` plus a
temp-dir race fix in the test helper).

## Next step

S4 live GitHub via `gh` (SPEC `docs/SPEC_ONBOARDING_KANBAN.md` section 4).
Claude's activity work already covers the GitHub page; coordinate, do not
duplicate.

## Blockers

None.

## Open items from earlier handovers

- Bare `HANDOVER.md` (legacy, read-only): S1/S2 entries landed earlier.
- `HANDOVER_2026-11-28_1647_opencode_kanban-s3.md`: S3 done.
- Reports + Checkouts + docs-sync handovers: done, no open items.
- Sister fix in the kit: `craft-biz/HANDOVER_2026-11-29_1805_opencode_nav-ids.md`.
  DevCraft needs no kit version bump (path dependency, same workspace build).

## Context the next agent needs

- Root cause: rail, quick row, and embedded list navigated by list index.
  Inserting Week second shifted every page by one (Week opened Graphs,
  Graphs opened Checkouts). `NavEntry::view(V_*)` on all 21 entries fixes it
  permanently; reordering the rail is safe now.
- Also fixed in passing: `today_app()` test helper used one pid-named temp
  dir across parallel tests and raced itself; it now appends an atomic
  counter. That flake was mine (third concurrent user), not legacy.
- To see it: close all devcraft windows first, then run `start.ps1` once.
  The launcher refuses to start a second window while the old build runs,
  and the installed Start Menu build predates Week.
