//! First-time user Welcome Screen ("3-3-1" studio pattern):
//! 1-line identity, 3 visual 1-click starter cards, 3 readiness pills,
//! persisted startup preference, and vector fleet radar / node graph emblem.
//!
//! Follows `mcp-central-docs/standards/rust-artcraft/CRAFT_WELCOME_SCREEN_STANDARD.md`:
//! every colour comes from the active skin's palette, and every pill reports
//! state the app holds right now.

use craft_biz_ui::a11y::AutomationId;
use craft_biz_ui::skins::SkinPalette;
use egui::{Color32, Pos2, Stroke, Vec2};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WelcomeAction {
    None,
    RefreshDigest,
    OpenBoard,
    OpenHelpCenter,
    EnterWorkspace,
}

/// What the three pills report. Filled by the app from its own state on
/// every frame the screen is open; nothing here is a constant.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Readiness {
    /// Checkouts with git state read, or `None` before the first read ends.
    pub checkouts: Option<usize>,
    /// A git read is running: (done, total).
    pub reading: Option<(usize, usize)>,
    /// Skills bundled in this build.
    pub skills: usize,
    /// Model chosen for the AI chat; empty when none is chosen.
    pub chat_model: String,
}

impl Readiness {
    /// Pill texts with whether each one is ready, in display order.
    pub fn pills(&self) -> [(String, bool); 3] {
        let git = match (self.reading, self.checkouts) {
            (Some((done, total)), _) => (format!("Reading git {done}/{total}"), false),
            (None, Some(0)) => ("No git checkouts found".to_string(), false),
            (None, Some(count)) => (format!("{count} checkouts read"), true),
            (None, None) => ("Git not read yet".to_string(), false),
        };
        let skills = if self.skills == 0 {
            ("No bundled skills".to_string(), false)
        } else {
            (format!("{} bundled skills", self.skills), true)
        };
        let model = self.chat_model.trim();
        let chat = if model.is_empty() {
            ("AI chat: no model chosen".to_string(), false)
        } else {
            (format!("AI chat model: {model}"), true)
        };
        [git, skills, chat]
    }
}

pub struct WelcomeState {
    pub open: bool,
    pub show_on_startup: bool,
}

impl Default for WelcomeState {
    fn default() -> Self {
        let show = should_show_on_startup();
        Self {
            open: show,
            show_on_startup: show,
        }
    }
}

impl WelcomeState {
    pub fn set_show_on_startup(&mut self, show: bool) {
        self.show_on_startup = show;
        save_startup_pref(show);
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        palette: &SkinPalette,
        ready: &Readiness,
    ) -> WelcomeAction {
        if !self.open {
            return WelcomeAction::None;
        }
        let mut action = WelcomeAction::None;

        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            action = WelcomeAction::EnterWorkspace;
        }

        // Softly dimmed backdrop
        let screen = ctx.content_rect();
        let dim = if palette.is_light { 110 } else { 170 };
        egui::Area::new(egui::Id::unique("devcraft_welcome_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                ui.painter()
                    .rect_filled(rect, 0.0, Color32::from_black_alpha(dim));
            });

