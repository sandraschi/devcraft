# Changelog

## Unreleased

- **Two sessions of one agent no longer share a claim** (2026-12-31): `devcraft_claim`, `devcraft_release`,
  `devcraft_focus` and `devcraft_move` take a `session`, and a claim belongs to that session, as with `stig.ps1`.
  Another Claude session is refused and told who holds the repo. Claude sessions pass their session id; without one
  the answer carries a note. Claims without a session still count for every session of their agent, and a claim
  written on `.` or on the full path of the repo is now seen as a claim on the whole repo.
- **The commit hook tells sessions apart too** (2026-12-31): the stale-base guard in `.githooks/commit-msg` uses the
  claim of the committing session and counts only commits with its `Agent-Session:` trailer as its own.
- **"Starship Console" on the phone pages and in the docs**: the space skin has the same name there as in the app. Old links with `?skin=LCARS` still work.

- **`mcp setup` is careful with client files** (2027-01-01): it could break a Codex `config.toml` in which the server
  was written with quotes or in an inline table. On Linux and macOS a private file stays private and keeps its owner,
  and a linked one stays a link. `--live` no longer overwrites the backup of the original file. A mapped network drive
  is refused as `--allow-path` at once, and the message about an entry that was left says what `--force` overwrites.
- **craft-biz 0.3.13** (2027-01-01): the saved zoom is applied once the window has its size, and the AI chat opens no
  console window.

## 0.11.2 - 2026-12-31

- **Task-oriented User Guide (`docs/guide/`)** (2026-12-31): 8 chapters covering Getting Started, Today/Week/Todos, Checkouts Kanban & 3D Graphs, My Crafts/Storytold Apps, NSSM Services/Ports/PC Health, Agents/Inventory/Claude Week, and CLI/MCP/Troubleshooting.
- **`Help -> User Guide...` menu item** (2026-12-31): opens the local `docs/guide/index.md` next to the binary (with GitHub fallback).
- **Offline PDF & EPUB 3 Owner's Manual** (2026-12-31): rebuilt directly from `docs/guide/` (17 pages).

## 0.11.1 - 2026-12-29

- **No console window beside the app** (2026-12-29): the installed app opened a black window next to its own, and
  the programs it asks (git, docker, PowerShell and others) now start hidden instead of each opening one. AI tools
  opened from DevCraft and a craft app's own build keep a window. When DevCraft cannot start, a message box says why.

## 0.11.0 - 2026-12-29

- **The sidebar follows the skin** (2026-12-29): after a start with `--skin` the sidebar and the bars kept the
  colours of that skin while the page showed another one, for example a light sidebar beside a dark page.
  `--skin` now sets the skin of the whole window.
- **DevCraft starts on a PC without the Visual C++ runtime** (2026-12-28): both programs needed a file
  that a fresh Windows does not have, so the installed app did not start there. The runtime is now built in.
- **`devcraft_sandbox_run` needs `confirm=true`** (2026-12-27): without it the call is refused. Restart AI clients after the update so that they start the new server.
- **The folder lock of the MCP server holds** (2026-12-28): with `--allow-path`, a path like
  `http://../../other/x`, a repository name with `..`, a snapshot tag, a link in the workspace or a
  resource could lead out of the allowed folders. Files are now checked in the form in which they are opened,
  the workspace itself has to be inside, and unknown arguments are refused. A locked server works by itself and
  not through the DevCraft window, which does not know the lock; `--connect` with a lock is an error.
  - `mcp setup` registers the client with the options it was given, so the lock is not lost. It ends with
    an error when an existing entry was left as it was.
  - Failures come back as errors, also inside `batch`: sandbox runs, smoke tests and builds with an exit
    code, services that did not start, processes that were not stopped, files a snapshot could not save.
  - `devcraft_focus`, `devcraft_mcp_copy_server`, `devcraft_agy_skill_install`, `devcraft_agy_skill_delete`
    and `devcraft_opencode_session_update` are labelled as reaching other programs.
  - A snapshot keeps files of the same name from different folders apart; the later one replaced the earlier one.
  - `devcraft_open` takes the name of a repository only, no path. `devcraft_checkpoint_worktree` keeps its
    snapshots in the workspace, where `devcraft_snapshots` lists them.
