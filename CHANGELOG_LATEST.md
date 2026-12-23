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
