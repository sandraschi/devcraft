//! The OpenCode tab of the Agents page: sessions, a transcript drawer,
//! search over all history and a 30-day cost strip; Today shows the week.
//!
//! Every read runs on a worker thread against a read-only connection, so the
//! frame never waits on the multi-GB OpenCode database. Search uses
//! DevCraft's own prose index (`oc_index`), built on first use.

use craft_biz_ui::skins::SkinPalette;
use craft_biz_ui::theme::Tone;
use craft_biz_ui::widgets;
use devcraft_core::agents::oc_index::{self, SyncReport};
use devcraft_core::agents::opencode::{self, Filter, Hit, Line, SessionRow, Stats};
use devcraft_core::agents::opencode_plugins::{self, PluginHealth};
use devcraft_core::agents::{store, AgentPaths};
use eframe::egui::{self, RichText, ScrollArea};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

/// Something the page cannot do itself and hands to the app.
pub enum Action {
    /// Open a folder in the file manager (goes through `devcraft_reveal`).
    Reveal(String),
}

enum SearchMsg {
    Progress(SyncReport),
    Done(Result<(Vec<Hit>, String), String>),
}

fn spawn<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(job());
    });
    rx
}

/// Poll a one-shot job. `Some` once it answered (or died).
fn take<T>(rx: &mut Option<Receiver<Result<T, String>>>) -> Option<Result<T, String>> {
    let got = match rx.as_ref()?.try_recv() {
        Ok(v) => v,
        Err(TryRecvError::Empty) => return None,
        Err(TryRecvError::Disconnected) => Err("the worker stopped without an answer".into()),
    };
    *rx = None;
    Some(got)
}

pub fn local_time(ms: i64, fmt: &str) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|t| t.format(fmt).to_string())
        .unwrap_or_default()
}

/// Days in the tab's stats strip.
const STRIP_DAYS: u32 = 30;

fn money(cost: f64) -> String {
    format!("${cost:.2}")
}

pub struct OpenCodeView {
    paths: AgentPaths,
    started: bool,
    sessions: Vec<SessionRow>,
    sessions_rx: Option<Receiver<Result<Vec<SessionRow>, String>>>,
    title_filter: String,
    project_filter: String,
    include_archived: bool,
    stats: Option<Stats>,
    stats_rx: Option<Receiver<Result<Stats, String>>>,
    week: Option<Stats>,
    week_rx: Option<Receiver<Result<Stats, String>>>,
    selected: Option<SessionRow>,
    transcript: Vec<Line>,
    transcript_rx: Option<Receiver<Result<Vec<Line>, String>>>,
    lookup_rx: Option<Receiver<Result<Option<SessionRow>, String>>>,
    rename_open: bool,
    rename_text: String,
    confirm_delete: bool,
    op_rx: Option<Receiver<Result<String, String>>>,
    op_done: String,
    query: String,
    hits: Vec<Hit>,
    scope: String,
    search_rx: Option<Receiver<SearchMsg>>,
    progress: Option<SyncReport>,
    plugins: Option<PluginHealth>,
    note: String,
}

impl OpenCodeView {
    pub fn new(paths: AgentPaths) -> Self {
        Self {
            paths,
            started: false,
            sessions: Vec::new(),
            sessions_rx: None,
            title_filter: String::new(),
            project_filter: String::new(),
            include_archived: false,
            stats: None,
            stats_rx: None,
            week: None,
            week_rx: None,
            selected: None,
            transcript: Vec::new(),
            transcript_rx: None,
            lookup_rx: None,
            rename_open: false,
            rename_text: String::new(),
            confirm_delete: false,
            op_rx: None,
            op_done: String::new(),
            query: String::new(),
            hits: Vec::new(),
            scope: String::new(),
            search_rx: None,
            progress: None,
            plugins: None,
            note: String::new(),
        }
    }

    fn present(&self) -> bool {
        self.paths.opencode_db.is_file()
    }

