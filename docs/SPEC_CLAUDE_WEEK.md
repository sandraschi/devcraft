# Spec: Claude week (usage pace)

Status: approved by Sandra 2026-12-01. Author: Claude (claude.ai session).
Idea source: https://tools.simonwillison.net/week-progress

## Intent

Sandra keeps nervously checking the weekly Claude usage of the `sandraschi`
account. A bare usage percentage says little without knowing how far through
the week it is. DevCraft shows both side by side and says whether the burn is
ahead of or behind an even pace, so one glance replaces the checking.

Her Claude week resets Saturday 10:00 Vienna time.

## Goals

- Percent of the Claude week elapsed and time left until the reset.
- Percent of the weekly limit used, read automatically.
- A verdict: points ahead of or behind an even burn, budget per remaining
  day, and the projected moment the limit runs out if the burn continues.
- Honest about age: a stale reading is shown as "at least X%" with its age.

## Non-goals

- No token or cost accounting, no per-model breakdown, no history chart.
- No alerts or notifications.

## Anti-goals

- DevCraft never reads Claude credentials and never calls an Anthropic
  endpoint. The product still does not listen on a port.
- No number is shown as current when it is not.

## Approaches considered

1. Manual entry of the percentage. Rejected: it is the checking she wants
   to stop.
2. Call the undocumented OAuth usage endpoint with the stored Claude Code
   token. Rejected: fragile, and it touches credentials.
3. **Chosen: statusline feed.** Claude Code passes `rate_limits.seven_day`
   (`used_percentage`, `resets_at`) and `rate_limits.five_hour` to its
   statusline command on stdin. `devcraft-mcp statusline` is that command:
   it stores the reading in `{workspace}/.devcraft/claude_usage.json` and
   prints a one-line status. DevCraft only reads that file, the same way it
   treats the digest.

## Design

- **Feed.** `devcraft-mcp statusline` reads the statusline JSON on stdin.
  When `rate_limits` is present it writes the snapshot (atomic: temp file
  then rename). When it is absent (before the first API response of a
  session) the previous snapshot is kept. It always prints one line.
- **Week window.** The end is `resets_at` from the feed. Without a feed the
  end is the next Saturday 10:00 local time. The window is the 7 days before
  the end. A `resets_at` in the past rolls forward in 7-day steps.
- **Reading age.** Usage only rises within a week, so an old reading is a
  lower bound. Older than 60 minutes is marked stale. A reading captured
  before the current window started is dropped and the tile shows time only.
- **Pace.** `delta = used - elapsed` in percentage points. Verdict:
  `out` at 100% used or more, `hot` above +5, `cool` below -5, otherwise
  `on pace`. Budget per day is `(100 - used) / days left`. The run-out
  moment is `start + window * 100 / used`, reported only when it falls
  before the reset.
- **Surfaces.** A "Claude week" tile on Today (two bars: time, usage; the
  verdict line; the age of the reading). A read-only tool
  `devcraft_claude_usage` for the CLI and MCP.

## Limits to state in the docs

- The reading refreshes only while a Claude Code session is running on the
  machine. Claude Desktop and claude.ai use the same weekly limit but do not
  feed the file.
- `rate_limits` is sent for Pro and Max subscriptions.
- The statusline JSON carries the all-models weekly limit only, not the
  model-specific weekly bar that `/usage` shows.

## Left to the builder

Tile layout within the Today page conventions, and the wording of the
one-line status.
