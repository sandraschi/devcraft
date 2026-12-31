# DevCraft Help & Operations Guide

DevCraft (`v0.11.1`) is the local fleet cockpit for one developer and four IDEs: **Cursor**, **OpenCode**, **Antigravity**, and **Claude**. It unifies repository health, a live Kanban of checkouts, git and GitHub digests, `_upstream` Storytold tracking, port and Windows NSSM service sentinels, time-machine snapshots, Docker sandboxes, craft-app freshness checks, and an embedded Ollama chat dock (`Ctrl+J`) into one pure-Rust desktop workstation (`#![forbid(unsafe_code)]`), CLI, and MCP `stdio` server.

---

## 1. What DevCraft Is & Does & Get Started

DevCraft reads your fleet workspace (`d:\Dev\repos` or `DEVCRAFT_ROOT`) directly from disk and local tools. The desktop window (`devcraft-app`) calls `devcraft-core` in-process, while `devcraft-mcp` exposes the same cockpit tools over CLI and MCP 2026-07-28 `stdio`. Nothing listens on a TCP port unless you start the opt-in Tailnet companion (`devcraft-mcp serve`, port `11259`, token-gated), the MCP server over HTTP (`devcraft-mcp --http 127.0.0.1:PORT`, this PC only, token-gated) or let AI clients control the window (`devcraft --control PORT` or its setting, this PC only, token-gated).

### 6-Step First-Run Tour

1. **Answer first-run setup**: On a fresh workspace the setup wizard opens first: confirm where the repos are, validate the GitHub handle against `gh auth`, and tick which scans run plus the refresh/report timetables. Answers land in `{workspace}/.devcraft/setup.json`; the Setup card on **LLM & Settings** re-edits them any time.
2. **Launch & Inspect Today**: Start `devcraft` (`cargo run -p devcraft-app` or the installed binary). The **Today** page immediately parses `mcp-central-docs/operations/fleet-status.md` into charts and tables. Any digest older than the configured stale threshold is flagged stale.
3. **Scan Sibling Checkouts**: Click **Refresh** in the top bar (or run `File > Refresh fleet` / `devcraft_refresh`) to scan all sibling repositories on a background thread. Git branch, dirty/untracked counts, ahead/behind, `.git/index.lock`, worktrees, and `HANDOVER.md` next steps populate **Checkouts**, **Git**, and **Graphs**.
4. **Triage the fleet checkouts**: Open **Checkouts** to see every checkout grouped into `Inbox`, `Ready`, `Active`, `Review`, `Blocked`, `Done`, and `Quiet`, split into holder swimlanes. Drag a card across lanes to claim or release it for that holder; drag across columns to move it (computed columns refuse). Click any card to open the detail drawer, attach a TaskCraft key (e.g., `BC-12`), pin, snooze, or claim it for an IDE.
5. **Open in Your IDE & Checkpoint**: In the detail drawer, click **Open** (Cursor, OpenCode, Antigravity, or Claude) to claim the checkout in `.devcraft/claims.json` and launch the editor. Before risky edits, use **Time machine** (`devcraft_checkpoint`) to snapshot modified files.
6. **Ask the Fleet Copilot (`Ctrl+J`)**: Press `Ctrl+J` (or **Window > Chat**) to open the right-hand Ollama chat dock. It is pre-loaded with DevCraft's bundled skills (`devcraft-workflow`, `devcraft-sops`) and live fleet status, and asks for confirmation before running any mutating tool.

---

## 2. Functions

DevCraft is organized into three crates:

