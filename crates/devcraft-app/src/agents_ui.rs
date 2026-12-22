//! Agents page: what OpenCode, Antigravity, Claude and Cursor keep on disk.
//!
//! The tab shell and, per tab, the sources that tab reads, each found or
//! missing with its path. The Overview and MCP configs tabs add the
//! cross-agent rollup (Phase 3); only the write actions of Phase 4 are still
//! out of scope.

use crate::antigravity_ui::AntigravityView;
use crate::claude_ui::ClaudeView;
use crate::cursor_ui::CursorView;
pub use crate::opencode_ui::Action;
use crate::opencode_ui::OpenCodeView;
use craft_biz_ui::skins::{self, SkinPalette};
use craft_biz_ui::theme::Tone;
use craft_biz_ui::widgets;
use devcraft_core::agents::{
    overview::{self, Overview},
    AgentPaths, Source,
};
use eframe::egui::{self, RichText};
#[cfg(test)]
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Overview,
    OpenCode,
    Antigravity,
    Claude,
    Cursor,
    McpConfigs,
}

impl Tab {
    pub const ALL: [Tab; 6] = [
        Tab::Overview,
        Tab::OpenCode,
        Tab::Antigravity,
        Tab::Claude,
        Tab::Cursor,
        Tab::McpConfigs,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::OpenCode => "OpenCode",
            Tab::Antigravity => "Antigravity",
            Tab::Claude => "Claude",
            Tab::Cursor => "Cursor",
            Tab::McpConfigs => "MCP configs",
        }
    }

    /// The `Source::agent` values this tab reads; empty means all.
    fn agents(self) -> &'static [&'static str] {
        match self {
            Tab::Overview => &[],
            Tab::OpenCode => &["opencode"],
            Tab::Antigravity => &["antigravity"],
            Tab::Claude => &["claude"],
            Tab::Cursor => &["cursor"],
            Tab::McpConfigs => &["opencode", "antigravity", "claude", "cursor"],
        }
    }

    /// What this tab will show, and when, for tabs not built yet. Honest
    /// about the shell state.
    fn coming(self) -> Option<&'static str> {
        Some(match self {
            Tab::Overview
            | Tab::OpenCode
            | Tab::Antigravity
            | Tab::Claude
            | Tab::Cursor => return None,
            Tab::McpConfigs => {
                "One grid of every MCP server against the five client configs, with drift findings, arrives in Phase 3."
            }
        })
    }

    /// Only the config files are MCP sources.
    fn keeps(self, source: &Source) -> bool {
        let agents = self.agents();
        if !agents.is_empty() && !agents.contains(&source.agent) {
            return false;
        }
        self != Tab::McpConfigs || source.name.contains("config")
    }
}

pub struct AgentsPage {
    pub tab: Tab,
    sources: Vec<Source>,
    pub opencode: OpenCodeView,
    pub agy: AntigravityView,
    claude: ClaudeView,
    cursor: CursorView,
    overview: Option<Overview>,
    overview_rx: Option<Receiver<Overview>>,
    overview_note: String,
    pub runway: crate::runway_ui::RunwayBlock,
    matrix: Option<devcraft_core::agents::mcp_matrix::Matrix>,
    matrix_filter: String,
    copy_server: String,
    copy_from: &'static str,
    copy_to: &'static str,
    copy_preview: Option<(String, String, String, String, String)>,
    matrix_note: String,
}

impl Default for AgentsPage {
    fn default() -> Self {
        Self::with_paths_and_root(&AgentPaths::discover(), std::path::Path::new("."))
    }
}

impl AgentsPage {
    pub fn new(root: &std::path::Path) -> Self {
        Self::with_paths_and_root(&AgentPaths::discover(), root)
    }

    /// Fixed paths for tests (workspace root reads as the current dir).
    #[cfg(test)]
    pub fn with_paths(paths: &AgentPaths) -> Self {
        Self::with_paths_and_root(paths, &PathBuf::from("."))
    }

