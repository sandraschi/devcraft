# DevCraft - fleet cockpit

## Overview

Local cockpit for one person working across the fleet with Cursor, OpenCode, Antigravity, and Claude. Version 0.11.1 (the workspace version in `Cargo.toml` is the source of truth). The window is the craft shell and calls `devcraft-core` in-process. MCP is stdio. The product does not listen on a port unless you ask for it (see Transport).

Read `HANDOVER.md` before starting, then `docs/PRD.md` and `docs/TIERED_PLAN.md`.

## Architecture and crates

- `crates/devcraft-core`:
  - `cockpit`: one state object for the window, the CLI, and MCP. Claims, pins, and snoozes live in `{workspace}/.devcraft`.
  - `board`: column rules. Review, Blocked, and Quiet refuse a drag.
  - `digest`: parse `operations/fleet-status.md`. This crate does not call `gh`.
  - `activity`: GitHub activity, last 7 days against the 7 before, read with `gh api graphql` (read only). Snapshot cached in `{workspace}/.devcraft/github_activity.json`; follower counts have no dates on GitHub, so each read adds a point to `{workspace}/.devcraft/followers_history.json`.
  - `handover`: the next step under a heading that starts with "next".
  - `ports`: the registry table, an audit that binds each registered port, and the last lock findings.
  - `ops`: scheduled fleet tasks, fleet and IDE MCP logs, and the monitoring stack on ports 12000-12008.
  - `fleet`, `backup`, `services`, `sandbox`, `meta`: audit, checkpoint, service restart, sandbox, and discovery. Time machine, Sandbox, and Services are pages.
  - `nssm`: NSSM services: list and health test without admin; create, edit, remove, start, stop, restart through one elevated PowerShell script each (one UAC prompt). Never kill an NSSM child process.
  - `health`: PC health for `devcraft_doctor`, Today and Telemetry (PATH length, disks, RAM and commit, disk errors). `crates/devcraft-core/scripts/health_facts.ps1` reads the facts, `evaluate` judges them and is tested with fake facts. Read only: never change the PATH. Drive rules live in `setup.json` (`health_drives`). The window part is `health_ui.rs`.
  - `lunch`: today's set lunch menus from `{workspace}/.devcraft/lunch.json`, fetched with curl and cached in `.devcraft/lunch/`. The Lunch page is optional (off by default, sidebar group QoL).
  - `usage`: the Claude week, fed by `devcraft-mcp statusline`.
  - `usage_pull`: the second feed for the Claude week, for people who only use Claude Desktop. It asks Anthropic's unofficial `GET /api/oauth/usage` endpoint with the Claude Code sign-in from `{claude home}/.credentials.json`, refreshes an expired token and rewrites that file, then stores the same snapshot. This is the only code in DevCraft that calls Anthropic or touches a credential (Sandra's decision, 2026-12-14). Tokens go to curl on stdin and are never logged. It runs when Today is opened, on the card's Refresh button, and for `devcraft_claude_usage` with `pull=true`; never in tests, and not on open when `DEVCRAFT_NO_USAGE_PULL` is set.
  - `inventory`: `devcraft_inventory`, read only. A catalog of IDEs, terminal clients, coding-agent CLIs and harnesses found by name along PATH and known folders (all from environment variables, no drive letters), optional `--version` reads for a safe subset, and loopback probes of Ollama, llama-server and LM Studio (raw `TcpStream`, no HTTP crate). The last time a runtime answered is kept in `{workspace}/.devcraft/inventory_seen.json`; a runtime that answered before and is now stopped or not answering is "awol" and carries a diagnosis with a recovery workflow. Env overrides: `DEVCRAFT_INVENTORY_DIRS`, `DEVCRAFT_LLAMA_SERVER`, `DEVCRAFT_LLAMA_SERVER_BIN`, `DEVCRAFT_LMSTUDIO`, `OLLAMA_HOST`. Adding a tool means a catalog row; adding a runtime also needs a diagnosis.
