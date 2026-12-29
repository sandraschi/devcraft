# Build Log - DevCraft

## v0.11.1 - 2026-12-29

- **Built and published by**: claude (Claude Opus 5.6, Claude Code session on Goliath), from `5283664`, with
  `release.ps1 -SkipGates -Publish`. fmt, clippy and 420 tests pass (289 core with the 5 that drive installed
  craft apps, 85 app, 46 mcp).
- **NSIS gate**: same installer script and binaries as v0.11.0, whose Phase 1 read still applies.
- **Failures in this run**: the first push (`c4a8abf`) failed on Linux, an unused import in a test that only runs
  on Windows. Fixed in `5283664`. Nothing had been published.
- **Console window**: measured with a Start-menu style launch. 0.11.0 opens one console window, 0.11.1 none in
  45 seconds, with git, docker and PowerShell running behind it.
- **Release files**: the same eight as v0.11.0, downloaded again and matching.
- **Installer run**: Windows Sandbox without `VCRUNTIME140.dll`: installs, starts from the Start menu, stays open,
  uninstalls. Done before the push and again with the published file.
- **CI**: `5283664` passed on Windows and Ubuntu before publishing; macOS was still waiting for a runner.

## v0.11.0 - 2026-12-29

- **Built and published by**: claude (Claude Opus 5.6, Claude Code session on Goliath), from `27021a8`, with
  `release.ps1 -SkipGates -Publish`. Tests, fmt and clippy were run on `f569d92`; after it only documents changed.
- **NSIS gate**: `TAURI_PRODUCTION_PITFALLS.md` Phase 1 read. Same installer script and binaries as v0.10.0;
  the Tauri, web frontend and Python sidecar items do not apply.
- **Failures found while preparing**:
  - The first build needed `VCRUNTIME140.dll` (BUG-141), as every release before it. Fixed with
    `+crt-static` in `.cargo/config.toml`; neither program imports the runtime now.
  - The sidebar kept the colours of a skin stored by the shell. Fixed, two tests.
  - Clippy refused the first form of the runtime test (constant assertion). Rewritten.
- **Release files**: `devcraft.exe` (30.1 MB), `devcraft-mcp.exe` (7.9 MB), `devcraft-0.11.0-setup.exe`
  (11.0 MB), `devcraft-0.11.0-windows-x64-portable.zip` (15.6 MB), `devcraft-v0.11.0.mcpb` (3.3 MB),
  `SHA256SUMS.txt`, manual as PDF and EPUB. All eight were downloaded again and match.
- **Installer run**: the published setup, in Windows Sandbox without `VCRUNTIME140.dll`: installs, the app starts
  from the Start menu and stays open, uninstalls. A `.devcraft` folder with the database stays behind when no
  repositories folder was chosen.
- **CI**: `27021a8` passed on Windows and Ubuntu before publishing; macOS was still running then.
- **Still there**: the console window beside the app (BUG-141, second half). The setup refuses to run while any
  `devcraft-mcp.exe` is running (exit code 2 when silent).

## v0.10.0 - 2026-12-23

- **Built and published by**: claude (Claude Opus 5.6, Claude Code session on Goliath), from `a4ec8df`.
- **NSIS gate**: `TAURI_PRODUCTION_PITFALLS.md` Phase 1 read. Installer script, manifest and binaries are
  the same set as v0.9.0, no new ports. B-H and J are Tauri, web frontend and Python sidecar items and
  do not apply; I (locked files) is covered by the close-the-program check from v0.8.2.
- **Gates**: run on `a4ec8df` beside the release build, then `release.ps1 -SkipGates -Publish`. fmt and
  clippy clean; tests 262 core + 73 app (1 ignored, needs a GPU) + 24 mcp passed, plus the 5 core tests
  that drive the installed craft apps.
- **Build folder**: a DevCraft window was running from `target\release`, which `release.ps1` refuses to
  build over. Built with `CARGO_TARGET_DIR` set to a folder of its own instead of closing the window;
  the script follows that variable. No failures in this run.