    fn with_paths_and_root(paths: &AgentPaths, root: &std::path::Path) -> Self {
        Self {
            tab: Tab::Overview,
            sources: paths.sources(),
            opencode: OpenCodeView::new(paths.clone()),
            agy: AntigravityView::new(paths.clone()),
            claude: ClaudeView::new(paths.clone(), root),
            cursor: CursorView::new(paths.clone()),
            overview: None,
            overview_rx: None,
            overview_note: String::new(),
            runway: crate::runway_ui::RunwayBlock::new(root),
            matrix: None,
            matrix_filter: String::new(),
            copy_server: String::new(),
            copy_from: "opencode",
            copy_to: "cursor",
            copy_preview: None,
            matrix_note: String::new(),
        }
    }

    /// Re-check which sources exist (file stats only, cheap).
    pub fn refresh(&mut self) {
        self.sources = AgentPaths::discover().sources();
        self.overview = None;
        self.runway.reload();
        self.matrix = None;
        self.cursor.reload();
    }

    pub fn found(&self) -> usize {
        self.sources.iter().filter(|s| s.present).count()
    }

    /// Start the Overview build on a worker thread (once). Heavy agent
    /// stores never block the frame; smoke never starts this.
    pub fn ensure_overview(&mut self) {
        if self.overview.is_some() || self.overview_rx.is_some() {
            return;
        }
        let paths = AgentPaths::discover();
        let now = chrono::Utc::now().timestamp_millis();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(overview::build(&paths, now));
        });
        self.overview_rx = Some(rx);
    }

    /// Collect a finished Overview. True while the worker is still running.
    pub fn poll_overview(&mut self) -> bool {
        if let Some(rx) = &self.overview_rx {
            match rx.try_recv() {
                Ok(over) => {
                    self.overview = Some(over);
                    self.overview_rx = None;
                }
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => {
                    self.overview_note = "the overview worker stopped without an answer".into();
                    self.overview_rx = None;
                }
            }
        }
        false
    }

    /// Newest session per checkout directory, for the Checkouts badges.
    pub fn newest_dirs(&self) -> &[overview::DirActivity] {
        self.overview
            .as_ref()
            .map(|o| o.newest.as_slice())
            .unwrap_or(&[])
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) -> Option<Action> {
        ui.horizontal_wrapped(|ui| {
            for tab in Tab::ALL {
                ui.selectable_value(&mut self.tab, tab, tab.label());
            }
            ui.separator();
            if ui.button(tla!("Re-check")).clicked() {
                self.refresh();
            }
        });
        ui.add_space(6.0);

        let tab = self.tab;
        if tab == Tab::OpenCode {
            let action = self.opencode.ui(ui, palette);
            ui.add_space(8.0);
            self.sources_list(ui, palette, tab);
            return action;
        }
        if tab == Tab::Antigravity {
            self.agy.ui(ui, palette);
            ui.add_space(8.0);
            self.sources_list(ui, palette, tab);
            return None;
        }
        if tab == Tab::Claude {
            self.claude.ui(ui, palette);
            ui.add_space(8.0);
            self.sources_list(ui, palette, tab);
            return None;
        }
        if tab == Tab::Cursor {
            self.cursor.ui(ui, palette);
            ui.add_space(8.0);
            self.sources_list(ui, palette, tab);
            return None;
        }
        if tab == Tab::Overview {
            self.overview_ui(ui, palette);
            return None;
        }
        if tab == Tab::McpConfigs {
            self.matrix_ui(ui, palette);
            ui.add_space(8.0);
            self.sources_list(ui, palette, tab);
            return None;
        }
        self.sources_list(ui, palette, tab);
        if let Some(coming) = tab.coming() {
            ui.add_space(8.0);
            widgets::section(ui, &tla!("Not built yet"), None);
            ui.add(egui::Label::new(RichText::new(coming).color(palette.text_primary)).wrap());
        }
        ui.add(
            egui::Label::new(
                RichText::new(
                    "Everything here is read-only: DevCraft opens the agents' files without writing them and never reads their credentials.",
                )
                .color(palette.text_secondary),
            )
            .wrap(),
        );
        None
    }

    fn overview_ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        use devcraft_core::agents::overview::ago_label;
        self.ensure_overview();
        let busy = self.poll_overview();
        if busy {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(300));
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(tla!("Reload")).clicked() {
                self.overview = None;
                self.runway.reload();
                self.ensure_overview();
            }
            if self.overview_rx.is_some() {
                ui.spinner();
                ui.label(RichText::new(tla!("Reading agent stores")).color(palette.text_secondary));
            }
        });
        if !self.overview_note.is_empty() {
            ui.label(RichText::new(&self.overview_note).color(palette.accent_warn));
        }
        let Some(over) = self.overview.clone() else {
            widgets::empty_state(
                ui,
                "No overview yet",
                "The worker is reading the agent stores.",
            );
            return;
        };
        self.runway.ui(ui, palette);
        let now_ms = chrono::Utc::now().timestamp_millis();
        for agent in &over.agents {
            ui.add_space(4.0);
            skins::skin_card(ui, palette, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    if agent.present {
                        skins::status_led(ui, palette.accent_ok);
                    } else {
                        skins::status_led(ui, palette.text_secondary);
                    }
                    ui.label(
                        RichText::new(agent.agent.clone())
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.separator();
                    if !agent.present {
                        ui.label(
                            RichText::new(tla!("not installed")).color(palette.text_secondary),
                        );
                        return;
                    }
                    ui.label(
                        RichText::new(format!("today {} · week {}", agent.today, agent.week))
                            .color(palette.text_primary),
                    );
                    if agent.cost_week > 0.0 {
                        ui.label(
                            RichText::new(format!("${:.2} this week", agent.cost_week))
                                .color(palette.text_primary),
                        );
                    }
                    if agent.last_ms > 0 {
                        ui.label(
                            RichText::new(format!("last {} ago", ago_label(agent.last_ms, now_ms)))
                                .color(palette.text_secondary),
                        );
                    }
                });
                if !agent.busy.is_empty() {
                    ui.label(
                        RichText::new(format!("busy now: {}", agent.busy.join(", ")))
                            .color(palette.accent_warn),
                    );
                }
                let series: Vec<f32> = over
                    .days
                    .iter()
                    .map(|d| match agent.agent.as_str() {
                        "opencode" => d.opencode as f32,
                        "antigravity" => d.agy as f32,
                        _ => d.claude as f32,
                    })
                    .collect();
                if series.iter().any(|v| *v > 0.0) {
                    widgets::sparkline(ui, &series, egui::vec2(280.0, 28.0), Tone::Info)
                        .on_hover_text("Sessions per day, last 14 days");
                }
            });
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new("Everything here is read-only: DevCraft opens the agents' files without writing them and never reads their credentials.")
                .color(palette.text_secondary),
        );
    }

    fn matrix_ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        if self.matrix.is_none() {
            self.matrix = Some(load_matrix());
        }
        let mut reload = false;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.matrix_filter)
                    .hint_text("Server")
                    .desired_width(180.0),
            );
            reload |= ui.button(tla!("Reload")).clicked();
        });
        if reload {
            self.matrix = Some(load_matrix());
        }
        if !self.matrix_note.is_empty() {
            ui.label(RichText::new(&self.matrix_note).color(palette.accent_warn));
        }
        self.copy_panel(ui, palette);
        let Some(matrix) = self.matrix.clone() else {
            return;
        };
        let filter = self.matrix_filter.trim().to_ascii_lowercase();
        let rows: Vec<_> = matrix
            .rows
            .iter()
            .filter(|r| filter.is_empty() || r.server.to_ascii_lowercase().contains(&filter))
            .collect();
        widgets::section(ui, &tla!("Servers"), Some(rows.len()));
        egui::Grid::new("mcp_matrix")
            .num_columns(6)
            .spacing([10.0, 4.0])
            .striped(true)
            .show(ui, |ui| {
                ui.label(RichText::new("").color(palette.text_secondary));
                for client in devcraft_core::agents::mcp_matrix::Client::ALL {
                    ui.label(
                        RichText::new(client.label())
                            .strong()
                            .color(palette.text_primary),
                    );
                }
                ui.end_row();
                for row in rows.iter().take(300) {
                    let mut name = RichText::new(&row.server).color(palette.text_primary);
                    if row.drift {
                        name = name.strong().color(palette.accent_warn);
                    }
                    ui.label(name);
                    for cell in &row.cells {
                        let text = if !cell.command.is_empty() {
                            short_command(&cell.command)
                        } else if !cell.url.is_empty() {
                            short_url(&cell.url)
                        } else {
                            "—".to_string()
                        };
                        let mut label =
                            RichText::new(text).size(11.5).color(palette.text_secondary);
                        if cell.disabled {
                            label = label.strikethrough();
                        }
                        if cell.missing_exe {
                            label = label.color(palette.accent_b);
                        }
                        ui.label(label).on_hover_text(cell_hover(cell));
                    }
                    ui.end_row();
                }
            });
        ui.add_space(6.0);
        if matrix.findings.is_empty() {
            ui.label(
                RichText::new(tla!(
                    "No drift: every configured server matches across clients."
                ))
                .color(palette.text_secondary),
            );
        } else {
            widgets::section(ui, &tla!("Findings"), Some(matrix.findings.len()));
            for finding in matrix.findings.iter().take(100) {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("- {finding}")).color(palette.text_primary),
                    )
                    .wrap(),
                );
            }
        }
    }

    /// Copy one server between client configs: preview shows before/after,
    /// Apply writes behind a timestamped backup. Never touches the registry.
    fn copy_panel(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        use devcraft_core::agents::mcp_matrix::Client;
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tla!("Copy server")).color(palette.text_primary));
            ui.add(
                egui::TextEdit::singleline(&mut self.copy_server)
                    .hint_text("name")
                    .desired_width(140.0),
            );
            egui::ComboBox::from_id_salt("mcp_copy_from")
                .selected_text(self.copy_from)
                .show_ui(ui, |ui| {
                    for client in Client::ALL {
                        ui.selectable_value(&mut self.copy_from, client.label(), client.label());
                    }
                });
            ui.label(RichText::new("->").color(palette.text_secondary));
            egui::ComboBox::from_id_salt("mcp_copy_to")
                .selected_text(self.copy_to)
                .show_ui(ui, |ui| {
                    for client in Client::ALL {
                        ui.selectable_value(&mut self.copy_to, client.label(), client.label());
                    }
                });
            if ui.button(tla!("Preview")).clicked() {
                match preview_copy(
                    self.copy_server.trim(),
                    self.copy_from,
                    self.copy_to,
                ) {
                    Some(p) => {
                        self.copy_preview = Some(p);
                        self.matrix_note.clear();
                    }
                    None => {
                        self.copy_preview = None;
                        self.matrix_note = "Nothing to preview: the server name, or the source client, does not configure it.".into();
                    }
                }
            }
            let can_apply = match &self.copy_preview {
                Some((server, from, to, _, _)) => {
                    server == self.copy_server.trim() && *from == self.copy_from && *to == self.copy_to
                }
                None => false,
            };
            if ui
                .add_enabled(can_apply, egui::Button::new(tla!("Apply")))
                .on_hover_text("Back the target up, then write; preview first")
                .clicked()
            {
                match apply_copy(
                    self.copy_server.trim(),
                    self.copy_from,
                    self.copy_to,
                ) {
                    Ok(backup) => {
                        self.matrix_note =
                            format!("Wrote {} (backup {}).", self.copy_to, backup);
                        self.copy_preview = None;
                        self.matrix = Some(load_matrix());
                    }
                    Err(e) => self.matrix_note = e,
                }
            }
        });
        if let Some((_, _, _, before, after)) = &self.copy_preview {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(tla!("Before")).color(palette.text_secondary));
                    ui.add(egui::Label::new(RichText::new(before).monospace().size(11.0)).wrap());
                });
                ui.vertical(|ui| {
                    ui.label(RichText::new(tla!("After")).color(palette.text_secondary));
                    ui.add(egui::Label::new(RichText::new(after).monospace().size(11.0)).wrap());
                });
            });
        }
    }

    fn sources_list(&self, ui: &mut egui::Ui, palette: &SkinPalette, tab: Tab) {
        let rows: Vec<&Source> = self.sources.iter().filter(|s| tab.keeps(s)).collect();
        let found = rows.iter().filter(|s| s.present).count();
        widgets::section(ui, &tla!("Sources"), Some(rows.len()));
        ui.add(
            egui::Label::new(
                RichText::new(format!("{found} of {} found on this machine.", rows.len()))
                    .color(palette.text_secondary),
            )
            .wrap(),
        );
        ui.add_space(4.0);
        for source in rows {
            ui.horizontal_wrapped(|ui| {
                if source.present {
                    widgets::pill(ui, "found", Tone::Info);
                } else {
                    widgets::pill(ui, "missing", Tone::Warn);
                }
                ui.label(
                    RichText::new(format!("{} {}", source.agent, source.name))
                        .color(palette.text_primary),
                );
            });
            ui.add(
                egui::Label::new(
                    RichText::new(&source.path)
                        .monospace()
                        .color(palette.text_secondary),
                )
                .wrap(),
            );
            ui.add_space(4.0);
        }
    }
}