- **`devcraft-core`**: Pure-Rust domain engine (`#![forbid(unsafe_code)]`):
  - **`cockpit`**: Unified state and tool dispatcher (`devcraft_status`, `devcraft_refresh`, `devcraft_board`, `devcraft_git`, `devcraft_digest`, `devcraft_reports`, `devcraft_crafts`, `devcraft_upstream`, `devcraft_brief`, `devcraft_claim`, `devcraft_release`, `devcraft_release_all`, `devcraft_release_stale_claims`, `devcraft_processes`, `devcraft_kill_stale_processes`, `devcraft_task`, `devcraft_todo_add`, `devcraft_todo_list`, `devcraft_todo_done`, `devcraft_todo_clear`, `devcraft_todo_set_due`, `devcraft_snapshots`, `devcraft_checkpoint`, `devcraft_checkpoint_repo`, `devcraft_sandbox`, `devcraft_sandbox_run`, `devcraft_tasks`, `devcraft_logs`, `devcraft_telemetry`, `devcraft_analyze`, `devcraft_lock`, `devcraft_skill_read`, `devcraft_freshness`, `devcraft_graphs`, `devcraft_workflow`, `devcraft_craft_build`, `devcraft_craft_smoke`, `devcraft_service`, `devcraft_restart`, `devcraft_pin`, `devcraft_move`, `devcraft_docker`, `devcraft_ports`, `devcraft_open`, `devcraft_reveal`, `devcraft_focus`, `devcraft_find`, `devcraft_recent`, `devcraft_reveal_repo`, `devcraft_doctor`, `devcraft_adn_status`, `devcraft_adn_search`, `devcraft_github_activity`, `devcraft_ci_failures`, `devcraft_claude_usage`, `devcraft_setup_get`, `devcraft_setup_set`).
  - **`processes`**: Detects running DevCraft processes and terminates duplicate or >=12h stale `devcraft-mcp` workers while protecting the current PID.
  - **`todos`**: Personal todo storage in `.devcraft/todos.json` with due-date sorting and prefix completion.
  - **`inventory`**: `devcraft_inventory` (read only). Finds installed IDEs, terminal clients, coding-agent CLIs and LLM harnesses by name along PATH and known folders, optionally reads `--version`, probes Ollama, llama-server and LM Studio over loopback, and remembers when each last answered in `.devcraft/inventory_seen.json`. Arguments: `versions`, `probe`, `category` (`ide`, `terminal`, `coding_agent`, `harness`).
  - **`board`**: Computes Kanban columns (`inbox`, `ready`, `active`, `review`, `blocked`, `done`, `quiet`) from working-tree facts and enforces drag/move rules. Lanes split claimed checkouts by holder (`cursor`, `opencode`, `agy`, `claude`) plus `unclaimed`; column WIP caps are Inbox 20, Active 3, Review 10.
  - **`fleet` & `graphs`**: Scans workspace checkouts, counts 26-week commit activity, source lines, languages, tags, authors, and weekday distributions. The night sky is drawn in `devcraft-app` (`sky_ui.rs`, places in `sky_map.rs`): drag turns, right drag moves, the wheel zooms once the pointer has moved onto the sky, double click resets, Drift switches the slow turn off.
  - **`ports`**: Reconciles `mcp-central-docs/operations/WEBAPP_PORTS.md` and `fleet-start.config.ps1` files against live TCP listeners (`127.0.0.1`).
  - **`nssm`**: NSSM-managed services: list (no admin), health test (TCP and HTTP probe of every listening or named port, log tails), and create, edit, remove, start, stop, restart through one elevated PowerShell script per action (one UAC prompt). Secret environment values are masked.
  - **`lunch`**: Today's set lunch menus from `.devcraft/lunch.json`: text pages are parsed (weekday headings, soups, dishes, prices), picture sheets are cached and shown.
  - **`services`**: Queries Windows services via `sc.exe` and performs safe NSSM restarts (`sc.exe stop` -> `sc.exe start` -> verify port listener).
  - **`backup`**: Atomic file snapshots stored in `.devcraft` (Time Machine).
  - **`sandbox`**: Executes commands inside Docker containers or isolated local subprocesses with explicit confirmation.
  - **`freshness` & `workflows`**: Audits `*craft` apps for release/debug binaries, `CHANGELOG.md`, `HELP.md`/docs, and menu bar compliance, and queues SOP requests under `.devcraft/workflows/`.
  - **`skills`**: Embeds `skills/devcraft-workflow/SKILL.md` and `skills/devcraft-sops/SKILL.md` for both MCP `resources/read` and the `Ctrl+J` chat preprompt.
  - **`setup`**: First-run onboarding answers in `{workspace}/.devcraft/setup.json`: gh account, seven scan flags, digest/HTML timetables, stale threshold. Missing file means not onboarded yet and every reader falls back to compiled defaults.
