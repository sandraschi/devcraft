//! Blogs page: morning reading from configurable AI-blogger feeds.
//!
//! The feeds live in SQLite (`{workspace}/.devcraft/devcraft.db`); this page
//! edits that table. Optional: shown in the sidebar only when turned on
//! (LLM & Settings, or the switch on this page). Nothing is fetched while
//! the page is off. The Today "Morning reading" card reads the same cache
//! and never fetches.

use craft_biz_ui::skins::{self, SkinPalette};
use craft_biz_ui::widgets;
use devcraft_core::blogs::{self, BlogPost, BlogSource, SourceWithLatest};
use eframe::egui::{self, RichText};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

/// How many posts per source the history expanders keep in memory.
const HISTORY_LIMIT: usize = 30;
/// The Today card re-reads the cache at most this often.
const TODAY_TTL: Duration = Duration::from_secs(60);

/// What the background thread sends back after a fetch.
struct BlogsSnap {
    rows: Vec<SourceWithLatest>,
    history: HashMap<String, Vec<BlogPost>>,
}

pub struct BlogsPage {
    root: PathBuf,
    on: bool,
    rows: Vec<SourceWithLatest>,
    history: HashMap<String, Vec<BlogPost>>,
    loaded: bool,
    rx: Option<Receiver<BlogsSnap>>,
    filter: String,
    show_history: bool,
    editing: bool,
    draft: Vec<BlogSource>,
    note: String,
    today_rows: Vec<SourceWithLatest>,
    today_history: HashMap<String, Vec<BlogPost>>,
    today_at: Option<Instant>,
    today_note: String,
}