- `devcraft_sandbox_run` without Docker works on Linux and macOS too; it always started the Windows shell.
- **Canary MCP & Live GUI Control Upgrade** (2026-12-27): `devcraft-mcp` now runs on shared `craft-biz::mcp` + `craft-mcp-connect` (pinned `77987aa`), replacing the hand-rolled stdio loop. Adds MCP tool annotations (`readOnlyHint`/`destructiveHint`/`openWorldHint`) on all 92 tools, `--compact` Core mode (11 tools with `find_commands`, `describe_command`, `call_command`, and transactional `batch` with `dry_run` + `_meta.progressToken` progress), `--param-check off|warn|strict`, `--structured`, `--allow-path`/`--require-allow-path`, `resources/templates/list` (`devcraft://skill/{name}`, `devcraft://repo/{name}`), `resources/subscribe`, workflow `prompts` (`fleet-triage`, `repo-handover`, `ci-investigate`), `completion/complete`, loopback Streamable HTTP (`--http` with Bearer auth + `Host`/`Origin` DNS-rebinding guard + `Mcp-Session-Id`), Auto/Bridged/Headless live GUI bridging, and `devcraft-mcp mcp setup` across 11 AI clients. `devcraft-app` bumped to the same `craft-biz-ui` rev, gaining `--control PORT`, opt-in live GUI control, and `Help > Connect AI Assistants...`.
- **Welcome screen follows the craft standard** (2026-12-24): its colours come from the active skin, so it is
  readable in light skins too (it was fixed dark blue before). The three pills report real state: checkouts
  read (or "Reading git n/m", "Git not read yet"), bundled skills, and the AI chat model ("no model chosen"
  in the warning colour). The constant "Fleet Gate: Ready" pill is gone. A Help button sits in the footer and
  card text is left-aligned. Tests check text contrast (4.5:1) in all 11 skins and draw the screen in a light
  and a dark skin.
- The night sky's controls (group by, search, drift, reset, replay) and the Graphs measure button have automation
  ids (`sky.*`, `graphs.measure`), so the demobench tour can drive them in any language.
- **PC health warnings** (2026-12-24): DevCraft flags a Windows PATH that is too long or nearly so, nearly
  full disks, little available RAM, a commit charge near its limit, and disk errors Windows logged in the
  last 7 days. They show as a card on Today, on the Telemetry page under "This PC" with the measured value,
  the limit and what to do, as a badge on Telemetry, and as `health` in `devcraft_doctor`.
  - PATH: an error when Explorer has really dropped the user half (`RegenerateUserEnvironment`, read only),
    a warning with fewer than 300 of about 4095 characters left. Entries that do nothing are listed:
    duplicates, missing folders, empty entries, unexpanded `%VAR%`. DevCraft never changes the PATH.
  - Disks: "Full on purpose" stops the warning for one drive; `devcraft_setup_set` takes `health_drives`,
    for example `F=ignore, D=20GB, G=5%`. Google Drive and `subst` letters are listed but not judged.
  - The check takes two to three seconds; `devcraft_doctor` with `health=false` skips it. Windows only.
- README screenshot of Graphs retaken with 0.10.0 (2026-12-23): it shows the 3D night sky.

## 0.10.0 - 2026-12-23

- **Night sky in 3D** (2026-12-23): the sky on the Graphs page turns, zooms and drifts (the drift has a
  switch that is remembered). Checkouts sit in groups by language or by craft domain, the newest commits
  nearest the middle of a group. It shows every checkout with commits instead of the 72 busiest, sizes no
  longer stop growing at 124 commits, and the ones touched in the last seven days glow. Click a star for
  its details, search to fly to one, and replay the 26 weeks. `devcraft_graphs` still answers with the
  72 busiest and now says which were touched in the last seven days. An older measurement needs one
  "Measure again" for the replay and the glow.
- README screenshots retaken with 0.9.0 (2026-12-23): Today, Graphs, Checkouts, and new ones of My Crafts
  and Storytold Apps. The old ones showed 0.2.0.

## 0.9.0 - 2026-12-23

