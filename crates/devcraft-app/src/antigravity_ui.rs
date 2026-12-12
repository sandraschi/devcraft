//! The Antigravity tab of the Agents page: conversations, search, skills and
//! the MCP server budget.
//!
//! The summaries database is small, but every read still runs on a worker
//! thread so the frame never waits on a live database file.

use crate::opencode_ui::local_time;
use craft_biz_ui::skins::SkinPalette;
use craft_biz_ui::theme::Tone;
use craft_biz_ui::widgets;
use devcraft_core::agents::antigravity::{self, Conversation, Hit, McpConfig, Skill, WeekStats};
use devcraft_core::agents::AgentPaths;
use eframe::egui::{self, RichText, ScrollArea};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

fn spawn<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(job());
    });
    rx
}

/// Finished-search jobs: hits plus the scope line ("all history", "scan").
type SearchOut = Result<(Vec<Hit>, String), String>;

pub struct AntigravityView {
    paths: AgentPaths,
    started: bool,
    convos: Vec<Conversation>,
    convos_rx: Option<Receiver<Result<Vec<Conversation>, String>>>,
    title_filter: String,
    week: Option<WeekStats>,
    week_rx: Option<Receiver<Result<WeekStats, String>>>,
    mcp: Option<McpConfig>,
    query: String,
    hits: Vec<Hit>,
    scope: String,
    search_rx: Option<Receiver<SearchOut>>,
    skills: Vec<Skill>,
    selected_skill: Option<Skill>,
    skill_body: String,
    skill_rx: Option<Receiver<Result<String, String>>>,
    install_open: bool,
    install_repo: String,
    install_name: String,
    confirm_delete: bool,
    op_rx: Option<Receiver<Result<String, String>>>,
    selected: Option<Conversation>,
    note: String,
}

impl AntigravityView {
    pub fn new(paths: AgentPaths) -> Self {
        Self {
            paths,
            started: false,
            convos: Vec::new(),
            convos_rx: None,
            title_filter: String::new(),
            week: None,
            week_rx: None,
            mcp: None,
            query: String::new(),
            hits: Vec::new(),
            scope: String::new(),
            search_rx: None,
            skills: Vec::new(),
            selected_skill: None,
            skill_body: String::new(),
            skill_rx: None,
            install_open: false,
            install_repo: String::new(),
            install_name: String::new(),
            confirm_delete: false,
            op_rx: None,
            selected: None,
            note: String::new(),
        }
    }

    fn present(&self) -> bool {
        self.paths.agy_summaries_db().is_file()
    }

    /// First use: conversations, week stats and MCP budget in the background.
    pub fn start(&mut self) {
        if self.started || !self.present() {
            return;
        }
        self.started = true;
        self.load_convos();
        let db = self.paths.agy_summaries_db();
        let now = chrono::Utc::now().timestamp_millis();
        self.week_rx = Some(spawn(move || {
            let conn = devcraft_core::agents::store::open_ro(&db)?;
            antigravity::week_stats(&conn, now)
        }));
        self.mcp = Some(antigravity::mcp_config(&self.paths.agy_mcp_config()));
        let skills_dir = self.paths.agy_skills_dir();
        let lock = self.paths.agents_dir.join(".skill-lock.json");
        self.skills = antigravity::skills(&skills_dir, &lock);
    }

    /// Conversations and steps over the last 7 days, plus busy-now.
    pub fn week(&self) -> Option<(usize, i64, usize)> {
        self.week
            .as_ref()
            .map(|w| (w.conversations, w.steps, w.busy_now))
    }

    pub fn mcp_budget(&self) -> Option<(usize, bool)> {
        self.mcp.as_ref().map(|m| (m.count, m.over_budget))
    }

    pub fn has_database(&self) -> bool {
        self.present()
    }

    fn load_convos(&mut self) {
        let db = self.paths.agy_summaries_db();
        let filter = Some(self.title_filter.trim().to_string()).filter(|s| !s.is_empty());
        self.convos_rx = Some(spawn(move || {
            let conn = devcraft_core::agents::store::open_ro(&db)?;
            antigravity::list_conversations(&conn, filter.as_deref(), 500)
        }));
    }