/// Read the five client configs plus the fleet registry and assemble the
/// matrix. Small files; a worker thread would be theater.
fn load_matrix() -> devcraft_core::agents::mcp_matrix::Matrix {
    use devcraft_core::agents::mcp_matrix::{self, Client};
    use devcraft_core::agents::AgentPaths;
    let paths = AgentPaths::discover();
    let read = |p: &std::path::Path| std::fs::read_to_string(p).unwrap_or_default();
    let clients = vec![
        (
            Client::OpenCode,
            mcp_matrix::parse_client(Client::OpenCode, &read(&paths.opencode_config)),
        ),
        (
            Client::AntigravityIde,
            mcp_matrix::parse_client(Client::AntigravityIde, &read(&paths.agy_mcp_config())),
        ),
        (
            Client::AntigravityCli,
            mcp_matrix::parse_client(Client::AntigravityCli, &read(&paths.agy_cli_mcp_config)),
        ),
        (
            Client::Claude,
            mcp_matrix::parse_client(Client::Claude, &read(&paths.claude_desktop_config)),
        ),
        (
            Client::Cursor,
            mcp_matrix::parse_client(Client::Cursor, &read(&paths.cursor_mcp)),
        ),
    ];
    let registry_path = devcraft_core::resolve_workspace_root()
        .join("mcp-central-docs")
        .join("operations")
        .join("fleet-registry.json");
    let registry = std::fs::read_to_string(&registry_path)
        .map(|text| mcp_matrix::registry_names(&text))
        .unwrap_or_default();
    mcp_matrix::build(clients, &registry)
}

