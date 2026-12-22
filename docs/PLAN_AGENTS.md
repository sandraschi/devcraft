# Agents Implementation Plan

Status: plan, 5 December 2026, reassessed 6 December 2026, refreshed 17 December 2026. Phases 0-4 built; shipped in 0.6.0 (Phases 0-1) and 0.7.0/0.8.x (Phases 2-4: tabs, Overview, MCP matrix, write actions; 88 served tools). Phase 5 released as 0.7.0, then 0.8.0 and 0.8.1. Runway unblocked 17 December 2026: agy CLI found and `agy usage --json` verified on Goliath (R0 done; 1.5.30 at first check, auto-updated to 1.5.32 the same day).

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. Do not start a phase whose decisions (section "Decisions for Sandra") are still open.

**Goal:** One Agents area in DevCraft that shows what OpenCode, Antigravity, Claude and Cursor have been doing across the fleet: sessions, transcripts, search, cost, skills and MCP configuration, read from the agents' own local files. It replaces the need to run opencode-cli-mcp, agy-mcp and agy-fleet-mcp just to look at this data. Those Python servers stay as they are for other clients.

**Why in DevCraft and not a new craft:** DevCraft is already the cockpit for these four agents (holders on the board, claims, open-in, the Claude week). A second craft would duplicate the shell, settings and MCP registration.

**Architecture:** A new `agents` module family in `devcraft-core` reads each agent's on-disk state read-only (SQLite files, JSON, JSONL) and turns it into plain structs. The cockpit serves them as `devcraft_*` tools; a new `agents_ui.rs` page draws them. Actions that change an agent's state never touch its files directly: they shell out to that agent's own CLI (`opencode api ...`, `opencode session ...`), the same way DevCraft uses `gh`.

**Tech stack:** Rust, rusqlite (new, see D1), serde_json, chrono, walkdir, egui 0.37 with the craft-biz-ui kit.

## Global constraints

- Read-only on every agent store. Open SQLite with `file:...?mode=ro` (URI), never `immutable` (opencode and Antigravity keep WAL files live). Never write an agent's DB, JSON or JSONL.
- Never read credentials. Explicit deny list, enforced in code and tested: opencode.db tables `account`, `account_state`, `control_account`, `credential`; `~/.claude/.credentials.json`; any `*token*` / `auth.json` file; the Antigravity CSRF token and language-server address. Queries name their columns; no `SELECT *` on any agent table.
- No network call from the Agents area. No listening port. (DevCraft itself does fetch: `gh` for GitHub and curl for the Lunch pages. The Agents area adds nothing to that.) The Cursor cloud API (spend, cloud agents) is out unless Sandra decides otherwise (D3).
- Secrets in MCP configs: `env` entries and headers are shown and returned through the NSSM rule (`nssm::is_secret_env` / `nssm::masked_env`: names containing PASS, SECRET, TOKEN, KEY, CREDENTIAL, PWD or AUTH become `KEY=***`). Bearer tokens inside `headers` and query strings in remote URLs are masked the same way.
- Heavy reads (opencode.db is about 15 GB, 300k messages) run off the UI thread with a row limit, like the git scan. Smoke must not open any agent store.
- Missing sources stay empty with a note (PRD rule): no agent installed means an empty tab with the path that was checked, not an error.
- Clippy denies `unwrap`, `expect`, `panic`, `todo`, `unimplemented` outside tests. ASCII punctuation in code, docs and output. LF line endings. Trunk only (`main`). Docs are added to, never removed.
- `mcpb/manifest.json` must list every served tool (test `mcpb_manifest_matches_the_served_tools`). Every new page must pass `pages_fit_their_width` at 1100, 800 and 600 points.

## Verified facts this plan rests on (Goliath, 2026-12-05)