- **Storytold Apps** (2026-12-22): a page for the 20 installed craft apps, with a tab per topic and a
  card per app: version, Open, and which agents have its MCP server on or off. Jobs on a checkout you
  pick: PDF manual, fleet spreadsheet, release slides from CHANGELOG.md (DeckCraft), copies of the
  `docs/screenshots` PNGs at 1200 pixels (PhotoCraft) and a report on the release exe (Craft Anything).
  New tool `devcraft_storytold`; `devcraft_export` takes the three new kinds. 91 tools.
- **Media libraries tab** (2026-12-22): on the Storytold Apps page, through MagpieCraft: items and size
  per kind, whether Plex, Calibre, Immich and Jellyfin can be read, a search over every library, and
  Open MagpieCraft. DevCraft has no client of its own for them. New tool `devcraft_media`. 92 tools.
- **Thirteen more jobs on Storytold Apps** (2026-12-22), also as `devcraft_export` kinds. From the newest
  release in CHANGELOG.md: an A4 sheet (DesignCraft), a title clip (EffectCraft), a mail draft that is
  never sent (MailCraft). From `docs/screenshots`: a video (FilmCraft), a GIF (AniCraft), AVIF copies
  (LightCraft). From files git tracks: Mermaid flowcharts as SVG (FigCraft), SVG as PNG (VectorCraft),
  sounds as FLAC (SoundCraft), DXF and DWG as PDF (CADCraft), STEP as STL (SolidCraft), pictures of 3D
  models (TextureCraft), a PDF check (PdfCraft). One bad file does not stop the others: it is listed in
  `not-converted.txt`. More than 100 files are refused. TextureCraft's renderer sometimes never
  returns; the job stops it after 10 seconds and tries twice more.
- **My Crafts** (2026-12-22): the Craft apps page now has a tab per domain (Business, Shops, Robotics
  and electronics, Maker and 3D, Media and music, AI and agents, Developer and system, Science and
  thinking, Life and leisure) with a card per app: Open, Smoke check, PDF manual, Folder, Details.
  The old table is under All, with a Group column that marks a repo in no group as ungrouped.
- The one-line text of a craft app is the first paragraph of its README, not its title.
- **Runway warning on Today** (2026-12-22): a card appears when a coding agent is ahead of its week,
  will run out more than 24 hours before its reset, or has reached its limit. No card when none is.
- **Export card on Reports** (2026-12-22): one click makes a PDF manual of a checkout (README,
  INSTALL and HELP) or a fleet spreadsheet, through the installed WordCraft, PdfCraft and GridCraft.
  Files go to `.devcraft/exports`. Also a tool, `devcraft_export`. 90 tools.
- `devcraft_refresh` scans eight checkouts at a time: 31 seconds for the whole workspace on Goliath,
  where the old scan had not finished after two minutes.