    fn search(&mut self) {
        let q = self.query.trim().to_string();
        if q.chars().count() < 2 || self.search_rx.is_some() {
            return;
        }
        let db = self.paths.agy_summaries_db();
        self.search_rx = Some(spawn(move || {
            let conn = devcraft_core::agents::store::open_ro(&db)?;
            antigravity::search(&conn, &q, 100)
        }));
        self.scope.clear();
    }

    fn take<T>(rx: &mut Option<Receiver<Result<T, String>>>) -> Option<Result<T, String>> {
        let got = match rx.as_ref()?.try_recv() {
            Ok(v) => v,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("the worker stopped without an answer".into()),
        };
        *rx = None;
        Some(got)
    }

    /// Collect finished jobs. True while any job is still running.
    pub fn poll(&mut self) -> bool {
        if let Some(got) = Self::take(&mut self.convos_rx) {
            match got {
                Ok(rows) => self.convos = rows,
                Err(e) => self.note = e,
            }
        }
        if let Some(got) = Self::take(&mut self.week_rx) {
            match got {
                Ok(stats) => self.week = Some(stats),
                Err(e) => self.note = e,
            }
        }
        if let Some(got) = Self::take(&mut self.search_rx) {
            match got {
                Ok((hits, scope)) => {
                    self.hits = hits;
                    self.scope = scope;
                }
                Err(e) => self.note = e,
            }
        }
        if let Some(got) = Self::take(&mut self.skill_rx) {
            match got {
                Ok(body) => self.skill_body = body,
                Err(e) => self.note = e,
            }
        }
        if let Some(got) = Self::take(&mut self.op_rx) {
            match got {
                Ok(line) => {
                    self.note = line;
                    self.reload_skills();
                }
                Err(e) => self.note = e,
            }
        }
        self.convos_rx.is_some()
            || self.week_rx.is_some()
            || self.search_rx.is_some()
            || self.skill_rx.is_some()
            || self.op_rx.is_some()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        if !self.present() {
            widgets::empty_state(
                ui,
                "No Antigravity database",
                &format!(
                    "Looked for {}. Set DEVCRAFT_AGY_HOME if it lives elsewhere.",
                    devcraft_core::clean_display_path(&self.paths.agy_summaries_db())
                ),
            );
            return;
        }
        self.start();
        if self.poll() {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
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
        self.week_strip(ui, palette);
        ui.add_space(6.0);
        self.search_box(ui, palette);
        ui.add_space(6.0);
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| self.conversation_list(ui, palette));
            cols[1].vertical(|ui| self.inspector(ui, palette));
        });
    }

    fn week_strip(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        widgets::section(ui, &tla!("Last 7 days"), None);
        let Some(week) = &self.week else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(tla!("Reading conversations")).color(palette.text_secondary),
                );
            });
            return;
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} conversations, {} steps{}",
                    week.conversations,
                    week.steps,
                    if week.busy_now > 0 {
                        format!(", {} busy now", week.busy_now)
                    } else {
                        String::new()
                    }
                ))
                .strong()
                .color(palette.text_primary),
            );
            if let Some(mcp) = &self.mcp {
                ui.separator();
                let label = if mcp.note.is_empty() {
                    format!(
                        "MCP servers: {}/{}",
                        mcp.count,
                        devcraft_core::agents::antigravity::MCP_BUDGET
                    )
                } else {
                    format!("MCP servers: {}", mcp.note)
                };
                ui.label(RichText::new(label).color(if mcp.over_budget {
                    palette.accent_b
                } else {
                    palette.text_secondary
                }));
                if mcp.over_budget {
                    ui.label(RichText::new(tla!("over budget")).color(palette.accent_b));
                }
            }
        });
        if self.week_rx.is_some() {
            ui.spinner();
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
                    .hint_text("Words from titles or bodies")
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
                ui.label(RichText::new("Searching").color(palette.text_secondary));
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
                .id_salt("agy_hits")
                .max_height(220.0)
                .show(ui, |ui| {
                    for hit in &self.hits {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(if hit.title.is_empty() {
                                        hit.id.clone()
                                    } else {
                                        format!("{}  {}", hit.last_modified, hit.title)
                                    })
                                    .color(palette.text_primary),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Open this conversation")
                            .clicked()
                        {
                            open = Some(hit.id.clone());
                        }
                        if !hit.snippet.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&hit.snippet).color(palette.text_secondary),
                                )
                                .wrap(),
                            );
                        }
                        ui.add_space(4.0);
                    }
                });
        }
        if let Some(id) = open {
            if let Some(row) = self.convos.iter().find(|c| c.id == id).cloned() {
                self.selected = Some(row);
            }
        }
    }

    fn conversation_list(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        widgets::section(ui, &tla!("Conversations"), Some(self.convos.len()));
        let mut reload = false;
        ui.horizontal_wrapped(|ui| {
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.title_filter)
                    .hint_text("Title")
                    .desired_width(180.0),
            );
            reload |= edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            reload |= ui.button(tla!("Reload")).clicked();
            if self.convos_rx.is_some() {
                ui.spinner();
            }
        });
        if reload {
            self.load_convos();
        }
        let mut open = None;
        ScrollArea::vertical()
            .id_salt("agy_convos")
            .max_height(480.0)
            .show(ui, |ui| {
                for row in &self.convos {
                    let picked = self.selected.as_ref().is_some_and(|s| s.id == row.id);
                    let title = if row.title.is_empty() {
                        &row.id
                    } else {
                        &row.title
                    };
                    let head = format!(
                        "{}{}  {}",
                        local_time(parse_ms(&row.last_modified), "%Y-%m-%d %H:%M"),
                        if row.busy { "  busy" } else { "" },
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
                                "{} steps  {}  {}",
                                row.steps, row.status, row.agent
                            ))
                            .size(11.5)
                            .color(palette.text_secondary),
                        )
                        .wrap(),
                    );
                }
            });
        if let Some(row) = open {
            self.selected = Some(row);
            self.selected_skill = None;
        }
    }

    /// Re-read the skills list and lock after an install or delete.
    fn reload_skills(&mut self) {
        self.skills = antigravity::skills(
            &self.paths.agy_skills_dir(),
            &self.paths.agents_dir.join(".skill-lock.json"),
        );
        self.selected_skill = None;
        self.skill_body.clear();
        self.confirm_delete = false;
    }

    fn inspector(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        widgets::section(ui, &tla!("Skills"), Some(self.skills.len()));
        if ui.button(tla!("Install skill")).clicked() {
            self.install_open = !self.install_open;
        }
        if self.install_open {
            ui.add(
                egui::TextEdit::singleline(&mut self.install_repo)
                    .hint_text("https://github.com/org/skill-repo")
                    .desired_width(ui.available_width().min(420.0)),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.install_name)
                    .hint_text("Folder name (empty takes the repo name)")
                    .desired_width(ui.available_width().min(420.0)),
            );
            ui.horizontal_wrapped(|ui| {
                if widgets::primary(ui, &tla!("Install")).clicked() {
                    let skills = self.paths.agy_skills_dir();
                    let lock = self.paths.agents_dir.join(".skill-lock.json");
                    let repo = self.install_repo.trim().to_string();
                    let name = Some(self.install_name.trim().to_string()).filter(|n| !n.is_empty());
                    self.install_open = false;
                    self.install_repo.clear();
                    self.install_name.clear();
                    self.op_rx = Some(spawn(move || {
                        antigravity::skill_install(&skills, &lock, &repo, name.as_deref())
                            .map(|skill| format!("Installed {} from {}.", skill.name, skill.source))
                    }));
                }
                if self.op_rx.is_some() {
                    ui.spinner();
                }
            });
        }
        let mut open_skill = None;
        ScrollArea::vertical()
            .id_salt("agy_skills")
            .max_height(180.0)
            .show(ui, |ui| {
                for skill in &self.skills {
                    let picked = self
                        .selected_skill
                        .as_ref()
                        .is_some_and(|s| s.name == skill.name);
                    if ui
                        .selectable_label(
                            picked,
                            RichText::new(&skill.name).color(palette.text_primary),
                        )
                        .clicked()
                    {
                        open_skill = Some(skill.clone());
                    }
                    if !skill.source.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "{} ({})",
                                    skill.source,
                                    if skill.source_type.is_empty() {
                                        "unknown source"
                                    } else {
                                        &skill.source_type
                                    }
                                ))
                                .size(11.5)
                                .color(palette.text_secondary),
                            )
                            .wrap(),
                        );
                    }
                }
            });
        if let Some(skill) = open_skill {
            self.selected_skill = Some(skill.clone());
            self.selected = None;
            self.skill_body.clear();
            self.confirm_delete = false;
            let dir = self.paths.agy_skills_dir();
            let name = skill.name.clone();
            self.skill_rx = Some(spawn(move || antigravity::skill_body(&dir, &name)));
        }
        ui.add_space(6.0);
        if let Some(skill) = self.selected_skill.clone() {
            widgets::card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new(&skill.name)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add(
                    egui::Label::new(
                        RichText::new(skill.path.clone())
                            .monospace()
                            .color(palette.text_secondary),
                    )
                    .wrap(),
                );
                ui.horizontal_wrapped(|ui| {
                    let delete_label = if self.confirm_delete {
                        "Confirm delete"
                    } else {
                        "Delete"
                    };
                    if ui
                        .button(delete_label)
                        .on_hover_text("Move the skill folder to _to_delete and drop its lock entry (asks twice)")
                        .clicked()
                    {
                        if self.confirm_delete {
                            self.confirm_delete = false;
                            let skills = self.paths.agy_skills_dir();
                            let lock = self.paths.agents_dir.join(".skill-lock.json");
                            let name = skill.name.clone();
                            self.op_rx = Some(spawn(move || {
                                antigravity::skill_delete(&skills, &lock, &name).map(|trash| {
                                    format!("Moved {name} to {trash}.")
                                })
                            }));
                        } else {
                            self.confirm_delete = true;
                        }
                    }
                });
                if self.skill_rx.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new(tla!("Reading SKILL.md")).color(palette.text_secondary),
                        );
                    });
                }
                ScrollArea::vertical()
                    .id_salt("agy_skill_body")
                    .max_height(300.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&self.skill_body).color(palette.text_primary),
                            )
                            .wrap(),
                        );
                    });
            });
        } else if let Some(row) = self.selected.clone() {
            widgets::card(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new(if row.title.is_empty() {
                        row.id.clone()
                    } else {
                        row.title.clone()
                    })
                    .strong()
                    .color(palette.text_primary),
                );
                if !row.preview.is_empty() {
                    ui.add(
                        egui::Label::new(RichText::new(&row.preview).color(palette.text_primary))
                            .wrap(),
                    );
                    ui.separator();
                }
                for (label, value) in [
                    ("Last", row.last_modified.clone()),
                    ("Steps", row.steps.to_string()),
                    ("Status", row.status.clone()),
                    ("Agent", row.agent.clone()),
                    ("Project", row.project.clone()),
                    ("Workspace", row.workspace.clone()),
                ] {
                    if value.is_empty() {
                        continue;
                    }
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{label}: {value}"))
                                .size(11.5)
                                .color(palette.text_secondary),
                        )
                        .wrap(),
                    );
                }
                if ui.button(tla!("Close")).clicked() {
                    self.selected = None;
                }
            });
        } else {
            ui.label(
                RichText::new(tla!("Pick a conversation or a skill."))
                    .color(palette.text_secondary),
            );
        }
    }
}

fn parse_ms(raw: &str) -> i64 {
    devcraft_core::agents::antigravity::parse_dt(raw)
        .map(|at| at.timestamp_millis())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_without_a_database_never_starts() {
        let paths = AgentPaths::from_env(|k: &str| match k {
            "HOME" => Some("/nonexistent-home".to_string()),
            _ => None,
        });
        let mut view = AntigravityView::new(paths);
        view.start();
        assert!(!view.has_database());
        assert!(!view.poll());
        assert_eq!(view.week(), None);
        assert_eq!(view.mcp_budget(), None);
    }
}