| Source | Path | What is there |
|---|---|---|
| OpenCode DB (re-verified on 2.4.5, 2026-12-06) | `~/.local/share/opencode/opencode.db` | v2 tables `session_v2` (3074 rows, cost, tokens, agent, model, directory, time_archived), `session_message` (300k, `type` + JSON `data`), `session_part`, `project`. Indexes on `session_message(session_id, time_created, id)` and `(session_id, type, seq)`. The v1 tables `session`, `message`, `part` stopped updating on 2026-11-17 and must not be used. |
| OpenCode text | `session_message`, `session_part` | User prose in `data.text`. Assistant entries (text, reasoning, tool) inline in `data.content` on older rows; newer rows leave `content` empty and store them as `session_part` rows (`type`, ordered by `ordinal`). Tool entries keep arguments in `state.input` (`path`, `oldString`, `newString`). Changed files in `data.snapshot.files`. Assistant messages total about 2.1 GB of JSON: a full-text pass is 30 s warm and minutes cold, so search needs a time-bounded first pass or an index (see Review focus). |
| OpenCode CLI | `opencode` (scoop `versions/opencode2`, 2.4.5 since 2026-12-06) | `opencode api <op or METHOD path> --param --data` calls the background service with its own auth (on Goliath the service is the desktop app's bundled 2.4.3 CLI, `serve --service`). A 404 exits 1 with `HTTP 404 Not Found` on stderr. `opencode session list/delete/export/import`. `opencode -s <id> <dir>` resumes a session. 2.4.5 added `run --worktree` and `run --archived`. |
| Antigravity | `~/.gemini/antigravity/conversation_summaries.db` | `conversation_summaries` (332 rows: title, preview, step_count, last_modified_time, workspace_uris, status, agent_name, parent) and an FTS5 table `conversations_fts` (959 chunks, user and agent bodies). |
| Antigravity skills | `~/.agents/skills/`, `~/.agents/.skill-lock.json` | Skill folders with SKILL.md; lock file with sources. |
| MCP configs | `~/.cursor/mcp.json`, `%APPDATA%/Claude/claude_desktop_config.json`, `~/.config/opencode/opencode.json`, `~/.gemini/antigravity/mcp_config.json`, `~/.gemini/antigravity-cli/mcp_config.json` | Per-client server lists (paths as used by agy-fleet-mcp). opencode 2.x nests servers under `mcp.servers` with `disabled`. |
| Fleet registry | `mcp-central-docs/operations/fleet-registry.json` | The fleet's own server list, for drift. |
| Claude Code | `~/.claude/projects/<dir-slug>/<session>.jsonl` | 86 transcripts, 42 MB, newest 2026-11-16. |
| Claude week | `{workspace}/.devcraft/claude_usage.json` | Already in DevCraft (`usage.rs`). |
| Cursor | `~/.cursor/mcp.json`, `~/.cursor-mcp/inbox/*.json` | Local config and the inter-agent inbox. Spend and cloud agents only via `api.cursor.com` with keys (D3). |

Rust crates: `rusqlite` 0.43.0 is current on crates.io. Check in Task 0.2 that its `bundled` build includes FTS5 (needed only to query Antigravity's FTS table).

## Decisions for Sandra

Decided 2026-12-06 (Sandra accepted the recommendations): D1 yes, rusqlite 0.43 bundled. D2 one Agents rail entry with tabs. D3 (a), Cursor tab local only for 0.7.0. D4 decided at the start of Phase 4 (no default was offered; Phases 0 to 3 do not depend on it). D5 agy-mcp and agy-fleet-mcp stay as they are.

- **D1 - rusqlite.** devcraft-core has no SQLite dependency today. OpenCode and Antigravity data is only reachable through SQLite. Proposal: add `rusqlite = { version = "0.43", features = ["bundled"] }` to devcraft-core (bundled = no system SQLite needed on a naked PC; adds about a minute to a clean build). Alternative: shell out to `sqlite3.exe` (not on a naked PC, fragile parsing). Recommended: rusqlite bundled.
- **D2 - Rail shape.** One rail entry "Agents" with tabs (Overview, OpenCode, Antigravity, Claude, Cursor, MCP configs), or one rail entry per agent. The rail already has 21 fixed entries plus the optional Lunch page. Recommended: one entry with tabs.
- **D3 - Cursor cloud.** Cursor spend and cloud agents need an API key and `api.cursor.com`. DevCraft reads no credentials so far; its network use is `gh` and the Lunch page fetches. Options: (a) leave it out, Cursor tab is local only; (b) read `CURSOR_API_KEY` from the environment, opt-in in Setup, read-only GETs. Recommended: (a) for 0.7.0.
- **D4 - Actions.** Phase 4 adds actions that change agent state (rename, archive, delete an opencode session; install or delete an Antigravity skill; sync MCP configs across clients). All go through confirm dialogs and the agents' own CLIs, and config sync writes a backup first. Approve the phase as a whole, pick items, or leave DevCraft read-only.
- **D5 - Python servers.** After 0.7.0, do agy-mcp and agy-fleet-mcp stay in the fleet as they are (recommended, they serve other clients), or get marked superseded for DevCraft users?

## Pages (D2 as recommended)

Rail entry **Agents**, page module `crates/devcraft-app/src/agents_ui.rs`. View ids: Lunch is optional and must stay past `VIEWS` (the `nav()` assert counts `VIEWS` plus one while Lunch is on), so Agents takes `V_AGENTS = 21`, `V_LUNCH` moves to 22 and `VIEWS` becomes 22. Update `nav_entries_carry_exact_view_ids` and the Lunch page-fit test with it. Tabs:

1. **Overview.** One KPI card per agent: sessions today and this week, last activity, cost this week (OpenCode, from `session_v2.cost`), Claude week verdict (existing `usage::pace`). A 14-day bar chart of sessions per agent per day in the holder colours the board already uses. "Busy now" list: opencode sessions with `time_busy` newer than `time_idle`, Antigravity conversations with `not_fully_idle`.
2. **OpenCode.** Session table (title, project directory, agent, model, cost, tokens, updated, archived flag) with filter box, project filter and "include archived". Selecting a row opens the drawer with the transcript (user and assistant text, tool calls collapsed to one line each). Search box searches titles and message text (off the UI thread, limit 200 hits, newest first). Stats strip: cost and tokens per day (30 days), top projects, top models. Buttons: Resume in OpenCode (launch `opencode -s <id> <dir>`), Copy session id, Reveal directory. Phase 4: Rename, Archive or Unarchive, Delete (confirm).
3. **Antigravity.** Conversations table from `conversation_summaries` (title, workspace, steps, status, last modified, agent), FTS search through `conversations_fts`, drawer with preview and summary. Skills list from `~/.agents/skills` with lock-file source and the SKILL.md shown in the drawer. MCP server count against the roughly 50-tool budget (agy-fleet-mcp's rule) with a warning above it. Phase 4: install skill from a GitHub repo, delete skill (confirm).
4. **Claude.** The Claude week card (existing). Claude Code sessions from the JSONL transcripts: project directory, first user prompt, message count, last activity; drawer with the transcript text. Button: Resume (`claude --resume <id>` in the project directory). Claude Desktop MCP servers from `claude_desktop_config.json` with the error count from the MCP logs that `ops` already reads.
5. **Cursor.** Local only (D3a): MCP servers from `~/.cursor/mcp.json`, the cursor-mcp inbox messages, and a note that spend and cloud agents are not read.
6. **MCP configs.** Matrix: rows are fleet servers (registry plus anything configured anywhere), columns are Cursor, Claude Desktop, OpenCode, Antigravity IDE, Antigravity CLI. A cell shows configured, disabled or absent, and marks entries whose command or URL differs between clients or whose executable path does not exist (opencode-cli-mcp's config drift check). Phase 4: copy one server's entry to another client (backup, confirm).

Board integration (Overview phase): a checkout card gets a small badge "opencode 2h", "agy 1d" or "claude 3d" for the newest agent session whose directory is that checkout, matched on the cleaned path. This uses the same index as the Overview, so it costs no extra scan.

## MCP and CLI tools

Flat names like the existing tools; all read-only unless marked.

| Tool | Arguments | Returns |
|---|---|---|
| `devcraft_agents_overview` | none | Per-agent KPIs, 14-day counts, busy list, newest session per checkout |
| `devcraft_opencode_sessions` | `query?`, `project?`, `include_archived?`, `limit?`, `offset?` | Session rows |
| `devcraft_opencode_session` | `id`, `max_messages?` | Session row plus transcript text |
| `devcraft_opencode_search` | `query`, `limit?`, `days?` | Hits: session id, title, role, time, snippet |
| `devcraft_opencode_stats` | `days?` | Cost and tokens per day, per project, per model |
| `devcraft_agy_conversations` | `query?`, `limit?` | Conversation rows (FTS when query is given) |
| `devcraft_agy_skills` | `name?` | Skill list, or one skill with its SKILL.md |
| `devcraft_claude_sessions` | `project?`, `limit?`, `id?` | Claude Code session rows, or one transcript |
| `devcraft_mcp_matrix` | `server?` | The matrix, with drift and missing-path findings |
| `devcraft_opencode_session_update` (write, Phase 4) | `id`, `title?`, `archived?` | Result of `opencode api` |
| `devcraft_opencode_session_delete` (write, Phase 4) | `id`, `confirm` | Result of `opencode session delete` |
| `devcraft_agy_skill_install` / `_delete` (write, Phase 4) | `repo` or `name`, `confirm` | Result |
| `devcraft_mcp_copy_server` (write, Phase 4) | `server`, `from`, `to`, `confirm` | Backup path and result |

The Window > Chat dock runs read-only tools without asking and waits for Allow once on the write tools; add the new names to `tool_read_only` accordingly.

## Review focus

- opencode v1 tables: every query uses `session_v2` / `session_message` / `session_part`. A test fixture contains stale v1 rows with a different title and asserts they never show.
- Where opencode 2.x keeps message text: assistant `content` arrays are empty on tool-call turns; confirm from real rows whether text also lives in `session_part` before writing the transcript renderer, and cover both in fixtures.
- Credential deny list: a test opens a fixture DB that has `account` and `credential` tables with marker values and asserts no tool output contains them.
- Large DB: search on the real 15 GB file must return the first page in under 3 seconds or show progress; the UI thread never blocks (page fit and smoke tests run with no DB present). opencode-cli-mcp's depot (2026-12-06) reached 0.4 s for 10 hits by filtering on prose in SQL (`json_each` over `data.content` after a cheap raw `LIKE`) and widening newest-first (30 days, 180 days, all); terms with few hits still pay the full pass. For DevCraft, consider an FTS5 sidecar in `.devcraft`, filled incrementally over the `session_message_time_created_idx` index.
- Paths: Windows paths in `session_v2.directory`, `workspace_uris` (file URIs) and Claude's project slugs normalize to the same checkout path; `clean_display_path` for display.
- Antigravity FTS: query syntax errors from user input (quotes, `*`, `-`) are caught and fall back to a LIKE search instead of failing.
- MCP matrix: opencode's `mcp.servers` nesting and `disabled` flag, Claude's `mcpServers`, Cursor's `mcpServers`, Antigravity's format, all parsed by the same normalizer as agy-fleet-mcp's `normalize_server_entry`.

---

## Phase 0 - Foundations (0.5 day)

### Task 0.1: Decisions recorded
- [x] D1, D2, D3 and D5 answered by Sandra on 2026-12-06 and written into this file under "Decisions for Sandra". D4 waits for Phase 4.

### Task 0.1b: Re-verify opencode facts on the installed version
- [x] 2026-12-06: scoop opencode2 upgraded 2.2.5 -> 2.4.5. Columns of `session_v2`, `session_message`, `session_part` unchanged; v1 tables still frozen at 2026-11-17; new table `blob_v2` (not used here); migration `20261203211648_session_parent_time_updated` applied. CLI subcommands as in the table. opencode-cli-mcp verified end to end against a 2.4.5 serve.

### Task 0.2: Dependency and module skeleton
**Files:** `Cargo.toml` (workspace dep), `crates/devcraft-core/Cargo.toml`, `crates/devcraft-core/src/lib.rs`, new `crates/devcraft-core/src/agents/mod.rs`
- [x] Add rusqlite per D1 (0.43, bundled). FTS5 is compiled in (test `fts5_is_compiled_in`).
- [x] `agents::paths`: `AgentPaths::from_env` (pure, tested on Windows and Unix layouts) and `discover()`, with `DEVCRAFT_OPENCODE_DB`, `DEVCRAFT_AGY_HOME`, `DEVCRAFT_CLAUDE_HOME`; home from `USERPROFILE` or `HOME`, Claude Desktop from `APPDATA`, Application Support or the XDG config folder. No drive letters anywhere (test `no_drive_letters_without_a_home`).
- [x] `agents::store`: `open_ro` uses `SQLITE_OPEN_READ_ONLY` (same guarantee as a `?mode=ro` URI, no URI encoding of Windows paths), busy timeout 2 s. `prepare` refuses the four credential tables and a bare `*` column list; string literals are not mistaken for table names.
- [x] `devcraft_doctor` gains `agents`: each source with path and present or missing. Unreadable (present but cannot be opened) is reported by the readers in later phases, not by doctor.
- [x] Tests: 9 in `agents::paths` and `agents::store` (missing file gives a note, writes fail on a read-only handle, deny list).
- Done 2026-12-06.

### Task 0.3: Page shell
**Files:** new `crates/devcraft-app/src/agents_ui.rs`, `crates/devcraft-app/src/main.rs`
- [x] `V_AGENTS = 21`, `V_LUNCH = 22`, `VIEWS = 22`, rail entry (group Agents), View menu item, both dispatch arms, `view_agents`. Tabs Overview, OpenCode, Antigravity, Claude, Cursor, MCP configs; each lists its sources (found or missing, with the path) and says which phase fills it. Re-check button.
- No migration needed for the renumbering: DevCraft and craft-biz do not persist the selected view id (checked 2026-12-06).
- [x] Covered by the existing `pages_fit_their_width` (1100, 800, 600; Agents also added to the 450 list) and `nav_entries_carry_exact_view_ids`; `nineteen_pages` pins the new ids. Two unit tests in `agents_ui` (tab filters, every tab names its phase).
- Not done: looking at the page by eye. The PNG dump needs a GPU device, which the winops session on Goliath does not have.
- Done 2026-12-06.

## Phase 1 - OpenCode read-only (1.5 days)

### Task 1.1: Core reader
**Files:** new `crates/devcraft-core/src/agents/opencode.rs`, fixture builder in its tests
- [x] Interfaces: `SessionRow`, `list_sessions(conn, filter) -> Vec<SessionRow>`, `transcript(conn, id, max) -> Vec<Line>`, `search(conn, query, limit, days, now) -> Vec<Hit>`, `stats(conn, days, now) -> Stats`, plus `resume_args(id, dir)`.
- [x] Fixture DB built in the test from the real column lists above, including stale v1 rows and credential tables.
- [x] Tests: archived filter, project filter, cost sums, transcript order oldest-first, tool-call lines collapsed, search snippet around the hit, empty query rejected.
- [x] Added (2026-12-07): `agents/oc_index.rs`, DevCraft's own FTS5 trigram index of user and assistant prose, in the cache folder (`%LOCALAPPDATA%\DevCraft\cache`, Library/Caches, XDG cache, or `DEVCRAFT_CACHE_DIR`) rather than `.devcraft`, since it is a rebuildable cache. Synced incrementally by `time_created` with a 6 h rewrite tail for messages that were still streaming. Reason: on the real DB a rare term scans most of 15 GB (100 s and more, I/O bound on the P3); the windowed scan alone could not meet the 3 s target. Measured on Goliath: first build about 2 minutes, index 184 MB, all-history searches 0.15 to 0.25 s. The scan stays as fallback for 2-character queries and while the index builds (30 days then).

### Task 1.2: Tools
**Files:** `crates/devcraft-core/src/cockpit.rs`, `mcpb/manifest.json`
- [x] `devcraft_opencode_sessions`, `_session`, `_search`, `_stats` in dispatch, `tool_read_only`, `tool_specs`, manifest (74 tools). The handlers live in `agents/tools.rs`; `cockpit.rs` carries three one-line hooks.
- [x] Tests in `agents/tools.rs` call the handlers on a fixture DB and a temp cache (index build, all-history hit, 2-character fallback, missing DB). Cockpit dispatch is covered by the manifest and window-coverage tests.
- [x] Manual on Goliath (debug build, warm): list 0.31 s, stats 0.15 s, session 0.10 s; search through the index 0.15 to 0.25 s for `devcraft`, `wordstat`, `gaussian splat`, `egui`.

### Task 1.3: OpenCode tab
- [x] Session list (rows rather than a grid so it fits narrow widths), title and folder filters, Archived, drawer with transcript, search box with index-build progress, 30-day stats strip with a cost sparkline, Resume (`opencode -s <id> <dir>` in a new console on Windows; elsewhere it shows the command) / Copy id / Reveal (through `devcraft_reveal`, so only folders inside the workspace). All loads on worker threads with spinners. `crates/devcraft-app/src/opencode_ui.rs`.
- [x] Today: "OpenCode this week: N sessions, cost" card under the Claude week card, with a Sessions button.
- [ ] Look at the tab and the Today card on screen (not done: the agent session has no GPU for kittest snapshots).

## Phase 2 - Antigravity and Claude read-only (1 day)

Done 2026-12-12 (muse): 81 served tools; Today gains an Antigravity card (conversations, steps, busy now, MCP count vs budget) and OpenCode token totals, and the Claude week card grows a Refresh button.

### Task 2.1: Antigravity reader and tab
**Files:** new `crates/devcraft-core/src/agents/antigravity.rs`
- [x] Conversations list, FTS search with LIKE fallback, skills list and SKILL.md read, MCP server count vs budget.
- [x] Tools `devcraft_agy_conversations`, `devcraft_agy_skills`; tab as specified.

### Task 2.2: Claude reader and tab
**Files:** new `crates/devcraft-core/src/agents/claude.rs`
- [x] JSONL transcript reader (streaming, skips malformed lines), project slug to directory mapping, session rows, transcript text.
- [x] Claude Desktop MCP server list plus error counts from the logs `ops` already finds.
- [x] Tool `devcraft_claude_sessions`; tab with the existing Claude week card at the top.

### Task 2.3: Cursor tab
- [x] `~/.cursor/mcp.json` servers, cursor-mcp inbox list with the message in the drawer, the D3 note.

## Phase 3 - Cross-agent (1 day)

Done 2026-12-12 (muse): 83 served tools. The Agents page grows an Overview tab (per-agent today/week/last activity/cost, busy-now, 14-day bars) and an MCP configs grid (five clients, drift + missing-executable findings); Checkouts cards carry a newest-session badge ("opencode 2h"). Overview builds on a worker thread; the Today and board paths only read the cache.

### Task 3.1: MCP matrix
**Files:** new `crates/devcraft-core/src/agents/mcp_matrix.rs`
- [x] One normalizer for the five client formats (OpenCode `mcp` map with `type`/`command[]`/`url`/`enabled`; the other four `mcpServers` with `command`/`url`/`disabled`), registry read, drift and missing-path findings.
- [x] Tool `devcraft_mcp_matrix`; MCP configs tab with the grid and a findings list.

### Task 3.2: Overview and board badges
- [x] `devcraft_agents_overview` built from the three readers (one cached index in memory, refreshed on page open and Reload, never during smoke).
- [x] Overview tab; newest-session badge on Checkouts cards.

## Phase 4 - Actions (1 day, D4 decided 2026-12-12: all items approved)

Done 2026-12-12 (muse): 88 served tools. The five write tools need `confirm=true` on top of the chat dock asking Allow once; every file write keeps a timestamped backup; the fleet registry is never written.

- [x] OpenCode rename / archive / unarchive via `opencode api` (PATCH `/api/session/{id}` with `title`/`archived`; verified flags against the 2.4.5 CLI), delete via `opencode session delete <id>`. Drawer buttons with two-step delete; a dead service offers `opencode service start`. Tools `devcraft_opencode_session_update`, `devcraft_opencode_session_delete`.
- [x] Antigravity skill install from GitHub (shallow clone into a temp dir, SKILL.md at top or one level down, lock entry with timestamped backup) and delete (moves to `_to_delete`, drops the lock entry). Tools `devcraft_agy_skill_install`, `devcraft_agy_skill_delete`.
- [x] MCP copy-server: preview shows before/after, Apply backs the target up beside it and writes; per-client shapes (OpenCode `type`/`command[]`/`url`/`enabled`, the other four `mcpServers`). Tool `devcraft_mcp_copy_server`. Never edits the fleet registry.
- [x] Write tools excluded from `tool_read_only`; Chat dock asks Allow once.

## Phase 5 - Release (0.5 day)

Status 17 December 2026: released as 0.7.0 (2026-12-12), then 0.8.0 and 0.8.1 (2026-12-14).

- [x] CHANGELOG, BUILD_LOG and the release routine carried through 0.7.0, 0.8.0, 0.8.1; README and HELP.md are current at 0.8.1 and the plan's phase boxes are kept up to date.
- [x] Version in the workspace `Cargo.toml` and mcpb manifest tool count (0.8.1; 88 tools).
- [ ] Screenshots of the Agents tabs for the README (light and dark) - not taken; `docs/screenshots/` still holds only board, graphs and today.
- [x] Release per the craft rules: per-user NSIS setup.exe and the plain exes as assets, no zip as the only download.

(Before this refresh `docs/PRD.md` still said 0.7.0 and `docs/TIERED_PLAN.md` stopped at 0.7.0; both were corrected on 17 December 2026.)

## Estimate

About 5 working days with agents, Phase 4 included (Phase 0: 0.5, 1: 1.5, 2: 1, 3: 1, 4: 1, 5: 0.5; less if D4 trims Phase 4). The longest risk is the opencode transcript format (where text lives in 2.x) and search speed on the 15 GB DB.

## Out of scope for 0.7.0

- Starting agent runs from DevCraft (opencode-cli-mcp's `opencode_runs`): the agents' own UIs and the Window > Chat dock cover this; revisit after 0.7.0.
- Semantic (RAG) search over transcripts.
- Cursor chat history (Cursor keeps it in per-workspace `state.vscdb`; undocumented format).
- Antigravity live conversation control (needs the language-server CSRF token).
- Any change to the Python MCP servers. Separate finding for opencode-cli-mcp: its depot still reads the frozen v1 tables (see Reassessment and the handover of 2026-12-06).

## Reassessment 2026-12-06

Checked against the repo and Goliath the morning after the plan was written.

- Repo: unchanged since the plan; `main` = origin, CI green on both 2026-12-05 commits (the plan, and agy's lint/dependency commit `a70571c`). 70 tools in `mcpb/manifest.json`.
- Corrected above: view numbering (Agents 21, Lunch moves to 22), the rail count, DevCraft's existing network use (Lunch fetches with curl), and secret masking for MCP configs (reuse `nssm::masked_env`).
- opencode: Goliath is on 2.2.5 (installed 2026-11-07, local scoop buckets out of date); upstream is 2.4.5 (2026-12-04). Release notes 2.2.6 to 2.4.5 show no change to the `/api/session` routes, serve auth, or the `run` flags used here. Relevant behaviour changes: 2.4.2 made a prompt to an archived session unarchive it and 2.4.4 reverted that; 2.4.3 fixed `session.update` ignoring `archived` in the plugin host; 2.2.6 added `opencode run --archived` and `--worktree`, and serve refuses browser requests to `/api/*` from disallowed origins (not an issue for CLI or httpx clients); 2.4.0 deletes stored blobs after a week. Database schema changes are not in release notes, hence Task 0.1b.
- opencode-cli-mcp: its depot (search, stats, export, RAG index, offline rename, archive and delete) still reads the v1 `session` / `message` / `part` tables, frozen since 2026-11-17. Not fixed yet.
- Decisions D1 to D5: still open on the morning of 2026-12-06; D1, D2, D3, D5 decided later that day (see "Decisions for Sandra").
- Later on 2026-12-06: opencode upgraded to 2.4.5 and re-verified (Task 0.1b). opencode-cli-mcp's depot fixed for the 2.x tables (`aa99966`); its `depot.iter_entries` and `snapshot_files` are the reference for how 2.x stores text, tools and changed files.

## Runway - token and quota supervision across agents (added 2026-12-08)

Status 2026-12-22: R2, the tool and Overview block of R4, and R5 are built. R1 has storage but no field on the card. R3 has the verdicts but no warning on Today or in the digest. D6 is open: `agy usage` runs only on the button or `refresh=true`.

**R0 done 2026-12-17:** the Antigravity CLI (agy) 1.5.30 (auto-updated to 1.5.32 the same day) is installed at
`C:\Users\sandr\AppData\Local\Packages\Claude_pzs8sxrjxfjjc\LocalCache\Local\agy\bin\agy.exe`
(Claude Desktop's sandboxed LocalCache, so the installer's PATH entry
`C:\Users\sandr\AppData\Local\agy\bin` points at nothing; the sandbox bin folder was added to the user PATH on 2026-12-17). `agy usage --json` exits 0 with no sign-in and returned real quota data. One real output (no account details present) is saved at `crates/devcraft-core/src/agents/fixtures/agy_usage_1.5.30.json`. Shape: `command.data.groups[]` with `name` and `buckets[]`; each bucket has `id`, `name`, `description`, `window` (`weekly` or `5h`), `remaining_fraction` (0..1), `reset_time` (RFC 3339), and an optional `disabled: true`. When the weekly limit is exhausted the 5 h bucket comes back `disabled: true` with `remaining_fraction: 1`; a parser MUST check `disabled` before trusting the fraction or it will show a full bucket on an empty account. Read on 2026-12-17: Gemini weekly 1% (resets 2026-12-21 00:24 UTC), Claude and GPT weekly 0% (resets 2026-12-22 11:12 UTC, 5 h disabled). Sandra confirmed the agy timeout runs to next Monday. Still unverified: whether `/statusline` can write quota to a file.

**Why.** On 2026-12-08 the Claude Max week was at 91 percent with 49 percent of the week elapsed, and devcraft showed "no usage reading": the statusline feed only refreshes while a Claude Code session runs, and the week had been spent in Claude Desktop. A pace view that is blind in exactly the case that matters is not a runway view. Goal: one table that says, per tool, how much is left, when it resets and when it runs out at the current pace, and says "unknown" where it cannot know.

### Per-tool sources (what is readable locally)

| Tool | Limit type | Source | State |
|---|---|---|---|
| Claude (Code) | weekly + 5 h | statusline feed `.devcraft/claude_usage.json` | Built, refreshes only while Claude Code runs |
| Claude (Desktop, claude.ai) | same weekly limit | no local feed | Needs manual entry (R1) |
| OpenCode (DeepSeek etc.) | money, no quota | `session_v2.cost`, tokens | Built (Phase 1) |
| Antigravity CLI (agy) | weekly + 5 h per model group | `agy usage --json` | Researched, see below, not tested on Goliath |
| Antigravity IDE/App | same quota pool as CLI | same as above | Same |
| Cursor | plan spend | `api.cursor.com` with key | Out of scope per D3a; revisit only if D3 is reopened |

### Antigravity CLI research (2026-12-08, from Google docs and third-party pages, NOT verified on Goliath)

- `agy usage` shows the model quota without starting the TUI, from v1.5.22 on. `--json` or `--output-format text|json|stream-json` for scripts. The same data is behind `/usage` (alias `/quota`) in the TUI, and `agy -p "/usage" --output-format json` also works.
- Output is per model group (Gemini Flash and Pro, Claude and GPT models) with Weekly Limit Remaining and, on Pro and Ultra plans, Five Hour Limit Remaining, as percentages plus time to next refresh. Accounts without Pro or Ultra get a weekly baseline quota.
- Quota is by agent workload, not by message count. If the weekly limit is hit, the 5 h quota does not recover by waiting.
- A third-party measurement (CLI 1.5.17, ACP mode) reports that `agy acp --agent <name>` burns 4.00x the quota per token compared with the default agent. Single source, treat as a hint to watch, not a fact.
- Pin the version while testing: `AGY_CLI_DISABLE_AUTO_UPDATE=1`.
- The CLI has a `/statusline` command (CLI only). Unexplored: it may let agy push quota to a file the way Claude Code's statusline does, which would fit the existing feed pattern and avoid polling.
- Goliath check on 2026-12-08: no `agy` on PATH, no `agy*.exe` in the usual per-user locations, `~/.gemini/antigravity-cli` empty. `AppData\Local\Programs\Antigravity` is the desktop app only. So the CLI may not be installed, or sits somewhere unusual. First task is to find or install it.
- Third-party `antigravity-usage` (npm) exists and reads quota from a running IDE. Not adopted: it adds a dependency and a credential path. Only `agy usage` itself should be used.

### Decision for Sandra

- **D6 - Shelling out to `agy usage`.** The Agents area promises no network call and no credential reads. `agy usage` makes a backend call using agy's own sign-in. DevCraft would not touch the credentials or the network itself; it would run a CLI and parse its JSON, the same way it runs `gh`. Options: (a) allow it as an opt-in Setup toggle, off by default, polled at most every 10 minutes and never during smoke; (b) no polling, only a manual "Refresh quota" button; (c) leave Antigravity out of Runway. Recommended: (a) with the manual button too.

### Tasks

**R0. Find or install agy on Goliath.** [ ] Locate or install the CLI, run `agy --version`, `agy usage --json` and save one real output as a test fixture (with account details removed). If the JSON shape differs from the docs, the fixture wins. Check whether `/statusline` can write quota to a file.

**R1. Manual Claude reading.** [ ] A "Set from usage page" field on the Claude week card: percent used plus the time it was read. Stored in the same snapshot file with a `source: manual` marker, shown as "manual, 3 h old" and treated as a lower bound after 60 minutes like any stale reading. A statusline feed reading newer than the manual one wins. No credentials, no network.

**R2. Core module `agents/runway.rs`.** [x] One struct per tool: `used_pct: Option<f64>`, `resets_at`, `elapsed_pct`, `runs_out_at`, `source` (feed, manual, agy_cli, local_cost), `age_minutes`, `stale`, `verdict`. Missing data gives `unknown`, never a guessed number. Reuse `usage::pace` for the Claude maths. Antigravity parser reads the fixture from R0.

**R3. Pace warning.** [ ] Verdict `ahead` when used percent exceeds 1.3 times the elapsed percent, `critical` when the projected run-out is more than 24 hours before reset. On Monday 2026-12-07 this would have fired at roughly 60 percent used with 30 percent of the week gone. Shown on the Today card and in the fleet morning digest.

**R4. Tool and page.** [ ] `devcraft_runway` (read-only, no arguments), listed in `tool_read_only` and `mcpb/manifest.json`. A Runway block at the top of the Agents Overview tab: one row per tool with used, resets, runs out at, source and age. OpenCode and other pay-per-token tools show money this week instead of a percent.

**R5. Tests.** [x] Pace maths with stale, manual and feed readings; `unknown` when no source; agy JSON fixture parse; the 1.3 threshold boundary; manifest and page-fit tests as usual.

**Out of scope here:** Cursor spend (D3a), model-specific Claude weekly bar (not in the statusline feed), any credential read.

**Prompt hygiene for this section:** no em dashes, LF only, trunk only, no `.bak` files committed.