/// First token's file stem: `C:\x\devcraft-mcp.exe --mcp` to `devcraft-mcp`.
fn short_command(command: &str) -> String {
    let token = match command.split_whitespace().next() {
        Some(t) => t.trim_matches(|c| c == '"' || c == '\''),
        None => return String::new(),
    };
    let base = token.rsplit(['/', '\\']).next().unwrap_or(token);
    base.strip_suffix(".exe")
        .or_else(|| base.strip_suffix(".cmd"))
        .unwrap_or(base)
        .to_string()
}

/// Host plus path, truncated: full URLs live in the hover text.
fn short_url(url: &str) -> String {
    let no_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    if no_scheme.chars().count() > 34 {
        format!("{}...", no_scheme.chars().take(34).collect::<String>())
    } else {
        no_scheme.to_string()
    }
}

fn cell_hover(cell: &devcraft_core::agents::mcp_matrix::ServerEntry) -> String {
    let mut parts = vec![format!("{}: {}", cell.client, cell.server)];
    if !cell.command.is_empty() {
        parts.push(cell.command.clone());
    }
    if !cell.url.is_empty() {
        parts.push(cell.url.clone());
    }
    if cell.disabled {
        parts.push("disabled".to_string());
    }
    if cell.missing_exe {
        parts.push("executable not found".to_string());
    }
    parts.join("\n")
}