- Opening a report passes Explorer a plain path instead of one with the `\\?\` prefix.

## 0.8.2 - 2026-12-22

- **Shared state is no longer lost between processes** (2026-12-22): the window, every IDE's
  `devcraft-mcp` and the iPad companion each kept their own copy of todos, claims, pins, snoozes and
  task keys, and every write replaced all five files from that copy. Tools now read the files again
  before they run, and writes hold `.devcraft/state.lock` and go through a temporary file. Four
  servers adding 40 todos at once: 0.8.1 kept 2, this build keeps 40. Restart running servers after
  the update, older ones do not take the lock.
- **A damaged state file is no longer replaced with an empty one**: the change is refused and the
  message names the file.
- **Long-running servers see the new digest, CI and GitHub snapshots** instead of the ones from when
  they started.
- **CI red means red now**: a later green run on the same workflow and branch clears a failure, and a
  snapshot of repos that are no longer watched is ignored.
- **iPad companion**: umlauts and other non-ASCII text in todos arrive intact.
- **Claude transcripts** show local time, like the other agent tabs.
- Four crashes on non-ASCII text at a cut position fixed (companion forms, blog dates, Antigravity
  dates, OpenCode plugin errors).
- **Runway** (first part): `devcraft_runway` and a block on the Agents Overview tab show, per agent,
  used percent, reset and projected run-out, or `unknown`. Antigravity is read with
  `agy usage --json`, only on Refresh quota or `refresh=true`. 89 tools.
- **Installer** asks to close DevCraft, and the IDEs that run `devcraft-mcp.exe`, before it
  replaces or removes files that are in use.

## 0.8.1 - 2026-12-14

- **Software renderer fallback** (2026-12-14): the window now picks its graphics adapter itself and falls back to a software rasterizer (Windows WARP) when the machine has no usable GPU, instead of showing a black window. This fixes the installed app in GPU-less VirtualBox VMs. Set `CRAFT_RENDERER=software` to force it, `hardware` to forbid it, `auto` is the default. Pinned to craft-biz v0.3.3.

## 0.8.0 - 2026-12-14

- **Agent usage block on Today** (2026-12-14): the Claude week, OpenCode this week and Antigravity this week cards now sit in one foldable block called Agent usage; the fold state is saved like the other Today sections. The Claude card gets a Sessions button that opens the Claude tab of the Agents page. The Claude week bars are recoloured: the limit-used bar is green up to the even-burn marker and takes the verdict colour beyond it (amber when hot, red when out), and the track follows the text colour so it reads on light and dark skins.
- **Status line** (2026-12-14): the bottom status bar shows what needs attention (checkouts, dirty, unpushed, CI red, Claude week pace, digest time, auto interval) instead of the long root path, and the dead Deutsch/English button is gone (craft-biz 0.3.1).
- **Skins and languages in the View menu** (2026-12-14): View > Interface Theme lists all 11 skins and View > Language lists the real locales plus Auto (system). The separate top-level Language menu is removed. Pinned to craft-biz v0.3.2.
- Linux Today goldens refreshed for the new Today layout.

- Welcome screen controls carry automation ids (`welcome.enter_workspace`, `welcome.show_on_startup`), so UI automation can leave the welcome overlay without matching its text.

- **Claude week: pull the limits from Anthropic** (2026-12-14): the Claude week card no longer
  depends on Claude Code running. Opening Today pulls the 5-hour and weekly limits once (at most
  once a minute), and the card's Refresh button pulls again; a failed pull says why on the card.
  `devcraft_claude_usage` takes `pull=true` and reports a failure as `pull_error`. New module
  `devcraft_core::usage_pull`. Unofficial on both ends: it uses the undocumented
  `GET https://api.anthropic.com/api/oauth/usage` endpoint and the Claude Code sign-in in
  `~/.claude/.credentials.json`, refreshing an expired token and writing the new pair back to
  that file. It needs one `claude` `/login` on the machine. Tokens are passed to curl on stdin,
  never on a command line. The statusline feed still works and writes the same snapshot.
  7 new tests. A live pull was verified on Goliath on 2026-12-14; the token refresh against
  Anthropic has only run against a fake transport so far.
- **iPad companion: sessions, HTTPS-ready, installable** (2026-12-13): `devcraft-mcp serve` no
  longer puts the token in every link. Sign in at `/login` (a password field the iPad can save)
  and a session cookie (HttpOnly, SameSite=Strict, Secure behind an HTTPS proxy) carries it;
  `?token=` on a page URL now signs in once and redirects to the clean URL. Cookie posts from
  other sites are refused. Optional Tailscale identity sign-in from `.devcraft/mobile.allow`,
  honoured only on the loopback proxy connection. Bearer tokens for scripts are unchanged. PWA
  manifest at `/manifest.webmanifest` with PNG icons and an apple-touch-icon, so the iPad
  installs it with a real icon. New tokens come from the OS random generator; an existing token
  file is kept. Requests are read until Content-Length is satisfied, with a 10 second timeout.
  `useless_format` clean-ups in `mobile.rs`. 17 new tests. See HELP.md, "Tailnet companion".

