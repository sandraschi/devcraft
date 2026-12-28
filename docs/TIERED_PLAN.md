# DevCraft tier plan

Status: 15 November 2026. Current version: 0.2.0.
The product is a cockpit. Tiers below are what shipped and what is still open. A box is checked only when the window or the tests do that thing.

## Tier 1 - Workspace and compound tools (v0.1.0)

Shipped in the 0.1.0 release.

- [x] Workspace: `devcraft-core`, `devcraft-mcp`, `devcraft-app`. Clippy denies unwrap, expect, panic, todo, and unimplemented.
- [x] Six local tools: fleet audit, worktree checkpoint, port audit, sandbox run, service restart, tool discovery.
- [x] MCP 2026-07-28 over stdio, and a portable zip.
- [x] Listening ports 11258 and 11259 were reserved for that release. v0.2.0 does not bind them.

## Tier 2 - Cockpit (v0.2.0)

Shipped on `main` as `14d3349` and `5e61dbf`.

- [x] Craft shell: File, Edit, View, Fleet, Window, Help, rail, command palette, status bar.
- [x] Ten pages. Fleet lists each one. Help includes the guide, the readme, and this changelog's sibling docs.
- [x] Upstream page reads the Storytold clones in `_upstream` (24-hour commits, diff, newest tag, changelog tail) and does not fetch.
- [x] Morning digest parsed into charts and tables. The file is not regenerated here.
- [x] Board computed from git, handover age, claims, pins, and snoozes. Refused drags stay refused.
- [x] Git scan and Docker probe off the UI thread. Smoke does not scan.
- [x] Port registry table on open. Audit marks listeners.
- [x] CLI, MCP, and the window call one cockpit. The desktop package lists 23 tools.
- [x] Gate on 2026-11-14: 20 tests in `devcraft-core` and `devcraft-app`, clippy `-D warnings` clean. `devcraft_upstream` listed 20 local Storytold clones. Smoke stays off that read.

## Tier 3 - Depth

The window does each of these. The Today screenshots are checked by `today_golden_light_and_dark`, which renders through wgpu: it runs in CI on Linux (Mesa software renderer, where the PNGs were made) and is skipped on Windows, where neither the CI runner nor the winops service session on Goliath has a GPU device. From v0.3 to v0.4 the checked-in PNGs showed a Today page from before the skin engine and the test failed when run; v0.5.0 pinned the skin, the root label and the Claude week reading and regenerated them.

- [x] Holder swimlanes, and a chart of commit age. Today's bars are digest totals and column counts.
- [x] A 14-day activity chart.
- [x] A TaskCraft key on a card, without turning this into the issue tracker.
- [x] Git worktree child cards.
- [x] End-of-day release of every claim.
- [x] Pages for the time machine, the sandbox, and service restart. The tools already exist.
- [x] Golden screenshots of Today in light and dark, checked in a test.

## Tier 4 - A person can launch it

- [x] Someone opens the window and confirms Today, the board, and Help.
- [x] CraftDeck card points at this checkout.
- [x] Installer only after the window has been looked at. `dist\devcraft-0.2.0-setup.exe` is staged. It is not published.

## After the tier plan

