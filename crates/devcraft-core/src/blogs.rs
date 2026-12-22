//! Morning-reading blogs: blogger sources and cached posts in SQLite.
//!
//! Sources live in a proper table (`blog_sources`), posts in `blog_posts`,
//! both in `{workspace}/.devcraft/devcraft.db`. Nothing is hardcoded at
//! runtime: the seed list below only fills an empty table on first run (or
//! on explicit reseed), and the Blogs page edits the table afterwards
//! (enable/disable, add, remove). Suggestion cards in the UI come from the
//! same seed list so a removed blogger can be re-added with one click.
//!
//! Fetching follows the lunch pattern: curl with a timeout, cached raw XML
//! under `{workspace}/.devcraft/blogs/`, RSS/Atom parsed by hand (no new
//! dependencies), HTML link extraction as fallback when a feed yields zero
//! items. History is capped at three months per source.

use chrono::NaiveDate;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Re-fetch a source when its newest cached fetch is older than this.
pub const REFRESH_AFTER_MINUTES: i64 = 180;
/// Keep posts from roughly the last quarter.
pub const HISTORY_DAYS: i64 = 92;
/// Upper bound per source so one daily blogger cannot flood the table.
pub const MAX_POSTS_PER_SOURCE: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BlogSource {
    pub id: String,
    pub name: String,
    pub feed_url: String,
    #[serde(default)]
    pub page_url: String,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BlogPost {
    pub source_id: String,
    pub guid: String,
    pub title: String,
    #[serde(default)]
    pub url: String,
    /// ISO date `YYYY-MM-DD` when parseable, else the raw date string.
    #[serde(default)]
    pub published: String,
    #[serde(default)]
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SourceWithLatest {
    pub source: BlogSource,
    pub post_count: usize,
    pub latest: Option<BlogPost>,
    pub error: Option<String>,
}

/// One verified suggestion for the Blogs page cards and first-run seeding.
/// Feed URLs verified 2026-12-09 (each fetched, returned a parseable feed,
// except Hamel whose feed URL comes from the `rel=alternate` tag on hamel.dev).
#[derive(Debug, Clone, Copy)]
pub struct BlogSuggestion {
    pub id: &'static str,
    pub name: &'static str,
    pub feed_url: &'static str,
    pub page_url: &'static str,
}

pub const SUGGESTIONS: &[BlogSuggestion] = &[
    BlogSuggestion {
        id: "simon-willison",
        name: "Simon Willison",
        feed_url: "https://simonwillison.net/atom/everything/",
        page_url: "https://simonwillison.net/",
    },
    BlogSuggestion {
        id: "raschka",
        name: "Sebastian Raschka - Ahead of AI",
        feed_url: "https://magazine.sebastianraschka.com/feed",
        page_url: "https://magazine.sebastianraschka.com/",
    },
    BlogSuggestion {
        id: "interconnects",
        name: "Nathan Lambert - Interconnects",
        feed_url: "https://www.interconnects.ai/feed",
        page_url: "https://www.interconnects.ai/",
    },
    BlogSuggestion {
        id: "eugene-yan",
        name: "Eugene Yan",
        feed_url: "https://eugeneyan.com/rss/",
        page_url: "https://eugeneyan.com/",
    },
    BlogSuggestion {
        id: "hamel",
        name: "Hamel Husain",
        feed_url: "https://hamel.dev/index.xml",
        page_url: "https://hamel.dev/",
    },
    BlogSuggestion {
        id: "latent-space",
        name: "Latent Space (swyx)",
        feed_url: "https://www.latent.space/feed",
        page_url: "https://latent.space/",
    },
    BlogSuggestion {
        id: "mollick",
        name: "Ethan Mollick - One Useful Thing",
        feed_url: "https://www.oneusefulthing.org/feed",
        page_url: "https://www.oneusefulthing.org/",
    },
    BlogSuggestion {
        id: "addy-osmani",
        name: "Addy Osmani",
        feed_url: "https://addyosmani.com/feed.xml",
        page_url: "https://addyosmani.com/",
    },
];

// ---------------------------------------------------------------- paths + db

pub fn db_path(root: &Path) -> PathBuf {
    root.join(".devcraft").join("devcraft.db")
}

pub fn cache_dir(root: &Path) -> PathBuf {
    root.join(".devcraft").join("blogs")
}

pub fn open_db(root: &Path) -> Result<Connection, String> {
    let path = db_path(root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let conn = Connection::open(&path).map_err(|e| e.to_string())?;
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         PRAGMA foreign_keys=ON;
         CREATE TABLE IF NOT EXISTS blog_sources (
           id TEXT PRIMARY KEY,
           name TEXT NOT NULL,
           feed_url TEXT NOT NULL UNIQUE,
           page_url TEXT NOT NULL DEFAULT '',
           enabled INTEGER NOT NULL DEFAULT 1,
           created_at TEXT NOT NULL,
           updated_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS blog_posts (
           source_id TEXT NOT NULL REFERENCES blog_sources(id) ON DELETE CASCADE,
           guid TEXT NOT NULL,
           title TEXT NOT NULL DEFAULT '',
           url TEXT NOT NULL DEFAULT '',
           published TEXT NOT NULL DEFAULT '',
           summary TEXT NOT NULL DEFAULT '',
           fetched_at TEXT NOT NULL,
           PRIMARY KEY (source_id, guid)
         );
         CREATE INDEX IF NOT EXISTS idx_blog_posts_published ON blog_posts(published DESC);
         CREATE INDEX IF NOT EXISTS idx_blog_posts_source ON blog_posts(source_id, published DESC);
         PRAGMA user_version=1;",
    )
    .map_err(|e| e.to_string())?;
    Ok(conn)
}

fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

// ---------------------------------------------------------------- page flag

/// The Blogs page is optional (sidebar group QoL, off by default), like Lunch.
/// The flag lives in `{workspace}/.devcraft/blogs.json`; the feeds themselves
/// live in SQLite. A missing or broken file reads as "off".
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BlogsPageConfig {
    #[serde(default)]
    pub enabled: bool,
}

pub fn page_config_path(root: &Path) -> PathBuf {
    root.join(".devcraft").join("blogs.json")
}

pub fn page_enabled(root: &Path) -> bool {
    std::fs::read_to_string(page_config_path(root))
        .ok()
        .and_then(|text| serde_json::from_str::<BlogsPageConfig>(&text).ok())
        .map(|config| config.enabled)
        .unwrap_or(false)
}

pub fn set_page_enabled(root: &Path, on: bool) -> Result<(), String> {
    let path = page_config_path(root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&BlogsPageConfig { enabled: on })
        .map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())
}

/// True when the cache is empty or the newest stored fetch is older than the
/// staleness threshold. The Blogs page and `devcraft_blogs` fetch then;
/// the Today card only reads and never fetches.
pub fn needs_refresh(conn: &Connection, now: chrono::DateTime<chrono::Utc>) -> bool {
    let newest: Option<String> = conn
        .query_row("SELECT MAX(fetched_at) FROM blog_posts", [], |row| {
            row.get(0)
        })
        .unwrap_or(None);
    let Some(stamp) = newest else {
        return true;
    };
    let Ok(when) = chrono::DateTime::parse_from_rfc3339(&stamp) else {
        return true;
    };
    now.signed_duration_since(when).num_minutes() >= REFRESH_AFTER_MINUTES
}

// ---------------------------------------------------------------- sources

pub fn check_source(source: &BlogSource) -> Result<(), String> {
    if source.id.is_empty()
        || !source
            .id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!(
            "source id {:?}: letters, digits, - and _ only",
            source.id
        ));
    }
    if source.name.trim().is_empty() {
        return Err(format!("source {} needs a name", source.id));
    }
    if !(source.feed_url.starts_with("https://") || source.feed_url.starts_with("http://"))
        || source
            .feed_url
            .chars()
            .any(|c| c.is_whitespace() || c == '"')
    {
        return Err(format!(
            "source {}: the feed URL must be http(s) without spaces",
            source.id
        ));
    }
    Ok(())
}

