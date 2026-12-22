//! Export card on the Reports page: a PDF manual of one checkout and a fleet
//! spreadsheet, made by the installed WordCraft, PdfCraft and GridCraft.

use craft_biz_ui::skins::{self, SkinPalette};
use devcraft_core::{
    cockpit::Cockpit,
    convert_jobs, craft_jobs,
    export::{self, Tools},
};
use eframe::egui::{self, RichText};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    Manual,
    Fleet,
    Slides,
    Screenshots,
    ExeReport,
    PdfCheck,
    ReleaseSheet,
    Diagrams,
    SvgPng,
    Avif,
    Video,
    Gif,
    TitleClip,
    Audio,
    CadPdf,
    Stl,
    ModelPreview,
    Mail,
}

impl Job {
    /// Its name in `craft_jobs`.
    pub fn kind(self) -> &'static str {
        match self {
            Job::Manual => "manual",
            Job::Fleet => "fleet",
            Job::Slides => "slides",
            Job::Screenshots => "screenshots",
            Job::ExeReport => "exe-report",
            Job::PdfCheck => "pdf-check",
            Job::ReleaseSheet => "release-sheet",
            Job::Diagrams => "diagrams",
            Job::SvgPng => "svg-png",
            Job::Avif => "avif",
            Job::Video => "video",
            Job::Gif => "gif",
            Job::TitleClip => "title-clip",
            Job::Audio => "audio",
            Job::CadPdf => "cad-pdf",
            Job::Stl => "stl",
            Job::ModelPreview => "model-preview",
            Job::Mail => "mail",
        }
    }

    pub fn label(self) -> String {
        match self {
            Job::Manual => tla!("PDF manual"),
            Job::Fleet => tla!("Fleet spreadsheet"),
            Job::Slides => tla!("Release slides"),
            Job::Screenshots => tla!("Smaller screenshots"),
            Job::ExeReport => tla!("Report on the exe"),
            Job::PdfCheck => tla!("Check the PDFs"),
            Job::ReleaseSheet => tla!("Release sheet"),
            Job::Diagrams => tla!("Diagrams as SVG"),
            Job::SvgPng => tla!("SVGs as PNG"),
            Job::Avif => tla!("Screenshots as AVIF"),
            Job::Video => tla!("Screenshot video"),
            Job::Gif => tla!("Screenshot GIF"),
            Job::TitleClip => tla!("Title clip"),
            Job::Audio => tla!("Sounds as FLAC"),
            Job::CadPdf => tla!("Drawings as PDF"),
            Job::Stl => tla!("STEP as STL"),
            Job::ModelPreview => tla!("3D model pictures"),
            Job::Mail => tla!("Release mail draft"),
        }
    }

    pub fn hint(self) -> String {
        match self {
            Job::Manual => tla!("README, INSTALL and HELP as one PDF."),
            Job::Fleet => tla!("One line per checkout: git state, CI, claims, version."),
            Job::Slides => tla!("The newest release in CHANGELOG.md, one slide per entry."),
            Job::Screenshots => tla!("Copies of docs/screenshots at 1200 pixels wide."),
            Job::ExeReport => tla!("Craft Anything's first look at the release build."),
            Job::PdfCheck => tla!("Opens every page of the checkout's PDFs and lists what fails."),
            Job::ReleaseSheet => tla!("The newest release as an A4 PDF with the first screenshot."),
            Job::Diagrams => {
                tla!("Mermaid flowcharts in the Markdown files. Other kinds are listed.")
            }
            Job::SvgPng => tla!("Every SVG at 1024 pixels wide, up to 100 files."),
            Job::Avif => tla!("Small copies of docs/screenshots for web pages."),
            Job::Video => tla!("The first 12 docs/screenshots PNGs, four seconds each, MP4."),
            Job::Gif => tla!("The first 12 docs/screenshots PNGs, two seconds each."),
            Job::TitleClip => tla!("Name and newest release as a four second MP4."),
            Job::Audio => tla!("Every sound file, peak levelled, 16 bit, up to 100 files."),
            Job::CadPdf => tla!("Every DXF and DWG drawing, up to 100 files."),
            Job::Stl => tla!("Every STEP model as a mesh for printing."),
            Job::ModelPreview => tla!("A picture of every GLB, OBJ, FBX and STL, up to 100 files."),
            Job::Mail => tla!("The newest release as an .eml file. Nothing is sent."),
        }
    }
}

