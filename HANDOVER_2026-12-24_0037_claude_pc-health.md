---
created: 2026-12-24
agent: claude
status: local commits, not pushed, not released
tags: [health, path, disks, memory]
---
# HANDOVER - devcraft PC health warnings - 2026-12-24 00:37 (claude)

## State

- New: `health` in `devcraft-core` (facts from `scripts/health_facts.ps1`, judged by `evaluate`), shown on
  Today, on Telemetry under "This PC" and in `devcraft_doctor`. Drive rules: `health_drives` in `setup.json`.
- Existed before: `devcraft_doctor` checked root, scan state, digest and tool binaries. Telemetry probed ports
  12000-12008 only. There was no disk, RAM or PATH check.
- Tests: core 282, window 77, MCP 24, all passing; format check clean.
- Clippy with warnings denied: core (all targets), MCP and window (test and plain builds) are clean. The
  last two ran as clippy-driver around `cargo test` and `cargo build`, because a plain `just lint` ran out of
  memory while checking the dependencies. `--smoke` exits 0.

## Next

1. Once memory is free, run `just lint` once in its normal form. Builds here kept failing because Goliath had 0.2 to 4 GB of commit charge left out of 256.
2. Look at the Today card and the Telemetry page in the window. They were only laid out headless.
3. Sandra decides which archive drives are full on purpose (F: and K: have about 0.2 GB free).

## Traps

- E0786 "invalid metadata" or "can't find crate" on random crates here means low commit memory, not bad code.
- `DEVCRAFT_DUMP_PAGES` failed with a lost GPU device in this session.
