---
created: 2026-12-01T12:55:00+01:00
agent: claude
model: claude-fable-5-2
status: done
tags: [devcraft, rust, claude-week, layout]
pinned_head: 9e26772
pinned_dirty: 0
---

# Claude week card, and cards that ran past the right edge

## What's happening right now

Two things landed together, written in a claude.ai cloud session on Linux
(not on Goliath):

1. **Claude week.** Today has a "Claude week" card and there is a read-only
   tool `devcraft_claude_usage`: percent of the weekly Claude limit used
   against percent of the week elapsed, a pace verdict, the budget per
   remaining day, and when the limit runs out at the current burn. Spec:
   `docs/SPEC_CLAUDE_WEEK.md`. Plan: `docs/PLAN_CLAUDE_WEEK.md`.
2. **Overflow fix.** Sandra reported cards overflowing the right app border
   instead of resizing. Reproduced headless and fixed for Today, Reports,
   Week and the Setup card.

## Last concrete action

Gate run on Linux: `cargo fmt --all --check` clean, `cargo clippy
--workspace --all-targets -- -D warnings` clean, `cargo test --workspace --
--skip today_golden_light_and_dark`: 75 core + 22 app + 2 mcp pass.
`devcraft-mcp statusline` exercised by hand with a sample JSON, with junk
and with empty stdin (always a line, always exit 0), then
`tool devcraft_claude_usage` read the stored reading back.

## Next step

On Goliath, wire the feed and look at the real thing:

1. Build, then set the status line in `C:\Users\sandr\.claude\settings.json`
   to the full path of `devcraft-mcp.exe` plus ` statusline` (snippet in
   HELP.md, section "Claude week"). This replaces any existing status line.
2. Start a Claude Code session, send one message, and check that
   `D:\Dev\repos\.devcraft\claude_usage.json` appears and that `resets_at`
   is Saturday 10:00 Vienna time.
3. Open DevCraft Today and compare the card with `/usage`.

## Blockers

None in the code. Not verified: a live Claude Code session on Windows. The
shape of `rate_limits` (`seven_day.used_percentage`, `resets_at` as epoch
seconds) comes from public statusline write-ups, not from a capture on
Goliath. The parser accepts epoch seconds, epoch milliseconds and RFC 3339.

## Open items

- GitHub and LLM & Settings still overflow below about 500 points wide. The
  rows involved (`widgets::kpi_row`, `widgets::empty_state`, the GitHub
  account row) come from the shared kit in craft-biz or need a wrapped
  layout; `pages_fit_their_width` therefore checks those two pages down to
  600 only.
- The golden PNGs under `crates/devcraft-app/tests/snapshots/` predate the
  skin engine and show the old Today page; CI skips
  `today_golden_light_and_dark` and it fails when run. README and
  TIERED_PLAN still say the screenshots are checked by that test.
  Regenerating or retiring them is Sandra's call; nothing was changed.
- In the light theme the bar labels inside the dark skin cards ("PRs",
  "Issues", ...) render dark on dark and are close to unreadable in the
  headless render. Not touched here.
- `mcpb/manifest.json` says "43 tools" and lists neither
  `devcraft_ci_failures` nor `devcraft_claude_usage`; it was already behind
  before this session and was left alone.
- Earlier handovers stand; nothing reopened.

## Context the next agent needs

- New core module `crates/devcraft-core/src/usage.rs`, pure and unit-tested
  (16 tests). `pace(snapshot, now, fallback)` is the whole model;
  `pace_now(root)` and `statusline_now(root, stdin)` bind it to the clock.
  No new dependencies.
- Usage only rises inside a week, so an old reading is a lower bound: older
  than 60 minutes it is marked stale and the card says "at least"; a
  reading from before the current week is dropped. The run-out projection
  uses the burn rate up to the reading, not up to now.
- `devcraft-mcp statusline` must never fail or print nothing: it is Claude
  Code's status line. `ingest_statusline` swallows bad JSON and write
  errors on purpose.
- Why cards overflowed: once any widget lays out wider than the page, egui
  widens the page's Ui, and everything after it (including
  `horizontal_wrapped`) wraps at the new width. One offender per page was
  enough. The offenders: `report_strip` used `vertical_centered` inside a
  horizontal row, so each bar took the whole remaining row (Reports was
  about 680 px too wide at any window size); the Today KPI grid was fixed
  at 4 columns; the Week quick-add row and the Setup timetable row did not
  wrap. A framed card also does not wrap inside `horizontal_wrapped`, so
  report cards are now laid out in rows by hand
  (`report_cards_per_row`).
- `DEVCRAFT_DUMP_PAGES=1 cargo test -p devcraft-app pages_fit` writes a PNG
  of every page at every tested width to the temp folder. Headless
  rendering works on Linux and in CI (wgpu software path).
