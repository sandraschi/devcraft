//! Collapsible dashboard cards.
//!
//! A card is a header row (arrow, title, optional count) over a body. Click the
//! header to fold the body away. Which cards are folded is remembered between
//! runs in `{workspace}/.devcraft/ui.json`, so the dashboard comes back the way
//! it was left.

use craft_biz_ui::skins::SkinPalette;
use eframe::egui::{self, RichText};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    collapsed: BTreeSet<String>,
}

/// The set of folded card ids, with its backing file.
#[derive(Debug, Default)]
pub struct Collapsed {
    ids: BTreeSet<String>,
    file: Option<PathBuf>,
}

impl Collapsed {
    /// Load from `{root}/.devcraft/ui.json`. A missing or broken file reads as
    /// "nothing folded".
    pub fn load(root: &Path) -> Self {
        let file = root.join(".devcraft").join("ui.json");
        let ids = std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str::<Saved>(&text).ok())
            .map(|saved| saved.collapsed)
            .unwrap_or_default();
        Self {
            ids,
            file: Some(file),
        }
    }

    pub fn is_collapsed(&self, id: &str) -> bool {
        self.ids.contains(id)
    }

    /// Flip one card and write the file. A failed write only loses the memory,
    /// never the click.
    pub fn toggle(&mut self, id: &str) {
        if !self.ids.remove(id) {
            self.ids.insert(id.to_string());
        }
        self.save();
    }

    pub fn set_all(&mut self, ids: &[&str], collapsed: bool) {
        for id in ids {
            if collapsed {
                self.ids.insert((*id).to_string());
            } else {
                self.ids.remove(*id);
            }
        }
        self.save();
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let saved = Saved {
            collapsed: self.ids.clone(),
        };
        if let Ok(text) = serde_json::to_string_pretty(&saved) {
            let _ = std::fs::write(file, text);
        }
    }
}

/// A titled section whose body can be folded. Returns whether the body ran.
pub fn section(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    state: &mut Collapsed,
    id: &str,
    title: &str,
    count: Option<usize>,
    body: impl FnOnce(&mut egui::Ui),
) -> bool {
    let folded = state.is_collapsed(id);
    let arrow = if folded { "\u{25B8}" } else { "\u{25BE}" };
    let label = match count {
        Some(n) => format!("{arrow}  {title}  ({n})"),
        None => format!("{arrow}  {title}"),
    };
    let response = ui
        .add(
            egui::Label::new(RichText::new(label).strong().color(palette.text_primary))
                .sense(egui::Sense::click()),
        )
        .on_hover_text(if folded {
            "Click to expand"
        } else {
            "Click to collapse"
        });
    if response.clicked() {
        state.toggle(id);
    }
    ui.add_space(2.0);
    if folded {
        ui.add_space(4.0);
        return false;
    }
    body(ui);
    true
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "devcraft-cards-{name}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn state_survives_a_restart() {
        let root = temp_root("persist");
        let mut state = Collapsed::load(&root);
        assert!(!state.is_collapsed("todos"));
        state.toggle("todos");
        state.toggle("age");
        assert!(state.is_collapsed("todos"));
        let again = Collapsed::load(&root);
        assert!(again.is_collapsed("todos") && again.is_collapsed("age"));
        let mut again = again;
        again.toggle("todos");
        assert!(!Collapsed::load(&root).is_collapsed("todos"));
    }

    #[test]
    fn broken_or_missing_file_reads_as_nothing_folded() {
        let root = temp_root("broken");
        std::fs::create_dir_all(root.join(".devcraft")).unwrap();
        std::fs::write(root.join(".devcraft").join("ui.json"), "{ nope").unwrap();
        assert!(!Collapsed::load(&root).is_collapsed("todos"));
    }

    #[test]
    fn set_all_folds_and_unfolds_together() {
        let root = temp_root("all");
        let mut state = Collapsed::load(&root);
        state.set_all(&["a", "b"], true);
        assert!(state.is_collapsed("a") && state.is_collapsed("b"));
        state.set_all(&["a", "b"], false);
        assert!(!state.is_collapsed("a") && !state.is_collapsed("b"));
    }
}
