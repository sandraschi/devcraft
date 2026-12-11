//! Services page: NSSM-managed Windows services. List, test, start, stop,
//! restart, create, edit and remove. Reading needs no administrator; every
//! change shows one UAC prompt on this desktop.

use craft_biz_ui::skins::{self, SkinPalette};
use craft_biz_ui::widgets;
use devcraft_core::nssm::{self, ActionOutcome, Control, Health, NssmService, Verdict};
use eframe::egui::{self, RichText};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};

#[derive(Default, Clone)]
struct Form {
    /// Empty when creating; the service being edited otherwise.
    editing: Option<NssmService>,
    name: String,
    application: String,
    parameters: String,
    directory: String,
    display_name: String,
    description: String,
    start_mode: String,
    stdout: String,
    stderr: String,
    env_text: String,
    /// The environment box is only written when this is ticked, so masked
    /// secrets are never saved back as `***`.
    edit_env: bool,
    restart: bool,
    error: String,
}

impl Form {
    fn new_service() -> Self {
        Self {
            start_mode: "auto".into(),
            ..Self::default()
        }
    }

    fn edit(svc: &NssmService) -> Self {
        Self {
            editing: Some(svc.clone()),
            name: svc.name.clone(),
            application: svc.application.clone(),
            parameters: svc.parameters.clone(),
            directory: svc.directory.clone(),
            display_name: svc.display_name.clone(),
            description: svc.description.clone(),
            start_mode: svc.start_mode.to_ascii_lowercase(),
            stdout: svc.stdout.clone(),
            stderr: svc.stderr.clone(),
            env_text: nssm::masked_env(&svc.env_extra).join("\n"),
            edit_env: false,
            restart: svc.is_running(),
            error: String::new(),
        }
    }

    fn env_lines(&self) -> Vec<String> {
        self.env_text
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect()
    }

    fn spec(&self) -> nssm::ServiceSpec {
        nssm::ServiceSpec {
            name: self.name.trim().to_string(),
            application: self.application.trim().to_string(),
            parameters: self.parameters.trim().to_string(),
            directory: self.directory.trim().to_string(),
            display_name: self.display_name.trim().to_string(),
            description: self.description.trim().to_string(),
            start_mode: self.start_mode.clone(),
            stdout: self.stdout.trim().to_string(),
            stderr: self.stderr.trim().to_string(),
            env_extra: self.env_lines(),
        }
    }

    fn edit_request(&self) -> nssm::ServiceEdit {
        let spec = self.spec();
        nssm::ServiceEdit {
            name: spec.name,
            application: Some(spec.application),
            parameters: Some(spec.parameters),
            directory: Some(spec.directory),
            display_name: Some(spec.display_name),
            description: Some(spec.description),
            start_mode: Some(spec.start_mode),
            stdout: Some(spec.stdout),
            stderr: Some(spec.stderr),
            env_extra: self.edit_env.then_some(spec.env_extra),
        }
    }
}

enum Job {
    Install(nssm::ServiceSpec),
    Edit(nssm::ServiceEdit, bool),
    Remove(String),
    Control(String, Control),
}

impl Job {
    fn label(&self) -> String {
        match self {
            Self::Install(spec) => format!("Creating {}", spec.name),
            Self::Edit(edit, _) => format!("Saving {}", edit.name),
            Self::Remove(name) => format!("Removing {name}"),
            Self::Control(name, action) => format!("{action:?} {name}"),
        }
    }

    fn run(self) -> Result<ActionOutcome, String> {
        match self {
            Self::Install(spec) => nssm::install(&spec),
            Self::Edit(edit, restart) => nssm::edit(&edit, restart),
            Self::Remove(name) => nssm::remove(&name),
            Self::Control(name, action) => nssm::control(&name, action, true),
        }
    }
}

#[derive(Default)]
pub struct ServicesPage {
    list: Vec<NssmService>,
    list_rx: Option<Receiver<Result<Vec<NssmService>, String>>>,
    asked: bool,
    note: String,
    filter: String,
    selected: Option<String>,
    health: HashMap<String, Health>,
    health_rx: Option<Receiver<Vec<Health>>>,
    action_rx: Option<Receiver<Result<ActionOutcome, String>>>,
    busy: String,
    last: Option<ActionOutcome>,
    form: Option<Form>,
    remove_confirm: String,
}

impl ServicesPage {
    /// A page that already holds a list, for tests.
    #[cfg(test)]
    pub fn with_list(list: Vec<NssmService>, selected: &str, editing: bool) -> Self {
        let form = list
            .iter()
            .find(|s| s.name == selected)
            .filter(|_| editing)
            .map(Form::edit);
        Self {
            list,
            asked: true,
            selected: Some(selected.to_string()),
            form,
            ..Self::default()
        }
    }

