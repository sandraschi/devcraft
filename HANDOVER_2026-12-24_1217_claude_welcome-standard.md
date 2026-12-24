# Handover: devcraft welcome screen brought in line with the craft standard

- Date: 2026-12-24 12:17 (Vienna clock)
- Agent: claude (fable-5.2, desktop app), working from a speechcraft session
- Asked by Sandra in chat: "if devcraft has a prob, fix it too"

## What was being worked on

`mcp-central-docs/standards/rust-artcraft/CRAFT_WELCOME_SCREEN_STANDARD.md` (new today) named two
defects in devcraft's welcome screen: fixed colours and a constant "Fleet Gate: Ready" pill.

## What changed

- `crates/devcraft-app/src/welcome.rs`
  - `draw(ctx, &SkinPalette, &Readiness)`; every colour comes from the skin palette.
  - New `Readiness { checkouts, reading, skills, chat_model }` with `pills()`. Pills: checkouts read /
    "Reading git n/m" / "Git not read yet" / "No git checkouts found"; bundled skills; AI chat model or
    "AI chat: no model chosen". A pill that is not ready uses the warning colour.
  - Card titles in the text colour with an accent rule above; card contents left-aligned.
  - Footer has a Help button (automation id `welcome.help`).
  - Five new tests: three for pill texts, contrast of text on window and card at 4.5:1 in all 11 skins,
    and a draw in Daylight and Battle.
- `crates/devcraft-app/src/main.rs`: builds `Readiness` from `pit`, the scan counters, the skills list
  and `chat.model`, and passes `self.skin.palette()`.
- `CHANGELOG.md`: one entry under Unreleased.

## Checked

- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace`: 83 + 282 + 24 passed, 0 failed, 6 ignored.
- Looked at headless renders in Daylight (light) and Battle (dark):
  `WGPU_BACKEND=vulkan DEVCRAFT_DUMP_PAGES=1 cargo test -p devcraft-app welcome` writes
  `devcraft-welcome-Daylight.png` and `devcraft-welcome-Battle.png` to the temp folder.

## Not checked

- The real window: another session held the screen for an installer smoke test, so the app was not
  started. Buttons, the checkbox and Escape were not clicked.
- With `DEVCRAFT_DUMP_PAGES=1` the render failed on the DX12 backend at that moment
  ("RequestDeviceError ... Device(Lost)"); Vulkan worked. Without the variable no render is made and
  the tests pass on any backend. Cause not looked into.
- No second reviewer.

## Not done on purpose

- The "AI chat" pill reports the chosen model, not whether the model answers; a reachability check
  would open a connection, which the standard forbids for the welcome screen.
- The welcome screen is still not suppressed for a start on a named screen: devcraft has no such
  start argument.
- `main.rs` is over 6,000 lines; not split here.
- Not pushed, not released.

## Next step

Open the app once and click through the welcome screen in a light skin.

## Addendum, 12:23

The screen came free. The real window was started on a throwaway data folder (Starship skin) and
captured: the screen opens over the app and the pills showed live state ("Reading git 19/425",
"2 bundled skills", "AI chat model: gemma4:12b"). The shortcut hint wrapped beside the pills, so it
now has its own line. Still not clicked: the buttons, the checkbox, Escape.