- **MCP smoke**: `[Console]::InputEncoding` set to UTF-8 without a byte order mark, as for v0.8.2.
- **Release & Artifacts**: `devcraft.exe` (26.2 MB), `devcraft-mcp.exe` (6.6 MB),
  `devcraft-0.10.0-setup.exe` (9.6 MB), `devcraft-0.10.0-windows-x64-portable.zip`,
  `devcraft-v0.10.0.mcpb` (2.8 MB, 92 tools), `SHA256SUMS.txt`. The SHA-256 of all six matches GitHub's
  digest. The setup was downloaded again and unpacked: both exes are the built ones.
- **Smoke**: `cli` + `MCP initialize` in `release.ps1`; `devcraft.exe --smoke` exit 0; both exes 0.10.0.
- **CI**: not finished for `a4ec8df` when this was written. `e48e02e`, the commit before (same code,
  older version number), passed on Windows and Ubuntu; its macOS job was still waiting for a runner
  when the next push cancelled the run.
- **Not verified**: the real 0.10.0 installer has not been run. Turning, zooming, clicking and the search
  flight in the night sky are covered by automated tests, not by hand. Drift CPU cost not measured.

## v0.9.0 - 2026-12-23

- **Built and published by**: claude (Claude Opus 5.6, Claude Code session on Goliath), from `fc19f14`.
- **NSIS gate**: `TAURI_PRODUCTION_PITFALLS.md` Phase 1 read. Same installer script as v0.8.2, no new
  binaries or ports. B-H and J are Tauri, web frontend and Python sidecar items and do not apply; I
  (locked files) is covered by the close-the-program check from v0.8.2.
- **Gates**: run on `fc19f14` beside the release build, then `release.ps1 -SkipGates -Publish`. fmt and
  clippy clean; tests 261 core + 57 app (1 ignored, needs a GPU) + 24 mcp passed, plus the 5 core
  tests that drive the installed craft apps.
- **MCP smoke**: `[Console]::InputEncoding` set to UTF-8 without a byte order mark in the same process,
  as for v0.8.2. `release.ps1` itself is still unchanged. No failures in this run.
- **Release & Artifacts**: `devcraft.exe` (26.1 MB), `devcraft-mcp.exe` (6.6 MB),
  `devcraft-0.9.0-setup.exe` (9.6 MB), `devcraft-0.9.0-windows-x64-portable.zip`,
  `devcraft-v0.9.0.mcpb` (2.8 MB, 92 tools), `SHA256SUMS.txt`. The SHA-256 of all six matches GitHub's
  digest. The setup was downloaded again and unpacked: both exes are the built ones.
- **Smoke**: `cli` + `MCP initialize` in `release.ps1`; `devcraft.exe --smoke` exit 0, version 0.9.0.
- **CI**: not finished when this was written. The run for `9ee17fc`, the commit before, passed on
  Windows and Ubuntu; macOS never got a runner.
- **Not verified**: the real 0.9.0 installer has not been run. My Crafts, Storytold Apps and Media
  libraries have not been looked at on a real screen.

## v0.8.2 - 2026-12-22

- **Built and published by**: claude (Claude Opus 5.6, Claude Code session on Goliath).
- **NSIS gate**: `TAURI_PRODUCTION_PITFALLS.md` Phase 1 read. B-H and J are Tauri, web frontend and
  Python sidecar items and do not apply. I (locked files) did apply: `installer/craft-installer.nsi`
  had no check for running programs. It now asks the user to close `devcraft.exe` and
  `devcraft-mcp.exe` and never kills them; a silent run stops with exit code 2. Tested with stand-in
  programs: refused while either ran, then installed and uninstalled cleanly.
- **Gates** (`release.ps1 -Publish`, no skips): fmt and clippy clean; tests 238 core + 46 app
  (1 ignored, needs a GPU) + 24 mcp passed.