    /// First use: load sessions and the 7-day stats in the background.
    pub fn start(&mut self) {
        if self.started || !self.present() {
            return;
        }
        self.started = true;
        self.plugins = Some(opencode_plugins::check(&self.paths));
        self.load_sessions();
        self.load_stats();
    }

    /// Sessions and cost over the last 7 days, once loaded (Today's KPI).
    pub fn week(&self) -> Option<(i64, f64)> {
        self.week.as_ref().map(|s| (s.sessions, s.cost))
    }

    /// Input and output tokens over the last 7 days, once loaded.
    pub fn week_tokens(&self) -> Option<(i64, i64)> {
        self.week.as_ref().map(|s| {
            let tin: i64 = s.days.iter().map(|d| d.tokens_input).sum();
            let tout: i64 = s.days.iter().map(|d| d.tokens_output).sum();
            (tin, tout)
        })
    }

    pub fn has_database(&self) -> bool {
        self.present()
    }

    fn load_sessions(&mut self) {
        let db = self.paths.opencode_db.clone();
        let text = |s: &str| Some(s.trim().to_string()).filter(|s| !s.is_empty());
        let filter = Filter {
            query: text(&self.title_filter),
            project: text(&self.project_filter),
            include_archived: self.include_archived,
            limit: 500,
            offset: 0,
        };
        self.sessions_rx = Some(spawn(move || {
            let conn = store::open_ro(&db)?;
            opencode::list_sessions(&conn, &filter)
        }));
    }

    fn load_stats(&mut self) {
        let now = chrono::Utc::now().timestamp_millis();
        let stats_for = |days: u32| {
            let db = self.paths.opencode_db.clone();
            spawn(move || {
                let conn = store::open_ro(&db)?;
                opencode::stats(&conn, days, now)
            })
        };
        self.stats_rx = Some(stats_for(STRIP_DAYS));
        self.week_rx = Some(stats_for(7));
    }

    fn open_session(&mut self, row: SessionRow) {
        let db = self.paths.opencode_db.clone();
        let id = row.id.clone();
        self.selected = Some(row);
        self.transcript.clear();
        self.rename_open = false;
        self.confirm_delete = false;
        self.op_done.clear();
        self.transcript_rx = Some(spawn(move || {
            let conn = store::open_ro(&db)?;
            opencode::transcript(&conn, &id, 2000)
        }));
    }

    /// Run validated CLI args on a worker thread; validation errors land in
    /// the note without spawning anything.
    fn run_op(&mut self, args: Result<Vec<String>, String>) {
        let args = match args {
            Ok(args) => args,
            Err(e) => {
                self.note = e;
                return;
            }
        };
        self.op_done.clear();
        self.op_rx = Some(spawn(move || opencode::run_cli(&args)));
    }

    fn open_session_id(&mut self, id: &str) {
        let db = self.paths.opencode_db.clone();
        let id = id.to_string();
        self.lookup_rx = Some(spawn(move || {
            let conn = store::open_ro(&db)?;
            opencode::session(&conn, &id)
        }));
    }

