# Getting started

This chapter takes you from installing DevCraft to scanning your workspace, triaging checkouts and opening a repo with a claim in your IDE.

## Install DevCraft

- **Scripted install on Windows (recommended)**:
  ```powershell
  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\install-craft.ps1
  ```
  Installs the desktop window (`devcraft.exe`) and CLI/MCP binary (`devcraft-mcp.exe`). Add `-RegisterClients` to register MCP with installed IDEs (`-Clients cursor,claude-desktop` narrows the list) or `-Mcpb` for Claude Desktop.
- **No silent open ports**: DevCraft calls `devcraft-core` in-process and keeps MCP on `stdio`. Nothing listens on a TCP port unless you explicitly enable `devcraft-mcp serve` (Tailnet), `--http`, or `--control`.

## 5-minute first-run tour

1. **Complete the setup wizard**: on a fresh workspace, confirm your repos folder (`DEVCRAFT_ROOT`), validate your GitHub handle against `gh auth`, and choose which scans and timetables run. Answers save to `{workspace}/.devcraft/setup.json` and can be edited anytime on **LLM & Settings**.
2. **Inspect Today**: **Today** opens immediately from the morning digest (`mcp-central-docs/operations/fleet-status.md`) and flags digests older than the stale threshold.
3. **Refresh the fleet**: click **Refresh** in the top bar (or `File -> Refresh fleet`) to scan all sibling repos on a background thread (branches, dirty/untracked counts, ahead/behind, `.git/index.lock`, worktrees and `HANDOVER.md`).
4. **Claim & open a checkout**: open **Checkouts**, click a card to open its drawer, and click **Open** for Cursor, OpenCode, Antigravity or Claude. DevCraft records the claim in `.devcraft/claims.json` and launches the editor.
5. **Open the Fleet Copilot (`Ctrl+J`)**: press `Ctrl+J` (or `Window -> Chat`) to open the right-hand Ollama chat dock, or press `Ctrl+K` for the Command Palette.
