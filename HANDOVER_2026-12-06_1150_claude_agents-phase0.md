---
created: 2026-12-06T11:50:00+01:00
agent: claude
model: claude-opus-5-5
status: ready
tags: [devcraft, agents, phase0]
pinned_head: ac8302e
pinned_dirty: 0
---

# Agents Phase 0 done; Phase 1 (OpenCode read-only) is next

## What's happening right now

`docs/PLAN_AGENTS.md` Phase 0 is built and pushed (`ac8302e`), CI green on
Ubuntu and Windows.

## Last concrete action

- `devcraft-core::agents::paths` (home-based paths, env overrides, presence
  check) and `agents::store` (read-only open, credential-table and `*`
  refusal), rusqlite 0.43 bundled with FTS5.
- Agents page shell: view 21, Lunch moved to 22, `VIEWS = 22`; six tabs that
  list their sources and name the phase that fills them.
- 145 tests pass; clippy -D warnings and fmt clean; smoke exit 0.

## Next step

Phase 1, Task 1.1: `agents::opencode` reader over `session_v2`,
`session_message`, `session_part` through `store::prepare`. Port the logic of
opencode-cli-mcp `depot.iter_entries` / `snapshot_files` / `search_transcripts`
(prose-only hits via `json_each`, widening time windows). Fixture DB with
frozen v1 rows and a credential table, as in opencode-cli-mcp
`tests/test_depot_v2.py`.

## Blockers

None.

## Open items

- The Agents page has not been looked at by eye: the PNG dump in
  `pages_fit_their_width` needs a GPU device, which the winops session on
  Goliath lacks. Someone should open DevCraft and check the page once.
- `crates/devcraft-app/src/main.rs.bak_20261203_195620` (agy's backup,
  untracked) still there.
