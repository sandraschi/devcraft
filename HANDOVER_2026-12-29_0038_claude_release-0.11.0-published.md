# Handover: DevCraft 0.11.0 published, not yet installed on Goliath

- Date: 2026-12-29, after midnight (Vienna clock)
- Agent: claude (Claude Opus 5.6, Claude Code on Goliath)
- Asked by Sandra in chat: "Test, then publish", "install 0.11.0 once the release is up"
- Follows `HANDOVER_2026-12-29_0030_claude_release-0.11.0-prepared.md`

## Done

- Tag and release `v0.11.0` from `27021a8`, eight files, manual (PDF and EPUB) included. All were downloaded
  again and match. README manual links point to 0.11.0.
- The published setup was run in Windows Sandbox without the Visual C++ runtime: installs, starts from the
  Start menu, stays open, uninstalls. The folder `.devcraft` with its database stays in the program folder
  when no repositories folder was chosen, because DevCraft puts its workspace there.

## Open

1. Install on Goliath. The setup stops with exit code 2 while any `devcraft-mcp.exe` runs, wherever the
   file lies, and 19 AI client connections (18 Claude, 1 Antigravity) still ran the one from 0.5.0.
   Nothing was closed. Sandra quits Claude and Antigravity, then runs `dist\devcraft-0.11.0-setup.exe`.
2. The default workspace of a fresh install should not be the program folder.
3. Languages and the console window: see `docs/gaps.md`.
