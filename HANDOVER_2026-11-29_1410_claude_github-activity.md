---
created: 2026-11-29T14:10:00+01:00
agent: claude
model: claude-opus-5-5
status: done
tags: [devcraft, rust, github, gh]
---

# GitHub page: this week vs last week

## What's happening right now

The GitHub page has a new section above the digest queues: two rolling 7-day
windows (never calendar weeks) read with `gh api graphql`, read only. KPIs with
change (commits, new repos, releases, stars, forks, followers; issues and PRs
opened, closed, merged), contributions per day, commits by repo (top 12),
releases in both windows, and a follower line.

## Last concrete action

`crates/devcraft-core/src/activity.rs` (collector plus pure tally and merge
functions, 5 tests), cockpit wiring and tool `devcraft_github_activity`
(`refresh=true` reads GitHub, otherwise the cached snapshot), app section on a
background thread (Refresh button, automatic once when the snapshot is 20 h old
or missing). Verified: core 50, mcp 2, app 14 pass; clippy clean; a real run
against sandraschi (420 repos, about 30 s) wrote the cache. Release
`devcraft.exe` and `devcraft-mcp.exe` copied into the install folder.

## Next step

Repack the Claude Desktop extension (`mcpb`) so its bundled `devcraft-mcp.exe`
carries the new tool too; it still runs the 2026-11-26 build.

## Blockers

None from this change. CI on main was already failing before it (last three
runs on 2026-11-28); not investigated here.

## Context the next agent needs

- `tests::today_golden_light_and_dark` failed locally with a wgpu
  `RequestDeviceError(Device(Lost))`; it was skipped for this run. GPU state on
  Goliath, not this change.
- Follower history was seeded with two real snapshots from the claude.ai
  dashboard (2026-11-22: 55, 2026-11-28: 57).
- Stars are read 40 newest per repo, forks 20; the snapshot `notes` say when a
  repo hits that cap.
- The page header no longer says the page does not call gh. The `digest`
  module still does not. The PRD gh bullet (setup validation only) is now out
  of date and was left for Sandra to reword.
- Workspace crates have no `[lints] workspace = true`, so the
  `unwrap_used`/`panic` denies in the root Cargo.toml are not enforced (cargo
  warns about it). Not changed here.
