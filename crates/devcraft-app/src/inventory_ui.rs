//! The Inventory page: every IDE, terminal client, coding-agent CLI and LLM
//! harness found on this machine, and whether the local LLM servers are up.
//!
//! The scan runs on a worker thread (the loopback probes and the process list
//! take a second or two). A runtime that was answering and has vanished gets a
//! plain explanation and a recovery workflow, with copyable commands.

use craft_biz_ui::skins::{self, SkinPalette};
use craft_biz_ui::widgets;
use devcraft_core::inventory::{
    self, Category, Diagnosis, Inventory, Options, Runtime, RuntimeState, ToolRow,
};
use eframe::egui::{self, Color32, RichText};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

/// Where a click on this page wants to go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Go {
    Services,
}

pub struct InventoryPage {
    root: PathBuf,
    inv: Option<Inventory>,
    rx: Option<Receiver<Inventory>>,
    versions: bool,
    only_found: bool,
    started: bool,
}

impl InventoryPage {
    pub fn new(root: &std::path::Path) -> Self {
        Self {
            root: root.to_path_buf(),
            inv: None,
            rx: None,
            versions: false,
            only_found: false,
            started: false,
        }
    }

    /// Runtimes that vanished or sit behind a foreign listener, for the rail badge.
    pub fn attention(&self) -> usize {
        self.inv
            .as_ref()
            .map(Inventory::attention_count)
            .unwrap_or(0)
    }

    fn start(&mut self) {
        if self.rx.is_some() {
            return;
        }
        self.started = true;
        let (tx, rx) = mpsc::channel();
        let root = self.root.clone();
        let opts = Options {
            versions: self.versions,
            probe: true,
        };
        std::thread::spawn(move || {
            let _ = tx.send(inventory::scan(&root, opts));
        });
        self.rx = Some(rx);
    }

    /// Pick up a finished scan. True while one is still running.
    pub fn poll(&mut self) -> bool {
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(inv) => {
                    self.inv = Some(inv);
                    self.rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        self.rx.is_some()
    }

    /// Scan once in the background so the rail badge is right before the page
    /// is ever opened.
    pub fn warm_up(&mut self) {
        if !self.started {
            self.start();
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) -> Option<Go> {
        let mut go = None;
        if !self.started {
            self.start();
        }
        let busy = self.poll();
        if busy {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }

        ui.horizontal_wrapped(|ui| {
            if widgets::primary(ui, &tla!("Re-scan")).clicked() {
                self.start();
            }
            ui.checkbox(&mut self.versions, "Read versions (slower)")
                .on_hover_text(tla!(
                    "Runs --version on tools that are safe to run. Applies to the next scan."
                ));
            ui.checkbox(&mut self.only_found, "Installed only");
            if busy {
                ui.spinner();
                ui.label(tla!("Scanning..."));
            }
        });
        ui.add_space(6.0);

        let Some(inv) = &self.inv else {
            ui.label(tla!(
                "Scanning this machine. Nothing is started or changed."
            ));
            return None;
        };

        ui.label(
            RichText::new(format!(
                "{} tools found. Detection looks along PATH and the usual npm, Bun, uv, cargo, scoop and installer folders. Anything elsewhere: set DEVCRAFT_INVENTORY_DIRS.",
                inv.found_total()
            ))
            .color(palette.text_secondary),
        );
        ui.add_space(8.0);

        widgets::section(ui, &tla!("Local LLM runtimes"), Some(inv.runtimes.len()));
        for runtime in &inv.runtimes {
            if runtime_card(ui, palette, runtime) {
                go = Some(Go::Services);
            }
            ui.add_space(6.0);
        }
        ui.add_space(6.0);

        for category in Category::ALL {
            let rows: Vec<&ToolRow> = inv
                .tools
                .iter()
                .filter(|t| t.category == category && (!self.only_found || t.present))
                .collect();
            let found = inv
                .tools
                .iter()
                .filter(|t| t.category == category && t.present)
                .count();
            let total = inv.tools.iter().filter(|t| t.category == category).count();
            widgets::section(
                ui,
                &format!("{}  ({found} of {total})", category.label()),
                None,
            );
            skins::skin_card(ui, palette, |ui| {
                ui.set_min_width(ui.available_width());
                if rows.is_empty() {
                    ui.label(tla!("Nothing installed in this group."));
                    return;
                }
                egui::Grid::new(format!("inv_{}", category.key()))
                    .num_columns(4)
                    .spacing([14.0, 5.0])
                    .striped(true)
                    .show(ui, |ui| {
                        for row in rows {
                            tool_row(ui, palette, row);
                            ui.end_row();
                        }
                    });
            });
            ui.add_space(8.0);
        }

        egui::CollapsingHeader::new(format!(
            "Where DevCraft looked ({} folders)",
            inv.searched.len()
        ))
        .id_salt("inv_searched")
        .show(ui, |ui| {
            ui.label(
                RichText::new(
                    tla!("A tool listed as not installed was in none of these, and in none of the known install files. Add its folder to DEVCRAFT_INVENTORY_DIRS."),
                )
                .color(palette.text_secondary),
            );
            for dir in &inv.searched {
                ui.label(RichText::new(dir).monospace().color(palette.text_primary));
            }
        });
        go
    }
}

fn state_color(palette: &SkinPalette, state: RuntimeState) -> Color32 {
    match state {
        RuntimeState::Running => palette.accent_ok,
        RuntimeState::Loading => palette.accent_warn,
        RuntimeState::Stopped | RuntimeState::NotAnswering | RuntimeState::Foreign => {
            palette.accent_b
        }
        RuntimeState::NotInstalled | RuntimeState::Unprobed => palette.text_secondary,
    }
}

fn tool_row(ui: &mut egui::Ui, palette: &SkinPalette, row: &ToolRow) {
    let led = if row.present {
        palette.accent_ok
    } else {
        palette.text_secondary
    };
    skins::status_led(ui, led);
    let name = ui.label(
        RichText::new(&row.name)
            .strong()
            .color(palette.text_primary),
    );
    if !row.note.is_empty() {
        name.on_hover_text(&row.note);
    }
    if row.present {
        let version = row.version.clone().unwrap_or_default();
        ui.label(RichText::new(version).color(palette.text_primary));
        ui.add(
            egui::Label::new(
                RichText::new(format!("{}  ({})", row.path, row.via)).color(palette.text_secondary),
            )
            .truncate(),
        )
        .on_hover_text(&row.path);
    } else {
        ui.label("");
        ui.label(RichText::new(tla!("not installed")).color(palette.text_secondary));
    }
}

/// One runtime. Returns true when the Services button was clicked.
fn runtime_card(ui: &mut egui::Ui, palette: &SkinPalette, runtime: &Runtime) -> bool {
    let mut open_services = false;
    skins::skin_card(ui, palette, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            skins::status_led(ui, state_color(palette, runtime.state));
            ui.label(
                RichText::new(&runtime.name)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.label(
                RichText::new(runtime.state.label().to_uppercase())
                    .strong()
                    .color(state_color(palette, runtime.state)),
            );
            if runtime.awol {
                ui.label(
                    RichText::new(tla!("WENT MISSING"))
                        .strong()
                        .color(palette.accent_b),
                );
            }
            ui.separator();
            ui.label(RichText::new(&runtime.endpoint).color(palette.text_secondary));
            if !runtime.detail.is_empty() {
                ui.label(RichText::new(&runtime.detail).color(palette.text_secondary));
            }
        });
        if let Some(when) = &runtime.last_running {
            ui.label(
                RichText::new(format!("Last seen running: {when}")).color(palette.text_secondary),
            );
        }
        if !runtime.binary.is_empty() {
            ui.label(RichText::new(&runtime.binary).color(palette.text_secondary));
        }
        if let Some(diagnosis) = &runtime.diagnosis {
            ui.add_space(4.0);
            let default_open = runtime.awol || runtime.state == RuntimeState::Foreign;
            egui::CollapsingHeader::new(
                RichText::new(&diagnosis.headline)
                    .strong()
                    .color(palette.text_primary),
            )
            .id_salt(format!("diag_{}", runtime.id))
            .default_open(default_open)
            .show(ui, |ui| {
                if diagnosis_body(ui, palette, diagnosis) {
                    open_services = true;
                }
            });
        }
    });
    open_services
}

