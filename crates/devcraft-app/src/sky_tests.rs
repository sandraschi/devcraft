use super::*;
use crate::sky_map::{apart, domain};
use devcraft_core::graphs::Star;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;

fn star(name: &str, lang: &str, weeks: &[u32]) -> Star {
    Star {
        name: name.into(),
        commits: weeks.iter().sum(),
        lines: 100,
        lang: lang.into(),
        weeks: weeks.to_vec(),
        recent: weeks.last().is_some_and(|commits| *commits > 0),
    }
}

fn snap(mut stars: Vec<Star>) -> GraphSnap {
    stars.sort_by_key(|star| std::cmp::Reverse(star.commits));
    serde_json::from_value(serde_json::json!({
        "generated": "t", "repos": stars.len(), "commits": 0, "lines": 0, "added": 0,
        "deleted": 0, "days": [], "weeks": [], "langs": [], "largest": [], "releases": [],
        "stars": stars,
    }))
    .unwrap()
}

fn fleet(count: usize) -> GraphSnap {
    let langs = ["Rust", "Python", "Python", "TypeScript", "HTML", ""];
    snap(
        (0..count)
            .map(|i| {
                star(
                    &format!("repo-{i}"),
                    langs[i % langs.len()],
                    &[i as u32 + 1, 0, (i % 3) as u32],
                )
            })
            .collect(),
    )
}

struct Page {
    sky: Sky,
    snap: GraphSnap,
    opened: Option<String>,
    over: f32,
    scroll: f32,
}

/// The sky in a scrolling page, 200 points below the top.
fn page(width: f32, snap: GraphSnap) -> Harness<'static, Page> {
    page_with_frames(width, snap, 0.25)
}

fn page_with_frames(width: f32, snap: GraphSnap, dt: f32) -> Harness<'static, Page> {
    let state = Page {
        sky: Sky {
            still: true,
            ..Sky::default()
        },
        snap,
        opened: None,
        over: 0.0,
        scroll: 0.0,
    };
    let mut page = Harness::builder()
        .with_size(egui::vec2(width, 900.0))
        .with_step_dt(dt)
        .with_accessibility_check(false)
        .build_ui_state(
            |ui, page: &mut Page| {
                let right = ui.max_rect().right();
                let out = egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(200.0);
                    if let Some(name) = page.sky.ui(ui, &page.snap) {
                        page.opened = Some(name);
                    }
                    page.over = ui.min_rect().right() - right;
                    ui.add_space(2000.0);
                });
                page.scroll = out.state.clamped_offset().y;
            },
            state,
        );
    page.run_steps(3);
    page
}

fn wheel(page: &mut Harness<'static, Page>, y: f32) {
    page.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, y),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    page.run_steps(12);
}

#[test]
fn groups_never_touch_and_every_star_is_inside_its_group() {
    let snap = fleet(400);
    for by in [By::Language, By::Domain] {
        let map = layout(&snap, by);
        assert_eq!(map.places.len(), 400);
        for (i, a) in map.clusters.iter().enumerate() {
            for b in &map.clusters[i + 1..] {
                assert!(
                    apart(a.at, b.at) > a.radius + b.radius,
                    "{} {}",
                    a.name,
                    b.name
                );
            }
        }
        for place in &map.places {
            let home = map
                .clusters
                .iter()
                .any(|cluster| apart(cluster.at, *place) <= cluster.radius + 0.001);
            assert!(home);
        }
    }
}

#[test]
fn newest_commits_sit_in_the_middle_of_a_group() {
    let snap = snap(vec![
        star("old", "Rust", &[90, 0, 0]),
        star("mid", "Rust", &[50, 1, 0]),
        star("new", "Rust", &[0, 0, 5]),
    ]);
    let map = layout(&snap, By::Language);
    let away = |name: &str| {
        let index = snap.stars.iter().position(|star| star.name == name);
        apart(map.places[index.unwrap()], map.clusters[0].at)
    };
    assert!(away("new") < away("mid") && away("mid") < away("old"));
}

#[test]
fn a_replayed_week_counts_only_the_past() {
    let star = star("a", "Rust", &[0, 4, 0, 6]);
    assert_eq!(at_week(&star, None), (10.0, true));
    assert_eq!(at_week(&star, Some(0.0)), (0.0, false));
    assert_eq!(at_week(&star, Some(0.5)), (2.0, false));
    assert_eq!(at_week(&star, Some(1.0)), (4.0, true));
    assert_eq!(at_week(&star, Some(2.0)), (4.0, false));
    assert_eq!(at_week(&star, Some(9.0)), (10.0, true));
}