impl BlogsPage {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            on: blogs::page_enabled(root),
            rows: Vec::new(),
            history: HashMap::new(),
            loaded: false,
            rx: None,
            filter: "All".to_string(),
            show_history: false,
            editing: false,
            draft: Vec::new(),
            note: String::new(),
            today_rows: Vec::new(),
            today_history: HashMap::new(),
            today_at: None,
            today_note: String::new(),
        }
    }

    /// Renders without fetching; the page behaves as if a fetch finished.
    #[cfg(test)]
    pub fn with_rows(
        root: &Path,
        rows: Vec<SourceWithLatest>,
        history: HashMap<String, Vec<BlogPost>>,
    ) -> Self {
        let mut page = Self::new(root);
        page.rows = rows;
        page.history = history;
        page.loaded = true;
        page
    }

    pub fn enabled(&self) -> bool {
        self.on
    }

    /// Turn the page on or off and save it.
    pub fn set_enabled(&mut self, on: bool) -> Result<(), String> {
        blogs::set_page_enabled(&self.root, on)?;
        self.on = on;
        Ok(())
    }

    fn refresh(&mut self) {
        if self.rx.is_some() {
            return;
        }
        let root = self.root.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let snap = fetch_snapshot(&root);
            let _ = tx.send(snap);
        });
        self.rx = Some(rx);
    }

    fn poll(&mut self) -> bool {
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(snap) => {
                    self.rows = snap.rows;
                    self.history = snap.history;
                    self.rx = None;
                    self.note.clear();
                    // A fetch brings the latest sources; the Today cache is
                    // stale now.
                    self.today_at = None;
                }
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.rx = None;
                    self.note = "fetching stopped without an answer".into();
                }
            }
        }
        false
    }

    /// Read the cache for the Today card. Never fetches and never seeds:
    /// an empty table means the page has not run yet.
    fn ensure_today(&mut self) {
        if let Some(at) = self.today_at {
            if at.elapsed() < TODAY_TTL {
                return;
            }
        }
        let conn = match blogs::open_db(&self.root) {
            Ok(conn) => conn,
            Err(e) => {
                self.today_note = e;
                return;
            }
        };
        match blogs::latest_per_source(&conn) {
            Ok(rows) => {
                let mut history = HashMap::new();
                for row in &rows {
                    let posts = blogs::posts_for_source(&conn, &row.source.id, HISTORY_LIMIT)
                        .unwrap_or_default();
                    history.insert(row.source.id.clone(), posts);
                }
                self.today_rows = rows;
                self.today_history = history;
                self.today_at = Some(Instant::now());
                self.today_note.clear();
            }
            Err(e) => {
                self.today_note = e;
            }
        }
    }

    fn matches_filter(&self, id: &str) -> bool {
        self.filter == "All" || self.filter == id
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        if !self.loaded {
            self.loaded = true;
            if self.on {
                self.refresh();
            }
        }
        if self.poll() {
            ui.ctx().request_repaint_after(Duration::from_millis(300));
        }
        ui.horizontal_wrapped(|ui| {
            if widgets::primary(ui, &tla!("Fetch now")).clicked() {
                self.refresh();
            }
            ui.checkbox(&mut self.show_history, "Show history");
            if ui.button(tla!("Sources")).clicked() {
                self.editing = !self.editing;
                self.draft = self.rows.iter().map(|r| r.source.clone()).collect();
            }
            ui.label(
                RichText::new(format!(
                    "{} sources, {} enabled",
                    self.rows.len(),
                    self.rows.iter().filter(|r| r.source.enabled).count()
                ))
                .color(palette.text_secondary),
            );
        });
        if self.rx.is_some() {
            ui.label(RichText::new(tla!("Fetching feeds")).color(palette.text_secondary));
        }
        if !self.note.is_empty() {
            ui.label(RichText::new(&self.note).color(palette.accent_warn));
        }
        if self.editing {
            self.sources_card(ui, palette);
        }
        if self.rows.is_empty() && self.rx.is_none() {
            widgets::empty_state(
                ui,
                &tla!("No bloggers yet"),
                "Fetch now reads the feeds, or add a source under Sources.",
            );
        }
        // Filter to one blogger or All.
        if !self.rows.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tla!("Show")).color(palette.text_secondary));
                egui::ComboBox::from_id_salt("blogs-filter")
                    .selected_text(filter_label(&self.rows, &self.filter))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.filter, "All".to_string(), "All");
                        for row in &self.rows {
                            ui.selectable_value(
                                &mut self.filter,
                                row.source.id.clone(),
                                &row.source.name,
                            );
                        }
                    });
            });
        }
        let rows = self.rows.clone();
        for row in rows.iter().filter(|r| self.matches_filter(&r.source.id)) {
            ui.add_space(6.0);
            let posts = self
                .history
                .get(&row.source.id)
                .cloned()
                .unwrap_or_default();
            source_card(ui, palette, row, &posts, self.show_history);
        }
        ui.add_space(6.0);
        self.suggestion_cards(ui, palette);
    }

    /// The Today "Morning reading" card body, wrapped in `cards::section` by
    /// the caller. Reads the cache only; fetching stays on the Blogs page.
    pub fn today_body(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        self.ensure_today();
        if !self.today_note.is_empty() {
            ui.label(RichText::new(&self.today_note).color(palette.accent_warn));
        }
        let enabled: Vec<SourceWithLatest> = self
            .today_rows
            .iter()
            .filter(|r| r.source.enabled)
            .cloned()
            .collect();
        if enabled.is_empty() {
            ui.label(
                RichText::new(tla!(
                    "No blogger posts cached yet. Open the Blogs page and press Fetch now."
                ))
                .color(palette.text_secondary),
            );
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tla!("Blogger")).color(palette.text_secondary));
            egui::ComboBox::from_id_salt("blogs-today-filter")
                .selected_text(filter_label(&enabled, &self.filter))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.filter, "All".to_string(), "All");
                    for row in &enabled {
                        ui.selectable_value(
                            &mut self.filter,
                            row.source.id.clone(),
                            &row.source.name,
                        );
                    }
                });
            if widgets::primary(ui, &tla!("Refresh")).clicked() {
                self.today_at = None;
                self.ensure_today();
            }
        });
        let history = self.today_history.clone();
        for row in enabled.iter().filter(|r| self.matches_filter(&r.source.id)) {
            ui.add_space(4.0);
            skins::skin_card(ui, palette, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(&row.source.name)
                            .strong()
                            .color(palette.text_primary),
                    );
                    if let Some(latest) = &row.latest {
                        if !latest.published.is_empty() {
                            ui.label(
                                RichText::new(&latest.published).color(palette.text_secondary),
                            );
                        }
                    }
                    if !row.source.page_url.is_empty() {
                        ui.hyperlink_to("blog", &row.source.page_url);
                    }
                });
                match &row.latest {
                    Some(latest) => {
                        post_line(ui, palette, latest);
                    }
                    None => {
                        ui.label(
                            RichText::new(match &row.error {
                                Some(e) => format!("No posts cached ({e})"),
                                None => "No posts cached yet.".to_string(),
                            })
                            .color(palette.text_secondary),
                        );
                    }
                }
                let posts = history.get(&row.source.id).cloned().unwrap_or_default();
                if posts.len() > 1 {
                    egui::CollapsingHeader::new(format!("History ({})", posts.len()))
                        .id_salt(("blogs-today-history", row.source.id.clone()))
                        .show(ui, |ui| {
                            for post in posts.iter().skip(1) {
                                ui.add_space(2.0);
                                post_line(ui, palette, post);
                            }
                        });
                }
            });
        }
    }

    fn sources_card(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        let mut save = false;
        let mut cancel = false;
        let mut remove = None;
        skins::skin_card(ui, palette, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(tla!("Sources")).strong());
            ui.label(
                RichText::new(tla!(
                    "One row per feed. Untick to pause a blogger without losing its posts."
                ))
                .color(palette.text_secondary),
            );
            let width = (ui.available_width() - 120.0).max(120.0);
            for (i, source) in self.draft.iter_mut().enumerate() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut source.enabled, "");
                    ui.add(egui::TextEdit::singleline(&mut source.name).desired_width(200.0));
                    if ui.button(tla!("Remove")).clicked() {
                        remove = Some(i);
                    }
                });
                egui::Grid::new(("blogs-src", i))
                    .num_columns(2)
                    .show(ui, |ui| {
                        for (label, value) in [
                            ("Id", &mut source.id),
                            ("Feed URL", &mut source.feed_url),
                            ("Page", &mut source.page_url),
                        ] {
                            ui.label(label);
                            ui.add(egui::TextEdit::singleline(value).desired_width(width));
                            ui.end_row();
                        }
                    });
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(tla!("Add blogger")).clicked() {
                    self.draft.push(BlogSource {
                        id: format!("blog-{}", self.draft.len() + 1),
                        name: "New blog".into(),
                        feed_url: "https://".into(),
                        page_url: String::new(),
                        enabled: true,
                    });
                }
                if ui.button(tla!("Defaults")).clicked() {
                    self.draft = blogs::SUGGESTIONS
                        .iter()
                        .map(|s| BlogSource {
                            id: s.id.to_string(),
                            name: s.name.to_string(),
                            feed_url: s.feed_url.to_string(),
                            page_url: s.page_url.to_string(),
                            enabled: true,
                        })
                        .collect();
                }
                if widgets::primary(ui, &tla!("Save")).clicked() {
                    save = true;
                }
                if ui.button(tla!("Close")).clicked() {
                    cancel = true;
                }
            });
        });
        if let Some(i) = remove {
            self.draft.remove(i);
        }
        if save {
            match save_sources(&self.root, &self.draft) {
                Ok(()) => {
                    self.editing = false;
                    self.note.clear();
                    self.refresh();
                }
                Err(e) => self.note = e,
            }
        }
        if cancel {
            self.editing = false;
        }
    }

    fn suggestion_cards(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        let known: HashSet<&str> = self.rows.iter().map(|r| r.source.id.as_str()).collect();
        let missing: Vec<_> = blogs::SUGGESTIONS
            .iter()
            .filter(|s| !known.contains(s.id))
            .collect();
        if missing.is_empty() {
            return;
        }
        widgets::section(ui, &tla!("Suggestions"), Some(missing.len()));
        let mut add: Option<BlogSource> = None;
        for suggestion in &missing {
            skins::skin_card(ui, palette, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(suggestion.name)
                            .strong()
                            .color(palette.text_primary),
                    );
                    if ui.button(tla!("Add")).clicked() {
                        add = Some(BlogSource {
                            id: suggestion.id.to_string(),
                            name: suggestion.name.to_string(),
                            feed_url: suggestion.feed_url.to_string(),
                            page_url: suggestion.page_url.to_string(),
                            enabled: true,
                        });
                    }
                });
                ui.label(RichText::new(suggestion.feed_url).color(palette.text_secondary));
            });
            ui.add_space(4.0);
        }
        if let Some(source) = add {
            match save_sources(&self.root, &{
                let mut all: Vec<BlogSource> = self.rows.iter().map(|r| r.source.clone()).collect();
                all.push(source);
                all
            }) {
                Ok(()) => {
                    self.note.clear();
                    self.refresh();
                }
                Err(e) => self.note = e,
            }
        }
    }
}