/// Read both client files and render the before/after for one server.
/// Returns the key plus pretty-printed before/after, or nothing with the
/// reason already resolved by the caller reading `matrix_note`.
fn preview_copy(
    server: &str,
    from: &str,
    to: &str,
) -> Option<(String, String, String, String, String)> {
    use devcraft_core::agents::{mcp_matrix, AgentPaths};
    let paths = AgentPaths::discover();
    let read = |p: &std::path::Path| std::fs::read_to_string(p).unwrap_or_default();
    let from_client = mcp_matrix::parse_client_name(from)?;
    let to_client = mcp_matrix::parse_client_name(to)?;
    if from_client == to_client || server.trim().is_empty() {
        return None;
    }
    let from_text = read(&config_path(&paths, from_client));
    let to_text = read(&config_path(&paths, to_client));
    let (before, after) =
        mcp_matrix::copy_preview(&from_text, from_client, &to_text, to_client, server.trim())
            .ok()?;
    Some((
        server.trim().to_string(),
        from.to_string(),
        to.to_string(),
        pretty(&before),
        pretty(&after),
    ))
}

fn apply_copy(server: &str, from: &str, to: &str) -> Result<String, String> {
    use devcraft_core::agents::{mcp_matrix, AgentPaths};
    let paths = AgentPaths::discover();
    let read = |p: &std::path::Path| std::fs::read_to_string(p).unwrap_or_default();
    let from_client =
        mcp_matrix::parse_client_name(from).ok_or_else(|| format!("unknown client: {from}"))?;
    let to_client =
        mcp_matrix::parse_client_name(to).ok_or_else(|| format!("unknown client: {to}"))?;
    if from_client == to_client {
        return Err("from and to are the same client".into());
    }
    let to_path = config_path(&paths, to_client);
    let to_text = read(&to_path);
    let from_text = read(&config_path(&paths, from_client));
    let (_, after) =
        mcp_matrix::copy_preview(&from_text, from_client, &to_text, to_client, server.trim())?;
    let applied = mcp_matrix::copy_apply(&to_text, to_client, server.trim(), &after)?;
    mcp_matrix::backup_and_write(&to_path, &applied)
}

