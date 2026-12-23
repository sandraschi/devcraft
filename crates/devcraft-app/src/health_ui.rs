//! Health of this PC: the warning card on Today and the "This PC" part of the
//! Telemetry page. `devcraft_core::health` reads and judges; this only draws.
//!
//! The check starts a PowerShell that takes two to three seconds, so it runs on
//! a worker thread: once at start and then every half hour.

use craft_biz_ui::skins::{self, SkinPalette};
use craft_biz_ui::widgets;
use devcraft_core::health::{self, DriveRules, Report, Severity, Warning};
use eframe::egui::{self, Color32, RichText};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

const REREAD: Duration = Duration::from_secs(30 * 60);

pub struct HealthBlock {
    root: PathBuf,
    report: Option<Report>,
    rx: Option<Receiver<Report>>,
    started: Option<Instant>,
}

impl HealthBlock {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            report: None,
            rx: None,
            started: None,
        }
    }

    #[cfg(test)]
    pub fn with_report(report: Report) -> Self {
        let mut block = Self::new(Path::new("no-such-workspace"));
        block.report = Some(report);
        block.started = Some(Instant::now());
        block
    }

    /// Check now. A check still running is dropped: it may have read old drive rules.
    pub fn start(&mut self) {
        self.started = Some(Instant::now());
        let (tx, rx) = mpsc::channel();
        let root = self.root.clone();
        std::thread::spawn(move || {
            let _ = tx.send(health::check(&root));
        });
        self.rx = Some(rx);
    }

    /// Start the first check, and a new one every half hour.
    pub fn warm_up(&mut self) {
        if self.started.is_none_or(|at| at.elapsed() > REREAD) {
            self.start();
        }
    }

    /// Pick up a finished check. True while one is still running.
    pub fn poll(&mut self) -> bool {
        match self.rx.as_ref().map(Receiver::try_recv) {
            Some(Ok(report)) => {
                self.report = Some(report);
                self.rx = None;
            }
            Some(Err(TryRecvError::Disconnected)) => self.rx = None,
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        self.rx.is_some()
    }

    fn warnings(&self) -> &[Warning] {
        self.report.as_ref().map_or(&[], |r| &r.warnings)
    }

    /// Number of warnings for the rail badge, and whether one is an error.
    pub fn attention(&self) -> (usize, bool) {
        let warnings = self.warnings();
        let error = warnings.iter().any(|w| w.severity == Severity::Error);
        (warnings.len(), error)
    }

    /// Today: one line per warning, nothing when there is none. True when
    /// Details was clicked.
    pub fn warning(&self, ui: &mut egui::Ui, palette: &SkinPalette) -> bool {
        if self.warnings().is_empty() {
            return false;
        }
        let mut details = false;
        skins::skin_card(ui, palette, |ui| {
            ui.set_min_width(ui.available_width());
            for warning in self.warnings() {
                headline(ui, palette, warning);
            }
            details = ui.button(tla!("PC health details")).clicked();
        });
        ui.add_space(6.0);
        details
    }

    /// The part on the Telemetry page. Returns new drive rules when a drive
    /// button was clicked, as text for `devcraft_setup_set`.
    pub fn ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) -> Option<String> {
        self.warm_up();
        let busy = self.poll();
        if busy {
            ui.ctx().request_repaint_after(Duration::from_millis(300));
        }
        widgets::section(ui, &tla!("This PC"), None);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!busy, egui::Button::new(tla!("Check this PC again")))
                .clicked()
            {
                self.start();
            }
            if busy {
                ui.spinner();
            }
            ui.label(
                RichText::new(tla!(
                    "PATH length, disks, memory and disk errors. Read only: nothing is changed."
                ))
                .color(palette.text_secondary),
            );
        });
        let Some(report) = &self.report else {
            ui.add_space(8.0);
            return None;
        };
        let mut change = None;
        skins::skin_card(ui, palette, |ui| {
            ui.set_min_width(ui.available_width());
            if report.warnings.is_empty() {
                ui.label(RichText::new(tla!("No warnings")).color(palette.text_primary));
            }
            for warning in &report.warnings {
                headline(ui, palette, warning);
                line(ui, palette, &format!("Limit: {}", warning.limit));
                line(ui, palette, &warning.action);
                ui.add_space(4.0);
            }
            for (name, reason) in &report.not_checked {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("Not checked: {name} ({reason})"))
                            .color(palette.accent_warn),
                    )
                    .wrap(),
                );
            }
            path_part(ui, palette, report);
            change = drive_part(ui, palette, report);
        });
        ui.add_space(8.0);
        change.map(|(letter, rule)| self.rules_with(&letter, rule))
    }

    /// Text for `devcraft_setup_set` after one drive's rule changed. The other
    /// rules come from the file, so one written elsewhere is kept.
    fn rules_with(&self, letter: &str, rule: Option<&str>) -> String {
        let mut rules: DriveRules = devcraft_core::setup::load(&self.root).0.health_drives;
        match rule {
            Some(rule) => rules.insert(letter.to_string(), rule.to_string()),
            None => rules.remove(letter),
        };
        health::drive_rules_text(&rules)
    }
}

fn color(palette: &SkinPalette, severity: Severity) -> Color32 {
    match severity {
        Severity::Error => palette.accent_b,
        Severity::Warning => palette.accent_warn,
    }
}

fn headline(ui: &mut egui::Ui, palette: &SkinPalette, warning: &Warning) {
    let tone = color(palette, warning.severity);
    ui.horizontal_wrapped(|ui| {
        skins::status_led(ui, tone);
        ui.label(RichText::new(&warning.title).strong().color(tone));
        ui.label(RichText::new(&warning.measured).color(palette.text_primary));
    });
}

