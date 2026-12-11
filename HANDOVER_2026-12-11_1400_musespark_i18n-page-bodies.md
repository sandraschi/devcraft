# HANDOVER 2026-12-11: DevCraft i18n, page bodies

## Done

Page modules now translate their chrome through `tla!`, which resolves
against the frame-scoped locale (`i18n::set_active` / `i18n::active`).
The app stamps the locale once per frame in `DevApp::view`, so a page that
has no `DevApp` reference still follows the Language menu.

Migrated: services_ui, graphs_ui, chat_dock, blogs_ui, opencode_ui,
onboard, lunch_ui, inventory_ui, agents_ui, welcome.

- 132 code keys, 132 en rows, audit clean (0 missing, 0 problems).
- de 117/132, es 124/132, fr 119/132 translated by hand. The remainder is
  words identical in the target language plus a few long prose lines.
- ja/ko/zh stay English-seeded by design (no CJK font in the bundle).

## Why a frame-scoped locale instead of a field per page

A first attempt added `pub lang` to each page struct. That inserted the
field into the wrong structs (`ChatMessage`, `Collapsed`, `SetupDraft`),
broke their constructors and cascaded to 57 errors. Reverted. The
atomic `set_active`/`active` pair needs no struct changes, does not touch
page tests, and is written and read on the same egui thread.

## Gates

fmt, clippy `-D warnings` (app + core, all targets), 210 tests passed
(1 ignored by design), `--smoke` PASS.

## Deliberate limits

- Diagnostic text (action logs, OS error strings, the prompt-size line)
  stays English, per the standard's rule for technical output.
- `main.rs` still holds about 700 literals: the page bodies that live
  there (Today, Board, Git, GitHub, Docker, Reports, Crafts, Upstream,
  Claims, Ports, Time machine, Sandbox, Tasks, Logs, Telemetry,
  Workflows, Memory, LLM) plus the help dialogs.

## Next

1. `i18n_extract.py candidates --app-root .` lists the remaining
   `main.rs` work by line.
2. Consider a `tla!` variant with placeholders (`tlaf!`) once a page needs
   one; none does today.
