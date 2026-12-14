//! The Claude tab of the Agents page: the week card, Code sessions with
//! transcripts and token totals, Desktop MCP servers and their log errors.
//!
//! Session files stream on a worker thread; the week card reads the small
//! snapshot file inline.

use crate::opencode_ui::local_time;
use craft_biz_ui::skins::{self, SkinPalette};
use craft_biz_ui::theme::Tone;
use craft_biz_ui::widgets;
use devcraft_core::agents::claude::{self, McpLogErrors, SessionRow};
use devcraft_core::agents::AgentPaths;
use devcraft_core::usage;
use eframe::egui::{self, RichText, ScrollArea};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

/// Sessions returned per call; the total on disk is about a hundred files.
const LIST_CAP: usize = 500;

fn spawn<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(job());
    });
    rx
}

pub struct ClaudeView {
    paths: AgentPaths,
    root: PathBuf,
    started: bool,
    sessions: Vec<SessionRow>,
    sessions_rx: Option<Receiver<Result<Vec<SessionRow>, String>>>,
    project_filter: String,
    selected: Option<SessionRow>,
    transcript: Vec<claude::TranscriptLine>,
    transcript_rx: Option<Receiver<Result<Vec<claude::TranscriptLine>, String>>>,
    log_errors: Vec<McpLogErrors>,
    log_rx: Option<Receiver<Vec<McpLogErrors>>>,
    note: String,
    /// The on-demand pull behind the week card's Refresh button.
    pull: crate::ClaudePull,
}

impl ClaudeView {
    pub fn new(paths: AgentPaths, root: &std::path::Path) -> Self {
        Self {
            paths,
            root: root.to_path_buf(),
            started: false,
            sessions: Vec::new(),
            sessions_rx: None,
            project_filter: String::new(),
            selected: None,
            transcript: Vec::new(),
            transcript_rx: None,
            log_errors: Vec::new(),
            log_rx: None,
            note: String::new(),
            pull: crate::ClaudePull::default(),
        }
    }

    fn present(&self) -> bool {
        self.paths.claude_projects().is_dir()
    }

    /// First use: sessions and log errors in the background.
    pub fn start(&mut self) {
        if self.started || !self.present() {
            return;
        }
        self.started = true;
        self.load_sessions();
        let log_dir = local_claude_logs_dir();
        self.log_rx = Some(spawn(move || claude::log_errors(&log_dir)));
    }

    /// Token totals over sessions active in the last 7 days.
    pub fn week_tokens(&self) -> (i64, i64) {
        let cutoff = chrono::Utc::now().timestamp_millis() - 7 * 86_400_000;
        self.sessions
            .iter()
            .filter(|s| s.last_ms >= cutoff)
            .fold((0, 0), |(tin, tout), s| {
                (tin + s.tokens_input.max(0), tout + s.tokens_output.max(0))
            })
    }

    #[cfg(test)]
    pub fn has_projects(&self) -> bool {
        self.present()
    }

    fn load_sessions(&mut self) {
        let dir = self.paths.claude_projects();
        let filter = Some(self.project_filter.trim().to_string()).filter(|s| !s.is_empty());
        self.sessions_rx = Some(spawn(move || {
            claude::list_sessions(&dir, filter.as_deref(), LIST_CAP)
        }));
    }

    fn open_session(&mut self, row: SessionRow) {
        let projects = self.paths.claude_projects();
        let (project, id) = (row.project.clone(), row.id.clone());
        self.selected = Some(row);
        self.transcript.clear();
        self.transcript_rx = Some(spawn(move || {
            let path = claude::session_file(&projects, &project, &id)?;
            claude::transcript(&path, 2000)
        }));
    }