fn config_path(
    paths: &devcraft_core::agents::AgentPaths,
    client: devcraft_core::agents::mcp_matrix::Client,
) -> std::path::PathBuf {
    use devcraft_core::agents::mcp_matrix::Client;
    match client {
        Client::OpenCode => paths.opencode_config.clone(),
        Client::AntigravityIde => paths.agy_mcp_config(),
        Client::AntigravityCli => paths.agy_cli_mcp_config.clone(),
        Client::Claude => paths.claude_desktop_config.clone(),
        Client::Cursor => paths.cursor_mcp.clone(),
    }
}

fn pretty(value: &serde_json::Value) -> String {
    if value.is_null() {
        "(not configured)".to_string()
    } else {
        serde_json::to_string_pretty(value).unwrap_or_else(|_| "(unprintable)".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths() -> AgentPaths {
        AgentPaths::from_env(|k: &str| match k {
            "HOME" => Some("/nonexistent-home".to_string()),
            _ => None,
        })
    }

    #[test]
    fn tabs_filter_their_sources() {
        let page = AgentsPage::with_paths(&paths());
        let count = |tab: Tab| page.sources.iter().filter(|s| tab.keeps(s)).count();
        assert_eq!(count(Tab::Overview), 11);
        assert_eq!(count(Tab::OpenCode), 2);
        assert_eq!(count(Tab::Antigravity), 4);
        assert_eq!(count(Tab::Claude), 3);
        assert_eq!(count(Tab::Cursor), 2);
        // Config files only: opencode.json, two Antigravity, Claude Desktop, Cursor.
        assert_eq!(count(Tab::McpConfigs), 5);
        assert_eq!(page.found(), 0);
    }

    #[test]
    fn every_unbuilt_tab_says_what_is_coming() {
        for tab in Tab::ALL {
            match tab.coming() {
                Some(text) => {
                    assert!(text.contains("Phase"), "{}", tab.label());
                    assert_eq!(
                        tab,
                        Tab::McpConfigs,
                        "{} is built but still says coming",
                        tab.label()
                    );
                }
                None => assert!(
                    matches!(
                        tab,
                        Tab::Overview
                            | Tab::OpenCode
                            | Tab::Antigravity
                            | Tab::Claude
                            | Tab::Cursor
                    ),
                    "{} is built",
                    tab.label()
                ),
            }
        }
    }
}
