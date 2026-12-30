# Working headless, Tailnet companion and troubleshooting

## CLI (`devcraft-mcp`) and MCP server

```powershell
# Workspace, port and tool audits
devcraft-mcp status
devcraft-mcp audit
devcraft-mcp ports
devcraft-mcp tool devcraft_doctor
devcraft-mcp tool devcraft_find --query craft
devcraft-mcp tool devcraft_recent --hours 24
devcraft-mcp tool devcraft_upstream
devcraft-mcp tool devcraft_github_activity --refresh true
devcraft-mcp tool devcraft_ci_failures --refresh true

# Todos & NSSM health
devcraft-mcp tool devcraft_todo_add --title "Cut release" --due today
devcraft-mcp tool devcraft_nssm_health --args name=speech-mcp

# Start MCP 2026-07-28 stdio server
devcraft-mcp --mcp
```

## Opt-in Tailnet iPad companion (`devcraft-mcp serve`)

Off by default. Run `devcraft-mcp serve` to expose your `todos.json` to iPad Safari and JSON clients on Tailnet port `11259` (token-gated).

## Troubleshooting

- **Black window for several minutes in a VirtualBox VM**: with VirtualBox 3D acceleration enabled (Mesa SVGA3D), the first render can take several minutes before drawing. Wait before killing the process.
- **`adn_search` fails mentioning `.writer.lock`**: the NSSM daemon is healthy, but a stray stdio `advanced-memory-mcp` process is holding the lock. Stop the stray stdio process and keep the NSSM daemon running.
- **`--screenshot` shows an empty board**: `--screenshot` captures after 10 frames before the background git scan completes; for a fully populated screenshot, open the window and wait for Refresh to finish.
- **Data locations**: workspace state lives in `{workspace}/.devcraft/` (`setup.json`, `claims.json`, `todos.json`, `ui.json`, `devcraft.db`); skin preference lives in `%LOCALAPPDATA%\devcraft\skin.json`.

## Keyboard shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl + K` | Open Command Palette |
| `Ctrl + J` | Toggle local Ollama Chat Dock |
| `Drag` / `Right-drag` / `Wheel` (Graphs) | Rotate / Pan / Zoom 3D fleet sky |
| `Double-click` (Graphs) | Reset 3D camera |