- [x] Today warns when the digest file is older than 26 hours.
- [x] Board filters by holder and by the shell search.
- [x] Ports shows lock findings.
- [x] Time machine snapshots one checkout. Sandbox runs a confirmed command.
- [x] Craft apps can smoke the selected checkout.
- [x] Tasks, Logs, and Telemetry pages, with the report or log shown in the drawer.
- [x] Personal todos in `todos.json` with a You section on Today and four MCP tools.
- [x] Tailnet-only `serve` companion (port 11259, token auth) with a mobile todos page and JSON API.
- [x] Dev-focus QoL pack (v0.3.0): `devcraft_focus/find/recent/reveal_repo/doctor` + CLI `--query/--hours/--limit`.
- [x] Memory page + read-only ADN connector (v0.3.0): daemon probe + `adn_search` over `127.0.0.1:10732`, never the DB.
- [x] Week page + nav trio + Checkouts rename + Reports rework + hilltop auto-refresh (v0.4.0): 7-day Gantt with drag-reschedule, Sidebar/Button bar/None View menu, explicit rail view ids, compact click-to-open Reports, digest-timetable background refresh.
- [x] Setup store + onboarding wizard (S1/S2): `{workspace}/.devcraft/setup.json`, gh validation, scan flags, timetables, Setup settings card.
- [x] Kanban upgrade (S3): holder swimlanes with lane-drop claim/release, WIP caps, rich cards, batch release.
- [x] Compact Reports + Checkouts rename: click-to-open cards under a log-scaled strip; Board page is Checkouts.
- [x] Claude week (v0.5.0): `usage` core module, `devcraft-mcp statusline` feed, `devcraft_claude_usage`, Today card. Verified on Linux by unit tests and headless renders; not yet run on Goliath against a live Claude Code session.
- [x] Page width regression test `pages_fit_their_width` (v0.5.0): every page but Checkouts at 1100, 800 and 600 points.
- [x] mcpb manifest lists the 63 served tools, held by test `mcpb_manifest_matches_the_served_tools` (v0.5.0).
- [ ] GitHub and LLM & Settings still overflow below about 500 points wide (shared-kit rows).
- [x] NSSM services (unreleased): list, health test, start/stop/restart, create, edit, remove; six `devcraft_nssm_*` tools and the Services page. List and test verified on Goliath against 17 services.
- [ ] NSSM: run create, edit, remove and an elevated restart live once (needs someone at the UAC prompt).
- [x] Lunch page (unreleased, QoL, optional): `devcraft_lunch`, Orlik parsed, Golden Harp sheet shown; fetched live on Goliath.
- [x] Blogs page (unreleased, QoL, optional): `devcraft_blogs`, 8 verified AI-blogger feeds in SQLite (`blog_sources`/`blog_posts`), per-source cards with history, Sources editor, suggestion cards; Today "Morning reading" card with blogger filter (cache-only); off by default.
- [ ] Lunch: read the text of picture sheets (local vision model) so their dishes and prices sit beside the text pages.
- [ ] Week eating plan (idea, 2026-12-03): home cooking and restaurant meals with cost.
- [ ] CI watchlist: `devcraft_ci_failures` for a setup-configured owner/repo list, Today CI RED KPI, `ci-red` board tags (unreleased until v0.5.0; opencode handover 2026-12-01 reports it verified live, box left for Sandra to tick).
- [x] v0.11.0 (prepared 2026-12-28): PC health warnings, welcome screen on the craft standard, MCP server on `craft-biz::mcp` with folder lock, compact mode, HTTP and client setup. 92 served tools.
- [x] v0.11.1 (2026-12-29): no console window beside the app, helper programs start hidden.
- [x] v0.10.0 (2026-12-23): the night sky on the Graphs page in 3D, with groups by language or craft domain, search, click for details and a 26-week replay. 92 served tools.
- [x] v0.9.0 (2026-12-23): My Crafts and Storytold Apps pages, Media libraries tab through MagpieCraft, export and craft app jobs (`devcraft_export`, `devcraft_storytold`, `devcraft_media`), Runway warning on Today. 92 served tools.
- [x] v0.8.2 (2026-12-22): DevCraft processes no longer overwrite each other's todos, claims and pins (.devcraft/state.lock); CI red means red now; iPad companion keeps umlauts; first part of Runway (`devcraft_runway`, Agents Overview block). 89 served tools.
- [x] v0.8.1 (2026-12-14): software renderer fallback via craft-biz v0.3.3 (Windows WARP) for GPU-less VMs, `CRAFT_RENDERER=auto|software|hardware`.
- [x] v0.8.0 (2026-12-14): Agent usage block on Today (Claude week, OpenCode this week, Antigravity this week folded into one section); status line shows what needs attention; skins and languages live in the View menu; Claude week pulls limits from Anthropic on demand (`usage_pull`); iPad companion sessions/cookies/HTTPS-ready/PWA manifest; stable automation ids on nav, menus, shell and todo form; 88 served tools.
- [x] v0.7.0 (2026-12-12): full-window i18n (sidebar, menus, page chrome and bodies in en/de/fr/es/ja/ko/zh from embedded TSV catalogs, `Language` menu with Auto system-locale follow); owner's manual (A5 PDF + EPUB 3) and refreshed screenshots. 78 served tools.
- [x] v0.6.1 (2026-12-10): Today hero is taller with two explainer lines and the action buttons in their own wrapped row under the title (no more right-edge push on a narrow dashboard); window and exe icon from a checked-in original mark. 78 served tools.
- [x] v0.6.0 (2026-12-10): Lunch, Inventory and Blogs pages (QoL, optional, off by default), NSSM services page + six tools, Agents Phase 0+1 (read-only OpenCode tab, index-backed search), stig-backed claims, craft Start/Stats drawer. 78 served tools.

## Verification

```powershell
cargo test -p devcraft-core -p devcraft-app -p devcraft-mcp
cargo clippy -p devcraft-core -p devcraft-app -p devcraft-mcp --all-targets -- -D warnings
cargo run -p devcraft-app -- --smoke
```

Smoke must stay fast. It reads the digest and the craft directories. It does not run `git status` on the fleet and it does not read `_upstream`.
