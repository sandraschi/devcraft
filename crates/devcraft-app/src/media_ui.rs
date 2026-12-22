//! Media libraries tab of Storytold Apps: what MagpieCraft has indexed, which
//! media servers it can read, and a search. Everything comes from MagpieCraft.

use craft_biz_ui::skins::{self, SkinPalette};
use devcraft_core::media::{self, Found, Server, State};
use eframe::egui::{self, RichText};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};

/// An answer that is still on its way, or the last one.
struct Asked<T> {
    rx: Option<Receiver<Result<T, String>>>,
    last: Option<Result<T, String>>,
}

impl<T> Default for Asked<T> {
    fn default() -> Self {
        Self {
            rx: None,
            last: None,
        }
    }
}

impl<T: Send + 'static> Asked<T> {
    fn start(&mut self, ask: impl FnOnce() -> Result<T, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(ask());
        });
        self.rx = Some(rx);
    }

    /// Take a finished answer. True while one is on its way.
    fn poll(&mut self, ctx: &egui::Context) -> bool {
        let answer = match self.rx.as_ref().map(Receiver::try_recv) {
            Some(Ok(answer)) => answer,
            Some(Err(TryRecvError::Disconnected)) => {
                Err("MagpieCraft stopped without an answer".into())
            }
            Some(Err(TryRecvError::Empty)) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
                return true;
            }
            None => return false,
        };
        self.last = Some(answer);
        self.rx = None;
        false
    }
}

#[derive(Default)]
pub struct MediaTab {
    state: Asked<State>,
    found: Asked<Found>,
    query: String,
    /// How the last start of MagpieCraft went.
    note: Option<Result<(), String>>,
}

impl MediaTab {
    pub fn ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette, root: &Path) {
        if self.state.last.is_none() && self.state.rx.is_none() {
            self.reload(root);
        }
        let loading = self.state.poll(ui.ctx());
        ui.horizontal_wrapped(|ui| {
            if ui.button(tla!("Open MagpieCraft")).clicked() {
                self.note = Some(media::open(root));
            }
            if ui
                .add_enabled(!loading, egui::Button::new(tla!("Reload")))
                .clicked()
            {
                self.reload(root);
            }
            if loading {
                ui.spinner();
            }
            match &self.note {
                Some(Ok(())) => {
                    ui.label(
                        RichText::new(tla!("MagpieCraft is starting"))
                            .color(palette.text_secondary),
                    );
                }
                Some(Err(error)) => warn(ui, palette, error),
                None => {}
            }
        });
        match &self.state.last {
            Some(Ok(state)) => {
                totals(ui, palette, state);
                servers(ui, palette, &state.servers);
            }
            Some(Err(error)) => warn(ui, palette, error),
            None => {}
        }
        self.search(ui, palette, root);
    }

    fn reload(&mut self, root: &Path) {
        let root = root.to_path_buf();
        self.state.start(move || media::state(&root));
    }

    fn search(&mut self, ui: &mut egui::Ui, palette: &SkinPalette, root: &Path) {
        let searching = self.found.poll(ui.ctx());
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text(tla!("Search every library"))
                    .desired_width(260.0),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let ready = !searching && !self.query.trim().is_empty();
            let clicked = ui
                .add_enabled(ready, egui::Button::new(tla!("Search")))
                .clicked();
            if ready && (enter || clicked) {
                let (root, query) = (root.to_path_buf(), self.query.clone());
                self.found.start(move || media::search(&root, &query));
            }
            if searching {
                ui.spinner();
            }
        });
        match &self.found.last {
            Some(Ok(found)) => hits(ui, palette, found),
            Some(Err(error)) => warn(ui, palette, error),
            None => {}
        }
    }
}

fn warn(ui: &mut egui::Ui, palette: &SkinPalette, error: &str) {
    ui.add(egui::Label::new(RichText::new(error).color(palette.accent_warn)).wrap());
}

/// `9.4 TB`, in the decimal units disks are sold in.
fn size(bytes: u64) -> String {
    let (value, unit) = match bytes as f64 {
        b if b >= 1e12 => (b / 1e12, "TB"),
        b if b >= 1e9 => (b / 1e9, "GB"),
        b => (b / 1e6, "MB"),
    };
    format!("{value:.1} {unit}")
}

fn totals(ui: &mut egui::Ui, palette: &SkinPalette, state: &State) {
    ui.add(
        egui::Label::new(
            RichText::new(format!(
                "{} items, {} in {} libraries. Last scan {}.",
                state.items,
                size(state.bytes),
                state.libraries,
                if state.last_scan.is_empty() {
                    "never"
                } else {
                    &state.last_scan
                }
            ))
            .color(palette.text_primary),
        )
        .wrap(),
    );
    ui.horizontal_wrapped(|ui| {
        for row in &state.kinds {
            let text = format!("{}: {} ({})", row.kind, row.items, size(row.bytes));
            ui.label(RichText::new(text).color(palette.text_secondary));
            ui.add_space(8.0);
        }
    });
}

