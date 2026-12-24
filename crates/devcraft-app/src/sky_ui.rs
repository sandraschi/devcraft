//! The night sky on the Graphs page: every checkout with commits as a star in a
//! 3D view to turn, zoom, search and replay. Drawn with the egui painter, so it
//! needs no web view and no GPU code of its own.

use crate::graphs_ui::{color_for, commas, swatch, INK, MUTED, PAPER};
use crate::sky_map::{at_week, find, language, layout, By, Map, FLAT, P3};
use craft_biz_ui::a11y::AutomationId as _;
use devcraft_core::graphs::GraphSnap;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, RichText, Sense, Vec2,
};

/// Id in the page state file for "the sky does not turn by itself".
pub const STILL: &str = "sky.still";

const HEIGHT: f32 = 440.0;
const YAW: f32 = 0.5;
const PITCH: f32 = 0.32;
const ZOOM: std::ops::RangeInclusive<f32> = 0.6..=14.0;
/// Weeks the replay plays per second.
const PACE: f32 = 3.5;
/// Seconds after a page scroll before the wheel can zoom.
const SETTLE: f64 = 0.4;

pub struct Sky {
    /// No drift. The page keeps this one between runs.
    pub still: bool,
    by: By,
    yaw: f32,
    pitch: f32,
    zoom: f32,
    pan: Vec2,
    search: String,
    fly: Option<usize>,
    /// Replay position in weeks; `None` is today.
    week: Option<f32>,
    playing: bool,
    /// The pointer came here on purpose, so the wheel zooms.
    armed: bool,
    scrolled: f64,
    map: Option<Map>,
}

impl Default for Sky {
    fn default() -> Self {
        Self {
            still: false,
            by: By::Language,
            yaw: YAW,
            pitch: PITCH,
            zoom: 1.0,
            pan: Vec2::ZERO,
            search: String::new(),
            fly: None,
            week: None,
            playing: false,
            armed: false,
            scrolled: f64::NEG_INFINITY,
            map: None,
        }
    }
}

/// Turns places into screen offsets from the middle of the card.
struct Camera {
    yaw: (f32, f32),
    pitch: (f32, f32),
    scale: f32,
    distance: f32,
}

impl Camera {
    fn new(sky: &Sky, map: &Map, size: Vec2) -> Self {
        // Half the height any group needs at the resting tilt, however it turns.
        let tall = map
            .clusters
            .iter()
            .map(|cluster| {
                let away = cluster.at[0].hypot(cluster.at[2]);
                (away + cluster.radius) * PITCH.sin() + cluster.radius * FLAT * PITCH.cos()
            })
            .fold(0.1, f32::max);
        Self {
            yaw: sky.yaw.sin_cos(),
            pitch: sky.pitch.sin_cos(),
            scale: (size.x / map.extent).min(size.y / tall) * 0.42,
            distance: map.extent * 5.0,
        }
    }

    /// Offset at zoom 1, depth (larger is nearer) and size factor.
    fn project(&self, at: P3) -> (Vec2, f32, f32) {
        let (ys, yc) = self.yaw;
        let (ps, pc) = self.pitch;
        let x = at[0] * yc + at[2] * ys;
        let z = at[2] * yc - at[0] * ys;
        let y = at[1] * pc - z * ps;
        let depth = at[1] * ps + z * pc;
        let near = self.distance / (self.distance - depth);
        (Vec2::new(x, -y) * self.scale * near, depth, near)
    }
}

/// A star as drawn in this frame.
struct Dot {
    star: usize,
    at: Pos2,
    depth: f32,
    radius: f32,
    lit: bool,
}

impl Sky {
    /// Draws the controls and the sky. Returns the checkout that was clicked.
    pub fn ui(&mut self, ui: &mut egui::Ui, snap: &GraphSnap) -> Option<String> {
        // The card is dark in every skin, so its controls are too.
        *ui.visuals_mut() = egui::Visuals::dark();
        if snap.stars.is_empty() {
            ui.label(RichText::new(tla!("No commits in this window yet")).color(MUTED));
            return None;
        }
        let stale = self.map.as_ref().is_none_or(|map| {
            map.measured != snap.generated || map.places.len() != snap.stars.len()
        });
        if stale {
            self.fly = None;
            self.week = None;
            self.playing = false;
        }
        self.controls(ui, snap);
        if stale || self.map.as_ref().is_some_and(|map| map.by != self.by) {
            self.map = Some(layout(snap, self.by));
        }
        let map = self.map.take()?;
        let opened = self.view(ui, snap, &map);
        self.map = Some(map);
        self.replay_bar(ui, snap);
        legend(ui, snap);
        opened
    }

