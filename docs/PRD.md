# DevCraft PRD

Status: 28 December 2026. Version 0.11.0.
Repo: `D:\Dev\repos\devcraft`

## Problem

One person works across hundreds of checkouts with Cursor, OpenCode, Antigravity, and Claude. Git status, the morning digest, Docker, the port registry, and the fleet reports live in different files. The v0.1.0 window was a stack of panes and advertised two listening ports.

## Goal

A local cockpit, the same shape as HelmCraft. The window is for the person. The four IDEs call the same stdio tools. The board is computed from the working trees and the digest that already exists. Missing sources stay empty with a note.

## What it does

- Reads `mcp-central-docs/operations/fleet-status.md` and shows the totals, the reply list, stale pull requests, stale issues, unanswered questions, dirty worktrees, and sync drift as charts and tables.
- Scans sibling directories for git status, the last commit, and the next line under a "next" heading in `HANDOVER.md`.
- Places a checkout on the board: index lock, unmerged paths, or a handover older than 7 days on a dirty tree is Blocked. A claim is Active. Dirty files or commits ahead of origin are Review. A commit younger than 24 hours is Done. A pin, or a handover younger than 7 days, is Ready. No commit, or a commit older than 60 days, is Quiet. Quiet cards are hidden.
- Accepts a drag as a command. Inbox snoozes for 24 hours. Ready toggles a pin. Active claims the checkout. Done releases a repo, or snoozes a digest card. Review, Blocked, and Quiet refuse the drag.
- Stores claims, pins, and snoozes in `{workspace}/.devcraft`, outside any project git tree.
- Lists craft checkouts (name ends with "craft", plus craft-deck, craft-biz, and craft-sandbox-vbox).
- Lists the Storytold craft clones under `_upstream` through `devcraft_upstream`: commits and the tree diff from the last 24 hours, the newest tag, and the top of `CHANGELOG.md` when the file exists. The first open of that page reads the clones in parallel. It does not fetch, merge, commit, or push. Smoke does not run this read.
- Lists six reports: the fleet daily page, the morning digest, the session log, the AIWatcher log, the port registry, and `STATUS.md`. A report is stale after 26 hours, or when the file is missing.
- Opens a checkout in Cursor, OpenCode, Antigravity, or Claude, and claims it for that holder.
- Shows Docker when `docker info` answers, and the port registry from `WEBAPP_PORTS.md`. Audit checks which of those ports accept a bind. The Ports page also lists errors and warnings from `fleet-gate/state/lock-findings.json`.
- Draws the 14-day commit bars, commit-age bars, and holder bars. The board can be filtered by holder and by the shell search.
- Graphs measures 26 weeks of commits, lines added and deleted, source lines by language, the largest checkouts, recent tags, the authors on those commits, and which weekdays the fleet commits. The night sky is one star per active checkout, in 3D, grouped by language or craft domain, with search, a 26-week replay, and a click that opens the checkout details. The read is off the UI thread. It does not edit a checkout. GitHub stargazer counts are not fetched.
- Puts time machine, sandbox, and service restart on their own pages. Time machine can snapshot one checkout's handover and changelog. Sandbox runs one confirmed short command off the UI thread.
- Lists scheduled fleet tasks, the report each job writes, fleet and IDE MCP logs, and the monitoring stack on ports 12000-12008. Selecting a task or a log shows the text in the drawer, with failure lines pulled out. The app does not call a model.
- Runs `start.ps1 -Smoke` for the selected craft app, off the UI thread, and keeps the last exit on the row.
- Opens a right-hand chat from Window > Chat. The preprompt is the bundled skills plus live status. Ollama answers. Read-only tools run. Other tools wait for Allow once.
- Workflows checks each craft app for a release exe, a debug exe, a changelog, help docs, and File/Help menu strings, and can build the selected checkout. SOP buttons write a request for craft-assess, assfix, gapfind, drift-scan, quality-check, or doc-sync. They do not edit the checkout.
- Marks the morning digest on Today when the file is older than 26 hours.
- Exposes the same operations on `devcraft-mcp tool <name>` and on MCP over stdio.
- Keeps personal todos in `{workspace}/.devcraft/todos.json`: quick capture with a due of today, tomorrow, a date, or none. The Today page shows a You section with an add box and Done buttons. `devcraft_todo_add/list/done/clear` are the MCP tools. This does not create a TaskCraft issue.
- Serves the same todos to iPad Safari on the Tailnet only: `devcraft-mcp serve` binds localhost plus the Tailscale IPv4 on port 11259 (opt-in, off by default, token in `.devcraft/mobile.token`). No `0.0.0.0`, no Funnel. Exposes public `/api/health` for fleet health probes.
- Auto-discovers the fleet workspace root via `DEVCRAFT_ROOT`, ancestor walk for `mcp-central-docs`, or `D:\Dev\repos` fallback (with `--root <PATH>` CLI override and clean path display without Windows `\\?\` prefix).
- Tracks claim age in `Claims` and flags claims older than 12 hours as stale, with one-click cleanup (`devcraft_release_stale_claims`) on Today and Claims.
- Adds a dev-focus QoL pack: `devcraft_focus` (claim + pin + open in one call), `devcraft_find` (fuzzy repo search), `devcraft_recent` (commits inside N hours), `devcraft_reveal_repo` (Explorer on the checkout), `devcraft_doctor` (root, scan, digest, tool bins).
- Adds a read-only `advanced-memory-mcp` connector (`adn.rs`, 20th page Memory): `devcraft_adn_status` (`sc.exe` service state + `GET 127.0.0.1:10732/health` + workspace file probe, never the DB) and `devcraft_adn_search` (streamable-HTTP handshake, `adn_search op={operation:query,text,page_size}`).
- Inspects running DevCraft processes (`devcraft_processes`) and terminates duplicate or stale (>=12h) `devcraft-mcp` workers while protecting the current PID (`devcraft_kill_stale_processes`, also on the Services page).
- Ships a DJCraft-inspired skin engine (`skins.rs`): 9 curated studio palettes (Battle Console, Cockpit Dark, Club Midnight, Carbon Deck, Shocking Pink Club, Synthwave Outrun, Star Trek LCARS, Baroque Velvet & Gold, and high-contrast Daylight Studio), 5 card frame styles (Bold Drop Shadow, Neon Outer Glow, LCARS Starfleet Bracket, Baroque Double Frame, Clean Flat), 6 animated background backdrops (Sparkle Club, Starfield Warp, Baroque Damask, Carbon Weave, Brushed Metal, Solid) with per-skin pairing and intensity control, luminous KPI deck with vector status LEDs, toolbar skin cycler + Sun/Moon toggle, and Settings picker persisted to `%LOCALAPPDATA%\devcraft\skin.json`. The Tailnet companion mirrors the desktop skin via CSS variables with a `?skin=` override.
- Asks three questions on first run (onboarding wizard): confirm the repos root, validate the GitHub handle against `gh auth`, tick scan flags and timetables. Answers live in `{workspace}/.devcraft/setup.json` (`devcraft_setup_get/set`); the Setup card on settings re-edits them. Missing file means not onboarded; every reader falls back to compiled defaults.
- Splits Checkouts into holder swimlanes (Unclaimed + cursor, opencode, agy, claude): a lane drop claims or releases the repo, a column drag moves it with WIP caps (Inbox 20, Active 3, Review 10). Cards carry age and dirty counts; a Release-all-claims button clears the board.
- Shows Reports as compact cards (click to reveal) under a packed log-scaled overview strip instead of full-width tables.
- Plans the week on a 7-day Gantt of dated todos (21st page Week): drag a diamond to reschedule (`devcraft_todo_set_due`), double-click to tick off, backlog list with per-day assignment, quick-add row.
- Stays fresh on screen #2 all day (hilltop mode): background re-scan on the setup digest timetable, status bar shows `auto 120m`, capped 60 s heartbeat keeps idle cheap.
- Offers Sidebar, Button bar, or None in the View menu instead of the per-page leporello; rail entries navigate by explicit view id so order can never shift pages.
- Manages NSSM services on the Services page and over MCP (`devcraft_nssm_*`): list, test, start, stop, restart, create, edit, remove. Reading needs no administrator; each change runs elevated with one UAC prompt and never kills a child process. Spec: `docs/SPEC_SERVICES_AND_LUNCH.md`.
- Optional Lunch page (QoL): today's set lunch menus from configurable restaurants (`devcraft_lunch`).
- Shows the Claude week on Today: percent of the weekly limit used against percent of the week elapsed, with a pace verdict (`devcraft_claude_usage`). The reading is fed by `devcraft-mcp statusline` from Claude Code's statusline JSON into `.devcraft/claude_usage.json`; DevCraft reads no credentials and calls no Anthropic endpoint. Spec: `docs/SPEC_CLAUDE_WEEK.md`.
- Watches CI for a setup-configured repo list: `devcraft_ci_failures` surfaces failed GitHub Actions runs (cached snapshot in `.devcraft/ci.json`, refresh via `gh`), Today shows a CI RED KPI, and failing repos get a `ci-red` tag on their Checkouts cards.

## What it does not do

- Listen on a port by default (only the opt-in `devcraft-mcp serve` Tailnet companion binds port 11259; `--http` and `--control` open a loopback port when asked). CraftDeck still installs apps. TaskCraft still tracks issues. A card key is a label. It does not create or edit an issue.
- Fetch, merge, commit, or push anything under `_upstream`.
- `gh` is read-only and narrow: setup validation (`gh api user`) plus the GitHub activity section (`gh api graphql` snapshots, cached in `.devcraft`). Digest rows stay file-based; nothing writes to GitHub.
- Treat a green smoke JSON as proof the window looks right. Someone still has to open it.

## Done when

`cargo run -p devcraft-app -- --smoke` prints version 0.11.0, `transport: stdio`, a present digest, `root: "D:\\Dev\\repos"`, and menu parity for File, Edit, View, Fleet, Window, Help (Language lives under View since 0.8.0). `cargo test -p devcraft-core -p devcraft-app -p devcraft-mcp` passes (282 core tests + 83 app tests + 45 mcp tests, skipping GPU `today_golden` on headless hosts). `cargo clippy --workspace --all-targets -- -D warnings` is clean. Today shows the hero console strip, luminous KPI deck, and digest tables on open, before the git scan finishes.