- **Stable automation ids** (2026-12-13): UI Automation now reports an `AutomationId` for the
  controls a driver needs, so demos and tests find them in any language. 45 of the 65
  interactive controls on the Today view carry one: the 23 nav tabs (`nav.<view>`, now also
  labelled for screen readers), the menu titles (`file`, `edit`, `view`, `fleet`, `language`,
  `window`, `help`) and their items (`run.<tool>`, `action.<id>`), the shell buttons
  (`shell.commands`, `shell.search`, `shell.signals`, `shell.theme_toggle`, `shell.zoom_reset`,
  `shell.skin_cycle`, `shell.skin_daylight`) and `devcraft.refresh_fleet` plus the todo form
  (`devcraft.todo_*`). Buttons inside the other views have none yet. Built on
  `craft_biz_ui::a11y`. No behaviour change.

## 0.7.0 - 2026-12-12

- **Full-window i18n across seven locales** (musespark): the sidebar (23 nav entries, 6 group headers), the Fleet menu, File/Edit/View/Window/Help actions, all ten page modules' chrome, and the `main.rs` page bodies translate through `tl!`/`tla!` (259 code keys, audit clean, 0 missing). English is the key and the fallback; de/fr/es are hand-translated and ja/ko/zh ship translated with a bundled CJK face (German umlauts draw from the bundled font). A `Language` menu offers Auto (follows the system locale) plus each locale; chrome repaints at draw time. Deliberately left English: dynamic counters and status lines (`format!` needs literals), paths, command lines, ids, and OS/`gh` error text. Catalogs live in `crates/devcraft-core/i18n/*.tsv`, embedded with `include_str!` so nothing is read from disk at runtime, on the shared `craft-i18n-tsv` engine with CLDR plurals and `{name}` placeholders. No new tools.

- **Owner's manual and release screenshots** (musespark): print-ready A5 PDF and EPUB 3 owner's manual (`docs/booklet/`, attached to the v0.6.1 release after the fact) plus refreshed screenshots.

## 0.6.1 - 2026-12-10

- **Today hero wraps and explains itself** (muse): the Fleet Console hero card is taller now, with two lines saying what DevCraft is and what Today shows. The action buttons (Release stale claims, Processes, Copy Status JSON) sit in their own wrapped row under the title instead of a right-aligned strip, so a squeezed-narrow dashboard no longer pushes them past the card edge. No new tools.

- **Window and exe icon from a checked-in mark** (opencode): original DevCraft mark (deep teal board, cream diamond outline, coral node dot; SVG source plus Pillow generator in `crates/devcraft-app/assets/`). Explorer shows it through `windows/app.ico` linked in `windows/app.rc` (embed-resource); the window and taskbar icon come from `assets/icon-256.png` through a new `SuiteApp::icon_png` hook. New test `bundled_window_icon_decodes` fails if the PNG stops decoding.

## 0.6.0 - 2026-12-10

- **Blogs morning briefing (SQLite-backed)** (muse): the morning's posts from 8 verified AI bloggers (Simon Willison and seven peers) with a few months of history each, on an optional Blogs page (sidebar group QoL, off by default; Setup and the page itself turn it on) and as read-only `devcraft_blogs` (78 tools). Sources live in a proper SQLite table (`blog_sources`, full CRUD on the page: enable, add, remove, `Defaults` restores the 8 suggestions); posts in `blog_posts`, capped at 3 months per source. Feeds are fetched with curl, parsed as RSS/Atom by hand (HTML links as fallback), refreshed after three hours; nothing is fetched while the page is off. Today gains a "Morning reading" card: latest post per enabled source with an All/one-blogger dropdown and per-blogger history, reading the cache only. Spec: `docs/SPEC_BLOGS.md`.

- **Craft apps page: Start and Stats in the detail drawer, smoke check explained** (opencode): selecting a craft app now opens a drawer that answers what the page is for. `Start app` launches the checkout with its own `start.ps1` (default path, detached; the script itself refuses a second window when the running build is current). `Run smoke check` keeps the old behavior but says what it is: a headless health check that builds, then runs `start.ps1 -Smoke` (the AppSmoke/CliSmoke commands on a throwaway database, no window), keeping the exit plus the last lines on the row. A Stats section reads the checkout without building: release/debug binary file, size and age, git branch, dirty count and last commit, handover next step, and which docs (README, CHANGELOG, PRD, AGENTS) exist, loaded off the UI thread. New tools `devcraft_craft_stats` (read-only) and `devcraft_craft_start` (77 tools; manifest and sops skill updated). The page header stays one compact strip so the table keeps the room.