/// Fetch every enabled feed, then read the table state back. One bad feed
/// never stops the rest; its error lands on its own card.
fn fetch_snapshot(root: &Path) -> BlogsSnap {
    let empty = BlogsSnap {
        rows: Vec::new(),
        history: HashMap::new(),
    };
    let conn = match blogs::open_db(root) {
        Ok(conn) => conn,
        Err(_) => return empty,
    };
    if blogs::ensure_seeded(&conn).is_err() {
        return empty;
    }
    let mut errors: HashMap<String, String> = HashMap::new();
    for (id, result) in blogs::refresh_enabled(root, &conn) {
        if let Err(e) = result {
            errors.insert(id, e);
        }
    }
    let mut rows = blogs::latest_per_source(&conn).unwrap_or_default();
    for row in rows.iter_mut() {
        row.error = errors.remove(&row.source.id);
    }
    let mut history = HashMap::new();
    for row in &rows {
        let posts =
            blogs::posts_for_source(&conn, &row.source.id, HISTORY_LIMIT).unwrap_or_default();
        history.insert(row.source.id.clone(), posts);
    }
    BlogsSnap { rows, history }
}

/// Write the Sources editor back: validate, upsert every draft row, remove
/// the sources left out of the draft (their posts cascade).
fn save_sources(root: &Path, draft: &[BlogSource]) -> Result<(), String> {
    for source in draft {
        blogs::check_source(source)?;
    }
    let conn = blogs::open_db(root)?;
    blogs::ensure_seeded(&conn)?;
    let mut seen = HashSet::new();
    for source in draft {
        if !seen.insert(source.id.clone()) {
            return Err(format!("source id {:?} is listed twice", source.id));
        }
        blogs::upsert_source(&conn, source)?;
    }
    let current = blogs::list_sources(&conn)?;
    for source in &current {
        if !seen.contains(&source.id) {
            blogs::remove_source(&conn, &source.id)?;
        }
    }
    Ok(())
}

