# Handover: DevCraft 0.11.0 prepared, not published

- Date: 2026-12-29, written after midnight (Vienna clock)
- Agent: claude (Claude Opus 5.6, Claude Code on Goliath)
- Asked by Sandra in chat: "Prepare 0.11.0", then the light sidebar, "uninstall the 0.5.0", the question
  about full translation, and slow typing everywhere in Windows

## State

- `main` holds 0.11.0 locally: `54f0ee7`, `ceab696`, `5691aa7`, `f569d92` and the commit with this file.
  Nothing pushed, no tag, no release.
- `dist\` holds the 0.11.0 files built from `f569d92`. Hashes match, the setup contains the built programs.
- The installed 0.5.0 was removed with its own uninstaller. Settings were kept. Left in
  `%LOCALAPPDATA%\Programs\DevCraft`: `devcraft-mcp.exe` (in use by 19 AI client connections at the
  time) and three older `devcraft-mcp.exe.*old*` copies that no installer made.

## What changed

- Sidebar: the shared shell keeps a skin of its own when started with `--skin`. Its colours stayed on the
  sidebar while the page showed DevCraft's skin. `paint_skin` drops them, `--skin` now sets DevCraft's skin.
  Reproduced with a stored `DaylightStudio`. Sandra's own `ui.json` holds no such skin, so it is NOT proven
  that this is what Sandra saw.
- BUG-141, first half: C runtime linked in (`.cargo/config.toml`), guarded by a test in `devcraft-mcp`.

## Next step

1. Sandra decides whether to publish. Then `scripts/release.ps1 -SkipGates -Publish` (push first, set
   `[Console]::InputEncoding` to UTF-8 without a byte order mark), upload the manual (PDF and EPUB), switch
   the README manual links from v0.10.0 to v0.11.0, write the publish lines in `BUILD_LOG.md`.
2. Languages: `craft-gates.py i18n --app-root .` reports 124 problems. See `docs/gaps.md`.
3. BUG-141, second half: black console window beside the release build.

## Not checked

- The 0.11.0 setup has not been run, neither here nor in Windows Sandbox.
- No person has looked at the translations; no `docs/i18n.md` says so yet.
