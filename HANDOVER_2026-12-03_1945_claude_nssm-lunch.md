---
created: 2026-12-03T19:45:00+01:00
agent: claude
model: claude-opus-5-5
status: done
tags: [devcraft, rust, nssm, lunch]
pinned_head: 36ee051
pinned_dirty: 0
---

# NSSM services and the Lunch page

## What's happening right now

Built and pushed on main (CI green on Windows and Ubuntu for 36ee051):
NSSM service management (Services page, six `devcraft_nssm_*` tools) and
the optional Lunch page (`devcraft_lunch`). Design and limits:
`docs/SPEC_SERVICES_AND_LUNCH.md`. Not released; still v0.5.0.

## Last concrete action

Live on Goliath with the debug build: `devcraft_nssm_list` (17 services,
ports right, the fleet-hub password masked), `devcraft_nssm_health` on
speech-mcp, advanced-memory-mcp, RustDeskHbbs, mcp-federation-hub and
aiwatcher-mcp (verdicts and log tails right), `devcraft_lunch
refresh=true` (Orlik's Thursday dishes and prices, the Golden Harp JPEG
cached). Wrote `D:\Dev\repos\.devcraft\lunch.json` with the page turned on
(no file existed before).

## Next step

Run the elevated paths once with Sandra at the desktop: create a throwaway
NSSM service (for example `C:\Windows\System32\ping.exe` with `-t
127.0.0.1`), edit its parameters, restart it, remove it. Each shows one
UAC prompt.

## Open items

- Not run live: create, edit, remove, elevated control.
- Lunch: picture sheets are shown, not read. A local vision model
  (Gemma 4 on Ollama) could extract the day's dishes and prices.
- Week eating plan: Sandra's idea, not designed yet.
- Claude week: still no reading on Goliath; no Claude Code CLI session has
  run there since the status line was set (only Claude Desktop, which does
  not call it).
- Workspace root paths print with a `\\?\` prefix in some JSON (the lunch
  image path); cosmetic.