- **First run failed** at the MCP initialize smoke, before any tag: `Parse error: expected value at
  line 1 column 1`. Windows PowerShell 5.1 puts a UTF-8 byte order mark (EF BB BF) in front of text
  piped to a program when the console input code page is UTF-8. The older installed 0.5.0 fails the
  same way, so it was not a regression. Fix for the run: set `[Console]::InputEncoding` to
  `New-Object Text.UTF8Encoding $false` in the same process, then call the unmodified `release.ps1`.
  The vendored script itself is not changed yet.
- **Release & Artifacts**: `devcraft.exe` (25.5 MB), `devcraft-mcp.exe` (6.2 MB),
  `devcraft-0.8.2-setup.exe` (9.3 MB), `devcraft-0.8.2-windows-x64-portable.zip`,
  `devcraft-v0.8.2.mcpb` (2.7 MB), `SHA256SUMS.txt`. The SHA-256 of all six matches GitHub's digest.
- **Smoke**: `cli` + `MCP initialize` in `release.ps1`; `devcraft.exe --smoke` exit 0.
- **CI**: Windows and Ubuntu passed; macOS never got a runner, so the run shows red.
- **Not verified**: the real 0.8.2 installer has not been run.


## v0.7.0 - 2026-12-12

- **Built and published by**: muse (Muse Spark, OpenCode session on Goliath).
- **NSIS gate**: same installer script as v0.3.0-v0.6.1 (no new binaries or ports; TSV catalogs are embedded in `devcraft-core` via `include_str!`); the applicable per-user-install items pass.
- **Gates** (`release.ps1 -Publish`, no skips, on Goliath):
  - `cargo fmt --all --check`: clean, no reflow needed.
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed.
  - `cargo test --workspace`: 171 core + 37 app (1 ignored) + 6 mcp passed, incl. the four new `i18n::tests` (catalog parse, locale resolve with English fallback, CLDR plurals, round-trip), `every_offered_locale_has_a_font`, and `pages_fit_their_width` over the translated chrome.
- **Release & Artifacts (`dist/`, published to `v0.7.0`)**: `devcraft.exe` (23.5 MB), `devcraft-mcp.exe` (5.7 MB), `devcraft-0.7.0-setup.exe` (8.7 MB NSIS), `devcraft-0.7.0-windows-x64-portable.zip` (extra), `devcraft-v0.7.0.mcpb` (2.4 MB, `mcpb validate` passed, 78 tools), `SHA256SUMS.txt`.
- **Smoke**: `cli` + `MCP initialize` passed in `release.ps1`. No `gh` hiccup this time: tag push, release create, and all 6 asset uploads succeeded in one run.
- **Not verified**: translated UI on a real screen (headless smoke only; goldens stay English); elevated NSSM create/edit/remove/control at a UAC prompt (carried over).

## v0.6.1 - 2026-12-10

- **Built and published by**: muse (Muse Spark, OpenCode session on Goliath).
- **NSIS gate**: same installer script as v0.3.0-v0.6.0, no new binaries or ports (the icon is embedded in `devcraft.exe`); the applicable per-user-install items pass.
- **Gates** (`release.ps1 -Publish`, no skips, on Goliath):
  - `cargo fmt --all --check`: clean after `cargo fmt -p devcraft-app` (hero button-row reflow plus the clippy-driven collapse).
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed. The first publish run failed here on `collapsible_if` in the new hero code; fixed, committed, pushed, rerun.
  - `cargo test --workspace`: 167 core + 36 app (1 ignored) + 6 mcp passed, incl. `bundled_window_icon_decodes` and `pages_fit_their_width` over the taller hero.
