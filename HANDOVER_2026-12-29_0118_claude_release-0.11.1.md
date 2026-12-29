# Handover: DevCraft 0.11.1 published, not yet installed on Goliath

- Date: 2026-12-29 (Vienna clock)
- Agent: claude (Claude Opus 5.6, Claude Code on Goliath)
- Asked by Sandra in chat: "Fix the console window", "Test, then publish"
- Follows `HANDOVER_2026-12-29_0038_claude_release-0.11.0-published.md`

## Done

- BUG-141, second half: the release build is a window program, and helper programs start through
  `devcraft_core::quiet::NoWindow`. The test `every_program_start_decides_about_its_window` reads the sources
  and fails on a start that does not say how it appears.
- Tag and release `v0.11.1` from `5283664`, eight files with the manual, downloaded again and matching.

## Open

1. Install on Goliath: quit Claude and Antigravity (tray, Quit), then run
   `dist\devcraft-0.11.1-setup.exe`. It refuses while any `devcraft-mcp.exe` runs.
2. The message box for a failed start has not been seen: two broken workspaces still opened normally.
3. `start.ps1 -Release` does not wait for the window any more, and `-Release -Smoke` cannot read the exit code
   of the app, because PowerShell does not wait for window programs. Debug, the default, is unchanged.
4. Languages and the default workspace: see `docs/gaps.md`.

## Worth knowing

- Lint for Linux before pushing: `cargo clippy` in WSL Ubuntu on a copy of the tree. The first 0.11.1 push
  failed on Linux with an import that only Windows used.
- In WSL the test `a_failure_with_details_is_an_error_and_stops_a_batch` fails, because WSL can start the
  Windows `powershell.exe`. On GitHub it passes.