        egui::Window::new("Welcome to DevCraft")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(760.0, 470.0))
            .frame(
                egui::Frame::new()
                    .corner_radius(10.0)
                    .fill(palette.canvas)
                    .stroke(Stroke::new(1.2, palette.card_border))
                    .inner_margin(egui::Margin::same(28)),
            )
            .show(ctx, |ui| {
                // 1. Hero Header with Vector Emblem
                ui.horizontal(|ui| {
                    draw_emblem(ui, palette, Vec2::new(64.0, 64.0));
                    ui.add_space(14.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(format!("DevCraft  v{}", env!("CARGO_PKG_VERSION")))
                                .size(24.0)
                                .strong()
                                .color(palette.text_primary),
                        );
                        ui.label(
                            egui::RichText::new(
                                tla!("Fleet orchestration, port and checkouts board, and Time Machine checkpoint studio."),
                            )
                            .size(14.5)
                            .color(palette.text_secondary),
                        );
                    });
                });

                ui.add_space(18.0);
                ui.separator();
                ui.add_space(14.0);

                // 2. Three 1-click Visual Starter Cards
                ui.columns(3, |cols| {
                    action = starter_card(
                        &mut cols[0],
                        palette,
                        "1. Refresh Fleet Digest",
                        "Scans git status, open PRs, and sync drift across all fleet repositories and updates the Today digest.",
                        "Refresh Digest",
                        palette.accent_ok,
                        WelcomeAction::RefreshDigest,
                    )
                    .or_else_action(action);

                    action = starter_card(
                        &mut cols[1],
                        palette,
                        "2. Open Fleet Checkouts",
                        "Shows every checkout placed by git state, active agent claims, dirty worktrees, and live port bindings across the fleet.",
                        "Open Checkouts",
                        palette.accent_a,
                        WelcomeAction::OpenBoard,
                    )
                    .or_else_action(action);

                    action = starter_card(
                        &mut cols[2],
                        palette,
                        "3. Guided Quickstart / Help Center",
                        "Step-by-step fleet onboarding, Fleet Gate protocols, Time Machine checkpoints, and bundled agent skills.",
                        "Open Help Center",
                        palette.accent_b,
                        WelcomeAction::OpenHelpCenter,
                    )
                    .or_else_action(action);
                });

                ui.add_space(18.0);

                // 3. Three Readiness Pills from the app's state + Keycap Hints
                ui.horizontal_wrapped(|ui| {
                    for (text, ok) in ready.pills() {
                        pill(ui, palette, &text, ok);
                    }
                });
                // On its own line: beside the pills it wrapped mid-phrase when
                // a pill was long ("Reading git 12/425", a long model name).
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new("Ctrl+K Palette  |  F1 Shortcuts  |  Ctrl+J AI Chat")
                        .small()
                        .color(palette.text_secondary),
                );

                ui.add_space(18.0);
                ui.separator();
                ui.add_space(10.0);

                // 4. Footer: Startup Preference + Help + Enter Workspace
                ui.horizontal(|ui| {
                    let mut show = self.show_on_startup;
                    if ui
                        .checkbox(&mut show, "Show welcome screen on startup")
                        .automation_id("welcome.show_on_startup")
                        .changed()
                    {
                        self.set_show_on_startup(show);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(
                                egui::RichText::new(tla!("Enter Workspace ->"))
                                    .size(14.5)
                                    .strong(),
                            )
                            .automation_id("welcome.enter_workspace")
                            .clicked()
                        {
                            action = WelcomeAction::EnterWorkspace;
                        }
                        if ui
                            .button("Help")
                            .automation_id("welcome.help")
                            .clicked()
                        {
                            action = WelcomeAction::OpenHelpCenter;
                        }
                    });
                });
            });

        if action != WelcomeAction::None {
            self.open = false;
        }
        action
    }
}

trait ActionOr {
    fn or_else_action(self, prev: WelcomeAction) -> WelcomeAction;
}

impl ActionOr for WelcomeAction {
    fn or_else_action(self, prev: WelcomeAction) -> WelcomeAction {
        if self != WelcomeAction::None {
            self
        } else {
            prev
        }
    }
}

fn starter_card(
    ui: &mut egui::Ui,
    palette: &SkinPalette,
    title: &str,
    desc: &str,
    btn: &str,
    accent: Color32,
    on_click: WelcomeAction,
) -> WelcomeAction {
    let mut act = WelcomeAction::None;
    egui::Frame::group(ui.style())
        .fill(palette.card_fill)
        .stroke(Stroke::new(1.0, palette.card_border))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            let width = ui.available_width();
            ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                ui.set_min_width(width);
                ui.set_min_height(175.0);
                // The accent is a rule above the title, so the title itself stays
                // in the text colour and is readable in every skin.
                let (bar, _) = ui.allocate_exact_size(Vec2::new(36.0, 3.0), egui::Sense::hover());
                ui.painter().rect_filled(bar, 1.5, accent);
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(title)
                        .size(15.5)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(desc)
                        .size(13.0)
                        .color(palette.text_secondary),
                );
                ui.add_space(12.0);
                if ui.button(btn).clicked() {
                    act = on_click;
                }
            });
        });
    act
}