#[derive(Default)]
pub struct ExportCard {
    repo: String,
    rx: Option<Receiver<Result<PathBuf, String>>>,
    last: Option<Result<PathBuf, String>>,
    /// The last job left files out and listed them.
    partly: bool,
}

impl ExportCard {
    fn start(&mut self, job: impl FnOnce() -> Result<PathBuf, String> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
        self.last = None;
        self.rx = Some(rx);
    }

    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }

    pub fn start_manual(&mut self, root: &Path, repo: &str) {
        let (root, repo) = (root.to_path_buf(), repo.to_string());
        self.start(move || craft_jobs::run(Job::Manual.kind(), &root, &repo));
    }

    pub fn can_run(&self, job: Job, pit: &Cockpit) -> bool {
        // Both need the fleet scan: the repo comes from it.
        !self.busy() && !pit.repos().is_empty() && (job == Job::Fleet || !self.repo.is_empty())
    }

    /// Run one job on the picked checkout.
    pub fn run(&mut self, job: Job, pit: &Cockpit) {
        let (root, repo) = (pit.root.clone(), self.repo.clone());
        match job {
            Job::Fleet => {
                let csv = export::fleet_csv(pit.repos(), pit.crafts(), &pit.ci_failing());
                self.start(move || export::fleet_sheet(&root, &csv, &Tools::discover()));
            }
            job => self.start(move || craft_jobs::run(job.kind(), &root, &repo)),
        }
    }

    /// The checkout the jobs work on.
    pub fn picker(&mut self, ui: &mut egui::Ui, pit: &Cockpit) {
        if self.repo.is_empty() {
            self.repo = pit
                .repos()
                .iter()
                .find(|r| r.name == "devcraft")
                .or(pit.repos().first())
                .map(|r| r.name.clone())
                .unwrap_or_default();
        }
        egui::ComboBox::from_id_salt("export-repo")
            .selected_text(&self.repo)
            .show_ui(ui, |ui| {
                for repo in pit.repos() {
                    ui.selectable_value(&mut self.repo, repo.name.clone(), &repo.name);
                }
            });
    }

    /// Take a finished export and show how it went. Returns a file to open.
    pub fn status(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) -> Option<PathBuf> {
        match self.rx.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(result)) => {
                self.partly = result
                    .as_ref()
                    .is_ok_and(|made| made.join(convert_jobs::FAILED).is_file());
                self.last = Some(result);
                self.rx = None;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.last = Some(Err("the export stopped without an answer".into()));
                self.rx = None;
            }
            Some(Err(TryRecvError::Empty)) => ui
                .ctx()
                .request_repaint_after(std::time::Duration::from_millis(200)),
            None => {}
        }
        let mut open = None;
        if self.rx.is_some() {
            ui.spinner();
        }
        match &self.last {
            Some(Ok(path)) => {
                ui.horizontal_wrapped(|ui| {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    ui.label(RichText::new(name).color(palette.accent_ok));
                    if ui.button(tla!("Open file")).clicked() {
                        open = Some(path.clone());
                    }
                    if self.partly {
                        let note =
                            tla!("Some did not convert, see not-converted.txt in the folder.");
                        ui.label(RichText::new(note).color(palette.accent_warn));
                    }
                });
            }
            Some(Err(error)) => {
                ui.add(egui::Label::new(RichText::new(error).color(palette.accent_warn)).wrap());
            }
            None => {}
        }
        open
    }

    /// Draw the card. Returns a finished file the user asked to open.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        palette: &SkinPalette,
        pit: &Cockpit,
    ) -> Option<PathBuf> {
        let mut open = None;
        skins::skin_card(ui, palette, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(tla!("Export"))
                    .strong()
                    .color(palette.text_primary),
            );
            ui.horizontal_wrapped(|ui| {
                self.picker(ui, pit);
                for job in [Job::Manual, Job::Fleet] {
                    if ui
                        .add_enabled(self.can_run(job, pit), egui::Button::new(job.label()))
                        .on_hover_text(job.hint())
                        .clicked()
                    {
                        self.run(job, pit);
                    }
                }
            });
            open = self.status(ui, palette);
        });
        open
    }
}
