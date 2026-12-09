# Spec: Blogs morning briefing (SQLite-backed)

Status: store, UI and MCP wiring landed on `main` (this spec).
Ask: Sandra 2026-12-09 ("devcraft is becoming my go-to morning app" +
"dont hardcode, give it a proper table in the db"). Built 2026-12-09:
Blogs page (`blogs_ui.rs`, optional, off by default), Today "Morning
reading" card, `devcraft_blogs` tool.

## Intent

One glance at the morning's posts from a configurable set of AI bloggers
(Simon Willison and seven peers), with a few months of history each, inside
the app Sandra already opens first. For other users the same page works with
their own set: suggestions plus a dropdown/filter rather than a fixed list.

## Storage: proper tables, no hardcoded sources at runtime

New module `crates/devcraft-core/src/blogs.rs`. SQLite at
`{workspace}/.devcraft/devcraft.db` (WAL mode, foreign keys on), the first
writer DB in devcraft (everything else is JSON; agent DBs are read-only).

- `blog_sources(id TEXT PK, name, feed_url UNIQUE, page_url, enabled,
  created_at, updated_at)`. Full CRUD: `upsert_source`, `set_enabled`,
  `remove_source` (posts cascade). Validation mirrors lunch: id charset,
  non-empty name, http(s) feed URL without spaces.
- `blog_posts(source_id FK CASCADE, guid, title, url, published, summary,
  fetched_at, PK(source_id, guid))` with indexes on `published` and
  `(source_id, published)`. Upserts cap at 100/source; `prune_old` drops
  rows with an ISO date older than 92 days. Unparseable dates are kept.
- `SUGGESTIONS` (8 verified feeds, checked 2026-12-09) only seeds an empty
  table via `ensure_seeded` and feeds the UI suggestion cards. After seeding
  the DB is the source of truth.
- Refresh: curl (25 s timeout, `DevCraft-blogs/1` UA) to
  `{workspace}/.devcraft/blogs/<id>.xml`, hand-rolled RSS `<item>` /
  Atom `<entry>` parsing (no new deps), HTML `<a>` extraction as fallback
  when a feed yields zero items. `refresh_enabled` fetches every enabled
  source; one bad feed never stops the rest. Staleness threshold 180 min,
  same as lunch.

Verified feeds (2026-12-09, each fetched): simon-willison
(`simonwillison.net/atom/everything/`), raschka
(`magazine.sebastianraschka.com/feed`), interconnects
(`www.interconnects.ai/feed`), eugene-yan (`eugeneyan.com/rss/`),
hamel (`hamel.dev/index.xml`, from the `rel=alternate` tag), latent-space
(`www.latent.space/feed`), mollick (`www.oneusefulthing.org/feed`),
addy-osmani (`addyosmani.com/feed.xml`).

Tests: 8 in-module (RSS/Atom/date/HTML-fallback parsing, seed + CRUD,
validation rejects, upsert + prune + cascade, latest-per-source).
`cargo test -p devcraft-core blogs`, `cargo clippy -p devcraft-core
--all-targets -- -D warnings` clean.

## UI plan (built 2026-12-09, `blogs_ui.rs`)

Modelled on the Lunch page (`lunch_ui.rs`): optional Blogs page, off by
default, sidebar group QoL, same enable switch in LLM & Settings.

- Blogs page: per-source cards (name, page link, latest post title + date +
  summary, error line when the fetch failed), `Fetch now`, `Show history`
  expanders, `Sources` editor (enable checkbox, name/feed/page fields,
  add/remove, `Defaults` restores the 8 suggestions), and
  suggestion cards for seeds not in the table ("Simon Willison - Add").
- Today "Morning reading" card: latest post per enabled source (title,
  blogger, date, link), collapsed under `cards::section` with the other
  dashboard cards, with a dropdown to filter to one blogger or All.
  History expander per blogger covers the 3-month window. The card reads
  the cache only and never fetches.
- Settings: LLM & Settings has the same enable switch, so another user picks
  their own set without touching code or JSON.

## MCP plan (built 2026-12-09)

- `devcraft_blogs` (read-only): latest posts per enabled source plus
  counts, `refresh=true` to force fetch. Follows the `devcraft_lunch`
  pattern in `cockpit.rs` (cache-first, refresh when stale).
- `devcraft_blog_sources_add/remove/enable` are deliberately *not*
  planned: source curation stays a window action, like lunch restaurants.

## What it does not do

- No full-text search over posts (opencode FTS index stays separate).
- No AI summaries of posts. The app does not call a model.
- No background polling while the page is off (same guard as lunch).
