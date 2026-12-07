---
created: 2026-12-07T01:45:00+01:00
agent: claude
model: claude-opus-5-5
status: ready
tags: [devcraft, agents, phase1, opencode]
pinned_head: 5b5c9c1
pinned_dirty: 0
---

# Agents Phase 1 (OpenCode read-only) done; Phase 2 is next when asked

## What's happening right now

`docs/PLAN_AGENTS.md` Phase 1 is built and pushed to main (`27933f0`,
`af53034`), plus a midnight fix in graphs (`f4e0e6c`) and regenerated Today
goldens (`5b5c9c1`, CI had been red since `75ef646` changed the pinned root
label to `C:\fleet` without new PNGs).

## Last concrete action

- `agents::opencode`: sessions, transcript, windowed prose scan, stats,
  `resume_args`.
- `agents::oc_index`: DevCraft's own FTS5 trigram index of OpenCode prose in
  the cache folder (`%LOCALAPPDATA%\DevCraft\cache\opencode_search.db`, or
  `DEVCRAFT_CACHE_DIR`), incremental by `time_created`, 6 h rewrite tail,
  time budget per sync. Goliath: first build about 2 min over 6 CLI calls,
  184 MB, all-history search 0.15 to 0.25 s. A plain scan took 30 to 100+ s
  for rare terms (the 15 GB DB is I/O bound on the P3), which is why the
  index exists.
- Tools `devcraft_opencode_sessions`, `_session`, `_search`, `_stats`
  (`agents/tools.rs`; cockpit has three hooks). Manifest 74 tools.
- App: `opencode_ui.rs` (OpenCode tab: list, filters, drawer, search with
  build progress, 30-day strip, Resume / Copy id / Reveal) and a Today card
  "OpenCode this week".
- libsqlite3-sys at opt-level 3 in the dev profile.
- Local: clippy -D warnings clean, all workspace tests pass.

## Next step

Phase 2 (Antigravity and Claude readers) only when Sandra asks.

## Blockers

None.

## Open items

- Nobody has looked at the Agents page or the Today card on screen; the
  agent session on Goliath has no GPU for kittest PNGs. Open DevCraft once.
- Resume opens a console only on Windows; elsewhere it shows the command.
- Reveal goes through `devcraft_reveal`, which refuses folders outside the
  workspace root.
- `crates/devcraft-app/src/main.rs.bak_20261203_195620` (agy's backup,
  untracked) is still in the main checkout.