fn row_to_source(row: &rusqlite::Row<'_>) -> rusqlite::Result<BlogSource> {
    let enabled: i64 = row.get(3)?;
    Ok(BlogSource {
        id: row.get(0)?,
        name: row.get(1)?,
        feed_url: row.get(2)?,
        page_url: row.get(4)?,
        enabled: enabled != 0,
    })
}

pub fn list_sources(conn: &Connection) -> Result<Vec<BlogSource>, String> {
    let mut stmt = conn
        .prepare("SELECT id, name, feed_url, enabled, page_url FROM blog_sources ORDER BY name")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], row_to_source)
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn enabled_sources(conn: &Connection) -> Result<Vec<BlogSource>, String> {
    Ok(list_sources(conn)?
        .into_iter()
        .filter(|s| s.enabled)
        .collect())
}

pub fn upsert_source(conn: &Connection, source: &BlogSource) -> Result<(), String> {
    check_source(source)?;
    let now = now_iso();
    let enabled: i64 = if source.enabled { 1 } else { 0 };
    conn.execute(
        "INSERT INTO blog_sources (id, name, feed_url, page_url, enabled, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)
         ON CONFLICT(id) DO UPDATE SET
           name=excluded.name, feed_url=excluded.feed_url,
           page_url=excluded.page_url, enabled=excluded.enabled,
           updated_at=excluded.updated_at",
        params![
            source.id,
            source.name,
            source.feed_url,
            source.page_url,
            enabled,
            now
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn set_enabled(conn: &Connection, id: &str, enabled: bool) -> Result<(), String> {
    let now = now_iso();
    let n = conn
        .execute(
            "UPDATE blog_sources SET enabled=?1, updated_at=?2 WHERE id=?3",
            params![if enabled { 1 } else { 0 }, now, id],
        )
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err(format!("no blog source {id:?}"));
    }
    Ok(())
}

pub fn remove_source(conn: &Connection, id: &str) -> Result<(), String> {
    let n = conn
        .execute("DELETE FROM blog_sources WHERE id=?1", params![id])
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err(format!("no blog source {id:?}"));
    }
    Ok(())
}

/// Insert the suggestion pack only when the table is empty (first run).
/// Returns the number of rows inserted.
pub fn ensure_seeded(conn: &Connection) -> Result<usize, String> {
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM blog_sources", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if count > 0 {
        return Ok(0);
    }
    let mut n = 0;
    for s in SUGGESTIONS {
        let source = BlogSource {
            id: s.id.to_string(),
            name: s.name.to_string(),
            feed_url: s.feed_url.to_string(),
            page_url: s.page_url.to_string(),
            enabled: true,
        };
        upsert_source(conn, &source)?;
        n += 1;
    }
    Ok(n)
}

