# Changelog

## Unreleased

- **Workspace lints apply to every crate** (Claude): `devcraft-core`, `devcraft-mcp` and `devcraft-app` opt into `[workspace.lints]` with `[lints] workspace = true`. Until now only the app's own `#![deny]` attribute was enforced, so `unwrap_used`, `expect_used`, `panic`, `unimplemented` and `todo` were not checked in core and mcp (an `unwrap()` added to core passed `cargo clippy -D warnings`). A root `clippy.toml` allows unwrap, expect and panic in tests. No existing code needed a change.
- **Serve token from OS randomness** (Claude): `devcraft-mcp serve` creates `.devcraft/mobile.token` from 32 bytes of OS randomness (64 hex characters, `getrandom`) instead of the clock in nanoseconds and the process id, which anyone who could guess the first start could narrow down. Presented tokens are compared without stopping at the first differing byte. An existing token file is kept; delete it to get a new token. Tests in `serve.rs`.
- **NSSM services: list, test, start, stop, create, edit, remove** (Claude): the Services page and six tools (`devcraft_nssm_list`, `devcraft_nssm_health`, `devcraft_nssm_install`, `devcraft_nssm_edit`, `devcraft_nssm_remove`, `devcraft_nssm_control`). The list comes from one PowerShell call without administrator rights: state, start mode, account, application, parameters, folder, logs, exit action, the nssm.exe process tree and the ports those processes listen on, plus ports named in the parameters (`--port`, `--rest-port`) or the environment (`PORT=`, `SPEECH_MCP_PORT=`). Environment values whose names hold PASS, SECRET, TOKEN, KEY, CREDENTIAL, PWD or AUTH show as `***`. The test probes every listening or named port with TCP and `GET /` and reads the log tails; verdicts are healthy, degraded (application not running, named port not listening, HTTP 5xx), down or disabled. Changes run as one elevated PowerShell script each, so one UAC prompt on the desktop; values are written to the NSSM registry keys with `Set-ItemProperty` instead of `nssm set` on a command line, because Windows PowerShell 5.1 drops embedded quotes from native arguments. Start, stop and restart try `sc.exe` as the user first and elevate only on access denied; nothing kills a child process. Writes need `confirm=true`, remove needs the service name as confirm. Verified on Goliath: the list (17 services) and health tests; create, edit, remove and an elevated control were not run live, they need someone at the UAC prompt.
- **Lunch page (optional, QoL)** (Claude): today's set lunch menus from the restaurants in `{workspace}/.devcraft/lunch.json`, on the Lunch page (sidebar group QoL, off by default; Setup and the page itself turn it on) and as `devcraft_lunch`. Two kinds of source: a text page that lists the week under German weekday headings (Gasthaus Orlik: soups, dishes and prices are parsed, today's day is picked by date) and a weekly sheet published as a picture (The Golden Harp Alsergrund: the JPEG is shown, its text is not read). Fetched with curl, cached for three hours and per day; nothing is fetched while the page is off. Restaurants can be added, edited and switched off on the page. Spec: `docs/SPEC_SERVICES_AND_LUNCH.md`.
- **CLI `--args`** (Claude): `devcraft-mcp tool <name> --args key=value` (repeatable, or a JSON object) passes fields that have no flag, such as `--args name=speech-mcp`.
- **MCP protocol negotiation** (Claude): MCP `initialize` now negotiates the protocol version: the client's requested version is echoed when supported (2026-07-28, 2025-11-25, 2025-06-18, 2025-03-26, 2024-11-05), else 2026-07-28. Claude Desktop rejected the fixed 2026-07-28 reply with 'Server's protocol version is not supported' and did not load the server for Cowork/Code sessions. A stale 0.2.0 DevCraft extension (which answered 2024-11-05) had masked this; it is uninstalled.
- **Docs: slow first start in a VirtualBox VM** (Claude): README Troubleshooting and HELP section 5 record that under VirtualBox 3D acceleration (Mesa SVGA3D) the first start shows a black window for several minutes and then draws. HELP Planned Extensions gains a fast-first-frame item for craft-biz-ui.

## 0.5.0 - 2026-12-01