    fn search(&mut self) {
        let q = self.query.trim().to_string();
        if q.chars().count() < 2 || self.search_rx.is_some() {
            return;
        }
        let db = self.paths.opencode_db.clone();
        let index = self.paths.opencode_index();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let run = || -> Result<(Vec<Hit>, String), String> {
                let conn = store::open_ro(&db)?;
                if q.chars().count() < 3 {
                    let now = chrono::Utc::now().timestamp_millis();
                    let hits = opencode::search(&conn, &q, 100, None, now)?;
                    return Ok((
                        hits,
                        "last 180 days (scan; 3+ characters use the index)".into(),
                    ));
                }
                let mut idx = oc_index::open_index(&index)?;
                loop {
                    let report = oc_index::sync(&conn, &mut idx, Some(Duration::from_secs(2)))?;
                    let done = report.complete;
                    let _ = tx.send(SearchMsg::Progress(report));
                    if done {
                        break;
                    }
                }
                let hits = oc_index::search(&idx, &conn, &q, 100, None)?;
                Ok((hits, "all history".into()))
            };
            let _ = tx.send(SearchMsg::Done(run()));
        });
        self.search_rx = Some(rx);
        self.progress = None;
    }

    /// Collect finished jobs. True while any job is still running.
    pub fn poll(&mut self) -> bool {
        if let Some(got) = take(&mut self.sessions_rx) {
            match got {
                Ok(rows) => self.sessions = rows,
                Err(e) => self.note = e,
            }
        }
        if let Some(got) = take(&mut self.stats_rx) {
            match got {
                Ok(stats) => self.stats = Some(stats),
                Err(e) => self.note = e,
            }
        }
        if let Some(got) = take(&mut self.week_rx) {
            match got {
                Ok(stats) => self.week = Some(stats),
                Err(e) => self.note = e,
            }
        }
        if let Some(got) = take(&mut self.transcript_rx) {
            match got {
                Ok(lines) => self.transcript = lines,
                Err(e) => self.note = e,
            }
        }
        if let Some(got) = take(&mut self.lookup_rx) {
            match got {
                Ok(Some(row)) => self.open_session(row),
                Ok(None) => self.note = "that session is gone".into(),
                Err(e) => self.note = e,
            }
        }
        if let Some(got) = take(&mut self.op_rx) {
            match got {
                Ok(line) => {
                    self.op_done = line;
                    self.load_sessions();
                    self.load_stats();
                }
                Err(e) => self.note = e,
            }
        }
        if let Some(rx) = &self.search_rx {
            loop {
                match rx.try_recv() {
                    Ok(SearchMsg::Progress(report)) => self.progress = Some(report),
                    Ok(SearchMsg::Done(result)) => {
                        match result {
                            Ok((hits, scope)) => {
                                self.hits = hits;
                                self.scope = scope;
                            }
                            Err(e) => self.note = e,
                        }
                        self.search_rx = None;
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.note = "search stopped without an answer".into();
                        self.search_rx = None;
                        break;
                    }
                }
            }
        }
        self.sessions_rx.is_some()
            || self.stats_rx.is_some()
            || self.week_rx.is_some()
            || self.transcript_rx.is_some()
            || self.lookup_rx.is_some()
            || self.op_rx.is_some()
            || self.search_rx.is_some()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) -> Option<Action> {
        if !self.present() {
            widgets::empty_state(
                ui,
                "No OpenCode database",
                &format!(
                    "Looked for {}. Set DEVCRAFT_OPENCODE_DB if it lives elsewhere.",
                    devcraft_core::clean_display_path(&self.paths.opencode_db)
                ),
            );
            return None;
        }
        self.start();
        if self.poll() {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        let mut action = None;
        if !self.note.is_empty() {
            ui.horizontal_wrapped(|ui| {
                widgets::pill(ui, "note", Tone::Warn);
                ui.add(
                    egui::Label::new(RichText::new(&self.note).color(palette.text_primary)).wrap(),
                );
                if ui.small_button(tla!("Dismiss")).clicked() {
                    self.note.clear();
                }
            });
        }
        if self.note.contains("opencode service start") {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(tla!("The background service is not answering."))
                        .color(palette.text_primary),
                );
                if widgets::primary(ui, &tla!("Start service")).clicked() {
                    self.note.clear();
                    self.run_op(Ok(opencode::service_start_args()));
                }
            });
        }
        self.plugins_strip(ui, palette);
        self.stats_strip(ui, palette);
        ui.add_space(6.0);
        self.search_box(ui, palette);
        ui.add_space(6.0);
        if self.selected.is_some() {
            action = self.drawer(ui, palette);
            ui.add_space(6.0);
        }
        self.session_list(ui, palette);
        action
    }

    fn plugins_strip(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        let Some(health) = self.plugins.clone() else {
            return;
        };
        if health.plugins.is_empty() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if health.ok {
                widgets::pill(ui, &format!("{} plugins ok", health.ok_count), Tone::Ok);
            } else {
                widgets::pill(
                    ui,
                    &format!(
                        "{} plugin{} broken",
                        health.failed_count,
                        if health.failed_count == 1 { "" } else { "s" }
                    ),
                    Tone::Danger,
                );
                let broken: Vec<String> = health
                    .plugins
                    .iter()
                    .filter(|p| !p.ok)
                    .map(|p| {
                        if let Some(err) = &p.last_log_error {
                            format!("{} ({err})", p.name)
                        } else if p.legacy_import {
                            format!("{} (v1 @opencode-ai/plugin)", p.name)
                        } else {
                            format!("{} (missing export default)", p.name)
                        }
                    })
                    .collect();
                ui.add(
                    egui::Label::new(RichText::new(broken.join("; ")).color(palette.text_primary))
                        .wrap(),
                );
            }
            if ui.small_button(tla!("Recheck")).clicked() {
                self.plugins = Some(opencode_plugins::check(&self.paths));
            }
        });
        ui.add_space(4.0);
    }

    fn stats_strip(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        widgets::section(ui, &format!("Last {STRIP_DAYS} days"), None);
        let Some(stats) = &self.stats else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(tla!("Reading cost and tokens")).color(palette.text_secondary),
                );
            });
            return;
        };
        let messages: i64 = stats.days.iter().map(|d| d.messages).sum();
        let tokens_in: i64 = stats.days.iter().map(|d| d.tokens_input).sum();
        let tokens_out: i64 = stats.days.iter().map(|d| d.tokens_output).sum();
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} sessions, {} assistant messages, {}, {:.1}M tokens in, {:.1}M out",
                    stats.sessions,
                    messages,
                    money(stats.cost),
                    tokens_in as f64 / 1e6,
                    tokens_out as f64 / 1e6
                ))
                .strong()
                .color(palette.text_primary),
            );
            let costs: Vec<f32> = stats.days.iter().map(|d| d.cost as f32).collect();
            widgets::sparkline(ui, &costs, egui::vec2(140.0, 22.0), Tone::Info)
                .on_hover_text("Cost per day");
        });
        let top = |buckets: &[opencode::Bucket]| -> String {
            buckets
                .iter()
                .take(3)
                .map(|b| format!("{} {}", b.key, money(b.cost)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        for (label, list) in [("Projects", &stats.by_project), ("Models", &stats.by_model)] {
            if !list.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("{label}: {}", top(list)))
                            .color(palette.text_secondary),
                    )
                    .wrap(),
                );
            }
        }
    }

    fn search_box(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        widgets::section(
            ui,
            &tla!("Search"),
            (!self.hits.is_empty()).then_some(self.hits.len()),
        );
        let mut go = false;
        ui.horizontal_wrapped(|ui| {
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Words from what you or the agent wrote")
                    .desired_width(320.0),
            );
            go |= edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            go |= ui
                .add_enabled(self.search_rx.is_none(), egui::Button::new("Search"))
                .clicked();
            if !self.hits.is_empty() && ui.button(tla!("Clear")).clicked() {
                self.hits.clear();
                self.scope.clear();
            }
        });
        if go {
            self.search();
        }
        if self.search_rx.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                let text = match &self.progress {
                    Some(p) if !p.complete => format!(
                        "Building the search index (first time only, a few minutes): through {}",
                        local_time(p.indexed_through, "%Y-%m-%d")
                    ),
                    _ => "Searching".to_string(),
                };
                ui.label(RichText::new(text).color(palette.text_secondary));
            });
        } else if !self.scope.is_empty() {
            ui.label(
                RichText::new(format!("{} hits, {}", self.hits.len(), self.scope))
                    .color(palette.text_secondary),
            );
        }
        let mut open = None;
        if !self.hits.is_empty() {
            ScrollArea::vertical()
                .id_salt("oc_hits")
                .max_height(260.0)
                .show(ui, |ui| {
                    for hit in &self.hits {
                        let head = format!(
                            "{}  {}  ({})",
                            local_time(hit.ts, "%Y-%m-%d %H:%M"),
                            if hit.title.is_empty() {
                                &hit.session_id
                            } else {
                                &hit.title
                            },
                            hit.role
                        );
                        if ui
                            .add(
                                egui::Button::new(RichText::new(head).color(palette.text_primary))
                                    .frame(false),
                            )
                            .on_hover_text("Open this session")
                            .clicked()
                        {
                            open = Some(hit.session_id.clone());
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(&hit.snippet).color(palette.text_secondary),
                            )
                            .wrap(),
                        );
                        ui.add_space(4.0);
                    }
                });
        }
        if let Some(id) = open {
            self.open_session_id(&id);
        }
    }

    fn drawer(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) -> Option<Action> {
        let row = self.selected.clone()?;
        let mut action = None;
        let mut close = false;
        widgets::card(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&row.title)
                        .strong()
                        .color(palette.text_primary),
                );
                if row.archived {
                    widgets::pill(ui, "archived", Tone::Neutral);
                }
                ui.label(RichText::new(money(row.cost)).color(palette.text_secondary));
            });
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "{}  {}  {}",
                        row.directory,
                        row.model.as_deref().unwrap_or(""),
                        local_time(row.time_updated, "%Y-%m-%d %H:%M")
                    ))
                    .monospace()
                    .color(palette.text_secondary),
                )
                .wrap(),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("Resume")
                    .on_hover_text("Open this session in OpenCode in a new console")
                    .clicked()
                {
                    self.note = resume(&row.id, &row.directory);
                }
                if ui.button(tla!("Copy id")).clicked() {
                    ui.ctx().copy_text(row.id.clone());
                }
                if !row.directory.is_empty() && ui.button(tla!("Reveal")).clicked() {
                    action = Some(Action::Reveal(row.directory.clone()));
                }
                if ui
                    .button(if row.archived { "Unarchive" } else { "Archive" })
                    .on_hover_text("Archive or unarchive through the OpenCode CLI")
                    .clicked()
                {
                    self.run_op(opencode::session_update_args(
                        &row.id,
                        None,
                        Some(!row.archived),
                    ));
                }
                if ui.button(tla!("Rename")).clicked() {
                    self.rename_open = !self.rename_open;
                    self.rename_text = row.title.clone();
                    self.confirm_delete = false;
                }
                let delete_label = if self.confirm_delete {
                    "Confirm delete"
                } else {
                    "Delete"
                };
                if ui
                    .button(delete_label)
                    .on_hover_text("Delete the session and its child sessions (asks twice)")
                    .clicked()
                {
                    if self.confirm_delete {
                        self.confirm_delete = false;
                        self.rename_open = false;
                        if let Ok(args) = opencode::session_delete_args(&row.id) {
                            self.run_op(Ok(args));
                            close = true;
                        }
                    } else {
                        self.confirm_delete = true;
                        self.rename_open = false;
                    }
                }
                if ui.button(tla!("Close")).clicked() {
                    close = true;
                }
            });
            if self.rename_open {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.rename_text)
                            .hint_text("New title")
                            .desired_width(240.0),
                    );
                    if widgets::primary(ui, &tla!("Apply")).clicked() {
                        self.rename_open = false;
                        self.confirm_delete = false;
                        self.run_op(opencode::session_update_args(
                            &row.id,
                            Some(self.rename_text.trim()),
                            None,
                        ));
                    }
                });
            }
            if !self.op_done.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(&self.op_done).color(palette.text_secondary))
                        .wrap(),
                );
            }
            ui.separator();
            if self.transcript_rx.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(tla!("Reading the transcript")).color(palette.text_secondary),
                    );
                });
            }
            ScrollArea::vertical()
                .id_salt("oc_transcript")
                .max_height(360.0)
                .show(ui, |ui| {
                    for line in &self.transcript {
                        let who = match (line.role.as_str(), line.kind.as_str()) {
                            (_, "tool") => "tool",
                            ("user", _) => "you",
                            _ => "agent",
                        };
                        let colour = if who == "you" {
                            palette.text_primary
                        } else {
                            palette.text_secondary
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "{} {}: {}",
                                    local_time(line.ts, "%H:%M"),
                                    who,
                                    line.text
                                ))
                                .color(colour),
                            )
                            .wrap(),
                        );
                    }
                });
        });
        if close {
            self.selected = None;
            self.transcript.clear();
            self.rename_open = false;
            self.confirm_delete = false;
            self.op_done.clear();
        }
        action
    }

    fn session_list(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        widgets::section(ui, &tla!("Sessions"), Some(self.sessions.len()));
        let mut reload = false;
        ui.horizontal_wrapped(|ui| {
            let a = ui.add(
                egui::TextEdit::singleline(&mut self.title_filter)
                    .hint_text("Title")
                    .desired_width(180.0),
            );
            let b = ui.add(
                egui::TextEdit::singleline(&mut self.project_filter)
                    .hint_text("Folder or project")
                    .desired_width(180.0),
            );
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            reload |= (a.lost_focus() || b.lost_focus()) && enter;
            reload |= ui
                .checkbox(&mut self.include_archived, "Archived")
                .changed();
            reload |= ui.button(tla!("Reload")).clicked();
            if self.sessions_rx.is_some() {
                ui.spinner();
            }
        });
        if reload {
            self.load_sessions();
            self.load_stats();
        }
        let mut open = None;
        ScrollArea::vertical()
            .id_salt("oc_sessions")
            .max_height(480.0)
            .show(ui, |ui| {
                for row in &self.sessions {
                    let picked = self.selected.as_ref().is_some_and(|s| s.id == row.id);
                    let title = if row.title.is_empty() {
                        &row.id
                    } else {
                        &row.title
                    };
                    let head = format!(
                        "{}  {}",
                        local_time(row.time_updated, "%Y-%m-%d %H:%M"),
                        title
                    );
                    if ui
                        .selectable_label(picked, RichText::new(head).color(palette.text_primary))
                        .clicked()
                    {
                        open = Some(row.clone());
                    }
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "{}  {}  {}{}",
                                row.directory,
                                row.model.as_deref().unwrap_or(""),
                                money(row.cost),
                                if row.archived { "  archived" } else { "" }
                            ))
                            .size(11.5)
                            .color(palette.text_secondary),
                        )
                        .wrap(),
                    );
                }
            });
        if let Some(row) = open {
            self.open_session(row);
        }
    }
}