fn filter_label(rows: &[SourceWithLatest], filter: &str) -> String {
    if filter == "All" {
        return "All".to_string();
    }
    rows.iter()
        .find(|r| r.source.id == filter)
        .map(|r| r.source.name.clone())
        .unwrap_or_else(|| "All".to_string())
}

fn post_line(ui: &mut egui::Ui, palette: &SkinPalette, post: &BlogPost) {
    ui.horizontal_wrapped(|ui| {
        if post.url.is_empty() {
            ui.label(
                RichText::new(&post.title)
                    .strong()
                    .color(palette.text_primary),
            );
        } else {
            ui.hyperlink_to(RichText::new(&post.title).strong(), &post.url);
        }
        if !post.published.is_empty() {
            ui.label(RichText::new(&post.published).color(palette.text_secondary));
        }
    });
    if !post.summary.is_empty() {
        ui.label(RichText::new(&post.summary).color(palette.text_primary));
    }
}

fn source_card(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    row: &SourceWithLatest,
    posts: &[BlogPost],
    show_history: bool,
) {
    skins::skin_card(ui, palette, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            if row.source.enabled {
                skins::status_led(ui, palette.accent_ok);
            } else {
                skins::status_led(ui, palette.text_secondary);
            }
            ui.label(
                RichText::new(&row.source.name)
                    .strong()
                    .size(15.0)
                    .color(palette.text_primary),
            );
            if row.source.enabled {
                ui.label(
                    RichText::new(format!("{} posts", row.post_count))
                        .color(palette.text_secondary),
                );
            } else {
                ui.label(RichText::new("paused").color(palette.text_secondary));
            }
            if !row.source.page_url.is_empty() {
                ui.hyperlink_to("Open blog", &row.source.page_url);
            }
        });
        if let Some(err) = &row.error {
            ui.label(RichText::new(err).color(palette.accent_b));
        }
        match &row.latest {
            Some(latest) => post_line(ui, palette, latest),
            None => {
                ui.label(
                    RichText::new(tla!("No posts cached yet. Press Fetch now."))
                        .color(palette.text_secondary),
                );
            }
        }
        if show_history && posts.len() > 1 {
            ui.add_space(4.0);
            egui::CollapsingHeader::new(format!("History ({})", posts.len()))
                .id_salt(("blogs-history", row.source.id.clone()))
                .show(ui, |ui| {
                    for post in posts.iter().skip(1) {
                        ui.add_space(2.0);
                        post_line(ui, palette, post);
                    }
                });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_page_is_off_and_shows_all() {
        let page = BlogsPage::new(Path::new("."));
        assert!(!page.enabled());
        assert_eq!(page.filter, "All");
        assert!(page.rows.is_empty());
    }

    #[test]
    fn unknown_filter_falls_back_to_all() {
        assert_eq!(filter_label(&[], "nope"), "All");
        assert_eq!(filter_label(&[], "All"), "All");
    }
}
