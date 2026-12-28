# DevCraft: known gaps

Last reviewed: 2026-12-29

Remove a line only when the item is fixed and tested.

## Not verified on a real screen or machine

- 2026-12-22: the Runway block (Agents, Overview) has only been laid out headless, never looked at.
  Rendering pages to PNG (`DEVCRAFT_DUMP_PAGES`) failed in the agent session.
- 2026-12-22: `devcraft_runway` with `refresh=true` has not been run live since it was built; the
  parser is tested against one real `agy usage --json` output (1.5.30).
- NSSM create, edit, remove and an elevated restart have never been run live (needs the UAC prompt).
- Claude week: the token refresh has only run against a fake transport.
- 2026-12-22: the Runway warning on Today and the Export card have only been tested headless.
- 2026-12-24: PC health has not been seen with a PATH that Explorer really dropped; that case is tested
  with fake input only. The card and the Telemetry part have only been laid out headless, never looked at:
  rendering to PNG failed with a lost GPU device.

## Behaviour

- PC health: Windows only. The 4095-character PATH limit is inferred from one case (BUG-125).
- Export: pictures placed with HTML `<img>` tags do not appear in the PDF manual.
- CI: the watchlist default was emptied in `eda1b16`, so a workspace that never saved one watches
  nothing. The snapshot refreshes only when the GitHub page opens or on request, and the Today KPI
  does not show its age.
- Runway: the "Set from usage page" field (R1) has storage (`usage::save_manual`) but no UI. The pace
  warning (R3) is on Today but not in the morning digest, which another repo writes. Decision D6 (how often DevCraft may
  run `agy usage`) is open; today it runs only on the button or `refresh=true`.
- State lock: only builds after 0.8.1 take `.devcraft/state.lock`. An older `devcraft-mcp` that is
  still running can overwrite newer state until it is restarted on the new build.
- GitHub and LLM & Settings overflow below about 500 points wide.
- Lunch: dishes on picture sheets are not read.
- TaskCraft issue create/edit sync is planned, not built.

- 2026-12-29: started from the Start menu, the release build opens a black console window beside its own.
  Hiding it needs `windows_subsystem = "windows"`, and every helper program started without its own
  console first, or each one flashes a window (BUG-141, second half).

- 2026-12-29: a fresh install puts its workspace (`.devcraft`) into the program folder until a repositories
  folder is chosen, so the folder stays after uninstalling.

## Languages

- 2026-12-29: the interface is not fully translated. Seven languages are offered, and all 268 catalog
  rows are filled in each, but `craft-gates.py i18n` reports 124 problems: at least 119 texts fixed in
  the code or used without a catalog row, no pseudo-languages `en-XA` and `ar-XB`, and no
  `docs/i18n.md`. Help, tool descriptions and many status messages are English only.

## Fleet standards

- No `craft-gates.toml` or `just gates` recipe, and no `.editorconfig`.
- `crates/devcraft-app/src/main.rs` (about 6700 lines) and `crates/devcraft-core/src/cockpit.rs`
  (about 3700) are far over the 600 to 800 line limit.
