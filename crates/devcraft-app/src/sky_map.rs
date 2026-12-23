//! Where the stars of the night sky sit: grouping, places, and what a week shows.

use devcraft_core::craft_groups;
use devcraft_core::graphs::{GraphSnap, Star};
use std::collections::BTreeMap;

/// Angle between neighbours on a sunflower spiral.
const GOLDEN: f32 = 2.399_963;
/// Two steps with no simple relation, so a cloud of stars has no pattern.
const STEP_UP: f32 = 0.569_840;
const STEP_ROUND: f32 = 0.754_878;
/// Groups are a little flat, like the card.
pub(crate) const FLAT: f32 = 0.7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum By {
    Language,
    Domain,
}

pub(crate) type P3 = [f32; 3];

pub(crate) struct Cluster {
    pub name: String,
    pub at: P3,
    pub radius: f32,
}

/// Where every star sits. Rebuilt only for a new measurement or grouping.
pub(crate) struct Map {
    pub measured: String,
    pub by: By,
    pub clusters: Vec<Cluster>,
    /// One place per star, in the order of `GraphSnap::stars`.
    pub places: Vec<P3>,
    pub extent: f32,
}

/// Commits up to a week and whether that week had any. `None` is today: all
/// commits, and lit for the last seven days.
pub(crate) fn at_week(star: &Star, week: Option<f32>) -> (f32, bool) {
    let Some(week) = week.filter(|_| !star.weeks.is_empty()) else {
        return (star.commits as f32, star.recent);
    };
    let last = star.weeks.len() - 1;
    let whole = (week.max(0.0) as usize).min(last);
    let past: u32 = star.weeks[..=whole].iter().sum();
    let coming = star.weeks.get(whole + 1).copied().unwrap_or(0) as f32;
    let share = (week - whole as f32).clamp(0.0, 1.0);
    (past as f32 + coming * share, star.weeks[whole] > 0)
}

/// How many names match, and the best one: exact, then a name that starts with
/// the text, then the busiest.
pub(crate) fn find(stars: &[Star], text: &str) -> (usize, Option<usize>) {
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return (0, None);
    }
    let hits: Vec<(usize, String)> = stars
        .iter()
        .enumerate()
        .map(|(index, star)| (index, star.name.to_lowercase()))
        .filter(|(_, name)| name.contains(&text))
        .collect();
    let best = hits
        .iter()
        .min_by_key(|(index, name)| (*name != text, !name.starts_with(&text), *index))
        .map(|(index, _)| *index);
    (hits.len(), best)
}

pub(crate) fn language(star: &Star) -> &str {
    if star.lang.is_empty() {
        "no code"
    } else {
        &star.lang
    }
}

pub(crate) fn domain(name: &str) -> &'static str {
    let label = craft_groups::label(name);
    if craft_groups::GROUPS
        .iter()
        .any(|(title, _)| *title == label)
    {
        label
    } else if name.contains("mcp") {
        "MCP servers"
    } else {
        "Everything else"
    }
}

/// Groups as balls on a disc, the largest in the middle, none touching. In a
/// ball the checkouts with the newest commits sit nearest its centre.
pub(crate) fn layout(snap: &GraphSnap, by: By) -> Map {
    let mut groups: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, star) in snap.stars.iter().enumerate() {
        let name = match by {
            By::Language => language(star),
            By::Domain => domain(&star.name),
        };
        groups.entry(name).or_default().push(index);
    }
    let mut groups: Vec<(&str, Vec<usize>)> = groups.into_iter().collect();
    groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(b.0)));

    let mut clusters: Vec<Cluster> = Vec::new();
    let mut places = vec![[0.0; 3]; snap.stars.len()];
    for (name, mut members) in groups {
        let count = members.len() as f32;
        let radius = 0.05 + 0.16 * count.cbrt();
        let mut step = 0.0_f32;
        let at = loop {
            let angle = step * GOLDEN;
            let away = step * 0.03;
            let at = [
                angle.cos() * away,
                (angle * 3.0).sin() * away * 0.12,
                angle.sin() * away,
            ];
            let free = clusters
                .iter()
                .all(|other| apart(other.at, at) > other.radius + radius + 0.35);
            if free {
                break at;
            }
            step += 1.0;
        };
        members.sort_by_key(|index| {
            let star = &snap.stars[*index];
            let newest = star.weeks.iter().rposition(|commits| *commits > 0);
            (!star.recent, std::cmp::Reverse(newest), *index)
        });
        for (rank, index) in members.into_iter().enumerate() {
            let share = (rank as f32 + 0.5) / count;
            let away = if count == 1.0 {
                0.0
            } else {
                radius * share.cbrt()
            };
            let up = 1.0 - 2.0 * (rank as f32 * STEP_UP + 0.5).fract();
            let flat = (1.0 - up * up).sqrt();
            let angle = rank as f32 * STEP_ROUND * std::f32::consts::TAU;
            places[index] = [
                at[0] + angle.cos() * flat * away,
                at[1] + up * away * FLAT,
                at[2] + angle.sin() * flat * away,
            ];
        }
        clusters.push(Cluster {
            name: name.to_string(),
            at,
            radius,
        });
    }
    // The sky turns around its middle, not around the largest group.
    for axis in 0..3 {
        let (low, high) = clusters
            .iter()
            .fold((f32::MAX, f32::MIN), |(low, high), cluster| {
                let (at, radius) = (cluster.at[axis], cluster.radius);
                (low.min(at - radius), high.max(at + radius))
            });
        let middle = (low + high) / 2.0;
        for cluster in &mut clusters {
            cluster.at[axis] -= middle;
        }
        for place in &mut places {
            place[axis] -= middle;
        }
    }
    let extent = clusters
        .iter()
        .map(|cluster| apart(cluster.at, [0.0; 3]) + cluster.radius)
        .fold(0.1, f32::max);
    Map {
        measured: snap.generated.clone(),
        by,
        clusters,
        places,
        extent,
    }
}

pub(crate) fn apart(a: P3, b: P3) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}
