# HANDOVER 2026-12-11: DevCraft i18n foundation

## Done

- `crates/devcraft-core/src/i18n.rs`: TSV catalogs with English as the key
  (fallback chain, CLDR plurals, `{name}` placeholders with RTL isolation,
  system locale, `check_all` audit, 7 unit tests). Standard:
  `mcp-central-docs/standards/CRAFT_I18N_STANDARD.md`.
- `crates/devcraft-core/i18n/{en,de,fr,es,ja,ko,zh}.tsv`, embedded with
  `include_str!` so nothing is read from disk at runtime.
- `tl!`/`tlf!`/`tln!` at the app crate root, above the `mod` declarations
  (macro_rules scope is textual). `tlf`/`tln` are `#[allow(unused_macros)]`
  until a screen needs them.
- `DevApp::locale` plus `DevApp::loc()`, `auto` follows the system locale.
- Localised the whole sidebar: all 23 nav entries and all 6 group headers.
- Localised the Fleet menu (24 entries and 4 actions), File > Refresh fleet,
  Export > Show checkouts JSON, Window > Chat, Help > Welcome Screen.
- New `Language` menu (Auto plus the four offered locales); `menu_action`
  now sets `self.locale` for `auto` and for any lang code.
- de/fr/es hand-authored for all 40 keys; German ASCII-transliterated.

## Gates

- Audit: 40 code keys, 40 en rows, 0 missing, 0 problems.
- Coverage: de 29/40, es 33/40, fr 31/40. The seeded remainder is words
  that are identical in the target language (Chat, Docker, Git, GitHub,
  Craft, Blogs, Sandbox), which coverage reports honestly.
- `cargo fmt`, `clippy -D warnings` (app + core, all targets),
  `cargo test -p devcraft-core -p devcraft-app` 210 passed 0 failed
  (1 ignored by design), `--smoke` PASS.

## Deliberate limits

- Page bodies are not localised yet. `i18n_extract.py candidates` lists
  796 literals in `main.rs` plus 317 across the nine page modules; the
  sidebar and menus were the high-visibility half.
- The nav and menu labels are translated at draw time, so switching locale
  repaints them. Long-lived state strings (notes, log lines) stay English,
  which the standard allows for diagnostics.

## Next

1. `candidates` by file: services_ui (51), graphs_ui (49), chat_dock (44),
   blogs_ui (43), opencode_ui (41), onboard (35), lunch_ui (27),
   inventory_ui (19), agents_ui (17), welcome (17), cards (8).
2. Then the 796 in `main.rs`, grouped by page.
3. ja/ko/zh translations wait on a CJK font.