/// The explanation and the workflow. True when the Services button was clicked.
fn diagnosis_body(ui: &mut egui::Ui, palette: &SkinPalette, d: &Diagnosis) -> bool {
    let mut services = false;
    ui.label(
        RichText::new(tla!("What happened"))
            .strong()
            .color(palette.text_primary),
    );
    ui.label(RichText::new(&d.what_happened).color(palette.text_primary));
    ui.add_space(4.0);
    ui.label(
        RichText::new(tla!("What it means"))
            .strong()
            .color(palette.text_primary),
    );
    ui.label(RichText::new(&d.meaning).color(palette.text_primary));
    ui.add_space(4.0);
    ui.label(
        RichText::new(tla!("What you will notice"))
            .strong()
            .color(palette.text_primary),
    );
    for symptom in &d.symptoms {
        ui.label(RichText::new(format!("- {symptom}")).color(palette.text_primary));
    }
    ui.add_space(4.0);
    ui.label(
        RichText::new(tla!("Recovery workflow"))
            .strong()
            .color(palette.text_primary),
    );
    for (index, step) in d.steps.iter().enumerate() {
        ui.add_space(2.0);
        ui.label(
            RichText::new(format!("{}. {}", index + 1, step.title))
                .strong()
                .color(palette.text_primary),
        );
        ui.label(RichText::new(&step.detail).color(palette.text_primary));
        if let Some(command) = &step.command {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(command)
                        .monospace()
                        .color(palette.text_primary),
                );
                if ui.small_button(tla!("Copy")).clicked() {
                    ui.ctx().copy_text(command.clone());
                }
            });
        }
    }
    ui.add_space(4.0);
    if ui.button(tla!("Open Services")).clicked() {
        services = true;
    }
    services
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn a_page_without_a_scan_has_no_attention() {
        let page = InventoryPage::new(std::path::Path::new("."));
        assert_eq!(page.attention(), 0);
    }
}