fn pill(ui: &mut egui::Ui, palette: &SkinPalette, text: &str, ok: bool) {
    let accent = if ok {
        palette.accent_ok
    } else {
        palette.accent_warn
    };
    egui::Frame::new()
        .fill(palette.card_fill)
        .stroke(Stroke::new(1.0, accent))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (dot, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, accent);
                ui.label(
                    egui::RichText::new(text)
                        .size(12.0)
                        .color(palette.text_primary),
                );
            });
        });
}

fn draw_emblem(ui: &mut egui::Ui, palette: &SkinPalette, size: Vec2) {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter_at(rect);
    let teal = palette.accent_ok;
    let gold = palette.accent_a;
    let blue = palette.accent_b;
    let grid = palette.card_border;

    p.rect_filled(rect, 10.0, palette.card_fill);
    p.rect_stroke(rect, 10.0, Stroke::new(1.5, teal), egui::StrokeKind::Inside);

    let c = rect.center();
    let r_outer = rect.width().min(rect.height()) * 0.36;
    let r_inner = r_outer * 0.52;

    // Concentric radar rings + subtle crosshair
    p.circle_stroke(c, r_outer, Stroke::new(1.1, grid));
    p.circle_stroke(c, r_inner, Stroke::new(1.0, grid));
    p.line_segment(
        [Pos2::new(c.x - r_outer, c.y), Pos2::new(c.x + r_outer, c.y)],
        Stroke::new(0.8, grid),
    );
    p.line_segment(
        [Pos2::new(c.x, c.y - r_outer), Pos2::new(c.x, c.y + r_outer)],
        Stroke::new(0.8, grid),
    );

    // Fleet node graph positions around radar
    let n1 = Pos2::new(c.x - r_outer * 0.65, c.y - r_outer * 0.55);
    let n2 = Pos2::new(c.x + r_outer * 0.72, c.y - r_outer * 0.42);
    let n3 = Pos2::new(c.x + r_outer * 0.52, c.y + r_outer * 0.68);
    let n4 = Pos2::new(c.x - r_outer * 0.62, c.y + r_outer * 0.52);

    // Graph edges + radar sweep ray
    p.line_segment([c, n1], Stroke::new(1.5, teal));
    p.line_segment([c, n2], Stroke::new(1.8, gold));
    p.line_segment([c, n3], Stroke::new(1.5, blue));
    p.line_segment([c, n4], Stroke::new(1.5, teal));
    p.line_segment([n1, n2], Stroke::new(1.0, grid));
    p.line_segment([n2, n3], Stroke::new(1.0, grid));

    // Nodes + central hub
    p.circle_filled(n1, 3.6, teal);
    p.circle_filled(n2, 4.0, gold);
    p.circle_filled(n3, 3.6, blue);
    p.circle_filled(n4, 3.4, teal);
    p.circle_filled(c, 4.8, gold);
    p.circle_stroke(c, 4.8, Stroke::new(1.2, palette.canvas));
}

fn pref_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("HOME"))
        .map(|root| {
            PathBuf::from(root)
                .join("devcraft")
                .join("welcome_hide.flag")
        })
}

fn should_show_on_startup() -> bool {
    let Some(path) = pref_path() else {
        return true;
    };
    !path.exists()
}

fn save_startup_pref(show: bool) {
    let Some(path) = pref_path() else {
        return;
    };
    if show {
        let _ = std::fs::remove_file(path);
    } else {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, b"hide");
    }
}

#[cfg(test)]
mod tests {
    use super::{Readiness, WelcomeAction, WelcomeState};
    use craft_biz_ui::skins::{BackdropStyle, SkinId, SkinState};

