//! Storytold Apps: the installed craft apps, one tab per topic, one card per
//! app with Open, its jobs, and which coding agents have its MCP server. The
//! last tab, Media libraries, is in `media_ui`.

use crate::export_ui::Job;
use craft_biz_ui::skins::{self, SkinPalette};
use devcraft_core::storytold::{self, Row};
use eframe::egui::{self, RichText};
use std::sync::mpsc::{self, Receiver, TryRecvError};

/// What a card button asks the page to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Open(&'static str),
    Run(Job),
}

/// The jobs that have been tried on real files, by app.
fn jobs(app: &str) -> &'static [Job] {
    match app {
        "WordCraft" => &[Job::Manual],
        "GridCraft" => &[Job::Fleet],
        "DeckCraft" => &[Job::Slides],
        "PhotoCraft" => &[Job::Screenshots],
        "Craft Anything" => &[Job::ExeReport],
        "PdfCraft" => &[Job::PdfCheck],
        "DesignCraft" => &[Job::ReleaseSheet],
        "FigCraft" => &[Job::Diagrams],
        "VectorCraft" => &[Job::SvgPng],
        "LightCraft" => &[Job::Avif],
        "FilmCraft" => &[Job::Video],
        "AniCraft" => &[Job::Gif],
        "EffectCraft" => &[Job::TitleClip],
        "SoundCraft" => &[Job::Audio],
        "CADCraft" => &[Job::CadPdf],
        "SolidCraft" => &[Job::Stl],
        "TextureCraft" => &[Job::ModelPreview],
        "MailCraft" => &[Job::Mail],
        _ => &[],
    }
}

/// The tab after the app groups.
const MEDIA: usize = storytold::GROUPS.len();

/// `tab` is an index into `storytold::GROUPS`, `MEDIA`, or `None` for All.
pub struct StorytoldPage {
    tab: Option<usize>,
    rows: Vec<Row>,
    rx: Option<Receiver<Vec<Row>>>,
    scanned: bool,
    /// How the last Open went.
    pub note: Option<Result<String, String>>,
}

impl Default for StorytoldPage {
    fn default() -> Self {
        Self {
            tab: Some(0),
            rows: Vec::new(),
            rx: None,
            scanned: false,
            note: None,
        }
    }
}

impl StorytoldPage {
    pub fn on_media(&self) -> bool {
        self.tab == Some(MEDIA)
    }

    pub fn rescan(&mut self) {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(storytold::scan());
        });
        self.rx = Some(rx);
    }

    /// Start the first scan, or take a finished one.
    pub fn poll(&mut self, ctx: &egui::Context) {
        if !self.scanned && self.rx.is_none() {
            self.rescan();
        }
        match self.rx.as_ref().map(Receiver::try_recv) {
            Some(Ok(rows)) => {
                self.rows = rows;
                self.scanned = true;
                self.rx = None;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.scanned = true;
                self.rx = None;
            }
            Some(Err(TryRecvError::Empty)) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
            None => {}
        }
    }

    pub fn open(&mut self, app: &str) {
        self.note = Some(storytold::open(app).map(|()| format!("{app} is starting")));
    }

    /// Tabs with the number of installed apps, and Rescan.
    pub fn bar(&mut self, ui: &mut egui::Ui) {
        let installed = |group: Option<&str>| {
            self.rows
                .iter()
                .filter(|r| r.exe.is_some() && group.is_none_or(|g| r.group == g))
                .count()
        };
        let mut tab = self.tab;
        let mut rescan = false;
        ui.horizontal_wrapped(|ui| {
            for (i, (title, _)) in storytold::GROUPS.iter().enumerate() {
                let text = format!("{title} {}", installed(Some(title)));
                ui.selectable_value(&mut tab, Some(i), text);
            }
            ui.selectable_value(&mut tab, Some(MEDIA), tla!("Media libraries"));
            ui.selectable_value(
                &mut tab,
                None,
                format!("{} {}", tla!("All"), installed(None)),
            );
            rescan = ui
                .add_enabled(self.rx.is_none(), egui::Button::new(tla!("Rescan")))
                .clicked();
        });
        self.tab = tab;
        if rescan {
            self.rescan();
        }
    }

    pub fn cards(
        &self,
        ui: &mut egui::Ui,
        palette: &SkinPalette,
        can_run: impl Fn(Job) -> bool,
    ) -> Option<Ask> {
        if !self.scanned {
            ui.spinner();
            return None;
        }
        let mut ask = None;
        for (i, (title, apps)) in storytold::GROUPS.iter().enumerate() {
            if self.tab.is_some_and(|tab| tab != i) {
                continue;
            }
            if self.tab.is_none() {
                ui.label(RichText::new(*title).strong().color(palette.text_primary));
            }
            let gap = ui.spacing().item_spacing.x;
            let per_row = ((ui.available_width() + gap) / (320.0 + gap))
                .floor()
                .clamp(1.0, 4.0) as usize;
            for chunk in apps.chunks(per_row) {
                ui.columns(per_row, |columns| {
                    for (ui, app) in columns.iter_mut().zip(chunk) {
                        let Some(row) = self.rows.iter().find(|r| r.name == app.name) else {
                            continue;
                        };
                        if let Some(asked) = card(ui, palette, app.name, row, &can_run) {
                            ask = Some(asked);
                        }
                    }
                });
                ui.add_space(4.0);
            }
        }
        ask
    }
}

