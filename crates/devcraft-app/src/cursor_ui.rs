//! The Cursor tab of the Agents page: MCP servers and the cursor-mcp
//! inter-agent inbox. Local configuration only; spend and cloud agents are
//! not read (plan decision D3a).

use craft_biz_ui::skins::{self, SkinPalette};
use craft_biz_ui::widgets;
use devcraft_core::agents::cursor::{self, CursorConfig, InboxMsg};
use devcraft_core::agents::AgentPaths;
use eframe::egui::{self, RichText, ScrollArea};

pub struct CursorView {
    paths: AgentPaths,
    config: Option<CursorConfig>,
    inbox: Vec<InboxMsg>,
    selected: Option<InboxMsg>,
    loaded: bool,
}

impl CursorView {
    pub fn new(paths: AgentPaths) -> Self {
        Self {
            paths,
            config: None,
            inbox: Vec::new(),
            selected: None,
            loaded: false,
        }
    }

    fn load(&mut self) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.config = Some(cursor::config(&self.paths.cursor_mcp));
        self.inbox = cursor::inbox(&self.paths.cursor_inbox);
    }

    /// Clear the cache so Re-check reads the files again.
    pub fn reload(&mut self) {
        self.loaded = false;
        self.selected = None;
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        self.load();
        if ui.button(tla!("Re-check")).clicked() {
            self.reload();
            self.load();
        }
        ui.add_space(4.0);
        let cfg = self.config.clone().unwrap_or(CursorConfig {
            path: String::new(),
            servers: Vec::new(),
            count: 0,
            note: String::new(),
        });
        widgets::section(ui, &tla!("MCP servers"), Some(cfg.count));
        if !cfg.note.is_empty() {
            ui.label(RichText::new(&cfg.note).color(palette.text_secondary));
        }
        ui.add(
            egui::Label::new(
                RichText::new(cfg.path.clone())
                    .monospace()
                    .color(palette.text_secondary),
            )
            .wrap(),
        );
        for server in cfg.servers.iter().take(200) {
            ui.horizontal_wrapped(|ui| {
                if server.disabled {
                    widgets::pill(ui, "disabled", craft_biz_ui::theme::Tone::Neutral);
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
        ui.add_space(6.0);
        widgets::section(ui, &tla!("Inbox"), Some(self.inbox.len()));
        ui.add(
            egui::Label::new(
                RichText::new(format!(
                    "{} messages. Spend and cloud agents are not read.",
                    self.inbox.len()
                ))
                .color(palette.text_secondary),
            )
            .wrap(),
        );
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                let mut open = None;
                ScrollArea::vertical()
                    .id_salt("cursor_inbox")
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for msg in &self.inbox {
                            let picked = self
                                .selected
                                .as_ref()
                                .is_some_and(|s| s.file == msg.file && s.modified == msg.modified);
                            let title = if msg.title.is_empty() {
                                &msg.file
                            } else {
                                &msg.title
                            };
                            if ui
                                .selectable_label(
                                    picked,
                                    RichText::new(title).color(palette.text_primary),
                                )
                                .clicked()
                            {
                                open = Some(msg.clone());
                            }
                            if !msg.from.is_empty() {
                                ui.label(
                                    RichText::new(format!("from {}  {}", msg.from, msg.modified))
                                        .size(11.5)
                                        .color(palette.text_secondary),
                                );
                            }
                        }
                    });
                if self.inbox.is_empty() {
                    ui.label(
                        RichText::new(tla!("The inbox is empty.")).color(palette.text_secondary),
                    );
                }
                if let Some(msg) = open {
                    self.selected = Some(msg);
                }
            });
            cols[1].vertical(|ui| {
                if let Some(msg) = self.selected.clone() {
                    widgets::card(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(
                            RichText::new(if msg.title.is_empty() {
                                msg.file.clone()
                            } else {
                                msg.title.clone()
                            })
                            .strong()
                            .color(palette.text_primary),
                        );
                        ScrollArea::vertical()
                            .id_salt("cursor_msg")
                            .max_height(300.0)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&msg.body).color(palette.text_primary),
                                    )
                                    .wrap(),
                                );
                            });
                        if ui.button(tla!("Close")).clicked() {
                            self.selected = None;
                        }
                    });
                } else {
                    ui.label(RichText::new(tla!("Pick a message.")).color(palette.text_secondary));
                }
            });
        });
    }
}