    fn reload(&mut self) {
        if self.list_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(nssm::list());
        });
        self.list_rx = Some(rx);
        self.asked = true;
    }

    fn test(&mut self, services: Vec<NssmService>) {
        if self.health_rx.is_some() || services.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(services.iter().map(nssm::health).collect());
        });
        self.health_rx = Some(rx);
    }

    fn start(&mut self, job: Job) {
        if self.action_rx.is_some() {
            return;
        }
        self.busy = format!(
            "{}: confirm the UAC prompt on this desktop if one appears.",
            job.label()
        );
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(job.run());
        });
        self.action_rx = Some(rx);
    }

    /// Collect finished background work. Returns true while something runs.
    pub fn poll(&mut self) -> bool {
        if let Some(rx) = &self.list_rx {
            match rx.try_recv() {
                Ok(Ok(list)) => {
                    self.note = format!("{} NSSM services", list.len());
                    self.list = list;
                    self.list_rx = None;
                }
                Ok(Err(e)) => {
                    self.note = e;
                    self.list_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.list_rx = None,
            }
        }
        if let Some(rx) = &self.health_rx {
            match rx.try_recv() {
                Ok(found) => {
                    for h in found {
                        self.health.insert(h.name.clone(), h);
                    }
                    self.health_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.health_rx = None,
            }
        }
        if let Some(rx) = &self.action_rx {
            match rx.try_recv() {
                Ok(result) => {
                    self.action_rx = None;
                    self.busy.clear();
                    match result {
                        Ok(done) => {
                            if done.ok {
                                self.form = None;
                                if done.action == "remove" {
                                    self.selected = None;
                                }
                            }
                            self.health.remove(&done.name);
                            self.last = Some(done);
                        }
                        Err(e) => {
                            self.last = None;
                            if let Some(form) = &mut self.form {
                                form.error = e.clone();
                            }
                            self.busy = e;
                        }
                    }
                    self.reload();
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.action_rx = None;
                    self.busy = "the action stopped without an answer".into();
                }
            }
        }
        self.list_rx.is_some() || self.health_rx.is_some() || self.action_rx.is_some()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        if !self.asked {
            self.reload();
        }
        if self.poll() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(300));
        }
        widgets::section(ui, &tla!("NSSM services"), Some(self.list.len()));
        ui.horizontal_wrapped(|ui| {
            if widgets::primary(ui, &tla!("Reload")).clicked() {
                self.reload();
            }
            if ui.button(tla!("Test all")).clicked() {
                self.test(self.list.clone());
            }
            if ui.button(tla!("New service")).clicked() {
                self.form = Some(Form::new_service());
            }
            ui.label(tla!("Filter"));
            ui.add(egui::TextEdit::singleline(&mut self.filter).desired_width(140.0));
        });
        let mut status = Vec::new();
        if self.list_rx.is_some() {
            status.push(tla!("Reading services"));
        }
        if self.health_rx.is_some() {
            status.push(tla!("Testing"));
        }
        if !self.note.is_empty() {
            status.push(self.note.clone());
        }
        if !status.is_empty() {
            ui.label(RichText::new(status.join(" | ")).color(palette.text_secondary));
        }
        if !self.busy.is_empty() {
            ui.label(
                RichText::new(&self.busy)
                    .strong()
                    .color(palette.accent_warn),
            );
        }
        if let Some(done) = &self.last {
            let tone = if done.ok {
                palette.accent_ok
            } else {
                palette.accent_b
            };
            let text = format!(
                "{} {}: {}{}{}",
                done.action,
                done.name,
                if done.ok { "done" } else { "failed" },
                if done.state_after.is_empty() {
                    String::new()
                } else {
                    format!(", now {}", done.state_after)
                },
                if done.elevated { " (elevated)" } else { "" }
            );
            ui.label(RichText::new(text).color(tone));
            for line in done.log.iter().filter(|l| !l.is_empty()).take(8) {
                ui.label(
                    RichText::new(line)
                        .monospace()
                        .size(11.5)
                        .color(palette.text_secondary),
                );
            }
        }
        ui.add_space(4.0);

        if self.form.is_some() {
            self.form_card(ui, palette);
            ui.add_space(6.0);
        }

        let filter = self.filter.trim().to_lowercase();
        let shown: Vec<NssmService> = self
            .list
            .iter()
            .filter(|s| filter.is_empty() || s.name.to_lowercase().contains(&filter))
            .cloned()
            .collect();
        if shown.is_empty() && self.list_rx.is_none() {
            ui.label(
                RichText::new(tla!("No NSSM services to show.")).color(palette.text_secondary),
            );
        }
        for svc in &shown {
            self.row(ui, palette, svc);
            if self.selected.as_deref() == Some(svc.name.as_str()) {
                self.detail(ui, palette, svc);
            }
        }
    }

    fn verdict_color(
        palette: &SkinPalette,
        verdict: Option<Verdict>,
        svc: &NssmService,
    ) -> egui::Color32 {
        match verdict {
            Some(Verdict::Healthy) => palette.accent_ok,
            Some(Verdict::Degraded) => palette.accent_warn,
            Some(Verdict::Down) => palette.accent_b,
            Some(Verdict::Disabled) => palette.text_secondary,
            None if svc.is_running() => palette.accent_ok,
            None if svc.start_mode.eq_ignore_ascii_case("disabled") => palette.text_secondary,
            None => palette.accent_b,
        }
    }

    fn row(&mut self, ui: &mut egui::Ui, palette: &SkinPalette, svc: &NssmService) {
        let verdict = self.health.get(&svc.name).map(|h| h.verdict);
        let selected = self.selected.as_deref() == Some(svc.name.as_str());
        ui.horizontal_wrapped(|ui| {
            skins::status_led(ui, Self::verdict_color(palette, verdict, svc));
            if ui
                .selectable_label(selected, RichText::new(&svc.name).strong())
                .clicked()
            {
                self.selected = if selected {
                    None
                } else {
                    Some(svc.name.clone())
                };
                self.remove_confirm.clear();
            }
            ui.label(RichText::new(&svc.state).color(palette.text_primary));
            ui.label(RichText::new(&svc.start_mode).color(palette.text_secondary));
            let ports: Vec<String> = svc.listening.iter().map(u16::to_string).collect();
            if !ports.is_empty() {
                ui.label(RichText::new(format!(":{}", ports.join(" :"))).monospace());
            }
            if let Some(v) = verdict {
                ui.label(
                    RichText::new(format!("{v:?}").to_lowercase()).color(palette.text_secondary),
                );
            }
        });
    }

    fn detail(&mut self, ui: &mut egui::Ui, palette: &SkinPalette, svc: &NssmService) {
        skins::skin_card(ui, palette, |ui| {
            ui.set_min_width(ui.available_width());
            let busy = self.action_rx.is_some();
            ui.horizontal_wrapped(|ui| {
                if widgets::primary(ui, "Test").clicked() {
                    self.test(vec![svc.clone()]);
                }
                for (label, action) in [
                    ("Start", Control::Start),
                    ("Stop", Control::Stop),
                    ("Restart", Control::Restart),
                ] {
                    let allowed = match action {
                        Control::Start => !svc.is_running(),
                        Control::Stop => svc.is_running(),
                        Control::Restart => true,
                    };
                    if ui
                        .add_enabled(allowed && !busy, egui::Button::new(label))
                        .clicked()
                    {
                        self.start(Job::Control(svc.name.clone(), action));
                    }
                }
                if ui.add_enabled(!busy, egui::Button::new("Edit")).clicked() {
                    self.form = Some(Form::edit(svc));
                }
            });
            let fields = [
                ("Application", svc.application.clone()),
                ("Parameters", svc.parameters.clone()),
                ("Folder", svc.directory.clone()),
                ("stdout", svc.stdout.clone()),
                ("stderr", svc.stderr.clone()),
                ("On exit", svc.exit_action.clone()),
                ("Account", svc.account.clone()),
                (
                    "Processes",
                    if svc.pid == 0 {
                        "not running".to_string()
                    } else {
                        let kids: Vec<String> = svc.app_pids.iter().map(u32::to_string).collect();
                        format!("nssm {} -> {}", svc.pid, kids.join(", "))
                    },
                ),
                (
                    "Ports",
                    format!(
                        "listening {:?}, named {:?}",
                        svc.listening, svc.configured_ports
                    ),
                ),
            ];
            for (label, value) in fields {
                if value.is_empty() {
                    continue;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(label).color(palette.text_secondary));
                    ui.label(RichText::new(value).monospace().size(12.0));
                });
            }
            if !svc.env_extra.is_empty() {
                ui.label(RichText::new("Environment").color(palette.text_secondary));
                for entry in nssm::masked_env(&svc.env_extra) {
                    ui.label(RichText::new(entry).monospace().size(11.5));
                }
            }
            if let Some(h) = self.health.get(&svc.name) {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("Test: {:?}", h.verdict))
                        .strong()
                        .color(Self::verdict_color(palette, Some(h.verdict), svc)),
                );
                for note in &h.notes {
                    ui.label(note);
                }
                for p in &h.ports {
                    let http = p.http.map(|s| format!(", HTTP {s}")).unwrap_or_default();
                    ui.label(
                        RichText::new(format!(
                            ":{} {}{}{}",
                            p.port,
                            if p.tcp { "answers" } else { "no answer" },
                            http,
                            if p.configured && !p.listening {
                                " (named, not listening)"
                            } else {
                                ""
                            }
                        ))
                        .monospace(),
                    );
                }
                if !h.log_tail.is_empty() {
                    ui.collapsing("Log tail", |ui| {
                        for line in &h.log_tail {
                            ui.label(RichText::new(line).monospace().size(11.0));
                        }
                    });
                }
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("Remove: type the name");
                ui.add(egui::TextEdit::singleline(&mut self.remove_confirm).desired_width(140.0));
                let ok = self.remove_confirm == svc.name && !busy;
                if ui
                    .add_enabled(ok, egui::Button::new("Remove service"))
                    .clicked()
                {
                    self.start(Job::Remove(svc.name.clone()));
                    self.remove_confirm.clear();
                }
            });
        });
    }

    fn form_card(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        let busy = self.action_rx.is_some();
        let Some(form) = &mut self.form else {
            return;
        };
        let mut submit = None;
        let mut cancel = false;
        skins::skin_card(ui, palette, |ui| {
            ui.set_min_width(ui.available_width());
            let creating = form.editing.is_none();
            ui.label(
                RichText::new(if creating {
                    "New NSSM service".to_string()
                } else {
                    format!("Edit {}", form.name)
                })
                .strong(),
            );
            let width = (ui.available_width() - 130.0).max(120.0);
            egui::Grid::new("nssm-form").num_columns(2).show(ui, |ui| {
                for (label, value, enabled) in [
                    ("Name", &mut form.name, creating),
                    ("Application", &mut form.application, true),
                    ("Parameters", &mut form.parameters, true),
                    ("Folder", &mut form.directory, true),
                    ("Display name", &mut form.display_name, true),
                    ("Description", &mut form.description, true),
                    ("stdout log", &mut form.stdout, true),
                    ("stderr log", &mut form.stderr, true),
                ] {
                    ui.label(label);
                    ui.add_enabled(
                        enabled,
                        egui::TextEdit::singleline(value).desired_width(width),
                    );
                    ui.end_row();
                }
                ui.label("Start");
                egui::ComboBox::from_id_salt("nssm-start")
                    .selected_text(form.start_mode.clone())
                    .show_ui(ui, |ui| {
                        for mode in ["auto", "delayed", "manual", "disabled"] {
                            ui.selectable_value(&mut form.start_mode, mode.to_string(), mode);
                        }
                    });
                ui.end_row();
            });
            if creating {
                ui.label("Environment, KEY=VALUE per line");
                ui.add(
                    egui::TextEdit::multiline(&mut form.env_text)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
            } else {
                ui.checkbox(
                    &mut form.edit_env,
                    "Change the environment (secrets show as *** and must be typed again)",
                );
                if form.edit_env {
                    ui.add(
                        egui::TextEdit::multiline(&mut form.env_text)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY),
                    );
                }
                ui.checkbox(&mut form.restart, "Restart afterwards if it is running");
            }
            if !form.error.is_empty() {
                ui.label(RichText::new(&form.error).color(palette.accent_b));
            }
            ui.horizontal_wrapped(|ui| {
                let label = if creating { "Create (UAC)" } else { "Save (UAC)" };
                if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
                    let spec = form.spec();
                    let checked = if creating {
                        nssm::validate(&spec, true, cfg!(windows))
                    } else {
                        nssm::validate(&spec, false, false)
                    };
                    match checked {
                        Err(e) => form.error = e,
                        Ok(()) if form.edit_env && form.env_text.contains("=***") => {
                            form.error = "replace every *** with the real value, or untick the environment box".into();
                        }
                        Ok(()) => {
                            form.error.clear();
                            submit = Some(if creating {
                                Job::Install(spec)
                            } else {
                                Job::Edit(form.edit_request(), form.restart)
                            });
                        }
                    }
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
                ui.label(
                    RichText::new("Changes run as administrator: one UAC prompt.")
                        .color(palette.text_secondary),
                );
            });
        });
        if cancel {
            self.form = None;
        }
        if let Some(job) = submit {
            self.start(job);
        }
    }
}