- **Release hiccup**: the first `-Publish` run pushed tag `v0.6.1` then `gh release create` failed with HTTP 500 from api.github.com. The release object existed anyway (false failure), so the six `dist/` assets were uploaded with `gh release upload --clobber`; all present on the release page.
- **Release & Artifacts (`dist/`, published to `v0.6.1`)**: `devcraft.exe` (23.2 MB), `devcraft-mcp.exe` (5.7 MB), `devcraft-0.6.1-setup.exe` (8.6 MB NSIS), `devcraft-0.6.1-windows-x64-portable.zip` (extra), `devcraft-v0.6.1.mcpb` (2.4 MB, `mcpb validate` passed, 78 tools), `SHA256SUMS.txt`.
- **Smoke**: `cli` + `MCP initialize` passed in `release.ps1`.
- **Not verified**: window/taskbar icon and the taller hero on a real screen (headless smoke only); elevated NSSM create/edit/remove/control at a UAC prompt (carried over from v0.6.0).

## v0.6.0 - 2026-12-10

- **Built and published by**: muse (Muse Spark, OpenCode session on Goliath).
- **NSIS gate**: `mcp-central-docs/standards/TAURI_PRODUCTION_PITFALLS.md` read; Phase 1 A-J audited. A-J are Tauri/Python sidecar items (Vite `API_BASE`, PyInstaller, WebView2, spawned backend); this repo is pure-Rust egui with no backend to spawn, so the applicable items pass: per-user install (`%LOCALAPPDATA%\Programs\DevCraft`, `RequestExecutionLevel user`), no hardcoded dev paths in the vendored `installer/craft-installer.nsi` (everything arrives as `/D` defines), no new binaries or ports from the Blogs change. Same installer script as v0.3.0-v0.5.0, no new gaps.
- **Gates** (`release.ps1 -Publish`, no skips, on Goliath):
  - `cargo fmt --all --check`: one reflow in new `devcraft_blogs` code plus two pre-existing long lines (`opencode_ui.rs`); fixed with `cargo fmt -p devcraft-core -p devcraft-mcp -p devcraft-app`, committed as `style: cargo fmt reflow`. Re-check clean.
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed.
  - `cargo test --workspace`: 167 core + 35 app (1 ignored) + 6 mcp passed, incl. new `blogs_tool_answers_from_the_cache`, page-flag/staleness, `blogs_page_fits`, and `pages_fit_their_width` extended to `V_BLOGS` (the `0..=V_LUNCH` loop had silently skipped it).
- **CI**: not waited on; gates run locally per precedent.
- **Release & Artifacts (`dist/`, published to `v0.6.0`)**: `devcraft.exe` (23.2 MB), `devcraft-mcp.exe` (5.7 MB), `devcraft-0.6.0-setup.exe` (8.6 MB NSIS), `devcraft-0.6.0-windows-x64-portable.zip` (extra), `devcraft-v0.6.0.mcpb` (2.4 MB, `mcpb validate` passed, 78 tools), `SHA256SUMS.txt`.
- **Smoke**: `cli` + `MCP initialize` passed in `release.ps1`. By hand on the release binary: `devcraft-mcp --version` prints 0.6.0; `devcraft.exe --smoke` prints version 0.6.0, `transport: stdio`, digest present.
- **Verified live on Goliath (2026-12-10, Sandra)**: the Blogs page looks good and fetch works against the feeds.
- **Not verified**: elevated NSSM create/edit/remove/control at a UAC prompt (carried over from v0.5.0).

## v0.5.0 - 2026-12-01

- **Built and published by**: Claude (claude.ai cloud session driving Goliath through winops PowerShell). Code written and tested on Linux, release built on Goliath.
- **Gates** (`release.ps1 -Publish`, no skips, on Goliath):
  - `cargo fmt --all --check`: passed.
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed.
  - `cargo test --workspace`: 76 core + 22 app (1 ignored) + 4 mcp passed. `today_golden_light_and_dark` is `#[ignore]`d on Windows (`Device(Lost)` in the winops service session); it runs and passes in CI on ubuntu-latest.
