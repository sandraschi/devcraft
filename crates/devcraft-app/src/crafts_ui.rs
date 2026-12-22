//! My Crafts: our own craft checkouts, one tab per domain, one card per app.
//! The All tab is the plain table and is drawn by the page itself.

use craft_biz_ui::skins::{self, SkinPalette};
use devcraft_core::{cockpit::CraftRow, craft_groups};
use eframe::egui::{self, RichText};
use std::collections::HashMap;

/// What a card button asks the page to do with one checkout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    Open(String),
    Smoke(String),
    Manual(String),
    Reveal(String),
    Details(String),
}

/// The open tab: an index into `craft_groups::GROUPS`, `None` for All.
pub struct CraftTabs {
    pub tab: Option<usize>,
}

impl Default for CraftTabs {
    fn default() -> Self {
        Self { tab: Some(0) }
    }
}

/// The checkouts of one tab that exist in the workspace.
fn members(tab: usize, crafts: &[CraftRow]) -> Vec<&CraftRow> {
    let names = craft_groups::GROUPS.get(tab).map_or(&[][..], |g| g.1);
    crafts
        .iter()
        .filter(|c| names.contains(&c.name.as_str()))
        .collect()
}

impl CraftTabs {
    pub fn bar(&mut self, ui: &mut egui::Ui, crafts: &[CraftRow]) {
        ui.horizontal_wrapped(|ui| {
            for (i, (title, _)) in craft_groups::GROUPS.iter().enumerate() {
                let text = format!("{} {}", title, members(i, crafts).len());
                ui.selectable_value(&mut self.tab, Some(i), text);
            }
            ui.selectable_value(
                &mut self.tab,
                None,
                format!("{} {}", tla!("All"), crafts.len()),
            );
        });
    }

    /// The cards of the open tab.
    pub fn cards(
        &self,
        ui: &mut egui::Ui,
        palette: &SkinPalette,
        crafts: &[CraftRow],
        smoke: &HashMap<String, String>,
        exporting: bool,
    ) -> Option<Ask> {
        let rows = members(self.tab?, crafts);
        if rows.is_empty() {
            ui.label(tla!("No checkout of this group is in the workspace."));
            return None;
        }
        let mut ask = None;
        let gap = ui.spacing().item_spacing.x;
        let per_row = ((ui.available_width() + gap) / (320.0 + gap))
            .floor()
            .clamp(1.0, 4.0) as usize;
        for chunk in rows.chunks(per_row) {
            ui.columns(per_row, |columns| {
                for (ui, craft) in columns.iter_mut().zip(chunk) {
                    let note = smoke.get(&craft.name).map(String::as_str);
                    if let Some(asked) = card(ui, palette, craft, note, exporting) {
                        ask = Some(asked);
                    }
                }
            });
            ui.add_space(4.0);
        }
        ask
    }
}

fn card(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    craft: &CraftRow,
    smoke: Option<&str>,
    exporting: bool,
) -> Option<Ask> {
    let mut ask = None;
    let name = || craft.name.clone();
    skins::skin_card(ui, palette, |ui| {
        // The card's border is drawn outside its content.
        ui.set_min_width((ui.available_width() - 3.0).max(0.0));
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(&craft.name)
                    .size(15.0)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.label(RichText::new(&craft.version).color(palette.text_secondary));
            let (state, color) = if craft.has_binary {
                (tla!("built"), palette.accent_ok)
            } else {
                (tla!("not built"), palette.text_secondary)
            };
            ui.label(RichText::new(state).color(color));
        });
        ui.add(egui::Label::new(RichText::new(&craft.tagline).color(palette.text_primary)).wrap());
        if let Some(note) = smoke {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("Smoke: {note}")).color(palette.text_secondary),
                )
                .wrap(),
            );
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(craft.can_start, egui::Button::new(tla!("Open")))
                .on_hover_text(tla!("Runs start.ps1, which builds first when needed."))
                .on_disabled_hover_text(tla!("This checkout has no start.ps1."))
                .clicked()
            {
                ask = Some(Ask::Open(name()));
            }
            if ui
                .add_enabled(craft.can_start, egui::Button::new(tla!("Smoke check")))
                .on_disabled_hover_text(tla!("This checkout has no start.ps1."))
                .clicked()
            {
                ask = Some(Ask::Smoke(name()));
            }
            if ui
                .add_enabled(!exporting, egui::Button::new(tla!("PDF manual")))
                .on_hover_text(tla!("README, INSTALL and HELP as one PDF."))
                .clicked()
            {
                ask = Some(Ask::Manual(name()));
            }
            if ui.button(tla!("Folder")).clicked() {
                ask = Some(Ask::Reveal(name()));
            }
            if ui.button(tla!("Details")).clicked() {
                ask = Some(Ask::Details(name()));
            }
        });
    });
    ask
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    fn craft(name: &str, can_start: bool) -> CraftRow {
        CraftRow {
            name: name.into(),
            path: String::new(),
            tagline: format!("What {name} does, in one sentence that is long enough to wrap."),
            version: "0.1.0".into(),
            has_binary: true,
            has_handover: false,
            can_start,
        }
    }

    type Shown = (CraftTabs, Option<Ask>, f32);

    fn page(width: f32, crafts: Vec<CraftRow>) -> egui_kittest::Harness<'static, Shown> {
        egui_kittest::Harness::builder()
            .with_size(egui::vec2(width, 900.0))
            .with_accessibility_check(false)
            .build_ui_state(
                move |ui, state: &mut Shown| {
                    let palette = skins::SkinState::load("devcraft").palette();
                    let allowed = ui.max_rect().right();
                    state.0.bar(ui, &crafts);
                    let asked = state.0.cards(ui, &palette, &crafts, &HashMap::new(), false);
                    state.1 = asked.or(state.1.take());
                    state.2 = ui.min_rect().right() - allowed;
                },
                (CraftTabs::default(), None, 0.0),
            )
    }

    #[test]
    fn a_tab_shows_only_its_own_checkouts_and_buttons_name_them() {
        let mut page = page(
            900.0,
            vec![craft("billcraft", true), craft("robotcraft", true)],
        );
        page.run();
        assert!(page.query_by_label("billcraft").is_some());
        assert!(page.query_by_label("robotcraft").is_none());
        page.get_by_label("Robotics and electronics 1").click();
        page.run();
        assert!(page.query_by_label("billcraft").is_none());
        page.get_by_label("Open").click();
        page.run();
        assert_eq!(page.state().1, Some(Ask::Open("robotcraft".into())));
    }

    #[test]
    fn a_checkout_without_start_script_cannot_be_opened() {
        let mut page = page(900.0, vec![craft("stockcraft", false)]);
        page.run();
        page.get_by_label("Open").click();
        page.run();
        assert_eq!(page.state().1, None);
    }

    #[test]
    fn cards_fit_the_page_at_every_width() {
        for width in [1400.0, 800.0, 420.0] {
            let crafts = craft_groups::GROUPS[0].1.iter().map(|n| craft(n, true));
            let mut page = page(width, crafts.collect());
            page.run();
            let over = page.state().2;
            assert!(over <= 1.0, "{over} too wide at {width}");
        }
    }
}
