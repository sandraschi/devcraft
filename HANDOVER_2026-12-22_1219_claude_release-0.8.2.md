# HANDOVER - devcraft release 0.8.2 - 2026-12-22 12:19 (claude)

## State

- v0.8.2 is published from `a597b4e`: tag plus six assets, hashes checked. Details in `BUILD_LOG.md`.
- The copy installed on Goliath is still **0.5.0** (`%LOCALAPPDATA%\Programs\DevCraft`), not 0.8.1.
  Installing needs every `devcraft-mcp.exe` closed, so Claude, Cursor, OpenCode and Antigravity must
  be quit first. No agent session hosted by one of those can finish the install itself.

## Next (asked for by Sandra on 2026-12-22; 1 and 2 were built later the same day, see `git log`; 3 is `docs/SPEC_CRAFT_PAGES.md`)

1. Export button: PDF manual of a repo's docs, and a fleet spreadsheet.
2. Runway warning on Today.
3. Design for a Craft Apps page (installed storytold apps), with Calibre, Plex and Immich handed to
   MagpieCraft rather than rebuilt.

## Traps

- `release.ps1` fails its MCP smoke on a UTF-8 console: see the v0.8.2 entry in `BUILD_LOG.md`. The
  same script is vendored in other craft repos.
- Any new tool that writes state must be listed in `changes_state` in `cockpit.rs`.

## Not done on purpose

- The vendored `release.ps1` was not edited here; the fix belongs in
  `mcp-central-docs/templates/craft-app` first.
