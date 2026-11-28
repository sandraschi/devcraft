---
created: 2026-11-28T17:25:00+01:00
agent: opencode
model: muse-spark
status: done
tags: [devcraft, rust, checkouts-rename]
pinned_head: 3800e31
pinned_dirty: 1
---

# Board page renamed to Checkouts

## What's happening right now

The Board page is now called Checkouts everywhere the user sees it: nav,
header, Fleet menu, Today KPI and chart section, welcome card, guide text,
README, HELP. Tool, module, and API names are unchanged on purpose.

## Last concrete action

Commit `3800e31` (`rename: Board page becomes Checkouts`), 4 files,
verified: fmt clean, clippy `-D warnings` clean, workspace 45 + 2 + 14 pass.

## Next step

S4 live GitHub via `gh` (SPEC `docs/SPEC_ONBOARDING_KANBAN.md` section 4).

## Blockers

None.

## Open items from earlier handovers

- Bare `HANDOVER.md` (legacy, read-only): S1/S2 entries landed earlier.
- `HANDOVER_2026-11-28_1647_opencode_kanban-s3.md`: S3 done; S4/S5/S6 open.
- `HANDOVER_2026-11-28_1655_opencode_reports-compact.md` and
  `HANDOVER_2026-11-28_1710_opencode_reports-strip.md`: Reports page done.

## Context the next agent needs

- New header subtitle states what the page shows: every checkout and
  worktree placed by git state, digest replies riding along in Inbox.
- Internal identifiers intentionally untouched: `V_BOARD`,
  `WelcomeAction::OpenBoard`, `devcraft_board`, `devcraft_move`,
  `crates/devcraft-core/src/board.rs`, mobile `/board` routes, PRD mechanism
  prose. Only user-visible strings were renamed.
- The page-list test (`nineteen_pages`) counts views, not names; the rename
  keeps all 20 views.