- **CI**: green on windows-latest and ubuntu-latest for `8e2a623`, the tagged commit.
- **Release & Artifacts (`dist/`, published to `v0.5.0`)**: `devcraft.exe` (19.6 MB), `devcraft-mcp.exe` (3.3 MB), `devcraft-0.5.0-setup.exe` (6.6 MB NSIS), `devcraft-0.5.0-windows-x64-portable.zip` (extra), `devcraft-v0.5.0.mcpb` (1.3 MB, `mcpb validate` passed, 63 tools), `SHA256SUMS.txt`.
- **Smoke**: `cli` + `MCP initialize` passed in `release.ps1`. By hand on the release binary: `devcraft-mcp --version` prints 0.5.0 (it printed 0.2.1 before); `statusline` fed a sample reading through a file redirect stored it and printed `Claude week 38% used / 45% elapsed, 8 pts under pace, 3d 20h left, 5h 12%`.
- **Found on the way**: the same sample piped from Windows PowerShell 5.1 was read as "no usage reading" because PowerShell prepends a UTF-8 byte order mark. Fixed in `8e2a623` (BOM stripped, test added) before the tag.
- **Not verified**: a live Claude Code session feeding the status line. `statusLine` is not set in `C:\Users\sandr\.claude\settings.json`, and the Claude Desktop extension copy of `devcraft-mcp.exe` is still the previous build.

## v0.4.0 - 2026-11-29

- **New**: first-run onboarding wizard + Setup page (`setup.json`, gh validation, scan flags, timetables); kanban holder swimlanes with lane-drag claim/release, WIP caps (Inbox 20, Active 3, Review 10), richer cards, release-all button; Week page (7-day Gantt, drag-reschedule via `devcraft_todo_set_due`, double-click done, backlog dating); hilltop auto-refresh on the setup timetable; Reports as compact click-to-open cards under a log-scaled strip; Board renamed to Checkouts; View menu nav trio (Sidebar / Button bar / None, rail navigates by explicit view id); GitHub week-over-week activity via `gh api graphql` (`devcraft_github_activity`, cached snapshot).
- **Gates** (run directly, then `release.ps1 -SkipGates -Publish` per precedent):
  - `cargo fmt -p devcraft-core -p devcraft-mcp -p devcraft-app -- --check`: passed.
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed.
  - `cargo test --workspace -- --skip today_golden`: 55 core + 2 mcp + 17 app passed (`today_golden` still `Device(Lost)` headless).
  - Live: `devcraft_setup_get/set` round-trip incl. real `gh api user` validation; `devcraft_github_activity` handshake 200.
- **Release & Artifacts (`dist/`, published to `v0.4.0`)**: `devcraft.exe` (19.4 MB), `devcraft-mcp.exe` (3.2 MB), `devcraft-0.4.0-setup.exe` (6.5 MB NSIS), portable zip (8.9 MB), `devcraft-v0.4.0.mcpb` (1.2 MB, `mcpb validate` passed), `SHA256SUMS.txt`.
- **Smoke**: `cli` + `MCP initialize` (`2026-07-28`) passed in `release.ps1`. Tag `v0.4.0` pushed, GitHub release created.

## v0.3.1 - 2026-11-27

- **Fix**: animated backdrops painted the full-window rect on the background layer and reached under the shell chrome.
- **Gates**:
  - `cargo fmt -p devcraft-core -p devcraft-mcp -p devcraft-app -- --check`: passed.
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed.
  - `cargo test -p devcraft-core -p devcraft-mcp`: 40 + 2 passed. `cargo test -p devcraft-app -- --skip today_golden`: 6 passed (new `backdrop_never_paints_outside_central_rect` included; `today_golden` still `Device(Lost)` headless).
- **Release & Artifacts (`dist/`, published to `v0.3.1`)**: same set as v0.3.0, rebuilt.
- **Smoke**: `cli` + `MCP initialize` (`2026-07-28`) passed in `release.ps1`. Tag `v0.3.1` pushed, GitHub release created.