fn card(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    app: &'static str,
    row: &Row,
    can_run: &impl Fn(Job) -> bool,
) -> Option<Ask> {
    let mut ask = None;
    let installed = row.exe.is_some();
    skins::skin_card(ui, palette, |ui| {
        // The card's border is drawn outside its content.
        ui.set_min_width((ui.available_width() - 3.0).max(0.0));
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(app)
                    .size(15.0)
                    .strong()
                    .color(palette.text_primary),
            );
            if installed {
                ui.label(RichText::new(&row.version).color(palette.text_secondary));
            } else {
                ui.label(RichText::new(tla!("not installed")).color(palette.accent_warn));
            }
        });
        ui.add(egui::Label::new(RichText::new(&row.purpose).color(palette.text_primary)).wrap());
        ui.add(egui::Label::new(RichText::new(agents(row)).color(palette.text_secondary)).wrap())
            .on_hover_text(tla!("Details are on the Agents page, MCP configs tab."));
        ui.horizontal_wrapped(|ui| {
            let missing = tla!("Install it from the ArtCraft Launcher.");
            if ui
                .add_enabled(installed, egui::Button::new(tla!("Open")))
                .on_disabled_hover_text(missing.as_str())
                .clicked()
            {
                ask = Some(Ask::Open(app));
            }
            for job in jobs(app) {
                let button = ui
                    .add_enabled(installed && can_run(*job), egui::Button::new(job.label()))
                    .on_hover_text(job.hint());
                let button = if installed {
                    button.on_disabled_hover_text(job.hint())
                } else {
                    button.on_disabled_hover_text(missing.as_str())
                };
                if button.clicked() {
                    ask = Some(Ask::Run(*job));
                }
            }
        });
    });
    ask
}

/// `MCP: opencode on, cursor off`.
fn agents(row: &Row) -> String {
    if row.agents.is_empty() {
        return "MCP: in no agent config".into();
    }
    let list: Vec<String> = row
        .agents
        .iter()
        .map(|a| format!("{} {}", a.agent, if a.on { "on" } else { "off" }))
        .collect();
    format!("MCP: {}", list.join(", "))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use devcraft_core::storytold::AgentLink;
    use egui_kittest::kittest::Queryable;

    fn page(missing: &str) -> StorytoldPage {
        let mut rows = Vec::new();
        for (group, apps) in storytold::GROUPS {
            for app in apps {
                rows.push(Row {
                    name: app.name.into(),
                    group: group.into(),
                    purpose: app.purpose.into(),
                    exe: (app.name != missing).then(|| "x.exe".into()),
                    version: "1.0.0".into(),
                    agents: vec![AgentLink {
                        agent: "opencode".into(),
                        on: false,
                    }],
                });
            }
        }
        StorytoldPage {
            rows,
            scanned: true,
            ..Default::default()
        }
    }

    type Shown = (StorytoldPage, Option<Ask>, f32);

    fn harness(width: f32, page: StorytoldPage) -> egui_kittest::Harness<'static, Shown> {
        egui_kittest::Harness::builder()
            .with_size(egui::vec2(width, 2400.0))
            .with_accessibility_check(false)
            .build_ui_state(
                move |ui, state: &mut Shown| {
                    let palette = skins::SkinState::load("devcraft").palette();
                    let allowed = ui.max_rect().right();
                    state.0.bar(ui);
                    let asked = state.0.cards(ui, &palette, |_| true);
                    state.1 = asked.or(state.1.take());
                    state.2 = ui.min_rect().right() - allowed;
                },
                (page, None, 0.0),
            )
    }

    #[test]
    fn every_core_job_has_one_button() {
        let mut kinds: Vec<&str> = storytold::GROUPS
            .iter()
            .flat_map(|(_, apps)| apps.iter())
            .flat_map(|app| jobs(app.name))
            .map(|job| job.kind())
            .filter(|kind| *kind != "fleet")
            .collect();
        kinds.sort_unstable();
        let mut known = devcraft_core::craft_jobs::KINDS.to_vec();
        known.sort_unstable();
        assert_eq!(kinds, known);
    }

    #[test]
    fn the_media_tab_replaces_the_cards() {
        let mut page = harness(1200.0, page(""));
        page.run();
        assert!(!page.state().0.on_media());
        page.get_by_label("Media libraries").click();
        page.run();
        assert!(page.state().0.on_media());
        assert!(page.query_by_label("WordCraft").is_none());
    }

    #[test]
    fn tabs_count_installed_apps_and_jobs_run() {
        let mut page = harness(1200.0, page("NoteCraft"));
        page.run();
        assert!(page.query_by_label("Documents 4").is_some());
        assert!(page.query_by_label("not installed").is_some());
        page.get_by_label("Release slides").click();
        page.run();
        assert_eq!(page.state().1, Some(Ask::Run(Job::Slides)));
        page.get_by_label("Images and design 5").click();
        page.run();
        assert!(page.query_by_label("WordCraft").is_none());
        assert!(page.query_by_label("PhotoCraft").is_some());
    }

    #[test]
    fn a_missing_app_has_no_live_buttons() {
        let mut page = harness(1200.0, page("DeckCraft"));
        page.run();
        page.get_by_label("Release slides").click();
        page.run();
        assert_eq!(page.state().1, None);
    }

    #[test]
    fn cards_fit_the_page_at_every_width() {
        for width in [1400.0, 800.0, 420.0] {
            let mut all = page("");
            all.tab = None;
            let mut page = harness(width, all);
            page.run();
            let over = page.state().2;
            assert!(over <= 1.0, "{over} too wide at {width}");
        }
    }
}