/// Start `opencode -s <id> <dir>` in a console of its own. Returns a note.
fn resume(id: &str, directory: &str) -> String {
    let args = match opencode::resume_args(id, directory) {
        Ok(a) => a,
        Err(e) => return e,
    };
    let line = format!("opencode {}", args.join(" "));
    let mut cmd = std::process::Command::new("opencode");
    cmd.args(&args);
    if !directory.is_empty() && std::path::Path::new(directory).is_dir() {
        cmd.current_dir(directory);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        cmd.creation_flags(CREATE_NEW_CONSOLE);
        match cmd.spawn() {
            Ok(_) => format!("Started: {line}"),
            Err(e) => format!("OpenCode did not start ({e}). Run: {line}"),
        }
    }
    #[cfg(not(windows))]
    {
        // No portable way to open a terminal window: say what to run.
        let _ = cmd;
        format!("Run in a terminal: {line}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_database_is_reported_not_loaded() {
        let paths = AgentPaths::from_env(|k: &str| match k {
            "HOME" => Some("/nonexistent-home".to_string()),
            _ => None,
        });
        let mut view = OpenCodeView::new(paths);
        view.start();
        assert!(!view.has_database());
        assert!(!view.poll(), "nothing is started without a database");
        assert_eq!(view.week(), None);
    }

    #[test]
    fn local_time_formats_and_tolerates_nonsense() {
        assert_eq!(local_time(i64::MAX, "%Y").len(), 0);
        assert_eq!(local_time(1_796_000_000_000, "%Y").len(), 4);
    }
}
