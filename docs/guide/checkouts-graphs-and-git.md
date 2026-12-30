# Checkouts Kanban, 3D Graphs and Time Machine

## Checkouts Kanban

![DevCraft Checkouts Kanban board](../screenshots/board.png)

- **Columns**: `Inbox` (WIP cap 20), `Ready`, `Active` (WIP cap 3), `Review` (WIP cap 10), `Blocked`, `Done` and `Quiet`, computed from real working-tree state.
- **Holder swimlanes**: groups checkouts by holder (`cursor`, `opencode`, `agy`, `claude`) plus `unclaimed`. Drag a card across lanes to claim or release it; click a card to pin, snooze, attach a local TaskCraft key, or launch an IDE.
- **Stale claim hygiene**: release expired or orphaned claims with `devcraft_release_stale_claims` and clean up duplicate `devcraft-mcp` workers with `devcraft_kill_stale_processes`.

## 3D Fleet Graphs

![DevCraft 3D fleet commit sky](../screenshots/graphs.png)

**Graphs** renders every checkout as a star in a 3D night sky sized by 26-week commit activity:
- Drag to rotate, right-drag to pan, scroll the mouse wheel to zoom, double-click to reset, and toggle **Drift** to stop the slow turn.
- Click any checkout for commit/LOC/language/tag stats, search to fly directly to a repo, or replay the 26-week timeline.

## GitHub Activity, CI Watchlist and Time Machine

- **GitHub page**: compares this week vs. last week (KPIs, daily bars, releases, followers) via read-only `gh api graphql`, plus a **CI watchlist** that tags failing repos with red `ci-red` badges on Today.
- **Time machine**: take atomic file snapshots (`devcraft_checkpoint` / `devcraft_checkpoint_repo`) in `.devcraft` before risky edits or batch changes.
