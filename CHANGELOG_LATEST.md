## 0.4.0 - 2026-11-29

- **First-run onboarding + Setup page**: the wizard asks where the repos are, validates the gh handle against `gh auth`, and ticks scan flags plus timetables into `{workspace}/.devcraft/setup.json` (`devcraft_setup_get`, `devcraft_setup_set`). Missing file means not onboarded; every reader falls back to compiled defaults.
- **Kanban upgrade**: holder swimlanes on Checkouts (Unclaimed + cursor, opencode, agy, claude); dragging across lanes claims or releases, lane drags on worktree/digest cards are refused. WIP caps (Inbox 20, Active 3, Review 10), richer cards (next step, age, dirty count, craft/gh tags), Release-all-claims batch button.
- **Week page (21st view)**: the next 7 days as milestones on a shared-kit Gantt. Drag a diamond to reschedule (`devcraft_todo_set_due`), double-click to tick off, backlog list with per-day assignment, quick-add row.
- **Hilltop mode**: the window re-scans on the setup digest timetable while it sits open all day (status bar shows `auto 120m`; `0` means manual refresh only), with a capped 60 s heartbeat so an idle window stays cheap.
- **Reports rework**: compact cards that open the report on click, plus a packed log-scaled overview strip instead of full-width meters.
- **Board renamed to Checkouts**: nav, header, Fleet menu, Today, welcome screen, guide, README, HELP.
- **View menu nav trio** (shared kit): Sidebar, Button bar, or None instead of the per-page leporello; rail entries navigate by explicit view id so order can never shift pages again.
- **GitHub activity, week over week** (Claude): `gh api graphql` snapshots (commits, repos, releases, stars, forks, issues, PRs, per-day contributions, follower history) cached in `.devcraft`, auto-refreshed past 20 h, with `devcraft_github_activity`.
