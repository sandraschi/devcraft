//! Agents page: what OpenCode, Antigravity, Claude and Cursor keep on disk.
//!
//! The tab shell and, per tab, the sources that tab reads, each found or
//! missing with its path. OpenCode is built (`opencode_ui`); the other
//! readers come in later phases (docs/PLAN_AGENTS.md) and each tab says
//! which one.

use crate::antigravity_ui::AntigravityView;
use crate::claude_ui::ClaudeView;
use crate::cursor_ui::CursorView;
pub use crate::opencode_ui::Action;
use crate::opencode_ui::OpenCodeView;
use craft_biz_ui::skins::SkinPalette;
use craft_biz_ui::theme::Tone;
use craft_biz_ui::widgets;
use devcraft_core::agents::{AgentPaths, Source};
use eframe::egui::{self, RichText};
#[cfg(test)]
use std::path::PathBuf;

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
            Tab::Overview => {
                "Per-agent activity, OpenCode cost this week, the Claude week and what is busy now arrive in Phase 3."
            }
            Tab::OpenCode | Tab::Antigravity | Tab::Claude | Tab::Cursor => return None,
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
        }
    }

    /// Re-check which sources exist (file stats only, cheap).
    pub fn refresh(&mut self) {
        self.sources = AgentPaths::discover().sources();
    }

    pub fn found(&self) -> usize {
        self.sources.iter().filter(|s| s.present).count()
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
                    assert!(
                        matches!(tab, Tab::Overview | Tab::McpConfigs),
                        "{} is built but still says coming",
                        tab.label()
                    );
                }
                None => assert!(
                    matches!(
                        tab,
                        Tab::OpenCode | Tab::Antigravity | Tab::Claude | Tab::Cursor
                    ),
                    "{} is built",
                    tab.label()
                ),
            }
        }
    }
}
