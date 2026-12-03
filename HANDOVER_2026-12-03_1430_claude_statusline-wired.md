---
created: 2026-12-03T14:30:00+01:00
agent: claude
model: claude-fable-5-2
status: waiting
tags: [devcraft, claude-week, goliath, install]
pinned_head: 6387102
pinned_dirty: 0
---

# Claude week feed wired on Goliath; first live reading still to come

## What's happening right now

Sandra asked for the v0.5.0 install and the status line wiring. Both are
done on Goliath. No repo code changed in this session.

## Last concrete action

- Downloaded `devcraft-0.5.0-setup.exe` from the v0.5.0 release, checked its
  SHA-256 against `SHA256SUMS.txt` (match), ran it with `/S`. Installed copy:
  `C:\Users\sandr\AppData\Local\Programs\DevCraft` (`devcraft.exe`,
  `devcraft-mcp.exe`, both 0.5.0). `devcraft-mcp --version` prints 0.5.0.
- Antigravity was running the installed `devcraft-mcp.exe --mcp` (PID 3708),
  so the old binary was renamed to `devcraft-mcp.exe.old-20261203` first; it
  keeps running until Antigravity restarts its MCP servers.
- Added `statusLine` to `C:\Users\sandr\.claude\settings.json`:
  `C:/Users/sandr/AppData/Local/Programs/DevCraft/devcraft-mcp.exe statusline`.
  No status line was set before. Backup beside it:
  `settings.json.bak-20261203-statusline`. The command was run by hand with
  empty stdin under cmd, Windows PowerShell and Git Bash from the home
  folder: each printed the time-only line, and the workspace root resolved
  to `D:\Dev\repos`.

## Next step

After the next message in a Claude Code session on Goliath, check that
`D:\Dev\repos\.devcraft\claude_usage.json` exists, that `resets_at` is
Saturday 10:00 Vienna time, and that the Today card agrees with `/usage`.
It did not exist 20 seconds after the settings change.

## Blockers

None. Waiting on a live Claude Code status line refresh.

## Open items

- Two stale files in the install folder: `devcraft-mcp.exe.old` (24 Nov)
  and `devcraft-mcp.exe.old-20261203`. Nothing was deleted.
- The Claude Desktop extension (`local.mcpb.sandra-schipal.devcraft`) is
  still the previous build; `devcraft-v0.5.0.mcpb` has to be installed
  through Claude Desktop.
- Windows services: DevCraft has `devcraft_service` (query one service by
  name through `sc.exe`), `devcraft_restart` (stop, start, check) and the
  Services page with one name box. There is no service list, no NSSM
  configuration read, no health test beyond the state, and no create, edit
  or remove. Sandra asked about this on 2026-12-03; nothing decided yet.
- Earlier handovers stand.