fn line(ui: &mut egui::Ui, palette: &SkinPalette, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).color(palette.text_primary)).wrap());
}

fn path_part(ui: &mut egui::Ui, palette: &SkinPalette, report: &Report) {
    let Some(path) = &report.path else { return };
    line(
        ui,
        palette,
        &format!(
            "PATH: {} of {} characters (machine {}, user {})",
            path.total_chars, path.limit_chars, path.machine_chars, path.user_chars
        ),
    );
    if path.trim.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(format!(
        "PATH entries that do nothing: {}, {} characters",
        path.trim.len(),
        path.trim_chars
    ))
    .id_salt("health_trim")
    .show(ui, |ui| {
        for trim in &path.trim {
            let entry = if trim.entry.is_empty() {
                "(empty)"
            } else {
                &trim.entry
            };
            line(
                ui,
                palette,
                &format!("{}: {entry}  ({})", trim.half, trim.detail),
            );
        }
    });
}

/// Every drive with its free space. Returns the letter and its new rule when a
/// button was clicked; no rule means the default again.
fn drive_part(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    report: &Report,
) -> Option<(String, Option<&'static str>)> {
    let mut change = None;
    egui::CollapsingHeader::new(format!("Drives: {}", report.drives.len()))
        .id_salt("health_drives")
        .default_open(report.drives.iter().any(|d| d.full))
        .show(ui, |ui| {
            for drive in &report.drives {
                ui.horizontal_wrapped(|ui| {
                    let gb = |bytes: u64| bytes as f64 / (1024.0 * 1024.0 * 1024.0);
                    ui.label(
                        RichText::new(format!(
                            "{}: {}  {:.1} GB free of {:.0} GB, {:.1}%  ({})",
                            drive.letter,
                            drive.label,
                            gb(drive.free),
                            gb(drive.total),
                            drive.free_percent,
                            drive.rule
                        ))
                        .color(palette.text_primary),
                    );
                    if drive.rule == "ignore" {
                        if ui.small_button(tla!("Warn again")).clicked() {
                            change = Some((drive.letter.clone(), None));
                        }
                    } else if drive.full
                        && ui
                            .small_button(tla!("Full on purpose"))
                            .on_hover_text(tla!("Stops the warning for this drive."))
                            .clicked()
                    {
                        change = Some((drive.letter.clone(), Some("ignore")));
                    }
                });
            }
        });
    change
}

#[cfg(test)]
mod tests {
    use super::*;
    use devcraft_core::health::{evaluate, DriveFacts, Facts};

    fn block(free: u64, rules: &str) -> HealthBlock {
        let facts = Facts {
            drives: Some(vec![DriveFacts {
                letter: "F".into(),
                label: "Video".into(),
                total: 5_000 << 30,
                free: free << 30,
                partition: Some(true),
            }]),
            ..Default::default()
        };
        let rules = health::parse_drive_rules(rules).unwrap();
        HealthBlock::with_report(evaluate(&facts, &rules, &|_| true))
    }

    /// Every text painted by `draw`.
    fn painted(mut draw: impl FnMut(&mut egui::Ui, &SkinPalette)) -> String {
        let ctx = egui::Context::default();
        let palette = skins::SkinState::load("devcraft").palette();
        let mut text = String::new();
        // The second frame has the sizes the folding headers need.
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| draw(ui, &palette));
            out.textures_delta.clear();
            text.clear();
            for clipped in out.shapes {
                if let egui::Shape::Text(shape) = clipped.shape {
                    text.push_str(shape.galley.text());
                    text.push('\n');
                }
            }
        }
        text
    }

    #[test]
    fn today_shows_a_full_disk_and_stays_empty_without_warnings() {
        let full = block(0, "");
        let text = painted(|ui, palette| {
            full.warning(ui, palette);
        });
        assert!(text.contains("Disk F: (Video) is nearly full"), "{text}");
        assert!(text.contains("0.0 GB free"), "{text}");
        assert_eq!(full.attention(), (1, true));

        for calm in [block(900, ""), block(0, "F=ignore")] {
            let text = painted(|ui, palette| {
                calm.warning(ui, palette);
            });
            assert_eq!(text, "");
            assert_eq!(calm.attention(), (0, false));
        }
    }

    #[test]
    fn the_page_shows_limit_action_and_what_was_not_checked() {
        let mut full = block(0, "");
        let text = painted(|ui, palette| {
            full.ui(ui, palette);
        });
        assert!(text.contains("Limit: under 5%"), "{text}");
        assert!(text.contains("F=ignore"), "{text}");
        assert!(text.contains("Not checked: memory"), "{text}");
        assert!(text.contains("Full on purpose"), "{text}");

        let mut ignored = block(0, "F=ignore");
        let text = painted(|ui, palette| {
            ignored.ui(ui, palette);
        });
        assert!(text.contains("Warn again"), "{text}");
    }

    #[test]
    fn changing_one_drive_keeps_the_other_rules() {
        let root = std::env::temp_dir().join(format!("devcraft-health-ui-{}", std::process::id()));
        let setup = devcraft_core::setup::Setup {
            health_drives: health::parse_drive_rules("K=ignore, F=ignore").unwrap(),
            ..Default::default()
        };
        devcraft_core::setup::save(&root, &setup).unwrap();
        let block = HealthBlock::new(&root);
        assert_eq!(
            block.rules_with("E", Some("ignore")),
            "E=ignore, F=ignore, K=ignore"
        );
        assert_eq!(block.rules_with("F", None), "K=ignore");
        let _ = std::fs::remove_dir_all(&root);
    }
}
