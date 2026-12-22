//! Runway block on the Agents Overview tab: per coding agent, how much of the
//! limit is used, when it resets and when it runs out at this burn.
//!
//! Drawing reads local files only. The Refresh quota button runs
//! `agy usage --json` once; nothing polls it.

use craft_biz_ui::skins::{self, SkinPalette};
use devcraft_core::agents::{
    runway::{self, Runway, RunwayVerdict, ToolRunway},
    AgentPaths,
};
use eframe::egui::{self, RichText};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub struct RunwayBlock {
    root: PathBuf,
    runway: Option<Runway>,
    rx: Option<Receiver<(Runway, String)>>,
    note: String,
}

impl RunwayBlock {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            runway: None,
            rx: None,
            note: String::new(),
        }
    }

    /// Read the sources again on the next draw.
    pub fn reload(&mut self) {
        self.runway = None;
        self.note.clear();
    }

    fn start(&mut self, ask_agy: bool) {
        let root = self.root.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let now = chrono::Utc::now();
            let note = match ask_agy.then(|| runway::refresh_agy(&root, now)) {
                Some(Err(error)) => error,
                _ => String::new(),
            };
            let _ = tx.send((runway::build(&root, &AgentPaths::discover(), now), note));
        });
        self.rx = Some(rx);
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        if self.runway.is_none() && self.rx.is_none() && self.note.is_empty() {
            self.start(false);
        }
        match self.rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok((runway, note))) => {
                self.runway = Some(runway);
                self.note = note;
                self.rx = None;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.note = "the runway worker stopped without an answer".into();
                self.rx = None;
            }
            Some(Err(TryRecvError::Empty)) => ui
                .ctx()
                .request_repaint_after(std::time::Duration::from_millis(300)),
            None => {}
        }
        skins::skin_card(ui, palette, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(tla!("Runway"))
                        .strong()
                        .color(palette.text_primary),
                );
                if ui
                    .add_enabled(self.rx.is_none(), egui::Button::new(tla!("Refresh quota")))
                    .on_hover_text(tla!("Runs agy usage --json once, with its own sign-in."))
                    .clicked()
                {
                    self.start(true);
                }
                if self.rx.is_some() {
                    ui.spinner();
                }
            });
            if !self.note.is_empty() {
                ui.add(
                    egui::Label::new(RichText::new(&self.note).color(palette.accent_warn)).wrap(),
                );
            }
            for row in self.runway.iter().flat_map(|r| &r.tools) {
                ui.horizontal_wrapped(|ui| {
                    skins::status_led(
                        ui,
                        match row.verdict {
                            RunwayVerdict::Cool | RunwayVerdict::OnPace => palette.accent_ok,
                            RunwayVerdict::Unknown => palette.text_secondary,
                            _ => palette.accent_warn,
                        },
                    );
                    ui.label(
                        RichText::new(&row.label)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.label(RichText::new(row_text(row)).color(palette.text_primary));
                });
                ui.add(
                    egui::Label::new(RichText::new(&row.note).color(palette.text_secondary)).wrap(),
                );
            }
        });
        ui.add_space(4.0);
    }
}

/// `99% used, 60% of the week gone, resets Mon 01:24, limit reached (agy usage, 3 h old)`.
fn row_text(row: &ToolRunway) -> String {
    let day = |at: &chrono::DateTime<chrono::Utc>| {
        at.with_timezone(&chrono::Local)
            .format("%a %H:%M")
            .to_string()
    };
    let Some(used) = row.used_pct else {
        return match row.money_week {
            Some(cost) => format!("${cost:.2} this week"),
            None => runway::verdict_text(row.verdict).to_string(),
        };
    };
    let mut parts = vec![format!("{used:.0}% used")];
    if let Some(elapsed) = row.elapsed_pct {
        parts.push(format!("{elapsed:.0}% of the week gone"));
    }
    if let Some(at) = &row.runs_out_at {
        parts.push(format!("runs out {}", day(at)));
    }
    if let Some(at) = &row.resets_at {
        parts.push(format!("resets {}", day(at)));
    }
    parts.push(runway::verdict_text(row.verdict).to_string());
    let age = match row.age_minutes {
        Some(m) if m >= 60 => format!(", {} h old", m / 60),
        Some(m) => format!(", {m} min old"),
        None => String::new(),
    };
    let floor = if row.stale { ", lower bound" } else { "" };
    format!(
        "{} ({}{age}{floor})",
        parts.join(", "),
        runway::source_text(row.source)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use devcraft_core::agents::runway::{agy_row, opencode_row};

    #[test]
    fn rows_say_unknown_money_or_percent() {
        let now = chrono::Utc::now();
        assert_eq!(row_text(&agy_row(None, None, now)), "unknown");
        assert_eq!(row_text(&opencode_row(None)), "unknown");
        assert_eq!(row_text(&opencode_row(Some(3.2))), "$3.20 this week");
        let mut row = agy_row(None, None, now);
        row.used_pct = Some(40.0);
        row.age_minutes = Some(125);
        row.stale = true;
        row.source = runway::RunwaySource::AgyCli;
        assert_eq!(
            row_text(&row),
            "40% used, unknown (agy usage, 2 h old, lower bound)"
        );
    }
}