- **Claude week** (Claude): a Today card and `devcraft_claude_usage` show the percent of the weekly Claude limit used against the percent of the week elapsed, with a pace verdict (`N pts hot`, `on pace`, `N pts under pace`, `limit reached`), the budget per remaining day, and when the limit runs out at the current burn. The reading comes from Claude Code's statusline JSON: set `devcraft-mcp statusline` as the status line command and it stores `rate_limits` in `{workspace}/.devcraft/claude_usage.json`. DevCraft reads no credentials and calls no Anthropic endpoint. The week ends at the feed's `resets_at`, or Saturday 10:00 local time without a feed. A reading older than 60 minutes is shown as a lower bound; one from before the current week is dropped. The field names and units match the Claude Code statusline docs (`used_percentage` 0 to 100, `resets_at` in Unix epoch seconds), and the release binary was fed a sample reading on Windows; it has not yet been watched through a live Claude Code session. Spec in `docs/SPEC_CLAUDE_WEEK.md`.
- **Cards no longer run past the right edge** (Claude): the Reports overview strip gave every bar the whole remaining row and pushed the page about 680 px too wide at any window size; report cards now lay out in rows that fit. The Today KPI grid drops from 4 columns to 3, 2 or 1 as the page narrows (zoomed in, chat dock open), and the Week quick-add row and the Setup timetable row wrap. Regression test `pages_fit_their_width` renders every page except Checkouts at 1100, 800 and 600 points wide and fails if any lays out wider than it is given. Still open: GitHub and LLM & Settings overflow below about 500 points (rows from the shared kit).
- **CI watchlist**: `devcraft_ci_failures` surfaces failed GitHub Actions runs for a setup-configured `owner/repo` watchlist (read-only `gh run list`, cached snapshot), with a CI RED Today KPI and `ci-red` tags on failing Checkouts cards.
- **Version is no longer a stale literal** (Claude): `APP_VERSION` was the string `0.2.1` through 0.3.x and 0.4.0, so `devcraft-mcp --version`, the MCP server info and the status JSON reported 0.2.1. It now comes from the workspace version.
- **mcpb manifest matches the server** (Claude): the manifest listed 43 tools (one of them twice) while the server lists 63; it now names all 63. The server listed `devcraft_sandbox_run` twice and lists it once now. Tests `mcpb_manifest_matches_the_served_tools` and `served_tool_names_are_unique` keep both from drifting again.
- **Today golden screenshots are real again** (Claude): the checked-in PNGs showed the Today page from before the skin engine, and the test could never pass because the page prints a temp folder name and, since this release, a wall-clock reading. The test now pins the skin (Battle Console for dark, Daylight Studio for light), the root label and the Claude week reading, and the PNGs are regenerated. It runs in CI on Linux with the software renderer the PNGs were made with, and stays skipped on Windows, where the CI runner has no GPU device.

## 0.4.0 - 2026-11-29

- **First-run onboarding + Setup page**: the wizard asks where the repos are, validates the gh handle against `gh auth`, and ticks scan flags plus timetables into `{workspace}/.devcraft/setup.json` (`devcraft_setup_get`, `devcraft_setup_set`). Missing file means not onboarded; every reader falls back to compiled defaults.
- **Kanban upgrade**: holder swimlanes on Checkouts (Unclaimed + cursor, opencode, agy, claude); dragging across lanes claims or releases, lane drags on worktree/digest cards are refused. WIP caps (Inbox 20, Active 3, Review 10), richer cards (next step, age, dirty count, craft/gh tags), Release-all-claims batch button.
- **Week page (21st view)**: the next 7 days as milestones on a shared-kit Gantt. Drag a diamond to reschedule (`devcraft_todo_set_due`), double-click to tick off, backlog list with per-day assignment, quick-add row.
- **Hilltop mode**: the window re-scans on the setup digest timetable while it sits open all day (status bar shows `auto 120m`; `0` means manual refresh only), with a capped 60 s heartbeat so an idle window stays cheap.
- **Reports rework**: compact cards that open the report on click, plus a packed log-scaled overview strip instead of full-width meters.
- **Board renamed to Checkouts**: nav, header, Fleet menu, Today, welcome screen, guide, README, HELP.
- **View menu nav trio** (shared kit): Sidebar, Button bar, or None instead of the per-page leporello; rail entries navigate by explicit view id so order can never shift pages again.
- **GitHub activity, week over week** (Claude): `gh api graphql` snapshots (commits, repos, releases, stars, forks, issues, PRs, per-day contributions, follower history) cached in `.devcraft`, auto-refreshed past 20 h, with `devcraft_github_activity`.