fn servers(ui: &mut egui::Ui, palette: &SkinPalette, servers: &[Server]) {
    ui.add_space(4.0);
    skins::skin_card(ui, palette, |ui| {
        // The card's border is drawn outside its content.
        ui.set_min_width((ui.available_width() - 3.0).max(0.0));
        ui.label(
            RichText::new(tla!("Media servers"))
                .strong()
                .color(palette.text_primary),
        );
        for server in servers {
            let (word, color) = if server.ready {
                ("ready", palette.accent_ok)
            } else {
                ("not running", palette.accent_warn)
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&server.name).color(palette.text_primary));
                ui.label(RichText::new(word).color(color));
                if !server.version.is_empty() {
                    ui.label(RichText::new(&server.version).color(palette.text_secondary));
                }
            });
            if !server.ready && !server.needs.is_empty() {
                let needs = RichText::new(&server.needs).color(palette.text_secondary);
                ui.add(egui::Label::new(needs).wrap());
            }
        }
    });
}

fn hits(ui: &mut egui::Ui, palette: &SkinPalette, found: &Found) {
    if found.hits.is_empty() {
        let text = format!("Nothing found for \"{}\".", found.query);
        ui.label(RichText::new(text).color(palette.text_secondary));
        return;
    }
    let count = if found.more {
        format!("First {} hits for \"{}\".", found.hits.len(), found.query)
    } else {
        format!("{} hits for \"{}\".", found.hits.len(), found.query)
    };
    ui.label(RichText::new(count).color(palette.text_secondary));
    for hit in &found.hits {
        let title = RichText::new(&hit.title).color(palette.text_primary);
        ui.add(egui::Label::new(title).wrap());
        let place = if hit.folder.is_empty() {
            format!("{}, {}", hit.kind, hit.library)
        } else {
            format!("{}, {}, {}", hit.kind, hit.library, hit.folder)
        };
        let place = RichText::new(place).small().color(palette.text_secondary);
        ui.add(egui::Label::new(place).wrap());
        ui.add_space(2.0);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use devcraft_core::media::{Hit, Kind};
    use egui_kittest::kittest::Queryable;

    fn tab() -> MediaTab {
        let mut tab = MediaTab::default();
        tab.state.last = Some(Ok(State {
            libraries: 2,
            items: 1234,
            bytes: 9_432_659_449_521,
            last_scan: "2026-12-06".into(),
            kinds: vec![Kind {
                kind: "video".into(),
                items: 1234,
                bytes: 2_500_000,
            }],
            servers: vec![
                Server {
                    name: "Plex Media Server".into(),
                    ready: true,
                    version: "1.43".into(),
                    needs: "nothing".into(),
                },
                Server {
                    name: "Immich".into(),
                    needs: "a key with a long explanation ".repeat(8),
                    ..Default::default()
                },
            ],
        }));
        tab.found.last = Some(Ok(Found {
            query: "tardi".into(),
            hits: vec![Hit {
                title: "It was the War of the Trenches ".repeat(5),
                kind: "comics".into(),
                library: "Comics".into(),
                folder: "Misc/deep/folder/".repeat(12),
            }],
            more: true,
        }));
        tab
    }

    #[test]
    fn totals_servers_and_hits_fit_every_width() {
        for width in [1200.0, 420.0] {
            let mut page = egui_kittest::Harness::builder()
                .with_size(egui::vec2(width, 1400.0))
                .with_accessibility_check(false)
                .build_ui_state(
                    |ui, state: &mut (MediaTab, f32)| {
                        let palette = skins::SkinState::load("devcraft").palette();
                        let allowed = ui.max_rect().right();
                        state.0.ui(ui, &palette, Path::new("nowhere"));
                        state.1 = ui.min_rect().right() - allowed;
                    },
                    (tab(), 0.0),
                );
            page.run();
            assert!(page.query_by_label("Immich").is_some());
            assert!(page.query_by_label("not running").is_some());
            assert!(page.query_by_label("video: 1234 (2.5 MB)").is_some());
            assert!(page.query_by_label("First 1 hits for \"tardi\".").is_some());
            assert!(page.state().1 <= 1.0, "{} at {width}", page.state().1);
        }
    }

    #[test]
    fn sizes_use_decimal_units() {
        assert_eq!(size(9_432_659_449_521), "9.4 TB");
        assert_eq!(size(114_420_939_641), "114.4 GB");
        assert_eq!(size(2_500_000), "2.5 MB");
    }
}