#[test]
fn craft_domains_come_from_the_craft_groups() {
    assert_eq!(domain("robotcraft"), "Robotics and electronics");
    assert_eq!(domain("plex-mcp"), "MCP servers");
    assert_eq!(domain("veogen"), "Everything else");
}

#[test]
fn search_prefers_the_exact_name() {
    let snap = snap(vec![
        star("my-gitcraft", "Rust", &[9]),
        star("gitcraft-two", "Rust", &[5]),
        star("gitcraft", "Rust", &[1]),
    ]);
    assert_eq!(find(&snap.stars, "GitCraft"), (3, Some(2)));
    assert_eq!(find(&snap.stars, "gitc"), (3, Some(1)));
    assert_eq!(find(&snap.stars, " "), (0, None));
}

#[test]
fn zoom_keeps_the_point_under_the_pointer() {
    let mut sky = Sky::default();
    let pointer = Vec2::new(120.0, -40.0);
    let world = (pointer - sky.pan) / sky.zoom;
    sky.zoom_at(pointer, 2.5);
    assert!((world * sky.zoom + sky.pan - pointer).length() < 0.01);
    sky.zoom_at(pointer, 1000.0);
    assert_eq!(sky.zoom, *ZOOM.end());
}

#[test]
fn a_click_on_a_star_opens_it() {
    let mut page = page(1200.0, snap(vec![star("only", "Rust", &[3])]));
    // One star sits in the middle of the view.
    let help = page.get_by_label_contains("Group by").rect();
    let at = egui::pos2(600.0, help.bottom() + 6.0 + HEIGHT / 2.0);
    page.hover_at(at);
    page.run_steps(2);
    for pressed in [true, false] {
        page.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        page.run_steps(1);
    }
    page.run_steps(2);
    assert_eq!(page.state().opened.as_deref(), Some("only"));
}

#[test]
fn the_wheel_zooms_only_after_the_pointer_moved_onto_the_sky() {
    let mut page = page(1200.0, fleet(50));
    page.hover_at(egui::pos2(600.0, 100.0));
    page.run_steps(2);
    wheel(&mut page, -100.0);
    let scrolled = page.state().scroll;
    assert!(scrolled > 50.0, "the page scrolls: {scrolled}");
    // The sky is now under the resting pointer, and the page keeps scrolling.
    wheel(&mut page, -60.0);
    assert!(page.state().scroll > scrolled + 20.0);
    assert_eq!(page.state().sky.zoom, 1.0);
    // Rest, then move on purpose.
    page.run_steps(60);
    page.hover_at(egui::pos2(620.0, 260.0));
    page.run_steps(3);
    let scrolled = page.state().scroll;
    wheel(&mut page, 100.0);
    assert!(page.state().sky.zoom > 1.1);
    assert_eq!(page.state().scroll, scrolled);
}

#[test]
fn a_unique_search_flies_to_the_star() {
    let mut page = page(1200.0, fleet(60));
    page.state_mut().sky.search = "repo-59".into();
    let index = find(&page.state().snap.stars, "repo-59").1;
    page.state_mut().sky.fly = index;
    page.run_steps(200);
    let sky = &page.state().sky;
    let map = sky.map.as_ref().unwrap();
    let camera = Camera::new(sky, map, egui::vec2(1184.0, HEIGHT));
    let off = camera.project(map.places[index.unwrap()]).0 * sky.zoom + sky.pan;
    assert!(sky.zoom > 2.9, "{}", sky.zoom);
    assert!(off.length() < 20.0, "{off:?}");
}

#[test]
fn an_old_measurement_still_draws_and_says_how_to_get_the_replay() {
    let mut old = fleet(20);
    for star in &mut old.stars {
        star.weeks.clear();
    }
    let page = page(1000.0, old);
    assert!(page
        .query_by_label_contains("Measure again to replay")
        .is_some());
}

#[test]
fn the_sky_fits_its_width() {
    for width in [1500.0, 800.0, 450.0] {
        let page = page(width, fleet(120));
        assert!(page.state().over <= 1.0, "{width}: {}", page.state().over);
    }
}

