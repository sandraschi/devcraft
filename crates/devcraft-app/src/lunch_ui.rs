//! Lunch page: today's set lunch menus from the restaurants in
//! `.devcraft/lunch.json`. Optional: shown in the sidebar only when turned on
//! (Setup, or the switch on this page).

use craft_biz_ui::skins::{self, SkinPalette};
use craft_biz_ui::widgets;
use devcraft_core::lunch::{self, LunchConfig, LunchSource, MenuDay, SourceKind, SourceMenu};
use eframe::egui::{self, RichText};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::SystemTime;

/// `11.9` -> `€ 11,90`.
pub fn euro(price: f64) -> String {
    format!("€ {price:.2}").replace('.', ",")
}

pub struct LunchPage {
    root: PathBuf,
    pub config: LunchConfig,
    menus: Vec<SourceMenu>,
    loaded: bool,
    rx: Option<Receiver<Vec<SourceMenu>>>,
    textures: HashMap<String, (SystemTime, egui::TextureHandle)>,
    show_week: bool,
    editing: bool,
    draft: Vec<LunchSource>,
    note: String,
    /// Today's date for the page; fixed in tests.
    today: Option<chrono::NaiveDate>,
}

impl LunchPage {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            config: lunch::load_config(root),
            menus: Vec::new(),
            loaded: false,
            rx: None,
            textures: HashMap::new(),
            show_week: false,
            editing: false,
            draft: Vec::new(),
            note: String::new(),
            today: None,
        }
    }

    #[cfg(test)]
    pub fn with_menus(root: &Path, menus: Vec<SourceMenu>, today: chrono::NaiveDate) -> Self {
        let mut page = Self::new(root);
        page.menus = menus;
        page.loaded = true;
        page.today = Some(today);
        page
    }

    pub fn enabled(&self) -> bool {
        self.config.enabled
    }

    /// Turn the page on or off and save it.
    pub fn set_enabled(&mut self, on: bool) -> Result<(), String> {
        self.config.enabled = on;
        lunch::save_config(&self.root, &self.config)
    }

    fn refresh(&mut self) {
        if self.rx.is_some() {
            return;
        }
        let root = self.root.clone();
        let today = self.today();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(lunch::refresh(&root, today));
        });
        self.rx = Some(rx);
    }

    fn today(&self) -> chrono::NaiveDate {
        self.today
            .unwrap_or_else(|| chrono::Local::now().date_naive())
    }

    fn poll(&mut self) -> bool {
        if let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok(menus) => {
                    self.menus = menus;
                    self.rx = None;
                    self.note.clear();
                }
                Err(mpsc::TryRecvError::Empty) => return true,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.rx = None;
                    self.note = "fetching stopped without an answer".into();
                }
            }
        }
        false
    }

    fn texture(
        &mut self,
        ctx: &egui::Context,
        id: &str,
        path: &str,
    ) -> Option<egui::TextureHandle> {
        let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
        if let Some((seen, tex)) = self.textures.get(id) {
            if *seen == modified {
                return Some(tex.clone());
            }
        }
        let bytes = std::fs::read(path).ok()?;
        let decoded = image::load_from_memory(&bytes).ok()?.to_rgba8();
        let size = [decoded.width() as usize, decoded.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, decoded.as_raw());
        let tex = ctx.load_texture(format!("lunch-{id}"), color, egui::TextureOptions::LINEAR);
        self.textures
            .insert(id.to_string(), (modified, tex.clone()));
        Some(tex)
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        if !self.loaded {
            self.menus = lunch::load_cached(&self.root);
            self.loaded = true;
            // Nothing goes out to the restaurants while the page is off.
            if self.config.enabled
                && lunch::needs_refresh(&self.root, &self.menus, chrono::Utc::now())
            {
                self.refresh();
            }
        }
        if self.poll() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(300));
        }
        let today = self.today();
        ui.horizontal_wrapped(|ui| {
            if widgets::primary(ui, &tla!("Fetch now")).clicked() {
                self.refresh();
            }
            ui.checkbox(&mut self.show_week, "Show the week");
            if ui.button(tla!("Restaurants")).clicked() {
                self.editing = !self.editing;
                self.draft = self.config.sources.clone();
            }
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    lunch::weekday_name(chrono::Datelike::weekday(&today)),
                    today.format("%d.%m.%Y")
                ))
                .color(palette.text_secondary),
            );
        });
        if self.rx.is_some() {
            ui.label(RichText::new(tla!("Fetching menus")).color(palette.text_secondary));
        }
        if !self.note.is_empty() {
            ui.label(RichText::new(&self.note).color(palette.accent_warn));
        }
        if self.editing {
            self.sources_card(ui, palette);
        }
        if self.menus.is_empty() && self.rx.is_none() {
            widgets::empty_state(
                ui,
                &tla!("No menus yet"),
                "Fetch now reads the restaurants listed under Restaurants.",
            );
        }
        let menus = lunch::today_menus(&self.menus, today);
        let width = ui.available_width();
        for (menu, full) in menus.iter().zip(self.menus.clone()) {
            ui.add_space(6.0);
            skins::skin_card(ui, palette, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(&menu.name)
                            .strong()
                            .size(15.0)
                            .color(palette.text_primary),
                    );
                    if !menu.address.is_empty() {
                        ui.label(RichText::new(&menu.address).color(palette.text_secondary));
                    }
                    if !menu.page.is_empty() {
                        ui.hyperlink_to(tla!("Open page"), &menu.page);
                    }
                    if let Some(at) = menu.fetched_at {
                        ui.label(
                            RichText::new(format!(
                                "read {}",
                                at.with_timezone(&chrono::Local).format("%d.%m. %H:%M")
                            ))
                            .size(11.5)
                            .color(palette.text_secondary),
                        );
                    }
                });
                if let Some(err) = &menu.error {
                    ui.label(RichText::new(err).color(palette.accent_b));
                }
                match menu.kind {
                    SourceKind::HtmlDays => {
                        if let Some(day) = &menu.today {
                            day_block(ui, palette, day, true);
                        } else if menu.not_this_week {
                            ui.label(
                                RichText::new(tla!("Today is not on the page (no lunch today, or the page still shows another week)."))
                                    .color(palette.text_secondary),
                            );
                        }
                        if self.show_week {
                            for day in &full.days {
                                if menu.today.as_ref() == Some(day) {
                                    continue;
                                }
                                ui.add_space(4.0);
                                day_block(ui, palette, day, false);
                            }
                        }
                    }
                    SourceKind::Image => {
                        if let Some(path) = &menu.image_path {
                            match self.texture(ui.ctx(), &menu.id, path) {
                                Some(tex) => {
                                    let size = tex.size_vec2();
                                    let w = (width - 40.0).clamp(160.0, 720.0).min(size.x);
                                    let h = size.y * w / size.x.max(1.0);
                                    ui.label(
                                        RichText::new(tla!("Weekly sheet, as published (a picture: DevCraft does not read its text)."))
                                            .size(11.5)
                                            .color(palette.text_secondary),
                                    );
                                    ui.add(egui::Image::new((tex.id(), egui::vec2(w, h))));
                                }
                                None => {
                                    ui.label(tla!("The picture could not be read."));
                                }
                            }
                        }
                    }
                }
            });
        }
    }

    fn sources_card(&mut self, ui: &mut egui::Ui, palette: &SkinPalette) {
        let mut save = false;
        let mut cancel = false;
        let mut remove = None;
        skins::skin_card(ui, palette, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(tla!("Restaurants")).strong());
            ui.label(
                RichText::new(tla!("Text pages list the week with weekday headings; picture sources show the sheet as published."))
                    .color(palette.text_secondary),
            );
            let width = (ui.available_width() - 120.0).max(120.0);
            for (i, source) in self.draft.iter_mut().enumerate() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut source.enabled, "");
                    ui.add(egui::TextEdit::singleline(&mut source.name).desired_width(200.0));
                    egui::ComboBox::from_id_salt(("lunch-kind", i))
                        .selected_text(match source.kind {
                            SourceKind::HtmlDays => "text page",
                            SourceKind::Image => "picture",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut source.kind,
                                SourceKind::HtmlDays,
                                "text page",
                            );
                            ui.selectable_value(&mut source.kind, SourceKind::Image, "picture");
                        });
                    if ui.button(tla!("Remove")).clicked() {
                        remove = Some(i);
                    }
                });
                egui::Grid::new(("lunch-src", i))
                    .num_columns(2)
                    .show(ui, |ui| {
                        for (label, value) in [
                            ("Id", &mut source.id),
                            ("Fetch URL", &mut source.url),
                            ("Page", &mut source.page),
                            ("Address", &mut source.address),
                        ] {
                            ui.label(label);
                            ui.add(egui::TextEdit::singleline(value).desired_width(width));
                            ui.end_row();
                        }
                    });
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(tla!("Add restaurant")).clicked() {
                    self.draft.push(LunchSource {
                        id: format!("place-{}", self.draft.len() + 1),
                        name: "New place".into(),
                        kind: SourceKind::HtmlDays,
                        url: "https://".into(),
                        page: String::new(),
                        address: String::new(),
                        enabled: true,
                    });
                }
                if ui.button(tla!("Vienna example")).clicked() {
                    self.draft = lunch::vienna_preset_sources();
                }
                if widgets::primary(ui, &tla!("Save")).clicked() {
                    save = true;
                }
                if ui.button(tla!("Close")).clicked() {
                    cancel = true;
                }
            });
        });
        if let Some(i) = remove {
            self.draft.remove(i);
        }
        if save {
            let mut config = self.config.clone();
            config.sources = self.draft.clone();
            match lunch::save_config(&self.root, &config) {
                Ok(()) => {
                    self.config = config;
                    self.editing = false;
                    self.note.clear();
                    self.refresh();
                }
                Err(e) => self.note = e,
            }
        }
        if cancel {
            self.editing = false;
        }
    }
}

fn day_block(ui: &mut egui::Ui, palette: &SkinPalette, day: &MenuDay, today: bool) {
    let title = if today {
        format!("Today, {}", day.label)
    } else {
        day.label.clone()
    };
    ui.label(RichText::new(title).strong().color(palette.accent_a));
    for soup in &day.soup {
        ui.label(RichText::new(soup).color(palette.text_secondary));
    }
    for (i, item) in day.items.iter().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("{}.", i + 1)).color(palette.text_secondary));
            ui.label(RichText::new(&item.text).color(palette.text_primary));
            if let Some(price) = item.price_eur {
                ui.label(RichText::new(euro(price)).strong().monospace());
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_euro_the_austrian_way() {
        assert_eq!(euro(11.9), "€ 11,90");
        assert_eq!(euro(9.0), "€ 9,00");
    }
}