    /// Collect finished jobs. True while any job is still running.
    pub fn poll(&mut self) -> bool {
        if let Some(rx) = &self.sessions_rx {
            match rx.try_recv() {
                Ok(Ok(rows)) => {
                    self.sessions = rows;
                    self.sessions_rx = None;
                }
                Ok(Err(e)) => {
                    self.note = e;
                    self.sessions_rx = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.note = "the worker stopped without an answer".into();
                    self.sessions_rx = None;
                }
            }
        }
        if let Some(rx) = &self.transcript_rx {
            match rx.try_recv() {
                Ok(Ok(lines)) => {
                    self.transcript = lines;
                    self.transcript_rx = None;
                }
                Ok(Err(e)) => {
                    self.note = e;
                    self.transcript_rx = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.note = "the worker stopped without an answer".into();
                    self.transcript_rx = None;
                }
            }
        }
        if let Some(rx) = &self.log_rx {
            match rx.try_recv() {
                Ok(errors) => {
                    self.log_errors = errors;
                    self.log_rx = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.log_rx = None,
            }
        }
        self.sessions_rx.is_some() || self.transcript_rx.is_some() || self.log_rx.is_some()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        if !self.present() {
            widgets::empty_state(
                ui,
                "No Claude projects",
                &format!(
                    "Looked for {}. Set DEVCRAFT_CLAUDE_HOME if it lives elsewhere.",
                    devcraft_core::clean_display_path(&self.paths.claude_projects())
                ),
            );
            return;
        }
        self.start();
        if self.poll() {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        let pace = usage::pace_now(&self.root);
        let offset = *chrono::Local::now().offset();
        // The card reads the snapshot every frame, so a finished pull shows
        // on the next one.
        if self.pull.poll() || self.pull.busy() {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        let mut refresh = false;
        crate::claude_week_card(
            ui,
            palette,
            &pace,
            offset,
            self.pull.busy(),
            self.pull.note(),
            &mut refresh,
        );
        if refresh {
            self.pull.start(&self.root);
            ui.ctx().request_repaint();
        }
        ui.add_space(6.0);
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
        let (tin, tout) = self.week_tokens();
        widgets::section(ui, &tla!("Sessions"), Some(self.sessions.len()));
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} tokens in, {} out this week",
                    compact(tin),
                    compact(tout)
                ))
                .color(palette.text_secondary),
            );
        });
        let mut reload = false;
        ui.horizontal_wrapped(|ui| {
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.project_filter)
                    .hint_text("Project")
                    .desired_width(220.0),
            );
            reload |= edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            reload |= ui.button(tla!("Reload")).clicked();
            if self.sessions_rx.is_some() {
                ui.spinner();
            }
        });
        if reload {
            self.load_sessions();
        }
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                let mut open = None;
                ScrollArea::vertical()
                    .id_salt("claude_sessions")
                    .max_height(420.0)
                    .show(ui, |ui| {
                        for row in &self.sessions {
                            let picked = self.selected.as_ref().is_some_and(|s| s.id == row.id);
                            let title = if row.title.is_empty() {
                                &row.id
                            } else {
                                &row.title
                            };
                            if ui
                                .selectable_label(
                                    picked,
                                    RichText::new(format!(
                                        "{}  {}",
                                        local_time(row.last_ms, "%Y-%m-%d %H:%M"),
                                        title
                                    ))
                                    .color(palette.text_primary),
                                )
                                .clicked()
                            {
                                open = Some(row.clone());
                            }
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "{}  {} in / {} out  {} messages",
                                        short_dir(&row.directory),
                                        compact(row.tokens_input),
                                        compact(row.tokens_output),
                                        row.messages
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
            });
            cols[1].vertical(|ui| self.drawer(ui, palette));
        });
        ui.add_space(6.0);
        self.desktop_section(ui, palette);
    }

    fn drawer(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        let Some(row) = self.selected.clone() else {
            ui.label(RichText::new(tla!("Pick a session.")).color(palette.text_secondary));
            return;
        };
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
            ui.add(
                egui::Label::new(
                    RichText::new(format!(
                        "{}  {} in / {} out",
                        row.directory,
                        compact(row.tokens_input),
                        compact(row.tokens_output)
                    ))
                    .monospace()
                    .color(palette.text_secondary),
                )
                .wrap(),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.button(tla!("Copy id")).clicked() {
                    ui.ctx().copy_text(row.id.clone());
                }
                if ui.button(tla!("Close")).clicked() {
                    self.selected = None;
                    self.transcript.clear();
                }
            });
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
                .id_salt("claude_transcript")
                .max_height(360.0)
                .show(ui, |ui| {
                    for line in &self.transcript {
                        let colour = if line.role == "you" {
                            palette.text_primary
                        } else {
                            palette.text_secondary
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "{} {}: {}",
                                    line.time, line.role, line.text
                                ))
                                .color(colour),
                            )
                            .wrap(),
                        );
                    }
                });
        });
    }

    fn desktop_section(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        let cfg = claude::desktop_config(&self.paths.claude_desktop_config);
        widgets::section(ui, &tla!("Claude Desktop MCP"), Some(cfg.count));
        if cfg.servers.is_empty() {
            ui.label(RichText::new(tla!("No servers configured.")).color(palette.text_secondary));
        }
        for server in cfg.servers.iter().take(100) {
            ui.horizontal_wrapped(|ui| {
                if server.disabled {
                    widgets::pill(ui, "disabled", Tone::Neutral);
                } else {
                    skins::status_led(ui, palette.accent_ok);
                }
                ui.label(
                    RichText::new(&server.name)
                        .strong()
                        .color(palette.text_primary),
                );
                if !server.command.is_empty() {
                    ui.label(
                        RichText::new(&server.command)
                            .monospace()
                            .color(palette.text_secondary),
                    );
                }
            });
        }
        ui.add_space(4.0);
        if self.log_rx.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tla!("Reading MCP logs")).color(palette.text_secondary));
            });
        }
        if self.log_errors.is_empty() {
            if self.log_rx.is_none() {
                ui.label(
                    RichText::new(tla!("No errors in recent MCP logs."))
                        .color(palette.text_secondary),
                );
            }
            return;
        }
        widgets::section(
            ui,
            &tla!("Log errors by server"),
            Some(self.log_errors.len()),
        );
        for row in &self.log_errors {
            egui::CollapsingHeader::new(format!("{} ({})", row.server, row.lines))
                .id_salt(("claude-log", row.server.clone()))
                .show(ui, |ui| {
                    for line in &row.sample {
                        ui.add(
                            egui::Label::new(
                                RichText::new(line)
                                    .monospace()
                                    .color(palette.text_secondary),
                            )
                            .wrap(),
                        );
                    }
                });
        }
    }
}

/// `%LOCALAPPDATA%/Claude/Logs` when set, else an empty dir (no errors).
fn local_claude_logs_dir() -> PathBuf {
    std::env::var("LOCALAPPDATA")
        .map(|local| PathBuf::from(local).join("Claude").join("Logs"))
        .unwrap_or_else(|_| PathBuf::from("."))
}

/// 1_234_567 to "1.2M", 987 to "987".
fn compact(n: i64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.max(0).to_string()
    }
}

fn short_dir(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_compaction_is_short() {
        assert_eq!(compact(987), "987");
        assert_eq!(compact(1500), "1.5k");
        assert_eq!(compact(2_300_000), "2.3M");
    }

    #[test]
    fn view_without_projects_never_starts() {
        let paths = AgentPaths::from_env(|k: &str| match k {
            "HOME" => Some("/nonexistent-home".to_string()),
            _ => None,
        });
        let mut view = ClaudeView::new(paths, std::path::Path::new("."));
        view.start();
        assert!(!view.has_projects());
        assert!(!view.poll());
        assert_eq!(view.week_tokens(), (0, 0));
    }
}
