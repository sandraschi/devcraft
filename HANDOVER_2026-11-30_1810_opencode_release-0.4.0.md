---
created: 2026-11-30T18:10:00+01:00
agent: opencode
model: muse-spark
status: done
tags: [devcraft, rust, release-0.4.0]
pinned_head: e54edd2
pinned_dirty: 0
---

# v0.4.0 released

## What's happening right now

v0.4.0 is tagged and published on GitHub with installer, portable zip,
and .mcpb. Working tree clean, main in sync with origin.

## Last concrete action

Ran gates manually (fmt clean, clippy `-D warnings` clean, 55 + 2 + 17
tests, golden skipped), committed release docs (`2554585`), pushed,
ran `scripts/release.ps1 -SkipGates -Publish`: tag `v0.4.0` pushed,
GitHub release created with `devcraft.exe` (19.4 MB),
`devcraft-mcp.exe` (3.2 MB), `devcraft-0.4.0-setup.exe` (6.5 MB),
portable zip (8.9 MB), `devcraft-v0.4.0.mcpb` (1.2 MB, mcpb validate
passed), `SHA256SUMS.txt`. BUILD_LOG entry committed (`e54edd2`).

## Next step

CI watchlist with board KPI and red-badge cards (per 2026-11-29 pick),
then Mail section, then S5/S6 tail (HTML export, scheduled tasks).

## Blockers

None.

## Open items from earlier handovers

- Bare `HANDOVER.md` (legacy, read-only): S1/S2 entries landed earlier.
- S3 kanban, Reports rework, Checkouts rename, docs-sync, nav trio,
  hilltop, Week handovers: all done, no open items.
- Claude's `HANDOVER_2026-11-29_1410_claude_github-activity.md`: activity
  page shipped inside this release; its open mcpb-repack item is now
  closed by the fresh `devcraft-v0.4.0.mcpb` bundle.

## Context the next agent needs

- Release flow that works: gates by hand, commit, push, then
  `release.ps1 -SkipGates -Publish` (never `-Publish` on a dirty tree;
  `-SkipGates` is legitimate only because the gates just ran).
- CHANGELOG_LATEST.md must start with the version line or the publish
  phase refuses to run.
- The installed Start Menu build is still v0.3.1 until Sandra runs the new `devcraft-0.4.0-setup.exe`.