// ---------------------------------------------------------------- posts

fn row_to_post(row: &rusqlite::Row<'_>) -> rusqlite::Result<BlogPost> {
    Ok(BlogPost {
        source_id: row.get(0)?,
        guid: row.get(1)?,
        title: row.get(2)?,
        url: row.get(3)?,
        published: row.get(4)?,
        summary: row.get(5)?,
    })
}

pub fn upsert_posts(
    conn: &Connection,
    source_id: &str,
    posts: &[BlogPost],
) -> Result<usize, String> {
    let now = now_iso();
    let mut n = 0;
    for post in posts.iter().take(MAX_POSTS_PER_SOURCE) {
        let guid = if post.guid.trim().is_empty() {
            post.url.clone()
        } else {
            post.guid.clone()
        };
        if guid.trim().is_empty() {
            continue;
        }
        conn.execute(
            "INSERT INTO blog_posts (source_id, guid, title, url, published, summary, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(source_id, guid) DO UPDATE SET
               title=excluded.title, url=excluded.url,
               published=excluded.published, summary=excluded.summary,
               fetched_at=excluded.fetched_at",
            params![
                source_id,
                guid,
                post.title,
                post.url,
                post.published,
                post.summary,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
        n += 1;
    }
    Ok(n)
}

/// Posts for one source, newest first. Unparseable dates sort as-is from SQLite.
pub fn posts_for_source(
    conn: &Connection,
    source_id: &str,
    limit: usize,
) -> Result<Vec<BlogPost>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT source_id, guid, title, url, published, summary FROM blog_posts
             WHERE source_id=?1 ORDER BY published DESC LIMIT ?2",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![source_id, limit as i64], row_to_post)
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn latest_per_source(conn: &Connection) -> Result<Vec<SourceWithLatest>, String> {
    let sources = list_sources(conn)?;
    let mut out = Vec::new();
    for source in sources {
        let posts = posts_for_source(conn, &source.id, 1)?;
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM blog_posts WHERE source_id=?1",
                params![source.id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        out.push(SourceWithLatest {
            source,
            post_count: count.max(0) as usize,
            latest: posts.into_iter().next(),
            error: None,
        });
    }
    Ok(out)
}

/// Drop posts whose parseable date is older than the history window.
pub fn prune_old(conn: &Connection, today: NaiveDate) -> Result<usize, String> {
    let cutoff = today - chrono::Duration::days(HISTORY_DAYS);
    let cutoff_s = cutoff.format("%Y-%m-%d").to_string();
    // Only prune rows with an ISO-date prefix; unparseable dates are kept.
    let n = conn
        .execute(
            "DELETE FROM blog_posts WHERE published GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]*'
             AND substr(published, 1, 10) < ?1",
            params![cutoff_s],
        )
        .map_err(|e| e.to_string())?;
    Ok(n)
}

// ---------------------------------------------------------------- parsing

fn decode_entities(text: &str) -> String {
    let mut out = text
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ");
    while let Some(start) = out.find("&#") {
        let Some(len) = out[start..].find(';') else {
            break;
        };
        let body = &out[start + 2..start + len];
        let code = if let Some(hex) = body.strip_prefix(['x', 'X']) {
            u32::from_str_radix(hex, 16).ok()
        } else {
            body.parse::<u32>().ok()
        };
        match code.and_then(char::from_u32).map(String::from) {
            Some(r) => out.replace_range(start..start + len + 1, &r),
            None => break,
        }
    }
    out
}

fn strip_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for c in text.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    decode_entities(&out)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn collapse(text: &str) -> String {
    decode_entities(text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Inner text of the first `<tag ...>...</tag>` (attributes allowed).
fn tag_inner(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let start = block.find(open.as_str())?;
    let after_open = block[start..].find('>')? + start + 1;
    let end = block[after_open..].find(close.as_str())? + after_open;
    Some(block[after_open..end].to_string())
}

/// Value of `attr="..."` on the first `<tag ...>` opener in the block.
fn tag_attr(block: &str, tag: &str, attr: &str) -> Option<String> {
    let open = format!("<{tag}");
    let start = block.find(open.as_str())?;
    let opener_end = block[start..].find('>')? + start;
    let opener = &block[start..opener_end];
    let needle = format!("{attr}=\"");
    let a = opener.find(needle.as_str())? + needle.len();
    let b = opener[a..].find('"')? + a;
    Some(opener[a..b].to_string())
}

fn truncate(text: &str, max: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let cut: String = flat.chars().take(max).collect();
    format!("{cut}...")
}

/// RFC 2822 (`Sun, 22 Nov 2026 ...`), RFC 3339 (`2026-12-09T05:52:48+00:00`)
/// or a bare `YYYY-MM-DD` each normalize to `YYYY-MM-DD`; anything else is
/// kept verbatim so the row is never dropped for a weird date.
pub fn normalize_date(raw: &str) -> String {
    let text = raw.trim();
    if text.is_empty() {
        return String::new();
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc2822(text) {
        return dt.format("%Y-%m-%d").to_string();
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(text) {
        return dt.format("%Y-%m-%d").to_string();
    }
    if let Some(day) = text.get(..10) {
        if day.as_bytes()[4] == b'-' && NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok() {
            return day.to_string();
        }
    }
    text.to_string()
}

fn blocks<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(open.as_str()) {
        let Some(after_open) = rest[start..].find('>').map(|n| start + n + 1) else {
            break;
        };
        let Some(end) = rest[after_open..]
            .find(close.as_str())
            .map(|n| after_open + n)
        else {
            break;
        };
        out.push(&rest[start..end + close.len()]);
        rest = &rest[end + close.len()..];
        if out.len() >= MAX_POSTS_PER_SOURCE {
            break;
        }
    }
    out
}

fn rss_item(post: &str, source_id: &str) -> Option<BlogPost> {
    let title = tag_inner(post, "title").map(|t| collapse(&strip_tags(&t)))?;
    let url = tag_inner(post, "link")
        .map(|l| collapse(&l))
        .unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let guid = tag_inner(post, "guid")
        .map(|g| collapse(&strip_tags(&g)))
        .filter(|g| !g.is_empty())
        .unwrap_or_else(|| url.clone());
    let raw_date = tag_inner(post, "pubDate")
        .or_else(|| tag_inner(post, "dc:date"))
        .unwrap_or_default();
    let summary = tag_inner(post, "description")
        .map(|d| truncate(&strip_tags(&d), 280))
        .unwrap_or_default();
    Some(BlogPost {
        source_id: source_id.to_string(),
        guid,
        title,
        url,
        published: normalize_date(&raw_date),
        summary,
    })
}

fn atom_entry(post: &str, source_id: &str) -> Option<BlogPost> {
    let title = tag_inner(post, "title").map(|t| collapse(&strip_tags(&t)))?;
    if title.is_empty() {
        return None;
    }
    let url = tag_attr(post, "link", "href").unwrap_or_default();
    let guid = tag_inner(post, "id")
        .map(|g| collapse(&strip_tags(&g)))
        .filter(|g| !g.is_empty())
        .unwrap_or_else(|| url.clone());
    let raw_date = tag_inner(post, "published")
        .or_else(|| tag_inner(post, "updated"))
        .unwrap_or_default();
    let summary = tag_inner(post, "summary")
        .or_else(|| tag_inner(post, "content"))
        .map(|d| truncate(&strip_tags(&d), 280))
        .unwrap_or_default();
    Some(BlogPost {
        source_id: source_id.to_string(),
        guid,
        title,
        url,
        published: normalize_date(&raw_date),
        summary,
    })
}

/// RSS `<item>` first, then Atom `<entry>`. One shared pass keeps the code
/// small; feeds are one or the other in practice.
pub fn parse_feed(xml: &str, source_id: &str) -> Vec<BlogPost> {
    let mut posts = Vec::new();
    for block in blocks(xml, "item") {
        if let Some(post) = rss_item(block, source_id) {
            posts.push(post);
        }
    }
    if !posts.is_empty() {
        return posts;
    }
    for block in blocks(xml, "entry") {
        if let Some(post) = atom_entry(block, source_id) {
            posts.push(post);
        }
    }
    posts
}

/// Fallback when a page has no parseable feed items: collect absolute
/// http(s) links with readable text. Used for HTML pages, never preferred
/// over a real feed.
pub fn parse_html_links(html: &str, base: &str) -> Vec<BlogPost> {
    let mut posts = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut rest = html;
    while let Some(a) = rest.find("<a") {
        let after = &rest[a..];
        let Some(end_tag) = after.find('>') else {
            break;
        };
        let opener = &after[..end_tag];
        let Some(href_start) = opener.find("href=\"").map(|n| n + 6) else {
            rest = &after[end_tag + 1..];
            continue;
        };
        let Some(href_end) = opener[href_start..].find('"').map(|n| n + href_start) else {
            rest = &after[end_tag + 1..];
            continue;
        };
        let mut href = opener[href_start..href_end].to_string();
        if href.starts_with('/') {
            if let Some(root_end) = base
                .find("://")
                .and_then(|n| base[n + 3..].find('/').map(|m| m + n + 3))
            {
                href = format!("{}{}", &base[..root_end], href);
            } else {
                href = format!("{}{}", base.trim_end_matches('/'), href);
            }
        }
        let body_start = end_tag + 1;
        let Some(close) = after[body_start..].find("</a>").map(|n| n + body_start) else {
            rest = &after[body_start..];
            continue;
        };
        let text = collapse(&strip_tags(&after[body_start..close]));
        rest = &after[close + 4..];
        if !href.starts_with("http") || text.chars().count() < 12 || !seen.insert(href.clone()) {
            continue;
        }
        // Skip feeds, assets, anchors and auth endpoints.
        let lower = href.to_lowercase();
        if lower.ends_with(".xml")
            || lower.ends_with(".rss")
            || lower.ends_with(".png")
            || lower.ends_with(".jpg")
            || lower.ends_with(".css")
            || lower.ends_with(".js")
            || lower.contains("/login")
        {
            continue;
        }
        posts.push(BlogPost {
            source_id: String::new(),
            guid: href.clone(),
            title: truncate(&text, 120),
            url: href,
            published: String::new(),
            summary: String::new(),
        });
        if posts.len() >= MAX_POSTS_PER_SOURCE {
            break;
        }
    }
    posts
}

// ---------------------------------------------------------------- fetching

fn curl() -> &'static str {
    if cfg!(windows) {
        "curl.exe"
    } else {
        "curl"
    }
}

pub fn download(url: &str, dest: &Path) -> Result<u16, String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("part");
    let mut cmd = Command::new(curl());
    cmd.args([
        "-sSL",
        "--max-time",
        "25",
        "-A",
        "DevCraft-blogs/1 (personal use)",
        "-o",
    ])
    .arg(&tmp)
    .args(["-w", "%{http_code}", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("curl did not run: {e}"))?;
    let status: u16 = String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .unwrap_or(0);
    if !out.status.success() || status != 200 {
        let _ = std::fs::remove_file(&tmp);
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(if status != 0 {
            format!("HTTP {status}")
        } else {
            format!("could not fetch: {}", err.trim())
        });
    }
    std::fs::rename(&tmp, dest).map_err(|e| e.to_string())?;
    Ok(status)
}

pub fn decode_page(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
    }
}

/// Fetch one source, parse RSS/Atom (HTML links as fallback), store posts,
/// prune to the history window. Returns stored post count.
pub fn refresh_source(
    root: &Path,
    conn: &Connection,
    source: &BlogSource,
) -> Result<usize, String> {
    check_source(source)?;
    let dest = cache_dir(root).join(format!("{}.xml", source.id));
    download(&source.feed_url, &dest)?;
    let xml = std::fs::read(&dest)
        .map(|b| decode_page(&b))
        .unwrap_or_default();
    let mut posts = parse_feed(&xml, &source.id);
    if posts.is_empty() && !xml.trim().is_empty() {
        // The URL may be an HTML page rather than a feed.
        let mut html_posts = parse_html_links(&xml, &source.feed_url);
        for post in html_posts.iter_mut() {
            post.source_id = source.id.clone();
        }
        posts = html_posts;
    }
    let n = upsert_posts(conn, &source.id, &posts)?;
    let today = chrono::Local::now().date_naive();
    prune_old(conn, today)?;
    conn.execute(
        "UPDATE blog_sources SET updated_at=?1 WHERE id=?2",
        params![now_iso(), source.id],
    )
    .map_err(|e| e.to_string())?;
    Ok(n)
}

/// Fetch every enabled source. One bad feed does not stop the rest; the
/// caller reads per-source counts from the returned table state.
pub fn refresh_enabled(root: &Path, conn: &Connection) -> Vec<(String, Result<usize, String>)> {
    let sources = enabled_sources(conn).unwrap_or_default();
    let mut out = Vec::new();
    for source in sources {
        let result = refresh_source(root, conn, &source);
        out.push((source.id.clone(), result));
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const RSS: &str = r#"<?xml version="1.0"?>
<rss version="2.0"><channel><title>Example</title>
<item><title>First post</title><link>https://example.com/a</link>
<guid>https://example.com/a</guid><pubDate>Sun, 22 Nov 2026 00:00:00 +0000</pubDate>
<description><p>Hello <b>world</b> &amp; friends</p></description></item>
<item><title></title><link>https://example.com/empty</link></item>
</channel></rss>"#;

    const ATOM: &str = r#"<?xml version="1.0"?>
<feed xmlns="http://www.w3.org/2005/Atom"><title>Example</title>
<entry><title>Atom post</title><link href="https://example.com/b"/>
<id>https://example.com/b</id><published>2026-12-09T05:52:48+00:00</published>
<summary>Short &lt;em&gt;summary&lt;/em&gt;</summary></entry>
</feed>"#;

    fn mem_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys=ON;
             CREATE TABLE blog_sources (id TEXT PRIMARY KEY, name TEXT NOT NULL,
               feed_url TEXT NOT NULL UNIQUE, page_url TEXT NOT NULL DEFAULT '',
               enabled INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
             CREATE TABLE blog_posts (source_id TEXT NOT NULL REFERENCES blog_sources(id) ON DELETE CASCADE,
               guid TEXT NOT NULL, title TEXT NOT NULL DEFAULT '', url TEXT NOT NULL DEFAULT '',
               published TEXT NOT NULL DEFAULT '', summary TEXT NOT NULL DEFAULT '',
               fetched_at TEXT NOT NULL, PRIMARY KEY (source_id, guid));
             CREATE INDEX idx_blog_posts_published ON blog_posts(published DESC);",
        )
        .unwrap();
        conn
    }

    #[test]
    fn parses_rss_items() {
        let posts = parse_feed(RSS, "demo");
        assert_eq!(posts.len(), 1);
        assert_eq!(posts[0].title, "First post");
        assert_eq!(posts[0].url, "https://example.com/a");
        assert_eq!(posts[0].published, "2026-11-22");
        assert_eq!(posts[0].summary, "Hello world & friends");
    }

    #[test]
    fn parses_atom_entries() {
        let posts = parse_feed(ATOM, "demo");
        assert_eq!(posts.len(), 1);
        assert_eq!(posts[0].title, "Atom post");
        assert_eq!(posts[0].published, "2026-12-09");
    }

    #[test]
    fn normalizes_dates() {
        assert_eq!(
            normalize_date("Sun, 22 Nov 2026 00:00:00 +0000"),
            "2026-11-22"
        );
        assert_eq!(normalize_date("2026-12-09T05:52:48+00:00"), "2026-12-09");
        assert_eq!(normalize_date("2026-09-18"), "2026-09-18");
        assert_eq!(normalize_date("yesterday"), "yesterday");
        assert_eq!(normalize_date(""), "");
    }

    #[test]
    fn html_fallback_links() {
        let html = r#"<html><body><a href="/p/one">A fairly long post title here</a>
<a href="https://example.com/feed.xml">RSS</a></body></html>"#;
        let posts = parse_html_links(html, "https://example.com/blog/");
        assert_eq!(posts.len(), 1);
        assert_eq!(posts[0].url, "https://example.com/p/one");
    }

    #[test]
    fn sources_crud_round_trip() {
        let conn = mem_db();
        assert_eq!(ensure_seeded(&conn).unwrap(), SUGGESTIONS.len());
        // Second call seeds nothing.
        assert_eq!(ensure_seeded(&conn).unwrap(), 0);
        let sources = list_sources(&conn).unwrap();
        assert_eq!(sources.len(), SUGGESTIONS.len());
        assert!(sources.iter().all(|s| s.enabled));

        set_enabled(&conn, "hamel", false).unwrap();
        assert_eq!(enabled_sources(&conn).unwrap().len(), SUGGESTIONS.len() - 1);
        assert!(set_enabled(&conn, "nope", true).is_err());

        remove_source(&conn, "hamel").unwrap();
        assert_eq!(list_sources(&conn).unwrap().len(), SUGGESTIONS.len() - 1);
        assert!(remove_source(&conn, "hamel").is_err());
    }

    #[test]
    fn rejects_bad_sources() {
        let conn = mem_db();
        let bad_id = BlogSource {
            id: "bad id".into(),
            name: "x".into(),
            feed_url: "https://example.com/feed".into(),
            page_url: String::new(),
            enabled: true,
        };
        assert!(upsert_source(&conn, &bad_id).is_err());
        let bad_url = BlogSource {
            id: "ok-id".into(),
            name: "x".into(),
            feed_url: "file:///etc/passwd".into(),
            page_url: String::new(),
            enabled: true,
        };
        assert!(upsert_source(&conn, &bad_url).is_err());
    }

    #[test]
    fn posts_upsert_and_prune() {
        let conn = mem_db();
        ensure_seeded(&conn).unwrap();
        let posts = parse_feed(RSS, "simon-willison");
        assert_eq!(upsert_posts(&conn, "simon-willison", &posts).unwrap(), 1);
        // Re-insert is an update, not a duplicate.
        assert_eq!(upsert_posts(&conn, "simon-willison", &posts).unwrap(), 1);
        assert_eq!(
            posts_for_source(&conn, "simon-willison", 10).unwrap().len(),
            1
        );

        // An ancient post gets pruned, this week's stays.
        let old = BlogPost {
            source_id: "simon-willison".into(),
            guid: "old".into(),
            title: "Old".into(),
            url: "https://example.com/old".into(),
            published: "2020-01-01".into(),
            summary: String::new(),
        };
        upsert_posts(&conn, "simon-willison", &[old]).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
        assert_eq!(prune_old(&conn, today).unwrap(), 1);
        assert_eq!(
            posts_for_source(&conn, "simon-willison", 10).unwrap().len(),
            1
        );

        // Removing the source cascades to its posts.
        remove_source(&conn, "simon-willison").unwrap();
        assert!(posts_for_source(&conn, "simon-willison", 10)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn page_flag_defaults_off_and_round_trips() {
        let dir = std::env::temp_dir().join(format!(
            "devcraft-blogs-page-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!super::page_enabled(&dir));
        super::set_page_enabled(&dir, true).unwrap();
        assert!(super::page_enabled(&dir));
        super::set_page_enabled(&dir, false).unwrap();
        assert!(!super::page_enabled(&dir));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn staleness_follows_the_newest_fetch() {
        use chrono::TimeZone;
        let conn = mem_db();
        let utc = chrono::Utc.with_ymd_and_hms(2026, 12, 9, 12, 0, 0).unwrap();
        // Empty cache is stale.
        assert!(super::needs_refresh(&conn, utc));
        // A fresh fetch is not.
        conn.execute(
            "INSERT INTO blog_sources (id, name, feed_url, page_url, enabled, created_at, updated_at)
             VALUES ('demo', 'Demo', 'https://example.com/feed', '', 1, 'x', 'x')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO blog_posts (source_id, guid, title, fetched_at)
             VALUES ('demo', 'g', 'T', '2026-12-09T11:00:00Z')",
            [],
        )
        .unwrap();
        assert!(!super::needs_refresh(&conn, utc));
        // A fetch from yesterday is.
        conn.execute(
            "UPDATE blog_posts SET fetched_at='2026-12-08T11:00:00Z' WHERE guid='g'",
            [],
        )
        .unwrap();
        assert!(super::needs_refresh(&conn, utc));
    }

    #[test]
    fn latest_lists_every_source() {
        let conn = mem_db();
        ensure_seeded(&conn).unwrap();
        let posts = parse_feed(RSS, "mollick");
        upsert_posts(&conn, "mollick", &posts).unwrap();
        let latest = latest_per_source(&conn).unwrap();
        assert_eq!(latest.len(), SUGGESTIONS.len());
        let mollick = latest.iter().find(|s| s.source.id == "mollick").unwrap();
        assert_eq!(mollick.post_count, 1);
        assert!(mollick.latest.is_some());
        let empty = latest.iter().find(|s| s.source.id == "hamel").unwrap();
        assert_eq!(empty.post_count, 0);
        assert!(empty.latest.is_none());
    }

    #[test]
    fn odd_dates_with_wide_characters_are_kept_verbatim() {
        assert_eq!(normalize_date("2026-12-1\u{e9}"), "2026-12-1\u{e9}");
        assert_eq!(normalize_date("2026-12-09 late"), "2026-12-09");
    }
}