## 0.3.1 - 2026-11-27

- **Backdrop no longer hides shell chrome**: `paint_backdrop` paints via the central panel Ui (panel rect + panel painter, behind page content) instead of the full-window background layer. Animated styles stay inside the content area; menu bar, nav rail, status bar, and detail dock are untouched.
- **Freeze toggle**: `SkinState.animate_backdrop` (default on, backfilled for existing `skin.json`) + settings checkbox. Uncheck to still animated styles on one frame and stop the 120ms repaint loop.
- **Regression test**: `backdrop_never_paints_outside_central_rect` renders all six styles headless and asserts every emitted shape stays clipped to the central rect.

## 0.3.0 - 2026-11-26

- **Dev-focus QoL pack**: `devcraft_focus` (claim + pin + open in one call), `devcraft_find` (fuzzy repo search), `devcraft_recent` (commits in last N hours), `devcraft_reveal_repo` (open checkout in Explorer), `devcraft_doctor` (root, scan, digest, tool bins). CLI `tool` gains `--query/--hours/--limit`.
- **Memory page (20th view, Ops group)**: Dev-focus buttons, `advanced-memory-mcp` daemon probe (`sc.exe` service state + `GET 127.0.0.1:10732/health` + `memory.json`/`data/` file sizes, never the DB), search box driving `devcraft_adn_search` (streamable-HTTP handshake, `adn_search op={operation:query,text,page_size}`).
- **Help refresh**: HELP.md tool list, 20-view nav, CLI examples, and Memory/ADN tips; in-app guide names the Memory page and focus tools.

## 0.2.1 - 2026-11-26

- **Antigravity SEP-1865 MCP-App Dashboard**: Added `ui://devcraft/dashboard.html` interactive resource and `devcraft_dashboard` tool (`devcraft-mcp`).
- **Animated backdrops**: ported DJCraft's six background underlays (Sparkle Club, Starfield Warp, Baroque Damask, Carbon Weave, Brushed Metal, Solid) with per-skin pairing, intensity slider, and animated repaint only for Sparkle/Warp. Golden screenshots pin Solid for determinism.
- **Two more palettes**: Carbon Deck and Shocking Pink Club (9 total).
- **iPad skins & PWA**: companion pages theme from CSS variables mapped to the desktop `skin.json`, `?skin=` override plus picker on More, `/manifest.json` and Apple meta tags for home-screen install.

## 0.2.0 - 2026-11-24

The window is the craft shell: File, Edit, View, Fleet, Window, Help, navigation rail, command palette, shared kanban, and a DJCraft-inspired skin engine.

