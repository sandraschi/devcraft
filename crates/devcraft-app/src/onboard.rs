//! First-run onboarding wizard: repos root, gh account, functionality.
//!
//! Shown when `{workspace}/.devcraft/setup.json` does not exist yet. Step 1
//! confirms the workspace root, step 2 validates the GitHub handle against
//! `gh auth`, step 3 ticks scan flags and timetables. Finish saves through
//! the same `devcraft_setup_set` tool the CLI and MCP use. Skipping only
//! dismisses the wizard for this session; it returns next launch until the
//! setup file exists.

use devcraft_core::{cockpit::Cockpit, setup};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardStep {
    Root,
    Gh,
    Profile,
    Features,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnboardAction {
    None,
    Finished,
    Skipped,
}

const KNOWN_HARNESSES: &[(&str, &str)] = &[
    ("claude", "Claude"),
    ("cursor", "Cursor"),
    ("antigravity", "Antigravity"),
    ("opencode", "OpenCode"),
    ("hermes", "Hermes Agent"),
];

const TIER_CHOICES: &[&str] = &["None", "Free", "Pro", "Max", "API", "Local", "Active"];

/// Editable copy of the setup answers, shared by the wizard and the Setup
/// settings card.
#[derive(Debug, Clone)]
pub struct SetupDraft {
    pub gh_account: String,
    pub gh_ok: bool,
    pub scans: setup::ScanFlags,
    pub sched_digest_mins: String,
    pub sched_html_mins: String,
    pub staleness_hours: String,
    pub ci_watch: String,
    pub repo_roots: String,
    pub machine_label: String,
    pub gpu_model: String,
    pub cloud_budget_usd: String,
    pub locale_city: String,
    pub ide_tiers: std::collections::BTreeMap<String, String>,
    pub note: String,
}

impl SetupDraft {
    pub fn from_setup(setup: &setup::Setup) -> Self {
        Self {
            gh_account: setup.gh_account.clone(),
            gh_ok: !setup.gh_account.is_empty(),
            scans: setup.scans.clone(),
            sched_digest_mins: setup.sched_digest_mins.to_string(),
            sched_html_mins: setup.sched_html_mins.to_string(),
            staleness_hours: setup.staleness_hours.to_string(),
            ci_watch: setup.ci_watch.join(", "),
            repo_roots: setup.profile.repo_roots.join(", "),
            machine_label: setup.profile.machine_label.clone(),
            gpu_model: setup.profile.gpu_model.clone(),
            cloud_budget_usd: setup.profile.cloud_budget_usd.to_string(),
            locale_city: setup.profile.locale_city.clone(),
            ide_tiers: setup.profile.ide_tiers.clone(),
            note: String::new(),
        }
    }

    pub fn numbers_ok(&self) -> bool {
        self.sched_digest_mins
            .trim()
            .parse::<u64>()
            .and_then(|_| self.sched_html_mins.trim().parse::<u64>())
            .and_then(|_| self.staleness_hours.trim().parse::<u64>())
            .and_then(|_| self.cloud_budget_usd.trim().parse::<u64>())
            .is_ok()
    }

    /// Digest refresh interval in minutes (0 = off). Only meaningful after
    /// `numbers_ok` passed.
    pub fn sched_mins(&self) -> u64 {
        self.sched_digest_mins.trim().parse::<u64>().unwrap_or(0)
    }

    pub fn to_args(&self) -> Value {
        let num = |s: &str| s.trim().parse::<u64>().unwrap_or(0);
        json!({
            "gh_account": self.gh_account.trim(),
            "scan_git": self.scans.git,
            "scan_digest": self.scans.digest,
            "scan_docker": self.scans.docker,
            "scan_upstream": self.scans.upstream,
            "scan_ports": self.scans.ports,
            "scan_telemetry": self.scans.telemetry,
            "scan_adn": self.scans.adn,
            "sched_digest_mins": num(&self.sched_digest_mins),
            "sched_html_mins": num(&self.sched_html_mins),
            "staleness_hours": num(&self.staleness_hours),
            "ci_watch": self.ci_watch.trim(),
            "repo_roots": self.repo_roots.trim(),
            "machine_label": self.machine_label.trim(),
            "gpu_model": self.gpu_model.trim(),
            "cloud_budget_usd": num(&self.cloud_budget_usd),
            "locale_city": self.locale_city.trim(),
            "ide_tiers": self.ide_tiers,
        })
    }
}

pub struct OnboardState {
    pub active: bool,
    pub step: OnboardStep,
    pub root_input: String,
    pub root_ok: bool,
    pub root_note: String,
    pub draft: SetupDraft,
}

impl OnboardState {
    pub fn should_show(root: &std::path::Path) -> bool {
        !setup::load(root).1
    }

    pub fn new(root: &std::path::Path, detected_root: &str) -> Self {
        let (setup, _) = setup::load(root);
        Self {
            active: Self::should_show(root),
            step: OnboardStep::Root,
            root_input: detected_root.to_string(),
            root_ok: false,
            root_note: String::new(),
            draft: SetupDraft::from_setup(&setup),
        }
    }

    pub fn back(&mut self) {
        self.step = match self.step {
            OnboardStep::Root => OnboardStep::Root,
            OnboardStep::Gh => OnboardStep::Root,
            OnboardStep::Profile => OnboardStep::Gh,
            OnboardStep::Features => OnboardStep::Profile,
        };
    }

    /// Advance; true when the step changed. Each step only advances when its
    /// answer validates, so the wizard can never save a broken setup.
    pub fn try_next(&mut self) -> bool {
        match self.step {
            OnboardStep::Root if self.root_ok => {
                self.step = OnboardStep::Gh;
                true
            }
            OnboardStep::Gh if self.draft.gh_ok => {
                self.step = OnboardStep::Profile;
                true
            }
            OnboardStep::Profile if self.draft.numbers_ok() => {
                self.step = OnboardStep::Features;
                true
            }
            _ => false,
        }
    }

    pub fn draw(&mut self, ctx: &egui::Context, pit: &mut Cockpit) -> OnboardAction {
        let mut action = OnboardAction::None;
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::unique("devcraft_onboard_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(rect, 0.0, egui::Color32::from_black_alpha(175));
            });
        egui::Window::new("First-time setup")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .fixed_size(egui::Vec2::new(720.0, 520.0))
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    let title = match self.step {
                        OnboardStep::Root => "1 of 4 - Where are your repos?",
                        OnboardStep::Gh => "2 of 4 - GitHub account (optional)",
                        OnboardStep::Profile => "3 of 4 - Machine, IDEs, harnesses & locale",
                        OnboardStep::Features => "4 of 4 - What should DevCraft run?",
                    };
                    ui.label(egui::RichText::new(title).size(20.0).strong());
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical()
                        .max_height(390.0)
                        .show(ui, |ui| match self.step {
                            OnboardStep::Root => {
                                let current = devcraft_core::clean_display_path(&pit.root);
                                self.draw_root(ui, &current);
                            }
                            OnboardStep::Gh => self.draw_gh(ui),
                            OnboardStep::Profile => Self::draw_profile(ui, &mut self.draft),
                            OnboardStep::Features => {
                                if Self::draw_features(ui, pit, &mut self.draft) {
                                    action = OnboardAction::Finished;
                                }
                            }
                        });
                    ui.add_space(10.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if self.step != OnboardStep::Root && ui.button(tla!("< Back")).clicked() {
                            self.back();
                        }
                        if self.step != OnboardStep::Features
                            && ui.button(tla!("Next >")).clicked()
                            && self.try_next()
                        {
                            // stepped
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(tla!("Skip for now")).clicked() {
                                action = OnboardAction::Skipped;
                            }
                        });
                    });
                });
            });
        action
    }

    fn draw_root(&mut self, ui: &mut egui::Ui, current_root: &str) {
        ui.label(tla!(
            "Your primary repositories folder (any directory with git checkouts)."
        ));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut self.root_input);
            if ui.button(tla!("Detect")).clicked() {
                self.root_input =
                    devcraft_core::clean_display_path(&devcraft_core::resolve_workspace_root());
                self.root_ok = false;
                self.root_note.clear();
            }
            if ui.button(tla!("Validate")).clicked() {
                match setup::validate_root(&self.root_input) {
                    Ok(path) => {
                        self.root_ok = true;
                        let here = devcraft_core::clean_display_path(&path);
                        let fleet = if setup::has_fleet_docs(&path) {
                            " (fleet docs detected)"
                        } else {
                            " (standalone workspace)"
                        };
                        self.root_note = if here == current_root {
                            format!("Root looks good{fleet}.")
                        } else {
                            format!(
                                "Valid{fleet}, but this setup saves here. Restart with DEVCRAFT_ROOT set to use that one."
                            )
                        };
                    }
                    Err(e) => {
                        self.root_ok = false;
                        self.root_note = e;
                    }
                }
            }
        });
        ui.add_space(6.0);
        ui.label(tla!("Extra repo folders (optional, comma-separated):"));
        ui.text_edit_singleline(&mut self.draft.repo_roots);
        if !self.root_note.is_empty() {
            ui.label(self.root_note.clone());
        }
    }

    fn draw_gh(&mut self, ui: &mut egui::Ui) {
        ui.label(tla!(
            "Used for live GitHub data and validated against gh auth. Optional for offline/local use."
        ));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut self.draft.gh_account);
            if ui.button(tla!("Use my gh login")).clicked() {
                match setup::current_gh_user() {
                    Ok(login) => {
                        self.draft.gh_account = login;
                        self.draft.gh_ok = true;
                        self.draft.note = "Took the gh login.".into();
                    }
                    Err(e) => {
                        self.draft.gh_ok = false;
                        self.draft.note = e;
                    }
                }
            }
            if ui.button(tla!("Validate")).clicked() {
                match setup::validate_gh(&self.draft.gh_account) {
                    Ok(login) => {
                        self.draft.gh_account = login;
                        self.draft.gh_ok = true;
                        self.draft.note = "Handle matches gh auth.".into();
                    }
                    Err(e) => {
                        self.draft.gh_ok = false;
                        self.draft.note = e;
                    }
                }
            }
            if ui.button(tla!("Continue without GitHub")).clicked() {
                self.draft.gh_account.clear();
                self.draft.gh_ok = true;
                self.draft.note = "Continuing in local-only mode (no GitHub handle).".into();
            }
        });
        if !self.draft.note.is_empty() {
            ui.label(self.draft.note.clone());
        }
    }

    /// Shared environment, hardware, IDE tier, and locale editor.
    pub fn draw_profile(ui: &mut egui::Ui, draft: &mut SetupDraft) {
        ui.label(tla!(
            "Describe your machine, local GPU, cloud token budget, IDEs/harnesses, and city."
        ));
        ui.add_space(6.0);
        egui::Grid::new("devcraft_profile_grid")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label(tla!("Extra repo folders"));
                ui.text_edit_singleline(&mut draft.repo_roots);
                ui.end_row();

                ui.label(tla!("Machine label"));
                ui.text_edit_singleline(&mut draft.machine_label);
                ui.end_row();

                ui.label(tla!("Local GPU / VRAM"));
                ui.text_edit_singleline(&mut draft.gpu_model);
                ui.end_row();

                ui.label(tla!("Cloud budget (USD/mo, 0=unset)"));
                ui.text_edit_singleline(&mut draft.cloud_budget_usd);
                ui.end_row();

                ui.label(tla!("City / Locale (e.g. Paris, Vienna)"));
                ui.text_edit_singleline(&mut draft.locale_city);
                ui.end_row();
            });
        ui.add_space(8.0);
        ui.label(egui::RichText::new(tla!("IDEs & agent harnesses")).strong());
        egui::Grid::new("devcraft_tiers_grid")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                for &(key, label) in KNOWN_HARNESSES {
                    ui.label(label);
                    let current = draft
                        .ide_tiers
                        .get(key)
                        .cloned()
                        .unwrap_or_else(|| "None".into());
                    let mut chosen = current.clone();
                    egui::ComboBox::from_id_salt(("onboard-tier", key))
                        .selected_text(&chosen)
                        .show_ui(ui, |ui| {
                            for &tier in TIER_CHOICES {
                                ui.selectable_value(&mut chosen, tier.to_string(), tier);
                            }
                        });
                    if chosen != current {
                        if chosen == "None" {
                            draft.ide_tiers.remove(key);
                        } else {
                            draft.ide_tiers.insert(key.to_string(), chosen);
                        }
                    }
                    ui.end_row();
                }
            });
    }

    /// Shared features editor used by the wizard and the Setup settings card.
    /// Returns true when the caller should save (wizard Finish button).
    pub fn draw_features(ui: &mut egui::Ui, pit: &mut Cockpit, draft: &mut SetupDraft) -> bool {
        let mut save = false;
        ui.label(tla!(
            "Scans and probes. Unchecked items stay off everywhere."
        ));
        for (label, flag) in [
            ("Git status scan", &mut draft.scans.git),
            ("Digest watch", &mut draft.scans.digest),
            ("Docker probe", &mut draft.scans.docker),
            ("Upstream scan", &mut draft.scans.upstream),
            ("Port audit", &mut draft.scans.ports),
            ("Telemetry stack", &mut draft.scans.telemetry),
            ("Memory daemon probe", &mut draft.scans.adn),
        ] {
            ui.checkbox(flag, label);
        }
        ui.add_space(6.0);
        ui.label(tla!(
            "Timetables in minutes (0 = off). Written as real scheduled tasks."
        ));
        ui.horizontal_wrapped(|ui| {
            ui.label(tla!("Digest refresh"));
            ui.text_edit_singleline(&mut draft.sched_digest_mins);
            ui.label(tla!("HTML reports"));
            ui.text_edit_singleline(&mut draft.sched_html_mins);
            ui.label(tla!("Stale after (h)"));
            ui.text_edit_singleline(&mut draft.staleness_hours);
        });
        ui.horizontal(|ui| {
            ui.label(tla!("CI watch"));
            ui.text_edit_singleline(&mut draft.ci_watch);
        });
        ui.label("CI watch: comma-separated owner/repo (optional, e.g. owner/app, owner/lib).");
        if !draft.numbers_ok() {
            ui.label(tla!("Timetables and stale hours must be whole numbers."));
        }
        ui.add_space(4.0);
        if ui.button(tla!("Save as scheduled setup")).clicked() && draft.numbers_ok() {
            match pit.call("devcraft_setup_set", &draft.to_args()) {
                Ok(_) => save = true,
                Err(e) => draft.note = e,
            }
        }
        if !draft.note.is_empty() {
            ui.label(draft.note.clone());
        }
        save
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("devcraft-onboard-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn wizard_shows_until_setup_exists() {
        let root = temp_root("show");
        assert!(OnboardState::should_show(&root));
        let setup = setup::Setup::default();
        setup::save(&root, &setup).unwrap();
        assert!(!OnboardState::should_show(&root));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn steps_advance_only_when_valid() {
        let root = temp_root("steps");
        let mut state = OnboardState::new(&root, "C:\\fleet");
        assert!(!state.try_next());
        state.root_ok = true;
        assert!(state.try_next());
        assert_eq!(state.step, OnboardStep::Gh);
        assert!(!state.try_next());
        state.draft.gh_ok = true;
        assert!(state.try_next());
        assert_eq!(state.step, OnboardStep::Profile);
        assert!(state.try_next());
        assert_eq!(state.step, OnboardStep::Features);
        state.back();
        assert_eq!(state.step, OnboardStep::Profile);
        state.back();
        assert_eq!(state.step, OnboardStep::Gh);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn draft_numbers_gate_the_save() {
        let root = temp_root("draft");
        let mut state = OnboardState::new(&root, "C:\\fleet");
        assert!(state.draft.numbers_ok());
        state.draft.sched_digest_mins = "soon".into();
        assert!(!state.draft.numbers_ok());
        let args = state.draft.to_args();
        assert_eq!(args["scan_git"], Value::Bool(true));
        let _ = std::fs::remove_dir_all(&root);
    }
}