- **Inventory page, collapsible dashboard cards, Todos card** (Claude): a new Inventory rail entry (view 22; the optional Lunch page moves to 23) lists installed IDEs, terminal clients, coding-agent CLIs and LLM harnesses with path and (on request) version, and probes Ollama, llama-server and LM Studio over loopback. A runtime that answered before and is now stopped or not answering is flagged "went missing" with a red rail badge, a plain explanation of what it means for agents pointed at it, and a recovery workflow with copyable commands (HELP.md, "llama-server went missing"). New read-only tool `devcraft_inventory` (75 tools); the last time each runtime answered is kept in `.devcraft/inventory_seen.json`. Today's cards fold (click a title; Collapse all and Expand all), remembered in `.devcraft/ui.json`. The "You" section is now the Todos card with a due picker, an optional note and a Move menu per item; it is still only a todo list, with no calendar or notes. Unit tests cover detection, probing, classification and every llama-server failure workflow. Not yet looked at on screen.

- **Claims are stigmergy claims** (Claude): `devcraft_claim`, `devcraft_focus` and the board's Claim move now also write a whole-repo claim (scope `*`, ttl 72 h, `source: devcraft`) to `<repo>/.stig/claims/`, the folder `mcp-central-docs/scripts/stig.ps1` uses, with the same exclusive-create lock. A live stig claim by another agent anywhere in the repo refuses the devcraft claim with the holder's name; an expired one is moved to `evaporated/`. Handing a card to another holder moves the stig claim with it. `devcraft_release`, `devcraft_release_all` and `devcraft_release_stale_claims` drop the stig claim and leave a `done` trace, but only for claims devcraft made: a claim an agent took with stig.ps1 is never released from the cockpit. The Claims page still lists only devcraft's own claims. New module `stig`, 5 tests (136 in devcraft-core). Tested against claim files in stig.ps1's format; not yet run against a live stig.ps1 session.
- **Agents page, Phase 1: OpenCode** (Claude): the OpenCode tab lists sessions (title and folder filters, archived), opens a transcript drawer (user and assistant text, tool calls as one line each), searches all history, and shows the last 30 days of cost, messages and tokens with top projects and models. Resume starts `opencode -s <id> <folder>` in a new console (Windows; elsewhere it shows the command), Copy id and Reveal sit in the drawer. Today gains an "OpenCode this week" card. Four read-only tools: `devcraft_opencode_sessions`, `devcraft_opencode_session`, `devcraft_opencode_search`, `devcraft_opencode_stats` (74 tools). Search uses DevCraft's own FTS5 trigram index of the prose in the cache folder (`%LOCALAPPDATA%\DevCraft\cache\opencode_search.db`, or `DEVCRAFT_CACHE_DIR`), built on first use and updated incrementally; OpenCode's database is still only opened read-only and its credential tables are never read. On Goliath (15 GB database, 300k messages) the first build took about 2 minutes and 184 MB, after which searches over all history take 0.15 to 0.25 s; a scan of the same database took 30 to 100+ s for rare terms. Until the index is built, and for 2-character queries, search scans the last 30 or 180 days. The bundled SQLite now builds at opt-level 3 in debug builds. Not yet looked at on screen.
- **Today's commits after midnight** (Claude): the commit graph bucketed by UTC date while "today" was the local date, so in the hour after local midnight today's commits were dropped (and test `a_temp_repo_is_measured` failed).
- **Agents page, Phase 0** (Claude): a new Agents rail entry (view 21; the optional Lunch page moves to 22) with tabs Overview, OpenCode, Antigravity, Claude, Cursor and MCP configs. For now each tab lists the files it will read, found or missing with the path, and says which phase of `docs/PLAN_AGENTS.md` fills it; no agent data is shown yet. `devcraft-core` gains `agents::paths` (every path from the home folder or an env override, no drive letters) and `agents::store` (SQLite opened read-only; queries naming the credential tables `account`, `account_state`, `control_account`, `credential`, or selecting `*`, are refused). New dependency: `rusqlite` 0.43 with bundled SQLite (FTS5 included). `devcraft_doctor` lists the agent sources.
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