    fn luminance(c: egui::Color32) -> f32 {
        let lin = |v: u8| {
            let s = f32::from(v) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    fn contrast(a: egui::Color32, b: egui::Color32) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    /// The screen paints text on `canvas` and on `card_fill`; both pairs must
    /// be readable (WCAG AA, 4.5:1) in every skin, light ones included.
    #[test]
    fn text_is_readable_in_every_skin() {
        for skin in SkinId::ALL {
            let p = skin.palette(skin.recommended_decor());
            for (what, fg, bg) in [
                ("title on window", p.text_primary, p.canvas),
                ("text on window", p.text_secondary, p.canvas),
                ("title on card", p.text_primary, p.card_fill),
                ("text on card", p.text_secondary, p.card_fill),
            ] {
                let ratio = contrast(fg, bg);
                assert!(ratio >= 4.5, "{}: {what} is {ratio:.2}:1", skin.label());
            }
        }
    }

    /// Draws the screen in a light and a dark skin. `DEVCRAFT_DUMP_PAGES=1`
    /// writes `devcraft-welcome-<skin>.png` to the temp folder for a look.
    #[test]
    fn draws_in_light_and_dark_and_stays_open() {
        for id in [SkinId::DaylightStudio, SkinId::BattleConsole] {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(None));
            let sink = seen.clone();
            let mut state = WelcomeState {
                open: true,
                show_on_startup: true,
            };
            let mut harness = egui_kittest::Harness::builder()
                .with_size(egui::vec2(1100.0, 700.0))
                .with_pixels_per_point(1.0)
                .with_accessibility_check(false)
                .build_ui(move |ui| {
                    craft_biz_ui::theme::install_fonts(ui.ctx());
                    let skin = SkinState {
                        skin: id,
                        decor: id.recommended_decor(),
                        last_dark: SkinId::BattleConsole,
                        backdrop: BackdropStyle::Solid,
                        backdrop_intensity: 1.0,
                        animate_backdrop: false,
                        app: "devcraft".to_string(),
                    };
                    skin.apply_to_ctx(ui.ctx());
                    let ready = Readiness {
                        checkouts: Some(140),
                        reading: None,
                        skills: 12,
                        chat_model: String::new(),
                    };
                    let action = state.draw(ui.ctx(), &skin.palette(), &ready);
                    *sink.lock().unwrap() = Some((action, state.open));
                });
            harness.run_steps(4);
            if std::env::var("DEVCRAFT_DUMP_PAGES").is_ok() {
                let path =
                    std::env::temp_dir().join(format!("devcraft-welcome-{}.png", id.short_label()));
                harness.render().unwrap().save(path).unwrap();
            }
            assert_eq!(*seen.lock().unwrap(), Some((WelcomeAction::None, true)));
        }
    }

    #[test]
    fn pills_report_what_is_missing() {
        let pills = Readiness::default().pills();
        assert_eq!(pills[0], ("Git not read yet".to_string(), false));
        assert_eq!(pills[1], ("No bundled skills".to_string(), false));
        assert_eq!(pills[2], ("AI chat: no model chosen".to_string(), false));
    }

    #[test]
    fn pills_report_what_is_there() {
        let ready = Readiness {
            checkouts: Some(140),
            reading: None,
            skills: 12,
            chat_model: " gemma3:12b ".to_string(),
        };
        let pills = ready.pills();
        assert_eq!(pills[0], ("140 checkouts read".to_string(), true));
        assert_eq!(pills[1], ("12 bundled skills".to_string(), true));
        assert_eq!(pills[2], ("AI chat model: gemma3:12b".to_string(), true));
    }

    #[test]
    fn a_running_git_read_is_not_ready() {
        let ready = Readiness {
            checkouts: Some(140),
            reading: Some((3, 140)),
            ..Readiness::default()
        };
        assert_eq!(ready.pills()[0], ("Reading git 3/140".to_string(), false));
    }
}
