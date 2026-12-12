# HANDOVER for Claude / next agent - devcraft closeout - 2026-12-12 23:45 (opencode)

## Who writes this, and why you should re-verify everything below

This is the closeout note of an opencode session (muse-spark-1.3-contributor) that took
over devcraft on 2026-12-10 and cut v0.6.1 and v0.7.0. As I write this, a sibling
muse session is landing Agents Phase 2-4 commits straight to `main` every few minutes
(88 tools and counting). **Re-run `git log --oneline -5` and `git status` before
trusting any state described here.** I touched nothing of the Agents work and ran no
gates on it; `cargo fmt --all --check` was clean on its tree at 23:40, that is all I know.

## What this session did (all pushed)

- `e6de08e` chore(release) 0.6.1 + `3117c1d` clippy fix + `8bef661` docs: Today hero
  buttons moved into a wrapped row under the title (two explainer lines added), window
  and exe icon from the checked-in mark. Released v0.6.1 (tag + 6 assets live).
- `803f144` chore(release) 0.7.0 + `45b55d0` docs: the 13-commit i18n batch from the
  2026-12-11 musespark session (embedded TSV catalogs en/de/fr/es/ja/ko/zh,
  `Language` menu, CLDR plurals, CJK face). Released v0.7.0 (tag + 6 assets live).
- Answered "do we have full standard i18n like notecraft": no. Upstream notecraft's
  runtime TSV approach is forbidden by the craft standard; the compliant path taken is
  `craft_i18n_multilingual_standard.md` + embedded catalogs.

## Release routine that works (two releases proved it)

1. `.bak` every file you will edit first (`Copy-Item $f "$f.$(Get-Date -Format
   yyyyMMdd_HHmmss).bak`); `.gitignore` covers `*.bak`, so the tree stays clean.
2. Version bump touches: `Cargo.toml`, `CHANGELOG.md` (prepend), `CHANGELOG_LATEST.md`
   (rewrite - this file IS the `gh release create --notes-file` source), `README.md`,
   `AGENTS.md`, `HELP.md`, `docs/PRD.md` (version + test counts), `docs/TIERED_PLAN.md`.
   That is 8 files; with BUILD_LOG + dated handover after, stay under 10 per commit.
3. Commit with `Agent:` / `Model:` / `Surface:` trailers (hook blocks without them;
   never `--no-verify`). Push `main` first - `release.ps1 -Publish` refuses ahead
   commits and stray branches.
4. `powershell -NoProfile -ExecutionPolicy Bypass -File scripts/release.ps1 -Publish`
   (background it; ~10-20 min: fmt, clippy `-D warnings`, full tests, release build,
   smoke, tag, create, upload).
5. If `gh release create` fails with HTTP 500, run `gh release view <tag>` BEFORE
   retrying: last time the release object existed anyway and only the asset upload
   needed a manual `gh release upload <tag> dist/* --clobber`.
6. After: BUILD_LOG entry (real gate numbers, artifact sizes, smoke, not-verified
   list) + dated `HANDOVER_*.md` (never the bare `HANDOVER.md`), commit, push.

## Known open items (verify - the active session may have closed some)

- Real-screen check: exe/taskbar icon, taller hero, German/CJK rendering. Headless
  smoke and goldens (English) cannot show fonts.
- Elevated NSSM create/edit/remove/control at a UAC prompt (carried since v0.5.0).
- `docs/PLAN_AGENTS.md` Phases 2-4 were the active work; 0.8.0 shape follows that file.
- This shell quirk bit twice: `Select-String` with a comma file list fails as multiple
  positional args - pipe `Get-ChildItem ... | Select-String` instead. And `cat` is
  banned in this shell; use `Get-Content`.

## Closeout state

Tree clean, `main` pushed through `45b55d0` (plus whatever the active session landed
after). No stashes, no stray branches at closeout time. opencode session ends here;
the repo is yours.
