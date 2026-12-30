# Agents, Inventory, Memory and Claude Week

## Inventory & Agents (`Agents` rail group)

- **Inventory (`devcraft_inventory`, read-only)**: detects installed IDEs, terminal clients, coding-agent CLIs and LLM harnesses along `PATH` and standard installer folders (add extra paths via `DEVCRAFT_INVENTORY_DIRS`), and probes local LLM servers (`Ollama`, `llama-server`, `LM Studio`) over loopback. If a previously seen runtime goes missing, DevCraft shows a red badge and a recovery workflow.
- **Agents area**: inspect OpenCode, Antigravity, Claude and Cursor sessions, transcripts, token totals, MCP matrix drift and skills (mostly read-only, with 5 confirm-gated write actions for OpenCode sessions, skills and MCP server copying).
- **Runway**: tracks quota used, reset times and projected run-out across Claude, Antigravity (`agy usage --json` on request) and OpenCode.

## Claude Week (`Today` card & `devcraft-mcp statusline`)

Compares weekly Claude usage against elapsed week time:
- Wire `devcraft-mcp statusline` into `~/.claude/settings.json` (`statusLine.command`) to record local session readings into `{workspace}/.devcraft/claude_usage.json` with zero credentials or network calls.
- Opening **Today** or clicking **Refresh** (or `devcraft_claude_usage` with `pull=true`) can also pull live usage via the Claude Code sign-in; set `DEVCRAFT_NO_USAGE_PULL` to disable automatic pulls on open.

## Memory / ADN (`Memory` page)

Read-only connector to `advanced-memory-mcp` (`127.0.0.1:10732`, or set `DEVCRAFT_ADN_URL` to point at WikiCraft on `127.0.0.1:11261`). Never opens database files directly; includes quick dev-focus buttons (**Doctor**, **Recent 24h**, **Reveal**, **Focus**) and `adn_search`.

## Local Ollama Chat Dock (`Ctrl+J`)

Press `Ctrl+J` (or `Window -> Chat`) to query fleet status, stale claims, logs or port conflicts using a local Ollama model grounded in bundled skills (`devcraft-workflow`, `devcraft-sops`). Read-only tools run automatically; mutating tools always ask for inline confirmation.
