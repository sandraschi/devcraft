# DevCraft

![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)
![Rust 1.90+](https://img.shields.io/badge/rust-1.90%2B-orange?logo=rust)
![MCP stdio](https://img.shields.io/badge/MCP-stdio-purple)
![ArtCraft harness](https://img.shields.io/badge/ArtCraft-harness-green)

> **User Guide & Owner's Manual**: Start with the task-oriented [**User Guide**](docs/guide/index.md), or download the offline [**EPUB 3 e-book**](https://github.com/sandraschi/devcraft/releases/download/v0.11.1/devcraft-manual-v0.11.1.epub) (Apple Books, Kindle, Kobo, Calibre) or [**Print-Ready A5 PDF**](https://github.com/sandraschi/devcraft/releases/download/v0.11.1/devcraft-manual-v0.11.1.pdf) ([source files](docs/booklet/)).

## Install

Tell Cursor, Claude, Antigravity, or OpenCode: **Install DevCraft from `https://github.com/sandraschi/devcraft`**

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\install-craft.ps1
```

Installs the Windows app and the CLI (Start Menu shortcut, CLI on the user PATH). `-RegisterClients` also registers the MCP exe with the IDEs that are installed. `-Clients cursor,claude-desktop` limits that list. `-Mcpb` installs the Claude Desktop extension bundle.

## Window

![Today](docs/screenshots/today.png)

Today is the morning digest. The checkouts and the reports are already on disk.

![Graphs](docs/screenshots/graphs.png)

Graphs is the night sky of the fleet. A circle is a checkout. Size is commits over 26 weeks. Since 0.10.0 the sky is 3D: drag to turn, wheel to zoom, click a checkout for its details, search to fly to one, and replay the 26 weeks.

![Checkouts](docs/screenshots/board.png)

Checkouts is every checkout and worktree placed by git state. Click a bar to open that column. Two cards are blanked in this picture.

![My Crafts](docs/screenshots/my-crafts.png)

My Crafts is our own craft apps, with a tab per domain.

![Storytold Apps](docs/screenshots/storytold-apps.png)

Storytold Apps is the installed craft apps, each with the jobs it can do on a checkout.

Local fleet cockpit for one person and four IDEs: Cursor, OpenCode, Antigravity, and Claude.

Status: **v0.11.1**. The window is the craft shell. It calls `devcraft-core` in-process. MCP stays on stdio by default. Nothing listens on a port unless you turn it on: the `devcraft-mcp serve` Tailnet companion, MCP over HTTP (`--http`) and control of the window by AI clients (`--control`); the last two answer on this PC only.

CraftDeck installs apps. This checkout is the view of the fleet. TaskCraft keeps issues.

## Pages

Today, Week, Graphs, Checkouts, Git, GitHub, Docker, Reports, My Crafts, Storytold Apps, Upstream, Claims, Ports, Time machine, Sandbox, Services, Tasks, Logs, Telemetry, Workflows, Memory, LLM & Settings.

Window > Chat opens the right-hand dock. The prompt is the bundled skills. Graphs measures commits, source lines, languages, and tags. Workflows checks craft-app freshness and queues SOP requests. Memory probes the advanced-memory daemon (read-only, port 10732) and hosts the dev-focus tools: focus, find, recent, reveal, doctor.

Upstream is the Storytold clones in `_upstream`: commits and the diff from the last 24 hours, the newest tag, and the changelog tail. It does not fetch.

Today draws the morning digest (`mcp-central-docs/operations/fleet-status.md`) as a luminous DJCraft-inspired KPI deck, hero console strip, charts, and tables as soon as the window opens. Git status and Docker fill in behind that. Claims, pins, snoozes, and personal todos are stored in `{workspace}/.devcraft`.

Today's dashboard cards fold: click a card title to collapse it, or use Collapse all and Expand all. What is folded is remembered in `{workspace}/.devcraft/ui.json`. The Todos card (formerly "You") is a plain todo list: a title, an optional day (today, tomorrow, in a week, a date or none) and an optional note, with Done and Move per item. It has no calendar and no notes page.

Inventory (rail group Agents) lists every IDE and editor, terminal client, coding-agent CLI and LLM harness found on this machine (Cursor, VS Code, Windsurf, Antigravity, Zed, Claude Code, OpenCode, Codex, Copilot CLI, Droid, Cline, Qwen Code, Gemini CLI, Aider, Goose, dsh, Pi, Oh My Pi, Hermes Agent, OpenClaw and more), with path and, on request, version. It also probes the local LLM runtimes (Ollama, llama-server, LM Studio) over loopback. A runtime that was answering and has gone missing gets a red rail badge, a plain explanation and a recovery workflow; see HELP.md, "llama-server went missing". Detection looks along PATH and the usual npm, Bun, uv, cargo, scoop and installer folders; set `DEVCRAFT_INVENTORY_DIRS` for anything elsewhere. Read only: nothing is started or changed.

## Skins & Visuals

DevCraft includes a DJCraft-inspired skin engine (`crates/devcraft-app/src/skins.rs`) with 9 curated palettes (**Battle Console**, **Cockpit Dark**, **Club Midnight**, **Carbon Deck**, **Shocking Pink Club**, **Synthwave Outrun**, **Star Trek LCARS**, **Baroque Velvet & Gold**, and high-contrast **Daylight Studio**), 5 card frame decorations (**Bold Drop Shadow**, **Neon Outer Glow**, **LCARS Starfleet Bracket**, **Baroque Double Frame**, **Clean Flat**), and 6 animated background backdrops (**Sparkle Club**, **Starfield Warp**, **Baroque Damask**, **Carbon Weave**, **Brushed Metal**, **Solid**). Switch live from the top bar (`Skin` cycler + Sun/Moon toggle) or **LLM & Settings** (palette, frame, backdrop, intensity).

## Feature Matrix

| Area | Status | Notes |
|---|---|---|
| Morning digest, Today console, luminous KPIs & charts | Implemented | Reads `fleet-status.md` immediately; flags digests >26h |
| GitHub activity, this week vs last week (KPIs, daily bars, repos, releases, follower trend) | Implemented | GitHub page; `gh api graphql`, read only; Refresh button or once a day; `devcraft_github_activity` tool |
| NSSM services: list, test, start/stop/restart, create, edit, remove | Implemented | Services page + six `devcraft_nssm_*` tools; reading needs no admin, changes show one UAC prompt each; list and test verified on Goliath, the elevated changes not yet run live |
| Lunch page (QoL, optional): today's set lunch menus | Implemented | `devcraft_lunch`; Gasthaus Orlik parsed from its text page, The Golden Harp sheet shown as a picture; off by default |
| Blogs page (QoL, optional): morning reading from AI-blogger feeds | Implemented | `devcraft_blogs`; SQLite tables `blog_sources`/`blog_posts`, 8 verified suggestions, Today "Morning reading" card with blogger filter; off by default |
| Inventory page: installed IDEs, terminal clients, coding-agent CLIs, LLM harnesses; local runtime health (Ollama, llama-server, LM Studio) with a recovery workflow when one goes missing | Implemented | `devcraft_inventory` (read only); detection and loopback probes unit-tested; not yet looked at on screen |
| Collapsible dashboard cards and the Todos card (due picker, note, Move) | Implemented | State in `.devcraft/ui.json`; not yet looked at on screen |
| Claude week: weekly limit used against week elapsed, pace verdict | Implemented | Today card + `devcraft_claude_usage`; reading fed by `devcraft-mcp statusline` (Claude Code status line command) into `.devcraft/claude_usage.json`; the statusline feed refreshes only while a Claude Code session runs and uses no credentials and no network. Since 2026-12-14 opening Today or pressing Refresh also pulls the limits from Anthropic's unofficial OAuth usage endpoint with the Claude Code sign-in (see HELP.md, "Claude week"); a live pull is verified, the token refresh is unit-tested only |
| CI watchlist: failed runs, red badges, Today KPI | Implemented | GitHub page section + `devcraft_ci_failures`; setup-configured `owner/repo` list, cached snapshot, `ci-red` card tags |
| Live checkouts kanban (lanes, WIP, batch release, rich cards) | Implemented | Holder swimlanes; Inbox 20 / Active 3 / Review 10; lane drag claims/releases; age + dirty on cards |
| First-run onboarding + Setup card | Implemented | Repos question, gh validation, scan flags, timetables in `{workspace}/.devcraft/setup.json` |
| Compact Reports (overview strip + click-to-open cards) | Implemented | Log-scaled mini-strip; click a card to reveal the file |
| DJCraft-inspired Skin Engine (9 palettes, 5 frames, 6 backdrops) | Implemented | Persisted in `%LOCALAPPDATA%\devcraft\skin.json`; Daylight >= 7:1 |
| Stale Claim Hygiene & Process Watchdog | Implemented | `devcraft_release_stale_claims`, `devcraft_processes`, `devcraft_kill_stale_processes` |
| Personal Todos & Opt-in Tailnet iPad Companion | Implemented | `.devcraft/todos.json`; `devcraft-mcp serve` on Tailnet port `11259` |
| Week: 7-day Gantt over dated todos | Implemented | Drag a diamond to reschedule, double-click to tick off, backlog dating per selected row |
| Upstream Storytold Tracker, Graphs, Ports, Services, Sandbox | Implemented | Read-only `_upstream` scan; `sc.exe` service control; confirmed sandbox |
| Dev-focus QoL tools (focus, find, recent, reveal, doctor) | Implemented | One-call claim+pin+open; fuzzy find; recent commits; Explorer reveal; env check |
| PC health: PATH too long for Explorer, full disks, low RAM and commit charge, disk errors | Implemented | Today card, Telemetry page + `devcraft_doctor` (`health`); Windows only, read only, a drive can be ignored or get its own threshold; the 4095-character PATH limit is inferred from one case; the case where Explorer has lost the user PATH is tested with fake input only; not yet looked at on screen |
| Memory page + read-only ADN connector | Implemented | Daemon health on `127.0.0.1:10732`, `adn_search` via streamable HTTP; never opens the DB |
| Runway: quota used, reset and projected run-out per agent | Partial | Agents Overview block + `devcraft_runway`; Claude, Antigravity (`agy usage --json`, on request only), OpenCode money; warning card on Today; no manual entry field; not yet looked at on screen |
| Export: PDF manual of a checkout, fleet spreadsheet | Implemented | Reports page + `devcraft_export`; needs WordCraft, PdfCraft and GridCraft installed |
| Storytold Apps: 20 craft apps by topic, version, agent MCP state, Open | Implemented | Storytold Apps page + `devcraft_storytold` |
| Storytold jobs: release slides, smaller screenshots, report on a built exe | Implemented | Storytold Apps page + `devcraft_export`; needs DeckCraft, PhotoCraft, Craft Anything (with its Deep mode on) |
| Storytold jobs: release sheet, title clip, mail draft, screenshot video, GIF and AVIF, SVG to PNG, sounds to FLAC, DXF to PDF, STEP to STL, 3D model pictures, PDF check | Implemented | Storytold Apps page + `devcraft_export`; each needs its app installed |
| Storytold jobs: Mermaid diagrams to SVG | Partial | FigCraft takes plain flowcharts only; subgraphs and other kinds are listed in `not-converted.txt` |
| Storytold jobs for NoteCraft and MaterialCraft | Planned | Open only: a notebook would land in your own notes, and no checkout holds a material |
| Media libraries: totals, Plex, Calibre, Immich and Jellyfin state, search | Implemented | Storytold Apps page, Media libraries tab + `devcraft_media`; needs MagpieCraft installed or built in its checkout |
| Storytold jobs for the video, sound, 3D and CAD apps; media libraries through MagpieCraft | Planned | [docs/SPEC_CRAFT_PAGES.md](docs/SPEC_CRAFT_PAGES.md) |
| Agents area: OpenCode, Antigravity, Claude, Cursor tabs (mostly read-only) | Partial | Sessions, transcripts, token totals, search (OpenCode index-backed, Antigravity FTS with LIKE fallback), skills, Desktop MCP log errors, 14-day Overview, MCP matrix with drift findings, newest-session board badges; 9 read-only `devcraft_*` tools plus 5 confirm-gated write tools (OpenCode rename/archive/delete, skill install/delete, MCP copy-server with backup) |
| Local Ollama Chat Dock (`Ctrl+J`) & Bundled Skills | Implemented | Read-only tools auto-run; mutating tools require confirmation |
| TaskCraft issue create/edit sync | Planned | Card keys are local labels in `.devcraft/tasks.json` |

## Troubleshooting

**Black window for minutes in a VirtualBox VM.** With VirtualBox 3D acceleration on (Mesa SVGA3D driver), the first start can show a black window for several minutes before it draws. Give it time before killing it. Details in [HELP.md](HELP.md), section 5.

## Docs

- [PRD](docs/PRD.md)
- [Tier plan](docs/TIERED_PLAN.md)
- [Handover](HANDOVER.md)
- [Changelog](CHANGELOG.md)
- [Known gaps](docs/gaps.md)

## Commands

```powershell
cargo run -p devcraft-app -- --smoke
cargo run -p devcraft-app
cargo run -p devcraft-mcp -- --mcp
cargo run -p devcraft-mcp -- mcp setup --dry-run --root D:\Dev\repos --allow-path D:\Dev\repos
cargo run -p devcraft-mcp -- --root D:\Dev\repos tool devcraft_status
cargo run -p devcraft-mcp -- tool devcraft_upstream
cargo run -p devcraft-mcp -- tool devcraft_processes
cargo run -p devcraft-mcp -- tool devcraft_doctor
cargo run -p devcraft-mcp -- tool devcraft_find --query craft
cargo run -p devcraft-mcp -- tool devcraft_recent --hours 24
cargo run -p devcraft-mcp -- tool devcraft_adn_status
cargo run -p devcraft-mcp -- tool devcraft_adn_search --query fleet --limit 2
cargo run -p devcraft-mcp -- tool devcraft_setup_get
cargo run -p devcraft-mcp -- tool devcraft_setup_set --gh-account sandraschi --scan-telemetry false
cargo run -p devcraft-mcp -- tool devcraft_setup_set --args "health_drives=F=ignore, K=ignore"
cargo run -p devcraft-mcp -- serve
```

`devcraft_refresh` scans sibling checkouts. `devcraft_status` does not (it returns cached root, digest totals, stale claims, open todos, and serve port immediately). `devcraft_upstream` reads `_upstream` and does not fetch. `devcraft-mcp serve` is opt-in and binds localhost + Tailscale IPv4 on port `11259`.

## Layout

```text
devcraft/
  crates/devcraft-core/   board, digest, claims, setup, processes, todos, ports, docker, adn
  crates/devcraft-mcp/    CLI, MCP 2026-07-28 over stdio, and Tailnet serve companion
  crates/devcraft-app/    egui window on craft-biz-ui + DJCraft skin engine + onboarding wizard
                          (inventory_ui: Inventory page; cards: foldable dashboard cards)
  crates/devcraft-core/src/inventory.rs   installed-tool catalog and local runtime probes
  docs/                   PRD and tier plan
```

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