## v0.3.0 - 2026-11-26

- **New**: dev-focus QoL pack (`devcraft_focus/find/recent/reveal_repo/doctor`) + read-only ADN connector (`adn.rs`) + 20th page Memory. Workspace version `0.2.1` -> `0.3.0`.
- **Gates** (run directly, then `release.ps1 -SkipGates -Publish` per v0.2.1 precedent - `cargo fmt --all` still inspects path-dep `craft-biz`):
  - `cargo fmt -p devcraft-core -p devcraft-mcp -p devcraft-app -- --check`: passed after `cargo fmt` (one long-line reflow in `mcp/main.rs`).
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed (fixed 2x `manual_range_contains` in `adn.rs`, 1x `large_enum_variant` allow on CLI `Commands`).
  - `cargo test -p devcraft-core -p devcraft-mcp`: 40 + 2 passed. `cargo test -p devcraft-app -- --skip today_golden`: 5 passed (`today_golden` still `Device(Lost)` headless).
  - Live: `devcraft_adn_status` up:true/RUNNING/v1.11.0; `devcraft_adn_search` handshake 200 (fixed Accept header, session handshake, `op={operation:query}` wrapper; daemon returns BUG-048 writer-lock text when a stray writer holds the lock - protocol path correct).
- **Release & Artifacts (`dist/`, published to `v0.3.0`)**:
  - `devcraft.exe` (17.4 MB), `devcraft-mcp.exe` (3.0 MB), `devcraft-0.3.0-setup.exe` (5.3 MB NSIS), `devcraft-0.3.0-windows-x64-portable.zip`, `devcraft-v0.3.0.mcpb` (1.1 MB, `mcpb validate` passed), `SHA256SUMS.txt`.
- **Smoke**: `cli` + `MCP initialize` (`2026-07-28`) passed in `release.ps1`. Tag `v0.3.0` pushed, GitHub release created.
- **Note**: `dist/` holds the fresh v0.3.0 build; v0.2.1 artifacts were replaced by the release script (single `dist/` staging dir).

## v0.2.1 - 2026-11-26

- **Architecture**: Pure-Rust workspace (`devcraft-core`, `devcraft-mcp`, `devcraft-app`). No Tauri/WebView2 or PyInstaller sidecar.
- **NSIS Preflight & Gates**:
  - `cargo fmt -p devcraft-core -p devcraft-mcp -p devcraft-app -- --check`: passed. Note: `release.ps1` runs `cargo fmt --all --check` which also inspects path-dependency `craft-biz`; `craft-biz-ui/src/app.rs` had a pre-existing 1-line formatting diff, so gates were verified directly on `devcraft` crates and `release.ps1` was invoked with `-SkipGates -Publish`.
  - `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed (0 warnings).
  - `cargo test -p devcraft-core`: 40 passed.
  - `cargo test -p devcraft-mcp`: 2 passed (`mobile::tests::skins_resolve_and_emit_vars`, `mcp_app::tests::mcp_app_metadata_matches_sep_1865`).
  - `cargo test -p devcraft-app -- --skip today_golden`: 5 passed. `today_golden_light_and_dark` fails in headless/sandboxed sessions with `wgpu` `RequestDeviceError(Device(Lost))`; isolated its temp dir to `devcraft-today-golden-<pid>` to avoid Windows pending-delete `Access is denied` collisions.
- **Release & Artifacts (`dist/`, published to `v0.2.1`)**:
  - `devcraft.exe` (17.3 MB)
  - `devcraft-mcp.exe` (2.9 MB)
  - `devcraft-0.2.1-setup.exe` (5.3 MB, NSIS installer)
  - `devcraft-0.2.1-windows-x64-portable.zip`
  - `devcraft-v0.2.1.mcpb` (1.1 MB, `mcpb validate` passed)
  - `SHA256SUMS.txt`
- **Smoke**: `cli` and `MCP initialize` (`2026-07-28`) passed in `release.ps1`.
