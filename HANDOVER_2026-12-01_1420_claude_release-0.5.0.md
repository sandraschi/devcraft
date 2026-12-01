---
created: 2026-12-01T14:20:00+01:00
agent: claude
model: claude-fable-5-2
status: done
tags: [devcraft, rust, release, claude-week]
pinned_head: 8e2a623
pinned_dirty: 0
---

# v0.5.0 released; manifest, version and golden test repaired

## What's happening right now

v0.5.0 is published: https://github.com/sandraschi/devcraft/releases/tag/v0.5.0
(tag on `8e2a623`). It carries the Claude week card, the page width fixes,
the CI watchlist, and three repairs Sandra asked for after the previous
handover.

## Last concrete action

`scripts\release.ps1 -Publish` on Goliath, no skipped gates: fmt, clippy
`--all-features -D warnings`, 76 core + 22 app (1 ignored) + 4 mcp tests,
release build, cli and MCP smoke, NSIS installer, mcpb (validate passed),
tag pushed, six assets uploaded. Details in BUILD_LOG.md.

## What was repaired

- **Today golden test.** It could never pass: the page prints a temp
  folder name and wall-clock times, the harness used kit visuals instead
  of the skin, and the PNGs predated the skin engine. It now pins the skin,
  the root label, the Claude week reading and the UTC offset. The PNGs are
  Linux renders (Mesa software GL). CI runs the test on ubuntu-latest; it
  is `#[ignore]`d on Windows, where neither the runner nor the winops
  service session can create a wgpu device.
- **"Unreadable bar labels in the light theme" was my mistake.** The
  previous handover reported dark labels on dark cards. That was the test
  harness, which set kit light visuals without applying the skin. Through
  the real path (`SkinState::apply_to_ctx`) Daylight Studio renders dark
  text on white cards. No product change was needed.
- **mcpb manifest.** It named 43 tools (one twice); the server lists 63.
  The gap was 21 tools, not the 2 the previous handover said. Fixed, and
  two tests hold the manifest and the served list together.
- **Version.** `APP_VERSION` was the literal `0.2.1`; it is the workspace
  version now. AGENTS.md said 0.2.0.

## Next step

Wire the Claude week feed on Goliath (Sandra to say where `devcraft-mcp.exe`
should live for this, since Claude Code will call it on every status line
refresh): install 0.5.0, set `statusLine` in
`C:\Users\sandr\.claude\settings.json` (snippet in HELP.md), send one
message in a Claude Code session, compare the Today card with `/usage`.

## Blockers

None.

## Open items

- Live Claude Code feed not yet watched end to end (see Next step). The
  field names and units match the Claude Code statusline docs.
- The Claude Desktop extension (`local.mcpb.sandra-schipal.devcraft`) still
  runs the previous `devcraft-mcp.exe`; reinstall `devcraft-v0.5.0.mcpb` to
  get `devcraft_claude_usage` and the corrected tool list there.
- GitHub and LLM & Settings overflow below about 500 points wide
  (`widgets::kpi_row`, `widgets::empty_state` in craft-biz, the GitHub
  account row).
- On Today, the "Checkout columns" card does not fill its column while git
  status is still arriving (cosmetic).
- TIERED_PLAN: the CI watchlist box is left unticked for Sandra; opencode's
  handover reports it verified live.

## Context the next agent needs

- Windows PowerShell 5.1 prepends a UTF-8 BOM when piping a string to a
  native program. `ingest_statusline` strips it. When testing a stdin
  reader from PowerShell, redirect from a file written without a BOM.
- winops PowerShell calls time out at about 140 s through the device
  bridge. Long jobs (the release takes several minutes) go through
  `Start-Process` with the output redirected to `D:\Dev\repos\temp`, then
  short polling calls.
- The card prints its times through an explicit UTC offset
  (`claude_week_card(.., offset)`); the window passes the local one. A
  test that prints local time is not reproducible across machines.