- **DJCraft-inspired Skin Engine (`skins.rs`)**: 7 curated palettes (Battle Console, Cockpit Dark, Club Midnight, Synthwave Outrun, Star Trek LCARS, Baroque Velvet & Gold, and high-contrast Daylight Studio), 5 card frame styles (Bold Drop Shadow, Neon Outer Glow, LCARS Starfleet Bracket, Baroque Double Frame, Clean Flat), luminous KPI deck with vector status LEDs, Today hero console strip, toolbar skin cycler + Sun/Moon toggle, and Settings picker persisted to `%LOCALAPPDATA%\devcraft\skin.json`.
- **Workspace root auto-discovery & `--root`**: `resolve_workspace_root()` checks `DEVCRAFT_ROOT`, walks ancestors for `mcp-central-docs`, and falls back to `D:\Dev\repos`; `clean_display_path()` strips the Windows `\\?\` prefix. `devcraft-mcp` adds a global `--root <PATH>` CLI flag.
- **Process Watchdog (`processes.rs`)**: `devcraft_processes` and `devcraft_kill_stale_processes` detect and clean duplicate or >=12h `devcraft-mcp` workers while protecting the current PID; wired into the Services page.
- **Stale Claim Hygiene**: `Claims` shows claim age and flags claims >=72h as stale; `devcraft_release_stale_claims` provides one-click cleanup on both Claims and Today.
- **Richer `devcraft_status`**: Returns `root`, `serve_port`, `crafts`, `stale_claims`, `todos_open`, `digest_age_hours`, `digest_stale`, `open_prs`, `stale_prs`, `open_issues`, `dirty_worktrees`, and `sync_drift` immediately without running a git scan.
- **Personal todos & Tailnet iPad companion**: `.devcraft/todos.json` (`devcraft_todo_add/list/done/clear`) with Today You section, plus opt-in `devcraft-mcp serve` on Tailnet port `11259` with `/todos`, `/api/todos`, and public `/api/health`.
- Fleet board computed from git status, handover age, claims, and the morning digest.
- Claims, pins, and 24-hour snoozes live in `.devcraft` at the workspace root.
- Pages for Today, Git, GitHub, Docker, reports, craft apps, Upstream, claims, and ports.
- Upstream page (`devcraft_upstream`): Storytold craft clones under `_upstream`. Each row is the last 24 hours of commits, the diff against the checkout from 24 hours ago, the newest tag, and the top of `CHANGELOG.md` when that file exists. The page only reads the local clones.
- CLI `devcraft-mcp tool <name>` and the stdio server call the same cockpit functions.
- Today, Git, and GitHub draw the morning digest as bar charts and tables (replies, stale PRs, stale issues, dirty trees, drift) before the git scan finishes.
- The git scan and the Docker probe run off the UI thread and fill the board as they arrive.
- Ports opens on the registry table. Audit marks which of those ports are listening.
- Fleet menu lists every page. Help includes a short guide and the changelog.
- PRD, tier plan, and handover describe this cockpit. The readme no longer advertises listening ports.
- Today adds commit-age bands, holder swimlanes (Cursor, OpenCode, Antigravity, Claude), and a 14-day commit chart filled from `git log --pretty=%cs` during the existing scan.
- Claims has Release every claim. Time machine, Sandbox, and Services are pages. Sandbox only checks Docker when the button is pressed. Services query and restart go through `sc.exe`.
- The `mcpb` manifest lists the 43 tools the server returns from `tools/list`.
- A card can carry a TaskCraft key such as BC-12. The key is stored in `.devcraft/tasks.json`. It does not create an issue.
- `git worktree list` adds a child card for each linked checkout. A drag on that card is refused.
- Today has golden screenshots in light and dark. `today_golden_light_and_dark` compares them.
- Today marks the morning digest when the file is older than 26 hours.
- The board filters by holder and by the shell search. Git search also matches the handover next line.
- A board column bar opens that column. Quiet stays off the board until its bar is clicked. The cards scroll inside the board.
- Ports lists lock findings from `fleet-gate/state/lock-findings.json`.
- Time machine can snapshot one checkout's handover and changelog. Sandbox runs one confirmed short command off the UI thread.
- Craft apps can run `start.ps1 -Smoke` for the selected row and keep the last exit.
- Tasks, Logs, and Telemetry pages. A task or log row shows the file in the drawer, with failure lines pulled out. Telemetry probes the monitoring stack on ports 12000-12008. The app does not call a model.
- Graphs draws a night sky of checkouts, who is shipping, weekday rhythm, commit weather, a code tide, a language ring, the heaviest checkouts, and a release spine. `devcraft_graphs` reads git off the UI thread and does not edit a checkout. GitHub star counts stay in the morning digest.
- Window > Chat (Ctrl+J) is a right-hand dock. The top bar has the same Chat button, because the menu popup is not in the window accessibility tree. Its preprompt is the bundled skills plus live status. Ollama is the provider. A missing model is an error. Read-only tools run. Other tools wait for Allow once. The input line uses the remaining width and does not grow the dock.
- Skills `devcraft-workflow` and `devcraft-sops` are compiled in, listed in Help, and served as `skill://` resources plus `devcraft_skill_read`.
- Workflows scans craft apps for a release exe, a debug exe, changelog, help docs, and File/Help menu strings. Debug and Release build the selected checkout after confirm. SOP buttons queue assfix, craft-assess, gapfind, drift-scan, quality-check, and doc-sync. They write a request. They do not edit the checkout.
- LLM & Settings lists installed Ollama models and the stdio MCP command.
- A folder at the fleet root is not scanned when the same name is a git checkout under `_upstream`.
- The readme shows the Today, Graphs, and Board windows.