    fn controls(&mut self, ui: &mut egui::Ui, snap: &GraphSnap) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tla!("Group by")).color(MUTED));
            ui.selectable_value(&mut self.by, By::Language, tla!("Language"))
                .automation_id("sky.by_language");
            ui.selectable_value(&mut self.by, By::Domain, tla!("Craft domain"))
                .automation_id("sky.by_domain");
            ui.separator();
            let field = ui
                .add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text(tla!("Find a checkout"))
                        .desired_width(150.0),
                )
                .automation_id("sky.search");
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if field.changed() || enter {
                let (count, best) = find(&snap.stars, &self.search);
                self.fly = best.filter(|_| enter || count == 1);
            }
            if !self.search.trim().is_empty() {
                let (count, _) = find(&snap.stars, &self.search);
                ui.label(RichText::new(count.to_string()).color(MUTED));
            }
            ui.separator();
            let mut drift = !self.still;
            let turn = ui.checkbox(&mut drift, tla!("Drift"));
            if turn.automation_id("sky.drift").changed() {
                self.still = !drift;
            }
            let back = ui.button(tla!("Reset view"));
            if back.automation_id("sky.reset").clicked() {
                self.reset();
            }
        });
        ui.add_space(6.0);
    }

    fn reset(&mut self) {
        *self = Self {
            still: self.still,
            by: self.by,
            armed: self.armed,
            map: self.map.take(),
            ..Self::default()
        };
    }

    fn view(&mut self, ui: &mut egui::Ui, snap: &GraphSnap, map: &Map) -> Option<String> {
        let (rect, response) = ui.allocate_exact_size(
            Vec2::new(ui.available_width(), HEIGHT),
            Sense::click_and_drag(),
        );
        if !ui.is_rect_visible(rect) {
            return None;
        }
        self.steer(ui, &response, rect);
        let camera = Camera::new(self, map, rect.size());
        self.advance(ui, &response, &camera, map);
        let camera = Camera::new(self, map, rect.size());

        let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        painter.rect_filled(rect, CornerRadius::same(12), Color32::from_rgb(6, 8, 18));
        let origin = rect.center() + self.pan;
        let query = self.search.trim().to_lowercase();
        let dots = self.dots(snap, map, &camera, origin);
        let hovered = response.hover_pos().and_then(|pos| {
            dots.iter()
                .map(|dot| (dot, pos.distance(dot.at) - dot.radius))
                .filter(|(_, gap)| *gap <= 5.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(dot, _)| dot.star)
        });
        for dot in &dots {
            let star = &snap.stars[dot.star];
            let near = (dot.depth / map.extent + 1.0) * 0.5;
            let mut strength = 0.5 + 0.5 * near.clamp(0.0, 1.0);
            if !query.is_empty() && !star.name.to_lowercase().contains(&query) {
                strength *= 0.2;
            }
            let color = color_for(&star.lang);
            if dot.lit {
                for (size, share) in [(3.0, 0.10), (2.0, 0.18)] {
                    let glow = color.gamma_multiply(share * strength);
                    painter.circle_filled(dot.at, dot.radius * size, glow);
                }
            }
            painter.circle_filled(dot.at, dot.radius, color.gamma_multiply(strength));
            if dot.lit {
                let core = PAPER.gamma_multiply(0.8 * strength);
                painter.circle_filled(dot.at, dot.radius * 0.35, core);
            }
            if hovered == Some(dot.star) || self.fly == Some(dot.star) {
                painter.circle_stroke(dot.at, dot.radius + 3.0, (1.5, PAPER));
            }
        }
        self.labels(&painter, rect, snap, map, &camera, &dots, hovered);

        let star = hovered.map(|index| &snap.stars[index])?;
        let opened = response.clicked().then(|| star.name.clone());
        response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!(
                "{}\n{} commits, {} lines, {}\n{}",
                star.name,
                commas(u64::from(star.commits)),
                commas(star.lines),
                language(star),
                tla!("Click for details.")
            ));
        opened
    }

    /// Drag turns, right drag moves, the wheel zooms at the pointer.
    fn steer(&mut self, ui: &egui::Ui, response: &egui::Response, rect: Rect) {
        let drag = response.drag_delta();
        if drag != Vec2::ZERO {
            self.fly = None;
            if response.dragged_by(egui::PointerButton::Primary) {
                self.yaw += drag.x * 0.008;
                self.pitch = (self.pitch + drag.y * 0.006).clamp(-1.4, 1.4);
            } else {
                self.pan += drag;
            }
        }
        if response.double_clicked() {
            self.reset();
        }
        let now = ui.input(|i| i.time);
        let (wheel, moved, pointer) = ui.input(|i| {
            let moved = i.pointer.delta() != Vec2::ZERO || i.pointer.any_pressed();
            (i.smooth_scroll_delta().y, moved, i.pointer.hover_pos())
        });
        // A page scrolled until the sky slides under the pointer keeps
        // scrolling: the wheel zooms only after the pointer moved here.
        if !response.hovered() {
            self.armed = false;
        } else if moved && now - self.scrolled > SETTLE {
            self.armed = true;
        }
        if wheel == 0.0 {
            return;
        }
        let Some(pointer) = pointer.filter(|_| self.armed) else {
            self.scrolled = now;
            return;
        };
        ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        self.fly = None;
        self.zoom_at(pointer - rect.center(), (wheel * 0.004).exp());
    }

    fn zoom_at(&mut self, at: Vec2, factor: f32) {
        let zoom = (self.zoom * factor).clamp(*ZOOM.start(), *ZOOM.end());
        self.pan = at - (at - self.pan) * (zoom / self.zoom);
        self.zoom = zoom;
    }

    /// Moves what moves by itself: the drift, a flight to a star, the replay.
    fn advance(&mut self, ui: &egui::Ui, response: &egui::Response, camera: &Camera, map: &Map) {
        let (dt, focused) = ui.input(|i| (i.stable_dt.min(0.1), i.focused));
        let mut moving = false;
        if let Some(star) = self.fly.filter(|star| *star < map.places.len()) {
            let goal = self.zoom.max(3.0);
            let step = 1.0 - (-6.0 * dt).exp();
            self.zoom += (goal - self.zoom) * step;
            let target = -camera.project(map.places[star]).0 * self.zoom;
            self.pan += (target - self.pan) * step;
            moving = true;
        } else if !self.still && self.search.is_empty() && !response.hovered() && focused {
            self.yaw = (self.yaw + 0.05 * dt) % std::f32::consts::TAU;
            moving = true;
        }
        if self.playing {
            let week = self.week.unwrap_or(0.0) + PACE * dt;
            self.week = Some(week);
            moving = true;
        }
        if moving {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        }
    }

    /// The stars that exist at the shown week, far ones first.
    fn dots(&self, snap: &GraphSnap, map: &Map, camera: &Camera, origin: Pos2) -> Vec<Dot> {
        let most = snap.stars.iter().map(|star| star.commits).max();
        let most = most.unwrap_or(1).max(1) as f32;
        let mut dots: Vec<Dot> = snap
            .stars
            .iter()
            .zip(&map.places)
            .enumerate()
            .filter_map(|(index, (star, place))| {
                let (commits, lit) = at_week(star, self.week);
                if commits <= 0.0 {
                    return None;
                }
                let (offset, depth, near) = camera.project(*place);
                let size = 1.5 + 13.0 * (commits / most).powf(0.35);
                Some(Dot {
                    star: index,
                    at: origin + offset * self.zoom,
                    depth,
                    radius: size * near * self.zoom.powf(0.6),
                    lit,
                })
            })
            .collect();
        dots.sort_by(|a, b| a.depth.total_cmp(&b.depth));
        dots
    }

    /// Group names always, star names where there is room: the busiest first,
    /// and more of them the closer the view.
    #[allow(clippy::too_many_arguments)]
    fn labels(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        snap: &GraphSnap,
        map: &Map,
        camera: &Camera,
        dots: &[Dot],
        hovered: Option<usize>,
    ) {
        let mut taken: Vec<Rect> = Vec::new();
        let mut write = |at: Pos2, anchor: Align2, text: &str, size: f32, color: Color32| {
            let galley =
                painter.layout_no_wrap(text.to_string(), FontId::proportional(size), color);
            let place = anchor.anchor_size(at, galley.size()).expand(2.0);
            if !rect.contains_rect(place) || taken.iter().any(|other| other.intersects(place)) {
                return false;
            }
            painter.rect_filled(place, CornerRadius::same(4), INK.gamma_multiply(0.75));
            painter.galley(place.min + Vec2::splat(2.0), galley, color);
            taken.push(place);
            true
        };
        let origin = rect.center() + self.pan;
        for cluster in &map.clusters {
            let top = [
                cluster.at[0],
                cluster.at[1] + cluster.radius * FLAT + 0.06,
                cluster.at[2],
            ];
            let at = origin + camera.project(top).0 * self.zoom;
            write(at, Align2::CENTER_BOTTOM, &cluster.name, 13.0, PAPER);
        }
        let query = self.search.trim().to_lowercase();
        let mut order: Vec<&Dot> = dots
            .iter()
            .filter(|dot| {
                query.is_empty() || snap.stars[dot.star].name.to_lowercase().contains(&query)
            })
            .collect();
        // Stars come sorted by commits, so the index is the rank.
        order.sort_by_key(|dot| (hovered != Some(dot.star), dot.star));
        let mut room = ((12.0 * self.zoom) as usize).min(90);
        for dot in order {
            if room == 0 {
                break;
            }
            let at = dot.at + Vec2::new(dot.radius + 4.0, 0.0);
            let name = &snap.stars[dot.star].name;
            if write(at, Align2::LEFT_CENTER, name, 11.0, PAPER) {
                room -= 1;
            }
        }
    }

    fn replay_bar(&mut self, ui: &mut egui::Ui, snap: &GraphSnap) {
        ui.add_space(6.0);
        let last = snap.stars[0].weeks.len().saturating_sub(1);
        if last == 0 {
            ui.label(RichText::new(tla!("Measure again to replay the weeks.")).color(MUTED));
            return;
        }
        let last = last as f32;
        if self.week.is_some_and(|week| week >= last) {
            self.week = None;
            self.playing = false;
        }
        ui.horizontal_wrapped(|ui| {
            let label = if self.playing {
                tla!("Pause")
            } else {
                tla!("Replay 26 weeks")
            };
            let play = ui.button(label).automation_id("sky.replay");
            if play.clicked() {
                self.playing = !self.playing;
                if self.playing && self.week.is_none() {
                    self.week = Some(0.0);
                }
            }
            ui.spacing_mut().slider_width = (ui.available_width() - 160.0).clamp(80.0, 420.0);
            let mut week = self.week.unwrap_or(last);
            let slider = egui::Slider::new(&mut week, 0.0..=last).show_value(false);
            if ui.add(slider).changed() {
                self.week = Some(week);
                self.playing = false;
            }
            let shown = match self.week {
                None => tla!("Today").to_string(),
                Some(week) => snap
                    .days
                    .get(week as usize * 7)
                    .map(|day| tla!("Week of {day}").replace("{day}", &day.day))
                    .unwrap_or_default(),
            };
            ui.label(RichText::new(shown).color(PAPER))
                .automation_id("sky.week");
        });
    }
}

fn legend(ui: &mut egui::Ui, snap: &GraphSnap) {
    ui.add_space(4.0);
    let mut shown: Vec<(Color32, String)> = Vec::new();
    for star in &snap.stars {
        let color = color_for(&star.lang);
        let name = language(star);
        match shown.iter_mut().find(|(other, _)| *other == color) {
            Some((_, names)) if !names.split(", ").any(|other| other == name) => {
                names.push_str(", ");
                names.push_str(name);
            }
            Some(_) => {}
            None => shown.push((color, name.to_string())),
        }
    }
    ui.horizontal_wrapped(|ui| {
        for (color, names) in &shown {
            swatch(ui, *color, names);
        }
    });
    let help = tla!("Drag to turn, right drag to move, wheel to zoom, double click to reset. Nearest the middle of a group: the newest commits.");
    ui.label(RichText::new(help).small().color(MUTED));
}

#[cfg(test)]
#[path = "sky_tests.rs"]
mod tests;