- **`devcraft-mcp`**: Universal CLI (`status`, `audit`, `snapshot`, `ports`, `discover`, `skills`, `tool`, `serve`) and MCP 2026-07-28 `stdio` JSON-RPC server (`--mcp`). `tool` accepts `--repo/--holder/--ide/--query/--hours/--limit/--gh-account/--scan-*/--sched-*/--staleness-hours` depending on the tool (dashes, not underscores).
- **`devcraft-app`**: 24-view `egui` desktop workstation (the Lunch view is optional) built on `craft-biz-ui` (`Today`, `Week`, `Graphs`, `Checkouts`, `Git`, `GitHub`, `Docker`, `Reports`, `My Crafts`, `Storytold Apps`, `Upstream`, `Claims`, `Ports`, `Time machine`, `Sandbox`, `Services`, `Tasks`, `Logs`, `Telemetry`, `Workflows`, `Memory`, `LLM & Settings`).
- **`adn`** (`devcraft-core/src/adn.rs`): Read-only `advanced-memory-mcp` connector. `GET /health` on `127.0.0.1:10732`, streamable-HTTP handshake + `adn_search`, `sc.exe` service probe, workspace file probe. Never opens the SQLite/LanceDB files. Set `DEVCRAFT_ADN_URL` (for example `http://127.0.0.1:11261`) to search WikiCraft's vault instead, served by `wikicraft-mcp --adn-aliases serve`; servers without MCP sessions are supported.

---

## 3. Usage (GUI, CLI & MCP)

### Desktop GUI (`devcraft`)

- **Navigation Rail**: Switch across all 20 views. **Fleet** and **View** menus also jump directly to any page.
- **Memory page**: Dev-focus buttons (Doctor, Recent 24h, Reveal selected, Focus selected), daemon probe, and an `adn_search` box. Search failures that mention the writer lock mean the daemon is healthy but a stray stdio writer holds `.writer.lock` - kill the stray `advanced-memory-mcp` process, keep the NSSM daemon.
- **Telemetry page, This PC**: Health of this Windows PC, read once at start and every half hour. Nothing is changed. Warnings also show on Today and in `devcraft_doctor` under `health`.
  - *PATH*: error when Explorer has dropped the user half of the PATH, warning when fewer than 300 of about 4095 characters are left. The limit is inferred from one case (BUG-125). "PATH entries that do nothing" lists what you can remove yourself in Windows.
  - *Disks*: warns under 5% and 100 GB free, or under 10% and 20 GB; under 10% and 5 GB is an error. For an archive drive that is full on purpose click **Full on purpose**, or set `health_drives` in `devcraft_setup_set` (`F=ignore, D=20GB, G=5%`; the list replaces the old one).
  - *Memory*: warns under 10% available RAM (error under 5%) and above 90% commit charge (error above 95%).
  - *Disk errors*: System log, provider `disk`, events 7, 11, 51, 52, 153 and 154 of the last 7 days, with the letters now on that disk number.
- **Command Palette (`Ctrl+K`)**: Fuzzy-search any cockpit tool or UI action and execute it with schema-generated forms.
- **Chat Dock (`Ctrl+J` / `Window > Chat`)**: Select a local Ollama model in **LLM & Settings**, ask questions about stale repos, failing logs, or port conflicts, and approve/deny any write tool call inline.
- **Headless Smoke & Screenshots**:
  ```powershell
  cargo run -p devcraft-app -- --smoke
  cargo run -p devcraft-app -- --screenshot target\shots\today.png --view 0
  ```
  `--screenshot` saves after ten frames, before the git scan and the app list are read. For a full page, open the window, wait for the scan and capture it.

### CLI (`devcraft-mcp`)

Run subcommands directly from PowerShell or scripts with JSON output:

