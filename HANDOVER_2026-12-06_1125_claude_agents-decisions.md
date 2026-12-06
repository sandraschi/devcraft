---
created: 2026-12-06T11:25:00+01:00
agent: claude
model: claude-opus-5-5
status: ready
tags: [devcraft, agents, plan, opencode]
pinned_head: ea6b475
pinned_dirty: 0
---

# Agents plan: decisions in, opencode facts re-verified; Phase 0 can start

## What's happening right now

`docs/PLAN_AGENTS.md` is decided except D4 (write actions, decided at the
start of Phase 4). Nothing is built.

## Last concrete action

- Sandra accepted the recommendations: D1 rusqlite 0.43 bundled, D2 one
  Agents rail entry with tabs, D3 Cursor tab local only, D5 Python servers
  stay. Recorded in the plan.
- scoop opencode2 upgraded 2.2.5 -> 2.4.5; Task 0.1b done (schema columns
  unchanged, new `blob_v2` table, one new migration).
- opencode-cli-mcp depot fixed for the 2.x tables (`aa99966` in that repo):
  `depot.iter_entries` / `snapshot_files` show how 2.x stores text, tools
  and changed files; search reached 0.4 s for 10 hits on the real 15 GB DB.

## Next step

Phase 0, Task 0.2: add rusqlite, `agents` module skeleton with paths and the
read-only store with the credential deny list; Task 0.3 page shell
(`V_AGENTS = 21`, `V_LUNCH = 22`, `VIEWS = 22`).

## Blockers

None for Phases 0 to 3.

## Open items

- The OpenCode desktop app's bundled background service is still 2.4.3 and
  now runs against a database migrated by 2.4.5. Updating the desktop app
  is Sandra's call; it was not touched.
- `crates/devcraft-app/src/main.rs.bak_20261203_195620` (agy's backup,
  untracked) still there.
- Earlier handovers stand.