- `crates/devcraft-app` pages added 2026-12-09: Inventory (`inventory_ui.rs`, view 22; Lunch is now 23) and foldable dashboard cards (`cards.rs`, state in `{workspace}/.devcraft/ui.json`). Build output stays off C:: do not point `CARGO_TARGET_DIR` at a C: path.
- `crates/devcraft-mcp`: CLI `devcraft-mcp tool <name>` and MCP 2026-07-28 (`--mcp`). Logs go to stderr.
- `crates/devcraft-app`: egui pages Today, Graphs, Board, Git, GitHub, Docker, Reports, My Crafts (tabs from `devcraft-core/src/craft_groups.rs`: add a new craft repo to one group there), Storytold Apps (app list in `devcraft-core/src/storytold.rs`, jobs in `export_jobs.rs`, `release_jobs.rs` and `convert_jobs.rs`, by name in `craft_jobs.rs`: try a job on real files before giving it a button; its Media libraries tab reads MagpieCraft through `media.rs`), Upstream, Claims, Ports, Time machine, Sandbox, Services, Tasks, Logs, Telemetry, Workflows, LLM & Settings, and the optional Lunch page. `services_ui.rs` and `lunch_ui.rs` hold the Services and Lunch pages. Menus are File, Edit, View, Fleet, Window, Help. Window > Chat is the right-hand dock. Upstream reads `_upstream` craft clones and does not fetch.
- `skills/`: `devcraft-workflow` and `devcraft-sops`, compiled into the binary and served over MCP as `skill://` resources.

## Transport
- The desktop window calls `devcraft_core` in-process.
- MCP and the CLI are stdio. There is no listening port by default. Opt-in only: `devcraft-mcp serve` (Tailnet companion, 11259), `devcraft-mcp --http HOST:PORT` (loopback, token) and `devcraft --control PORT` (loopback, token).
- `devcraft-mcp tool devcraft_refresh` scans the fleet. `devcraft_status` does not.

## Commands
```powershell
# Headless smoke test
cargo run -p devcraft-app -- --smoke

# Run Desktop UI
cargo run -p devcraft-app

# Start FastMCP stdio server
cargo run -p devcraft-mcp -- --mcp
```


## Documentation preservation and hooks

On 2026-11-20 a README "standardization" sweep across the fleet deleted project descriptions,
status sections and user warnings in nine repos. Full rules:
`mcp-central-docs/standards/CONTENT_PRESERVATION_STANDARD.md`.

- Applying any standard or template restructures; it never deletes. Move content (within the file
  or to `docs/` with a link), do not drop it. Never remove what the project is, what it is based on,
  its status (what works, what does not, what is not built) or warnings to users.
- Remove content only when Sandra explicitly asks for that removal, in this repo.
- Never add claims you have not verified (release downloads, versions, test counts, features).
- Only standards with `status: active` may be applied across repos. A change across several repos is
  done on one repo first and approved by Sandra; its commits name the tool and carry a `Sweep-Id:` line.
- `.githooks/commit-msg` blocks a commit that deletes a Markdown file, removes 20% of its lines
  (15 or more) or removes 3 or more headings. A removal Sandra asked for passes with
  `Docs-Removal-Approved: <who and why>` in the message. Enable once per clone:
  `git config core.hooksPath .githooks`. Never use `--no-verify`; if a hook blocks you, stop and ask.


## Fleet rules: line endings and branches

- Line endings are LF only (UTF-8, no BOM); only `.bat` and `.cmd` keep CRLF. The repo's
  `.gitattributes` (`* text=auto eol=lf`) and `.editorconfig` enforce this; do not remove or
  loosen them. If a tool wrote CRLF, convert your own files back to LF before committing, and
  never commit a whole-file line-ending diff.
- One trunk: work on the default branch. Do not leave `agent/*`, feature or WIP branches behind.
  If a risky change needs isolation, use a short-lived branch or worktree, rebase it onto the
  trunk, merge it and delete it before you finish.
- Before pushing, `git fetch` and rebase onto the remote trunk. Never force-push the trunk.
- Full rules: `mcp-central-docs/templates/agent_kit/AGENTS.md` and
  `mcp-central-docs/standards/GIT_AND_GITHUB.md`.
