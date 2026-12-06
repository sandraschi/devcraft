---
created: 2026-12-06T11:00:00+01:00
agent: claude
model: claude-opus-5-5
status: waiting
tags: [devcraft, agents, plan, opencode]
pinned_head: a70571c
pinned_dirty: 0
---

# Agents area planned and reassessed; waiting on Sandra's decisions

## What's happening right now

Sandra decided (2026-12-05) that the agent views for OpenCode, Antigravity,
Claude and Cursor go into DevCraft as an Agents area, not a separate
idecraft. `docs/PLAN_AGENTS.md` is the plan. It was reassessed this morning
and corrected; nothing is built.

## Last concrete action

- 2026-12-05: wrote and pushed `docs/PLAN_AGENTS.md` (`6e8bb26`).
- 2026-12-05: committed agy's uncommitted work from 2026-12-03 (`a70571c`):
  workspace clippy lints now applied in all three crates, clippy.toml for
  tests, unused core deps dropped (databasecraft-store, thiserror, tokio),
  Lunch-aware nav assert. clippy clean, 134 tests passed, CI green.
  agy had also deleted 11 handovers from 27-30 Nov; restored, because
  HANDOVER_STANDARD v2.0 rule 6 forbids pruning by agents.
- 2026-12-06: reassessment, see the section at the end of the plan. Fixed:
  view numbering (Agents 21, Lunch 22, VIEWS 22), rail count, DevCraft's
  existing network use (Lunch curl), secret masking for MCP configs via
  `nssm::masked_env`. Added Task 0.1b (re-verify opencode facts after an
  upgrade).

## Next step

Sandra answers D1 to D5 in the plan (rusqlite bundled, one Agents rail entry,
Cursor cloud out, which Phase 4 write actions, Python servers kept). Then
Phase 0.

## Blockers

- Decisions D1 to D5.
- opencode on Goliath is 2.2.5 (2026-11-07); upstream 2.4.5 (2026-12-04).
  Upgrading is Sandra's call (it is her main coding tool). If upgraded,
  do Task 0.1b first.

## Open items

- opencode-cli-mcp (separate repo): its depot reads the v1 tables
  `session` / `message` / `part`, frozen since 2026-11-17 when opencode
  moved to `session_v2` / `session_message` / `session_part`. Search,
  stats, export, RAG index and the offline rename/archive/delete are stale
  or write to dead tables. Not fixed.
- `crates/devcraft-app/src/main.rs.bak_20261203_195620` (agy's backup,
  untracked) is still there; not deleted.
