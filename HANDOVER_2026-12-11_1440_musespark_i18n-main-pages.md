# HANDOVER 2026-12-11: DevCraft i18n, main.rs pages

## Done

`main.rs` page bodies now translate through `tla!`: Today, Board, Git,
GitHub (activity and CI), Docker, Reports, Crafts, Upstream, Claims,
Time machine, Sandbox, Services, Lunch, Blogs, Agents, Inventory, Ports,
Graphs, Workflows, Memory, Week, LLM, Tasks, Logs, Telemetry, plus the
detail drawers and top actions.

- 259 code keys, 259 en rows, audit clean (0 missing, 0 problems).
- de 236/259, es 248/259, fr 243/259 translated by hand.
- ja/ko/zh stay English-seeded by design.

## What was wrapped, and what was not

Wrapped: button/small_button/heading/label/checkbox/selectable/menu_button/
collapsing/radio/add_enabled first-string arguments, plus
`widgets::section`, `widgets::primary`, `widgets::empty_state` and
`self.header` titles, and `RichText::new` sentences.

Deliberately left English:
- `format!("{...}")` strings, which cannot take a translated format
  argument (the compiler requires a literal). Those are the dynamic
  counter and status lines.
- Paths, command lines (`devcraft-mcp --mcp`, `sc.exe ...`), ids, and
  error text from the OS or `gh`.

## Gates

fmt, clippy `-D warnings`, 210 tests passed (1 ignored by design),
`--smoke` PASS.

## Notes for the next pass

- `tla!` is used throughout rather than `tl!(self.loc(), ..)` because
  these are `&mut self` methods whose closures borrow `self`; calling
  `self.loc()` inside them fails to borrow-check.
- `format!` with a translated body needs `i18n::fmt` plus `{name}`
  placeholders. If a dynamic line really must be translated, convert it
  to a `tlf!` template rather than a `format!` wrapper.
- Remaining candidates in `main.rs` are now mostly the two categories
  above; `candidates --app-root .` shows them by line.
