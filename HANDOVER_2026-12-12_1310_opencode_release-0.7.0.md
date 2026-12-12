# Handover - devcraft 0.7.0 release - 2026-12-12 13:10 (opencode)

- **Branch:** `main`, clean, pushed. Tag `v0.7.0` on the remote, GitHub release live with all 6 assets. No `gh` hiccup this time.
- **What shipped in 0.7.0:** the 13-commit i18n batch from the 2026-12-11 musespark session (TSV catalogs en/de/fr/es/ja/ko/zh embedded via `include_str!`, `tl!`/`tla!` across sidebar/menus/page chrome/page bodies, `Language` menu with Auto system-locale follow, CLDR plurals on the shared `craft-i18n-tsv` engine, bundled CJK face, German umlaut fix) plus the owner's manual (PDF + EPUB 3, attached to v0.6.1) and refreshed screenshots. No new tools (78). Gates: 171 core + 37 app (1 ignored) + 6 mcp.
- **Not verified (carried):** translated UI on a real screen; elevated NSSM create/edit/remove/control at a UAC prompt.
- **Next:** 0.7.x maintenance or 0.8.0 candidates from `docs/PLAN_AGENTS.md` Phase 2-4 (Agents page: Claude, Cursor, Antigravity tabs), GitHub and LLM & Settings overflow below ~500 points, lunch picture-sheet reading. Real-screen check of German/CJK rendering is the highest-value verification.