```powershell
# Workspace & port audits
cargo run -p devcraft-mcp -- status
cargo run -p devcraft-mcp -- audit
cargo run -p devcraft-mcp -- ports
cargo run -p devcraft-mcp -- discover mcp

# Cockpit tools
cargo run -p devcraft-mcp -- tool devcraft_status
cargo run -p devcraft-mcp -- tool devcraft_refresh
cargo run -p devcraft-mcp -- tool devcraft_upstream
cargo run -p devcraft-mcp -- tool devcraft_claim --repo devcraft --holder cursor
cargo run -p devcraft-mcp -- tool devcraft_claim --repo devcraft --holder claude --args session=$env:CLAUDE_CODE_HOST_SESSION_ID

# Dev-focus QoL pack (one dev, four IDEs)
cargo run -p devcraft-mcp -- tool devcraft_focus --repo devcraft --holder opencode --ide opencode
cargo run -p devcraft-mcp -- tool devcraft_find --query craft
cargo run -p devcraft-mcp -- tool devcraft_recent --hours 24
cargo run -p devcraft-mcp -- tool devcraft_reveal_repo --repo devcraft
cargo run -p devcraft-mcp -- tool devcraft_doctor

# Memory / advanced-memory-mcp (read-only, daemon on 127.0.0.1:10732)
cargo run -p devcraft-mcp -- tool devcraft_adn_status
cargo run -p devcraft-mcp -- tool devcraft_adn_search --query fleet --limit 2
# Same against WikiCraft vault spaces (wikicraft-mcp --adn-aliases serve on 11261)
$env:DEVCRAFT_ADN_URL = 'http://127.0.0.1:11261'; cargo run -p devcraft-mcp -- tool devcraft_adn_status

# Onboarding answers (same file the setup wizard writes)
cargo run -p devcraft-mcp -- tool devcraft_setup_get
cargo run -p devcraft-mcp -- tool devcraft_setup_set --gh-account sandraschi --scan-telemetry false --sched-digest-mins 120

# Bundled skills
cargo run -p devcraft-mcp -- skills list
cargo run -p devcraft-mcp -- skills show devcraft-workflow

# Personal todos (same file the Today You section shows)
cargo run -p devcraft-mcp -- tool devcraft_todo_add --title "Buy milk" --due today
cargo run -p devcraft-mcp -- tool devcraft_todo_list
cargo run -p devcraft-mcp -- tool devcraft_todo_done --id t1a2b3
cargo run -p devcraft-mcp -- tool devcraft_todo_clear
cargo run -p devcraft-mcp -- tool devcraft_todo_set_due --id t1a2b3 --due tomorrow
# (The desktop section is now the Todos card: due picker, optional note, Move menu per item.)

# What is installed, and are the local LLM servers up (read only)
cargo run -p devcraft-mcp -- tool devcraft_inventory
cargo run -p devcraft-mcp -- tool devcraft_inventory --args category=coding_agent

# GitHub activity, this week vs last week (cached snapshot unless refresh)
cargo run -p devcraft-mcp -- tool devcraft_github_activity
cargo run -p devcraft-mcp -- tool devcraft_github_activity --refresh true

# Failed CI runs on the setup watchlist (cached snapshot unless refresh)
cargo run -p devcraft-mcp -- tool devcraft_ci_failures
cargo run -p devcraft-mcp -- tool devcraft_ci_failures --refresh true

# Claude week: weekly limit used against week elapsed (reads the stored reading)
cargo run -p devcraft-mcp -- tool devcraft_claude_usage
```

### NSSM services (Services page)

- **List** (`devcraft_nssm_list`): every service whose program is `nssm.exe`, with state, start mode, application, parameters, folder, logs, the processes NSSM started and the ports they listen on. Ports named in the parameters or the environment are listed too. Reading needs no administrator.
- **Test** (`devcraft_nssm_health`): connects to each port, sends `GET /`, reads the last lines of the stdout and stderr logs, and says healthy, degraded, down or disabled with the reasons.
- **Start, Stop, Restart** (`devcraft_nssm_control`): through the service control manager as you first; if Windows says access denied, through NSSM elevated (one UAC prompt). DevCraft never kills the child process (NSSM would start it again).
- **New service, Edit, Remove** (`devcraft_nssm_install`, `devcraft_nssm_edit`, `devcraft_nssm_remove`): one UAC prompt each. Edit changes only the fields that differ. Secret environment values are shown as `***`; the environment is only written when "Change the environment" is ticked, and every `***` must be replaced by the real value first. Remove needs the service name typed again.
- **From the CLI**: `devcraft-mcp tool devcraft_nssm_health --args name=speech-mcp`; `devcraft-mcp tool devcraft_nssm_control --args name=speech-mcp --args action=restart --args confirm=true --args elevate=true`.

### Lunch (QoL)

