# Handover - devcraft 0.6.1 release - 2026-12-10 18:18 (opencode)

- **Branch:** `main`, clean, pushed through `3117c1d`. Tag `v0.6.1` on the remote, GitHub release live with all 6 assets.
- **What shipped in 0.6.1:** Today hero is taller with two explainer lines; its buttons (Release stale claims, Processes, Copy Status JSON) sit in a wrapped row under the title instead of a right-aligned strip (no more right-edge push on a narrow dashboard). Window/exe icon from the checked-in original mark (`assets/`, `windows/app.ico` + `SuiteApp::icon_png`). No new tools (78).
- **Release hiccup to remember:** `gh release create` returned HTTP 500 but the release object existed anyway; assets went up with `gh release upload --clobber`. If a future publish fails at that step, check `gh release view` before retrying.
- **Not verified (carried):** icon and taller hero on a real screen; elevated NSSM create/edit/remove/control at a UAC prompt.
- **Open question from Sandra:** full craft-standard i18n like notecraft. Answer given: devcraft has zero i18n; upstream notecraft uses runtime TSV (forbidden by the craft standard); the compliant path is `craft_i18n_multilingual_standard.md` + `craft_biz_ui::i18n`. No code written; candidate for 0.7.0.
- **Next:** 0.7.0 candidates are i18n (spec first), Agents Phase 2 per `docs/PLAN_AGENTS.md`, GitHub and LLM & Settings overflow below ~500 points, lunch picture-sheet reading.
