# HANDOVER - devcraft release 0.10.0 - 2026-12-23 11:25 (claude)

## State

- v0.10.0 is published from `a4ec8df`: tag plus six assets, hashes checked. Details in `BUILD_LOG.md`.
- New since 0.9.0: the 3D night sky on the Graphs page (`sky_ui.rs`, `sky_map.rs`, `sky_tests.rs`).
- The copy installed on Goliath is still **0.5.0** (`%LOCALAPPDATA%\Programs\DevCraft`). Installing
  needs every `devcraft-mcp.exe` closed, so Claude, Cursor, OpenCode and Antigravity must be quit
  first. No agent session hosted by one of those can finish the install itself.

## Next

1. Sandra installs 0.10.0, then presses "Measure again" once on Graphs: an older measurement has no
   exact weekly numbers for the replay.
2. Try the sky by hand: turn, zoom, click, search, drift.
3. Retake `docs/screenshots/graphs.png`. It still shows the 0.9.0 sky. Check the picture for private
   repo names before it goes into the public repo.

## Traps

- `release.ps1` refuses to build while DevCraft runs from `target\release`. Set `CARGO_TARGET_DIR` to
  another folder, or close the window.
- `release.ps1` fails its MCP smoke on a UTF-8 console: see the v0.8.2 entry in `BUILD_LOG.md`.
- CI shows red when GitHub has no macOS runner. Look at the Windows and Ubuntu jobs.
- A push cancels the CI run that is still going for the commit before it.