- Off by default. Turn it on in LLM & Settings (Setup: "Lunch page (QoL)") or on the page; it then appears in the sidebar under QoL.
- Restaurants live in `{workspace}/.devcraft/lunch.json` and are edited on the page (Restaurants). Defaults: Gasthaus Orlik (Spittelauer Platz 1) and The Golden Harp Alsergrund (Alserbachstraße 37).
- Two kinds: **text page** (the week as text under German weekday headings; today's soups, dishes and prices are shown, "Show the week" shows the rest) and **picture** (a weekly sheet published as an image; DevCraft shows it as published and does not read its text).
- Menus are fetched with curl, cached in `.devcraft/lunch/`, and fetched again after three hours or on a new day. Nothing is fetched while the page is off. `devcraft-mcp tool devcraft_lunch` answers from the cache; `--args refresh=true` fetches now.

### Blogs (QoL)

- Off by default. Turn it on in LLM & Settings ("Blogs page (QoL): morning reading") or on the page; it then appears in the sidebar under QoL.
- Sources live in SQLite (`{workspace}/.devcraft/devcraft.db`, tables `blog_sources` and `blog_posts`) and are edited on the page (Sources): enable checkbox, name, feed URL and page, add, remove, `Defaults` restores the 8 verified AI-blogger suggestions. Removed bloggers can be re-added from the suggestion cards.
- Feeds are fetched with curl, cached as XML in `.devcraft/blogs/`, parsed as RSS/Atom by hand (HTML links as fallback), and fetched again after three hours. Nothing is fetched while the page is off; history is capped at three months per source. `devcraft-mcp tool devcraft_blogs` answers from the cache; `--args refresh=true` fetches now.
- The Today "Morning reading" card shows the latest post per enabled source with a blogger dropdown and per-blogger history. It reads the cache only and never fetches.

### Claude week (`devcraft-mcp statusline`)

The Today card "Claude week" and `devcraft_claude_usage` compare how much of the weekly Claude limit is used with how much of the week has passed.

- **Feed**: Claude Code passes `rate_limits` (5-hour and 7-day `used_percentage` and `resets_at`) to its status line command on stdin. Make `devcraft-mcp statusline` that command in `~/.claude/settings.json` (use the full path to the binary; this replaces an existing status line):

```json
{
  "statusLine": {
    "type": "command",
    "command": "devcraft-mcp statusline"
  }
}
```

- **What it does**: stores the reading in `{workspace}/.devcraft/claude_usage.json` and prints one line, for example `Claude week 60% used / 44% elapsed, 16 pts hot, 3d 21h left`. It always exits 0 and always prints a line, also on bad input.
- **Week end**: the feed's `resets_at`; without a feed, Saturday 10:00 local time.
- **Limits**: the reading refreshes only while a Claude Code session is running on this machine (Claude Desktop and claude.ai use the same weekly limit but do not feed the file). `rate_limits` is sent for Pro and Max subscriptions, after the first API response of a session. Only the all-models weekly limit is in the feed, not the model-specific weekly bar that `/usage` shows. A reading older than 60 minutes is shown as a lower bound ("at least"); one from before the current week is dropped.
- **Privacy**: the statusline feed reads no Claude credentials and calls no Anthropic endpoint. The pull below does both.
- **Pull (for Claude Desktop only use)**: opening Today pulls the limits from Anthropic once (at most once a minute) and the card's Refresh button pulls again. `devcraft_claude_usage` does it with `pull=true`. This is unofficial on both ends: it calls the undocumented `GET https://api.anthropic.com/api/oauth/usage` endpoint, which may change or disappear, and it authenticates with the Claude Code sign-in in `~/.claude/.credentials.json`. When that access token has expired, DevCraft exchanges the stored refresh token for a new pair and writes it back to that file, as Claude Code does. Run `claude` once and use `/login` to create the sign-in; without it the card says "No Claude Code sign-in found". Tokens go to curl on stdin, never on a command line, and are never logged. Set `DEVCRAFT_NO_USAGE_PULL` to stop the pull on open (Refresh still pulls).

### Tailnet companion (`devcraft-mcp serve`)

Opt-in and off by default. Serves the same `todos.json` to iPad Safari and to JSON clients over the Tailnet only:

```powershell
cargo run -p devcraft-mcp -- serve
```

- **Binds** `127.0.0.1` plus the Tailscale IPv4 on port `11259`. Never `0.0.0.0`, never Funnel. `--bind localhost` for desktop-only testing.
- **Auth**: sign in once at `/login` with the token in `{workspace}/.devcraft/mobile.token` (created on first run); the form is a password field, so the iPad can save it. That starts a session cookie (HttpOnly, SameSite=Strict, Secure behind HTTPS). `?token=` on a page URL still works once: it sets the cookie and redirects to the clean URL, so the token does not stay in history or links. Scripts use `Authorization: Bearer` (or `?token=` on `/api/` paths) and get no cookie. Posts that rely on the cookie are refused when they come from another site. Missing/bad token returns `401`; delete `mobile.token` to rotate it.
- **Tailscale identity (optional)**: list Tailscale logins, one per line, in `{workspace}/.devcraft/mobile.allow`. Behind `tailscale serve` those users sign in with no token. The identity header is honoured only on the loopback connection from the proxy and ignored everywhere else. No file means off.
- **HTTPS**: run `devcraft-mcp serve --bind localhost`, then `tailscale serve --bg --https=11259 http://127.0.0.1:11259` and open `https://<goliath>.<tailnet>.ts.net:11259/`. Tailnet only; do not use Funnel. Undo with `tailscale serve --https=11259 off`. Plain HTTP on the Tailscale IP still works, but without HTTPS the cookie cannot be marked Secure.
- **Routes**: pages `GET /` (Today digest), `/board`, `/todos`, `/git`, `/github`, `/crafts`, `/tasks`, `/reports`, `/more`; JSON `GET /api/status|digest|board|git|crafts|todos`; `POST /api/refresh` (background rescan), `POST /api/todos|todos/done|todos/clear`.
- **Skins & PWA**: pages theme from CSS `:root` variables mapped to the desktop `skin.json` (9 palettes); `?skin=` overrides per load and the More page has a picker. `GET /manifest.webmanifest`, the icons and Apple web-app meta tags let iPads install it home-screen as a standalone app. There is no service worker (the pages are live server-rendered data, so offline caching would show stale boards, and iOS installs without one), and no JavaScript. An installed iPad app keeps its own cookies, so sign in again inside it once.
- **Public probe**: `GET /api/health` needs no token (liveness only, reveals nothing) for fleet health checks.
- **iPad**: open the HTTPS address (or `http://<goliath-tailnet-ip>:11259/`), sign in, then Share, Add to Home Screen. Desktop, MCP, and iPad all read/write the same file.

### MCP `stdio` Server (`devcraft-mcp --mcp`)

Configure your IDE (`Cursor`, `Antigravity`, `Claude`, `OpenCode`) to launch `devcraft-mcp.exe --mcp` over `stdio`:

- **Protocol**: MCP `2026-07-28` (`initialize`, `tools/list`, `tools/call`, `resources/list`, `resources/read`).
- **Stdout discipline**: `stdout` is 100% JSON-RPC; all diagnostics go to `stderr`.
- **Resources**: Exposes `skill://devcraft-workflow/SKILL.md` and `skill://devcraft-sops/SKILL.md`.
- **Folder lock**: `--allow-path DIR` (repeatable) limits the files a client can reach to these folders; `--require-allow-path` refuses to start without one. The workspace (`--root`) has to be inside. Sessions, skills and settings of other coding agents are only given out when their folders are allowed too. Refused under a lock: installing a service or changing what it runs, `devcraft_logs`, `devcraft_analyze`, `devcraft_media` and `devcraft_nssm_health`, which read all over the PC, and `devcraft_sandbox_run` without Docker.
- **What the lock does not cover**: services, processes, network addresses, and what a repository's own scripts do when they are started. Hard links cannot be recognised, and a repository's own git settings can name further places. `devcraft_doctor` leaves out the OpenCode plugins. Usage meters still read numbers from the agents' folders.
- **Setup**: `devcraft-mcp mcp setup --root DIR --allow-path DIR` registers the server with your AI clients, including the lock and the other start options. An existing entry with other options is left alone and reported; `--force` replaces it.
- **Failures** have `isError: true` and stop a `batch`; the details are in the answer.

---

## 4. Tips & Tricks

- **First run answers three questions**: where the repos are, which gh account, and which scans run on what timetable. Skipping the wizard just asks again next launch; the Setup card on LLM & Settings edits the same file any time.
- **Hilltop mode**: leave the window on the second screen all day. It re-scans on the digest timetable from Setup (status bar shows `auto 120m`; `0` means manual refresh only). Freeze animated backdrops for a still, cheap window.
- **Drag across lanes to claim**: dropping a card into a holder lane claims it there; dragging back to Unclaimed releases it. Column rules still apply on top.
- **Reports open on click**: the Reports page is compact cards now; one click reveals the file, no separate Open button. The log-scaled strip on top flattens no one: one ancient file cannot hide the rest.
- **Week is the plan, not the archive**: the Gantt shows open todos due in the next 7 days; drag a diamond to another day to reschedule, double-click to tick off. Dateless todos wait in Backlog below; select one and pick a day.
- **One-call focus**: `devcraft_focus` claims + pins + opens a repo for your holder/IDE. Use it from the Memory page (Focus selected) instead of three separate clicks.
- **Find before you scroll**: `devcraft_find` matches scanned checkouts by substring; `devcraft_recent --hours 24` lists what actually moved. Both are read-only and instant.
- **Memory first, DB never**: the Memory page probes `advanced-memory-mcp-daemon` (`RUNNING`?), `GET /health`, and `memory.json` size. Search runs `adn_search(operation=query)` over streamable HTTP - DevCraft never opens the vault DB, so it cannot corrupt the index.

- **Fast Read-Only Status**: Call `devcraft_status` before `devcraft_refresh` when you only need cached counts, claims, stale alerts, and digest age - `devcraft_status` does not walk all sibling git directories.
- **Skins & Daylight Mode**: Use the top-bar `Skin` button + Sun/Moon toggle (or **LLM & Settings**) to switch across 9 studio palettes and 5 card frame decorations. Animated backdrops live only inside the content area; if the motion bothers the GPU, uncheck **Animate backdrop** in the skin card to freeze one still frame.
- **Stale MCP Process Cleanup**: Open **Services** (or run `devcraft-mcp tool devcraft_kill_stale_processes`) to inspect running `devcraft-mcp` instances and stop stale duplicates without affecting the active session.
- **iPad Todos on the Tailnet**: Run `devcraft-mcp serve` on the desktop, then open `http://<tailnet-ip>:11259/` (or the HTTPS address, see the Tailnet companion section) in iPad Safari and sign in. Same `todos.json` as the Today You section; `GET /api/health` stays public for fleet probes.
- **Upstream Never Fetches**: `Upstream` and `devcraft_upstream` read local git history in `_upstream/*` (last 24h commits, diff stats, latest tag, `CHANGELOG.md` tail) without touching the network.
- **Keyboard-First Navigation**:
  - `Ctrl+K`: Open Command Palette
  - `F1`: Open Keyboard Shortcuts cheat sheet
  - `Ctrl+J`: Toggle the right-hand Ollama Chat Dock
  - `Ctrl+,`: Open **LLM & Settings** (Preferences)
  - `Esc`: Close any open modal or Help Center window
- **Log & Task Triage**: In **Tasks** or **Logs**, select any entry and run `devcraft_analyze` (using its `task:` or `log:` id) to extract failure lines and stack traces without opening huge log files manually.
- **Fold the dashboard**: click any card title on Today to collapse it; Collapse all and Expand all sit above the charts. DevCraft remembers the folded cards in `.devcraft/ui.json`.
- **Todos, not a calendar**: the Todos card holds a title, an optional day and an optional note. Use Move to change the day. There are no notes pages and no calendar entries; the Week page plots todos that have a day.
- **Inventory first when an agent will not start**: the Inventory page shows whether the agent's CLI is installed where DevCraft looks, and whether its model server is answering. Tools in an unusual folder: set `DEVCRAFT_INVENTORY_DIRS` (separated like PATH).
- **Non-Destructive SOP Queueing**: `devcraft_workflow` writes a markdown request to `.devcraft/workflows/` and never edits the target repository directly.

---

## 5. Common Pitfalls & Safety

- **Port Conflicts (`WEBAPP_PORTS.md`)**: Never hardcode a port. Always check the **Ports** page (`devcraft_ports`) and claim ports via `mcp-central-docs/fleet-gate/claim_ports.py`, which cross-checks `WEBAPP_PORTS.md` and every `fleet-start.config.ps1`.
- **NSSM Service Restarts**: Never restart an NSSM-managed Windows service by killing its child process (`taskkill` / `Stop-Process`) - NSSM will respawn or orphan state. Use `Services` (`devcraft_restart`) or `sc.exe stop <name>` followed by `sc.exe start <name>`, then verify a **new PID** owns the expected port.
- **llama-server went missing (the Inventory page calls it "went missing")**: DevCraft itself does not need llama-server, but any agent or harness whose model provider points at it does (default `127.0.0.1:8080`). When the server is gone those clients fail with "connection refused", ECONNREFUSED or "fetch failed", or sit on "thinking" because they retry a dead endpoint quietly. The Inventory page probes `/health` and tells the cases apart: **stopped** (nothing listens, no process), **not answering** (a process or an open port without a valid answer: wedged, or on another port), **loading** (HTTP 503 while the model loads; normal for minutes with a large GGUF) and **port taken** (something else answers there). Recovery, in order: (1) confirm with `curl.exe -s http://127.0.0.1:8080/health`, a healthy server returns `{"status":"ok"}`; (2) look for a leftover process, it holds GPU memory and makes the next start fail with out of memory; (3) start it in a visible terminal first so the errors are readable, for example `llama-server -m <model.gguf> --host 127.0.0.1 --port 8080 -c 65536 -ngl 99 --jinja` (`--jinja` is needed for tool calls; if VRAM is short lower `-c` or `-ngl`, or use a smaller quant); (4) if it runs as an NSSM service, restart it from Services and never kill its child process; for a plain process wedged after waiting about ten minutes with no GPU activity, kill the whole tree (`taskkill /PID <pid> /T /F`); (5) make it stay up by running it as an NSSM service with restart on exit; (6) while it is down, point the harnesses at Ollama (`ollama launch <agent> --model <model>`). If llama-server runs on another port, set `DEVCRAFT_LLAMA_SERVER=127.0.0.1:<port>`; if its binary is off PATH, `DEVCRAFT_LLAMA_SERVER_BIN`. A runtime counts as gone only if DevCraft saw it answering before; one that was never started is simply shown as stopped.
- **Worktree & Git Hygiene**:
  - Linked git worktrees appear as child cards (`<repo>#<worktree>`). They follow their parent checkout's column and intentionally refuse independent Kanban drags.
  - Columns `Review`, `Blocked`, and `Quiet` are computed from working-tree state (dirty files, unpushed commits, `.git/index.lock`, unmerged paths) and cannot be overridden by dragging.
  - A stale `.git/index.lock` forces a repo into `Blocked` until cleared.
- **Commit Size & Backup Discipline**: Keep commits to a **maximum of 10 files** per commit and per script invocation. When editing 3+ files, create timestamped `.bak` backups first or run `devcraft_checkpoint` / `devcraft_checkpoint_repo`.
- **Safety Gates**: Mutating operations (`devcraft_workflow`, `devcraft_craft_build`, `devcraft_sandbox_run`) require explicit `confirm: true` (and UI arming) before execution. All crates enforce `#![forbid(unsafe_code)]` and deny `unwrap_used`, `expect_used`, and `panic`.
- **Black window for minutes in a VirtualBox VM**: in a Windows 11 guest with VirtualBox 3D acceleration on (Guest Additions Mesa SVGA3D driver; a console reports `Mesa: SVGA3D; build: RELEASE` and `Mesa: 24.0.2`), the first start of DevCraft showed a black window for several minutes and then drew normally (seen 2026-12-01, 3D acceleration left on). Wait before killing it. Up to 0.11.0 `devcraft.exe` holds the terminal until the window closes, so commands pasted after it wait too. If it stays black far longer, try `WGPU_BACKEND=dx12`, or turn off Enable 3D Acceleration in the VM's Display settings. What blocks the first frame is not known yet, see Planned Extensions.

---

## 6. Planned Extensions

- **Fast first frame in VMs** (craft-biz-ui, all craft apps): find out what keeps the window black for minutes on a first start under VirtualBox Mesa SVGA3D (shader compilation, adapter setup, or the first fleet scan), and draw a status frame before that work so the window never looks dead.
- **Live Telemetry Auto-Thresholds**: Configurable alert thresholds on the **Telemetry** view (`12000–12008` stack) with one-click jump to matching **Logs** entries.
- **Multi-Provider Chat Routing**: Optional fallback beyond local Ollama (`127.0.0.1:11434`) in **LLM & Settings** while keeping local-first defaults.
- **Worktree Diff Preview**: Inline diff summary in the detail drawer for `<repo>#<worktree>` child cards before launching an IDE.
- **Batch Freshness Runner**: One-click sequential `--smoke` verification across all stale `*craft` apps with summary export.

---

## 7. Other Crafts

| Craft / Component | Role in Ecosystem | How DevCraft Interacts |
| :--- | :--- | :--- |
| **`CraftDeck`** (`craft-deck`) | Installs and updates Craft desktop apps and MCP bundles | Lists installed apps; DevCraft monitors their freshness |
| **`TaskCraft`** (`taskcraft`) | Issue & task tracker across the fleet | DevCraft attaches TaskCraft keys (e.g. `BC-12`) to checkout cards without creating duplicate issues |
| **`craft-biz` / `craft-biz-ui`** | Shared `egui` shell, menu bar bookends, command palette, Help Center | `devcraft-app` runs on `craft-biz-ui`'s `Shell` and `SuiteApp` trait |
| **`craft-sandbox-vbox`** | Isolated VM/sandbox execution environment | Complementary to DevCraft's Docker/subprocess **Sandbox** view |
| **`_upstream/*`** | Read-only Storytold reference clones (`celcraft`, `cadcraft`, etc.) | Tracked on **Upstream** (`devcraft_upstream`); never modified directly |