#[test]
fn dragging_turns_the_sky_and_reset_brings_it_back() {
    let mut page = page(1200.0, fleet(50));
    let from = egui::pos2(600.0, 420.0);
    page.hover_at(from);
    page.run_steps(2);
    page.drag_at(from);
    page.run_steps(1);
    page.hover_at(from + egui::vec2(100.0, 40.0));
    page.run_steps(2);
    page.drop_at(from + egui::vec2(100.0, 40.0));
    page.run_steps(2);
    let (yaw, pitch) = (page.state().sky.yaw, page.state().sky.pitch);
    assert!(yaw > YAW + 0.5 && pitch > PITCH + 0.1, "{yaw} {pitch}");
    assert_eq!(page.state().opened, None);
    page.get_by_label("Reset view").click();
    page.run_steps(2);
    assert_eq!(page.state().sky.yaw, YAW);
}

#[test]
fn the_replay_runs_to_today_and_stops() {
    let mut page = page(1200.0, fleet(50));
    page.get_by_label("Replay 26 weeks").click();
    page.run_steps(2);
    assert!(page.state().sky.playing && page.state().sky.week.is_some());
    page.run_steps(120);
    assert!(!page.state().sky.playing && page.state().sky.week.is_none());
}

#[test]
fn the_sky_drifts_only_when_switched_on() {
    let mut page = page(1200.0, fleet(50));
    page.run_steps(20);
    assert_eq!(page.state().sky.yaw, YAW);
    page.get_by_label("Drift").click();
    page.run_steps(20);
    assert!(page.state().sky.yaw > YAW);
}

fn press(page: &mut Harness<'static, Page>, at: Pos2, button: egui::PointerButton, down: bool) {
    page.event(egui::Event::PointerButton {
        pos: at,
        button,
        pressed: down,
        modifiers: egui::Modifiers::NONE,
    });
    page.run_steps(1);
}

#[test]
fn right_drag_moves_the_sky_and_a_double_click_resets_it() {
    let mut page = page_with_frames(1200.0, fleet(50), 1.0 / 60.0);
    // The top left corner of the sky, away from every star.
    let from = egui::pos2(60.0, 300.0);
    let to = from + egui::vec2(80.0, 30.0);
    page.hover_at(from);
    page.run_steps(2);
    press(&mut page, from, egui::PointerButton::Secondary, true);
    page.hover_at(to);
    page.run_steps(2);
    press(&mut page, to, egui::PointerButton::Secondary, false);
    let sky = &page.state().sky;
    assert!((sky.pan - (to - from)).length() < 1.0, "{:?}", sky.pan);
    assert_eq!((sky.yaw, sky.pitch), (YAW, PITCH));
    for down in [true, false, true, false] {
        press(&mut page, to, egui::PointerButton::Primary, down);
    }
    page.run_steps(2);
    assert_eq!(page.state().sky.pan, Vec2::ZERO);
    assert_eq!(page.state().opened, None);
}

#[test]
fn a_double_click_on_a_star_also_opens_it() {
    let mut page = page_with_frames(1200.0, snap(vec![star("only", "Rust", &[3])]), 1.0 / 60.0);
    let help = page.get_by_label_contains("Group by").rect();
    let at = egui::pos2(600.0, help.bottom() + 6.0 + HEIGHT / 2.0);
    page.state_mut().sky.yaw = YAW + 1.0;
    page.hover_at(at);
    page.run_steps(2);
    for down in [true, false, true, false] {
        press(&mut page, at, egui::PointerButton::Primary, down);
    }
    page.run_steps(2);
    assert_eq!(page.state().sky.yaw, YAW);
    assert_eq!(page.state().opened.as_deref(), Some("only"));
}

/// Demo tours find these by id, whatever the language. Renaming one breaks them.
#[test]
fn the_controls_have_automation_ids() {
    use egui_kittest::kittest::By as Find;
    let sky = page(900.0, fleet(12));
    for id in [
        "sky.by_language",
        "sky.by_domain",
        "sky.search",
        "sky.drift",
        "sky.reset",
        "sky.replay",
        "sky.week",
    ] {
        let found = sky
            .query_all(Find::new().predicate(move |n| n.author_id() == Some(id)))
            .count();
        assert_eq!(found, 1, "{id}");
    }
}
