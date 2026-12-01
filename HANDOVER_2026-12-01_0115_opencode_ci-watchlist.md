---
created: 2026-12-01T01:05:00+01:00
agent: opencode
model: muse-spark
status: done
tags: [devcraft, rust, ci-watchlist]
pinned_head: c171ed9
pinned_dirty: 0
---

# CI watchlist with red badges and Today KPI

## What's happening right now

`devcraft_ci_failures` is live: read-only `gh run list --status failure` per
watched repo, cached in `.devcraft/ci.json`, with a failing-runs section on
the GitHub page, a CI RED Today KPI, and `ci-red` tags on failing Checkouts
cards. Verified live against real GitHub data (5 failed devcraft runs
returned). All gates green: fmt clean, clippy `-D warnings` clean, 58 core +
18 app + 2 mcp tests pass (golden skipped, headless GPU).

## Last concrete action

Two commits on main: `39d8017` (backend: new `ci.rs` probe + cache, setup
`ci_watch` field, cockpit tool/getter/`cards()` flag) and `c171ed9` (app:
kick + pump, GitHub CI section with auto-refresh, Today KPI, card tags;
MCP `--ci-watch` passthrough; onboarding Setup field; COVERAGE + tests +
docs). Pre-existing work was already in the tree; this session deduplicated
one doubled KPI block and one doubled tag push, then verified everything
end to end.

## Next step

Mail section: read-only MailCraft surfacing with rules + safety filter,
then S5/S6 tail (HTML export, scheduled tasks) — per 2026-11-29 pick order.

## Blockers

None. `gh` auth present; no network calls in tests (fixture-based).

## Open items from earlier handovers

- Bare `HANDOVER.md` (legacy, read-only): S1/S2 entries landed earlier.
- All prior dated handovers stand; nothing reopened.
- No release cut for this: CHANGELOG has an `## Unreleased` CI entry for
  the next version bump.

## Context the next agent needs

- Watchlist lives in `setup.ci_watch` (`owner/repo` strings, default
  `["sandraschi/devcraft"]`); invalid entries (no `/`) are rejected by
  `devcraft_setup_set`, not silently dropped.
- `devcraft_ci_failures` with no `refresh` serves cache, collecting on
  first run; `refresh: true` forces `gh`. MCP CLI has no generic boolean
  flag, same as `devcraft_github_activity` — refresh only via MCP JSON.
- Board matching is by short repo name (`owner/name` -> `name`); digest
  `gh:` cards never get the badge.
- UI auto-refreshes when the snapshot is older than 24h; Today KPI links
  to the GitHub page; run URLs open via hyperlink.
