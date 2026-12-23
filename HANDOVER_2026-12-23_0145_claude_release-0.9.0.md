# HANDOVER - devcraft release 0.9.0 - 2026-12-23 01:45 (claude)

## State

- v0.9.0 is published from `fc19f14`: tag plus six assets, hashes checked. Details in `BUILD_LOG.md`.
- The copy installed on Goliath is still **0.5.0** (`%LOCALAPPDATA%\Programs\DevCraft`). Installing
  needs every `devcraft-mcp.exe` closed, so Claude, Cursor, OpenCode and Antigravity must be quit
  first. No agent session hosted by one of those can finish the install itself.

## Next

1. Sandra installs 0.9.0 and looks at My Crafts, Storytold Apps and Media libraries on a real screen.
2. Retake `docs/screenshots`: they show 0.2.0, and the video, GIF and release sheet jobs use them.

## Traps

- `release.ps1` fails its MCP smoke on a UTF-8 console: see the v0.8.2 entry in `BUILD_LOG.md`. The
  same script is vendored in other craft repos.
- TextureCraft 2026-12 hangs in about 1 render of 14; `convert_jobs.rs` stops it and tries again.
- CI shows red when GitHub has no macOS runner. Look at the Windows and Ubuntu jobs.

## Not done on purpose

- No job for NoteCraft and MaterialCraft: reasons in `docs/SPEC_CRAFT_PAGES.md`.
- The vendored `release.ps1` was not edited here; the fix belongs in
  `mcp-central-docs/templates/craft-app` first.
