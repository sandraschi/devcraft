//! Today's set lunch menus from a configurable list of restaurants.
//!
//! Two kinds of source:
//! - `html_days`: a page that lists the week as text, one German weekday
//!   heading per day (`Montag 30.November`), soups, numbered dishes and a
//!   price line (`Menü 1 11,90€ Menü 2 11,40€`). Gasthaus Orlik publishes
//!   its week like that.
//! - `image`: a weekly sheet published as a picture. The Golden Harp in
//!   Alsergrund publishes its "Wochenempfehlung" as a JPEG. DevCraft keeps
//!   the picture and shows it; it does not read the text out of it.
//!
//! Pages are fetched with curl (`curl.exe` ships with Windows 10 and later)
//! and cached under `{workspace}/.devcraft/lunch/`. Nothing is fetched unless
//! the Lunch page is turned on or a refresh is asked for.

use chrono::{DateTime, Datelike, NaiveDate, Utc, Weekday};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

/// A cached menu older than this is fetched again when the page asks.
pub const REFRESH_AFTER_MINUTES: i64 = 180;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    HtmlDays,
    Image,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LunchSource {
    /// Short id used for cache file names: letters, digits and `-`.
    pub id: String,
    pub name: String,
    pub kind: SourceKind,
    /// What is fetched: the page for `html_days`, the picture for `image`.
    pub url: String,
    /// The page a person opens to see the menu.
    #[serde(default)]
    pub page: String,
    #[serde(default)]
    pub address: String,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LunchConfig {
    /// Shows the Lunch page in the sidebar.
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub sources: Vec<LunchSource>,
}

/// Optional Vienna example preset (never loaded automatically on a naked install).
pub fn vienna_preset_sources() -> Vec<LunchSource> {
    vec![
        LunchSource {
            id: "orlik".into(),
            name: "Gasthaus Orlik".into(),
            kind: SourceKind::HtmlDays,
            url: "https://www.gasthaus-orlik.at/mittagmenues.html".into(),
            page: "https://www.gasthaus-orlik.at/mittagmenues.html".into(),
            address: "Spittelauer Platz 1, 1090 Wien".into(),
            enabled: true,
        },
        LunchSource {
            id: "golden-harp-1090".into(),
            name: "The Golden Harp Alsergrund".into(),
            kind: SourceKind::Image,
            url: "https://www.goldenharp1090.at/images/menu1090.jpg".into(),
            page: "https://www.goldenharp1090.at/wochenempfehlung.html".into(),
            address: "Alserbachstraße 37, 1090 Wien".into(),
            enabled: true,
        },
    ]
}

/// Backwards-compatible alias for the opt-in Vienna example preset.
pub fn default_sources() -> Vec<LunchSource> {
    vienna_preset_sources()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MenuItem {
    pub text: String,
    pub price_eur: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MenuDay {
    pub weekday: String,
    /// The heading as printed (`Montag 30.November`).
    pub label: String,
    pub date: Option<NaiveDate>,
    /// Soup choices (`Tagessuppe oder Rindssuppe mit Nudeln`).
    pub soup: Vec<String>,
    pub items: Vec<MenuItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SourceMenu {
    pub id: String,
    pub name: String,
    pub kind: SourceKind,
    pub page: String,
    pub address: String,
    pub fetched_at: Option<DateTime<Utc>>,
    pub days: Vec<MenuDay>,
    /// The cached picture of an `image` source.
    pub image_path: Option<String>,
    pub error: Option<String>,
}

/// Today's entry for one source.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TodayMenu {
    pub id: String,
    pub name: String,
    pub kind: SourceKind,
    pub page: String,
    pub address: String,
    pub fetched_at: Option<DateTime<Utc>>,
    pub today: Option<MenuDay>,
    /// The source lists days, but today's date is not among them (last
    /// week's page, or no lunch today).
    pub not_this_week: bool,
    pub image_path: Option<String>,
    pub error: Option<String>,
}

// ---------------------------------------------------------------- config

pub fn dir(root: &Path) -> PathBuf {
    root.join(".devcraft").join("lunch")
}

pub fn config_path(root: &Path) -> PathBuf {
    root.join(".devcraft").join("lunch.json")
}

pub fn load_config(root: &Path) -> LunchConfig {
    std::fs::read_to_string(config_path(root))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_config(root: &Path, config: &LunchConfig) -> Result<(), String> {
    for source in &config.sources {
        check_source(source)?;
    }
    let path = config_path(root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(config).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| e.to_string())
}

pub fn check_source(source: &LunchSource) -> Result<(), String> {
    if source.id.is_empty()
        || !source
            .id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(format!(
            "source id {:?}: letters, digits and - only",
            source.id
        ));
    }
    if source.name.trim().is_empty() {
        return Err(format!("source {} needs a name", source.id));
    }
    if !(source.url.starts_with("https://") || source.url.starts_with("http://"))
        || source.url.chars().any(|c| c.is_whitespace() || c == '"')
    {
        return Err(format!(
            "source {}: the URL must be http(s) without spaces",
            source.id
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------- parsing

const WEEKDAYS: [(&str, Weekday); 7] = [
    ("montag", Weekday::Mon),
    ("dienstag", Weekday::Tue),
    ("mittwoch", Weekday::Wed),
    ("donnerstag", Weekday::Thu),
    ("freitag", Weekday::Fri),
    ("samstag", Weekday::Sat),
    ("sonntag", Weekday::Sun),
];

const MONTHS: [&str; 12] = [
    "januar",
    "februar",
    "märz",
    "april",
    "mai",
    "juni",
    "juli",
    "august",
    "september",
    "oktober",
    "november",
    "dezember",
];

pub fn weekday_name(day: Weekday) -> &'static str {
    match day {
        Weekday::Mon => "Montag",
        Weekday::Tue => "Dienstag",
        Weekday::Wed => "Mittwoch",
        Weekday::Thu => "Donnerstag",
        Weekday::Fri => "Freitag",
        Weekday::Sat => "Samstag",
        Weekday::Sun => "Sonntag",
    }
}

fn decode_entities(text: &str) -> String {
    let mut out = text
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&euro;", "€")
        .replace("&auml;", "ä")
        .replace("&ouml;", "ö")
        .replace("&uuml;", "ü")
        .replace("&Auml;", "Ä")
        .replace("&Ouml;", "Ö")
        .replace("&Uuml;", "Ü")
        .replace("&szlig;", "ß");
    // Numeric entities: &#228; and &#xE4;
    while let Some(start) = out.find("&#") {
        let Some(len) = out[start..].find(';') else {
            break;
        };
        let body = &out[start + 2..start + len];
        let code = if let Some(hex) = body.strip_prefix(['x', 'X']) {
            u32::from_str_radix(hex, 16).ok()
        } else {
            body.parse::<u32>().ok()
        };
        let replacement = code.and_then(char::from_u32).map(String::from);
        match replacement {
            Some(r) => out.replace_range(start..start + len + 1, &r),
            None => break,
        }
    }
    out
}

/// The visible text of a page, one line per block: `<br>`, `</div>`, `</p>`,
/// `</li>`, `</h1>` to `</h6>` and `</tr>` end a line. Scripts and styles
/// are dropped.
pub fn html_to_lines(html: &str) -> Vec<String> {
    let lower = html.to_ascii_lowercase();
    let mut text = String::with_capacity(html.len() / 2);
    let mut i = 0;
    let bytes = html.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let rest = &lower[i..];
            let skip = [("<script", "</script>"), ("<style", "</style>")]
                .iter()
                .find(|(open, _)| rest.starts_with(open));
            if let Some((_, close)) = skip {
                i = rest
                    .find(close)
                    .map(|n| i + n + close.len())
                    .unwrap_or(bytes.len());
                continue;
            }
            let end = lower[i..]
                .find('>')
                .map(|n| i + n + 1)
                .unwrap_or(bytes.len());
            let tag = &lower[i..end];
            let breaks = tag.starts_with("<br")
                || [
                    "</div", "</p", "</li", "</tr", "</h1", "</h2", "</h3", "</h4", "</h5", "</h6",
                ]
                .iter()
                .any(|t| tag.starts_with(t));
            if breaks {
                text.push('\n');
            }
            i = end;
            continue;
        }
        let next = lower[i..].find('<').map(|n| i + n).unwrap_or(bytes.len());
        text.push_str(&html[i..next]);
        i = next;
    }
    decode_entities(&text)
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect()
}

/// `11,90€`, `€ 10,50`, `12.50 EUR` -> 11.9, 10.5, 12.5. The last price on
/// the line wins.
pub fn find_price(text: &str) -> Option<f64> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = None;
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if i + 2 < chars.len()
                && matches!(chars[i], ',' | '.')
                && chars[i + 1].is_ascii_digit()
                && chars[i + 2].is_ascii_digit()
                && chars.get(i + 3).is_none_or(|c| !c.is_ascii_digit())
            {
                let number: String = chars[start..i + 3]
                    .iter()
                    .map(|c| if *c == ',' { '.' } else { *c })
                    .collect();
                let after: String = chars[i + 3..].iter().take(5).collect();
                let before: String = chars[start.saturating_sub(3)..start].iter().collect();
                let euro = after.trim_start().starts_with('€')
                    || after.trim_start().to_ascii_uppercase().starts_with("EUR")
                    || before.contains('€');
                if euro {
                    found = number.parse().ok();
                }
                i += 3;
                continue;
            }
        }
        i += 1;
    }
    found
}

/// A price line such as `Menü 1 11,90€ Menü 2 11,40€` or
/// `Menü 1 + Menü 2 11,90€`: (menu number, price) pairs.
pub fn price_line(line: &str) -> Option<Vec<(usize, f64)>> {
    if !line.contains("Menü") || !line.contains('€') {
        return None;
    }
    let mut pairs = Vec::new();
    let mut pending = Vec::new();
    for segment in line.split("Menü").skip(1) {
        let segment = segment.trim();
        let digits: String = segment.chars().take_while(char::is_ascii_digit).collect();
        if let Ok(n) = digits.parse::<usize>() {
            pending.push(n);
        }
        if let Some(price) = find_price(segment) {
            for n in pending.drain(..) {
                pairs.push((n, price));
            }
        }
    }
    if pairs.is_empty() {
        None
    } else {
        Some(pairs)
    }
}

fn infer_year(day: u32, month: u32, today: NaiveDate) -> Option<NaiveDate> {
    let mut year = today.year();
    let diff = month as i32 - today.month() as i32;
    if diff > 6 {
        year -= 1;
    } else if diff < -6 {
        year += 1;
    }
    NaiveDate::from_ymd_opt(year, month, day)
}

/// `Montag 30.November`, `Dienstag, 01.12.`, `Mittwoch 2. Dezember`.
pub fn day_heading(line: &str, today: NaiveDate) -> Option<(Weekday, Option<NaiveDate>)> {
    let lower = line.trim().to_lowercase();
    let (name, weekday) = WEEKDAYS.iter().find(|(name, _)| lower.starts_with(name))?;
    let rest = lower[name.len()..].trim_start_matches([',', ' ', ':']);
    // A dish line that merely starts with a weekday is not a heading.
    if rest.chars().count() > 20 {
        return None;
    }
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let day = digits.parse::<u32>().ok();
    let after = rest[digits.len()..].trim_start_matches(['.', ' ']);
    // Austrian names first: Jänner and Feber.
    let month = [("jänner", 1), ("feber", 2)]
        .iter()
        .find(|(m, _)| after.starts_with(m))
        .map(|(_, n)| *n)
        .or_else(|| {
            MONTHS
                .iter()
                .position(|m| after.starts_with(m))
                .map(|i| i as u32 + 1)
        })
        .or_else(|| {
            let m: String = after.chars().take_while(char::is_ascii_digit).collect();
            m.parse::<u32>().ok().filter(|m| (1..=12).contains(m))
        });
    let date = match (day, month) {
        (Some(d), Some(m)) => infer_year(d, m, today),
        _ => None,
    };
    Some((*weekday, date))
}

fn is_stop_line(line: &str) -> bool {
    let lower = line.to_lowercase();
    [
        "preise inkl",
        "impressum",
        "zurück zum seiteninhalt",
        "änderungen vorbehalten",
    ]
    .iter()
    .any(|stop| lower.starts_with(stop))
}

fn numbered(line: &str) -> Option<&str> {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 2 {
        return None;
    }
    let rest = &line[digits..];
    rest.strip_prefix(')')
        .or_else(|| rest.strip_prefix('.'))
        .map(str::trim)
        .filter(|r| !r.is_empty())
}

/// The week of an `html_days` page.
pub fn parse_days(lines: &[String], today: NaiveDate) -> Vec<MenuDay> {
    let mut days: Vec<MenuDay> = Vec::new();
    let mut in_items = false;
    for line in lines {
        if let Some((weekday, date)) = day_heading(line, today) {
            days.push(MenuDay {
                weekday: weekday_name(weekday).to_string(),
                label: line.trim().to_string(),
                date,
                ..MenuDay::default()
            });
            in_items = false;
            continue;
        }
        let Some(day) = days.last_mut() else {
            continue;
        };
        if is_stop_line(line) {
            break;
        }
        if line.chars().all(|c| c == '*' || c == '-' || c == ' ') {
            in_items = true;
            continue;
        }
        if let Some(pairs) = price_line(line) {
            for (n, price) in pairs {
                if let Some(item) = day.items.get_mut(n.saturating_sub(1)) {
                    item.price_eur = Some(price);
                }
            }
            continue;
        }
        if let Some(text) = numbered(line) {
            in_items = true;
            day.items.push(MenuItem {
                text: text.to_string(),
                price_eur: find_price(text),
            });
            continue;
        }
        if !in_items {
            match day.soup.last_mut() {
                Some(last) if last.ends_with(" oder") || last.ends_with('/') => {
                    last.push(' ');
                    last.push_str(line);
                }
                _ => day.soup.push(line.clone()),
            }
            continue;
        }
        match day.items.last_mut() {
            Some(last) if last.price_eur.is_none() => {
                if !last.text.ends_with('/') {
                    last.text.push(' ');
                }
                last.text.push_str(line);
                if let Some(price) = find_price(line) {
                    last.price_eur = Some(price);
                }
            }
            _ => day.items.push(MenuItem {
                text: line.clone(),
                price_eur: find_price(line),
            }),
        }
    }
    days.retain(|day| !day.items.is_empty() || !day.soup.is_empty());
    days
}

/// Today's day of a source, and whether the source lists days but not today.
pub fn pick_today(days: &[MenuDay], today: NaiveDate) -> (Option<MenuDay>, bool) {
    if days.is_empty() {
        return (None, false);
    }
    let name = weekday_name(today.weekday());
    let dated = days.iter().any(|d| d.date.is_some());
    let found = days.iter().find(|d| {
        if dated {
            d.date == Some(today)
        } else {
            d.weekday == name
        }
    });
    match found {
        Some(day) => (Some(day.clone()), false),
        None => (None, true),
    }
}

// ---------------------------------------------------------------- fetching

fn curl() -> &'static str {
    if cfg!(windows) {
        "curl.exe"
    } else {
        "curl"
    }
}

/// Fetch `url` into `dest`. Returns the HTTP status.
pub fn download(url: &str, dest: &Path) -> Result<u16, String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = dest.with_extension("part");
    let mut cmd = Command::new(curl());
    cmd.args([
        "-sSL",
        "--max-time",
        "25",
        "-A",
        "DevCraft-lunch/1 (personal use)",
        "-o",
    ])
    .arg(&tmp)
    .args(["-w", "%{http_code}", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| format!("curl did not run: {e}"))?;
    let status: u16 = String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .unwrap_or(0);
    if !out.status.success() || status != 200 {
        let _ = std::fs::remove_file(&tmp);
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(if status != 0 {
            format!("HTTP {status}")
        } else {
            format!("could not fetch: {}", err.trim())
        });
    }
    std::fs::rename(&tmp, dest).map_err(|e| e.to_string())?;
    Ok(status)
}

/// Page bytes as text: UTF-8, or Windows-1252 when it is not valid UTF-8.
pub fn decode_page(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|b| char::from(*b)).collect(),
    }
}

fn image_ext(url: &str) -> &'static str {
    let lower = url.to_ascii_lowercase();
    if lower.ends_with(".png") {
        "png"
    } else {
        "jpg"
    }
}

/// Fetch and parse one source.
pub fn fetch_source(root: &Path, source: &LunchSource, today: NaiveDate) -> SourceMenu {
    let mut menu = SourceMenu {
        id: source.id.clone(),
        name: source.name.clone(),
        kind: source.kind,
        page: if source.page.is_empty() {
            source.url.clone()
        } else {
            source.page.clone()
        },
        address: source.address.clone(),
        fetched_at: None,
        days: Vec::new(),
        image_path: None,
        error: None,
    };
    if let Err(e) = check_source(source) {
        menu.error = Some(e);
        return menu;
    }
    let base = dir(root);
    match source.kind {
        SourceKind::HtmlDays => {
            let dest = base.join(format!("{}.html", source.id));
            match download(&source.url, &dest) {
                Ok(_) => {
                    menu.fetched_at = Some(Utc::now());
                    let html = std::fs::read(&dest)
                        .map(|b| decode_page(&b))
                        .unwrap_or_default();
                    menu.days = parse_days(&html_to_lines(&html), today);
                    if menu.days.is_empty() {
                        menu.error =
                            Some("the page has no weekday headings this parser knows".into());
                    }
                }
                Err(e) => menu.error = Some(e),
            }
        }
        SourceKind::Image => {
            let dest = base.join(format!("{}.{}", source.id, image_ext(&source.url)));
            match download(&source.url, &dest) {
                Ok(_) => {
                    menu.fetched_at = Some(Utc::now());
                    menu.image_path = Some(dest.to_string_lossy().into_owned());
                }
                Err(e) => {
                    menu.error = Some(e);
                    // An older picture is still better than none.
                    if dest.is_file() {
                        menu.image_path = Some(dest.to_string_lossy().into_owned());
                    }
                }
            }
        }
    }
    menu
}

fn cache_path(root: &Path) -> PathBuf {
    dir(root).join("menus.json")
}

pub fn load_cached(root: &Path) -> Vec<SourceMenu> {
    std::fs::read_to_string(cache_path(root))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Fetch every enabled source and cache the result.
pub fn refresh(root: &Path, today: NaiveDate) -> Vec<SourceMenu> {
    let config = load_config(root);
    let menus: Vec<SourceMenu> = config
        .sources
        .iter()
        .filter(|s| s.enabled)
        .map(|s| fetch_source(root, s, today))
        .collect();
    if let Ok(text) = serde_json::to_string_pretty(&menus) {
        let _ = std::fs::create_dir_all(dir(root));
        let _ = std::fs::write(cache_path(root), text);
    }
    menus
}

/// True when the cache is missing, older than three hours, from another
/// day, or names other sources than the config.
pub fn needs_refresh(root: &Path, menus: &[SourceMenu], now: DateTime<Utc>) -> bool {
    let config = load_config(root);
    let wanted: Vec<&str> = config
        .sources
        .iter()
        .filter(|s| s.enabled)
        .map(|s| s.id.as_str())
        .collect();
    let have: Vec<&str> = menus.iter().map(|m| m.id.as_str()).collect();
    if wanted != have {
        return true;
    }
    menus.iter().any(|m| match m.fetched_at {
        None => true,
        Some(at) => {
            (now - at).num_minutes() > REFRESH_AFTER_MINUTES
                || at.with_timezone(&chrono::Local).date_naive()
                    != now.with_timezone(&chrono::Local).date_naive()
        }
    })
}

pub fn today_menus(menus: &[SourceMenu], today: NaiveDate) -> Vec<TodayMenu> {
    menus
        .iter()
        .map(|m| {
            let (day, not_this_week) = pick_today(&m.days, today);
            TodayMenu {
                id: m.id.clone(),
                name: m.name.clone(),
                kind: m.kind,
                page: m.page.clone(),
                address: m.address.clone(),
                fetched_at: m.fetched_at,
                today: day,
                not_this_week,
                image_path: m.image_path.clone(),
                error: m.error.clone(),
            }
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// The structure of Gasthaus Orlik's page (markup as published, two
    /// days of dishes shortened).
    const ORLIK: &str = r#"<html><head><style>.x{}</style><script>var a = "<div>Montag 1.Januar</div>";</script></head><body>
<div class="imHeading5">Mittagsmenüs</div><div>Unsere Mittagsmenüs servieren wir von 11:00 Uhr bis 14:30 Uhr</div>
<div class="imHeading5 lh1-5 imTACenter" role="heading" aria-level="5">Montag 30.November <br></div><div class="imTACenter"><div><div data-line-height="1" class="lh1"><div><b><span class="fs14lh1"><br></span></b></div><div><b><span class="fs14lh1">Tagessuppe oder</span></b></div><div><b><span class="fs14lh1">Rindssuppe mit Nudeln</span></b></div><div><b><span class="fs14lh1">***</span></b></div><div><b><span class="fs14lh1">1) Wildragout/Reh/Hirsch/Knödel</span></b></div><div><b><span class="fs14lh1">2) Gebackenes Melanzani Cordon Bleu(Käse)/</span></b></div><div><b><span class="fs14lh1">Sauce Tartare</span></b></div></div><div><div><span class="fs14lh1 cf1">Menü 1 11,90&euro; Menü 2 11,40€ </span></div></div></div></div>
<div><div class="imHeading5" role="heading">Donnerstag 03.Dezember</div></div><div><div><b>Tagessuppe oder</b></div><div><b>Rindssuppe mit Nudeln</b></div><div><b>***</b></div><div><b>1) Gegrilltes Schweinsrückensteak/Speckfisolen/</b></div><div><b>Pfeffersauce/Braterdäpfel</b></div><div><b>2) Hausgemachter Erdäpfelpuffer/Blattsalat/Kräuterdip</b></div><div><span>Menü 1 11,90€ Menü 2 11,40€</span></div></div>
<div><div class="imHeading5">Freitag 04.Dezember</div></div><div><div>Tagessuppe oder</div><div>Rindssuppe mit Nudeln</div><div>***</div><div>1) Gebackenes Kabeljaufilet/Erdäpfelsalat</div><div>2) Spaghetti Bolognaise/frischer Parmesan</div><div>Menü 1 + Menü 2 11,90€</div></div>
<div>Preise inkl. MwSt; Änderungen vorbehalten</div><div>Impressum</div></body></html>"#;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    /// `DEVCRAFT_LUNCH_SAMPLE=<saved page> cargo test -p devcraft-core real_page
    /// -- --nocapture` parses a saved copy of a real page and prints the week.
    #[test]
    fn real_page_when_given() {
        let Ok(path) = std::env::var("DEVCRAFT_LUNCH_SAMPLE") else {
            return;
        };
        let html = decode_page(&std::fs::read(path).unwrap());
        let days = parse_days(&html_to_lines(&html), Utc::now().date_naive());
        for day in &days {
            println!("{} {:?} soup={:?}", day.label, day.date, day.soup);
            for item in &day.items {
                println!("   {:?} {}", item.price_eur, item.text);
            }
        }
        assert!(!days.is_empty());
    }

    #[test]
    fn turns_markup_into_lines() {
        let lines = html_to_lines(ORLIK);
        assert!(lines.contains(&"Montag 30.November".to_string()));
        assert!(lines.contains(&"Menü 1 11,90€ Menü 2 11,40€".to_string()));
        assert!(
            !lines.iter().any(|l| l.contains("Montag 1.Januar")),
            "script text dropped"
        );
        assert!(!lines.iter().any(|l| l.contains('<')));
        assert_eq!(html_to_lines("a&#228;b&#xFC;c &amp; d"), vec!["aäbüc & d"]);
    }

    #[test]
    fn parses_the_orlik_week() {
        let days = parse_days(&html_to_lines(ORLIK), date(2026, 12, 3));
        assert_eq!(days.len(), 3);
        let monday = &days[0];
        assert_eq!(monday.weekday, "Montag");
        assert_eq!(monday.date, Some(date(2026, 11, 30)));
        assert_eq!(monday.soup, vec!["Tagessuppe oder Rindssuppe mit Nudeln"]);
        assert_eq!(monday.items.len(), 2);
        assert_eq!(monday.items[0].text, "Wildragout/Reh/Hirsch/Knödel");
        assert_eq!(monday.items[0].price_eur, Some(11.9));
        assert_eq!(
            monday.items[1].text,
            "Gebackenes Melanzani Cordon Bleu(Käse)/Sauce Tartare"
        );
        assert_eq!(monday.items[1].price_eur, Some(11.4));
        let thursday = &days[1];
        assert_eq!(
            thursday.items[0].text,
            "Gegrilltes Schweinsrückensteak/Speckfisolen/Pfeffersauce/Braterdäpfel"
        );
        let friday = &days[2];
        assert_eq!(friday.items[0].price_eur, Some(11.9));
        assert_eq!(friday.items[1].price_eur, Some(11.9));
    }

    #[test]
    fn picks_today_by_date() {
        let days = parse_days(&html_to_lines(ORLIK), date(2026, 12, 3));
        let (today, stale) = pick_today(&days, date(2026, 12, 3));
        assert!(!stale);
        assert_eq!(today.unwrap().weekday, "Donnerstag");
        // Next Thursday the page still shows this week.
        let (today, stale) = pick_today(&days, date(2026, 12, 10));
        assert!(today.is_none());
        assert!(stale);
        // Tuesday is not on this shortened page.
        assert!(pick_today(&days, date(2026, 12, 1)).1);
        assert_eq!(pick_today(&[], date(2026, 12, 1)), (None, false));
    }

    #[test]
    fn reads_headings_and_years() {
        let dec = date(2026, 12, 3);
        assert_eq!(
            day_heading("Montag 30.November", dec),
            Some((Weekday::Mon, Some(date(2026, 11, 30))))
        );
        assert_eq!(
            day_heading("Dienstag, 01.12.", dec),
            Some((Weekday::Tue, Some(date(2026, 12, 1))))
        );
        // A January page read in late December belongs to next year.
        assert_eq!(
            day_heading("Samstag 2. Jänner", dec),
            Some((Weekday::Sat, Some(date(2027, 1, 2))))
        );
        assert_eq!(
            day_heading("Montag 1.Feber", date(2027, 1, 30)),
            Some((Weekday::Mon, Some(date(2027, 2, 1))))
        );
        assert_eq!(
            day_heading("Montag 4.Januar", dec),
            Some((Weekday::Mon, Some(date(2027, 1, 4))))
        );
        assert_eq!(day_heading("Samstag", dec), Some((Weekday::Sat, None)));
        assert_eq!(
            day_heading("Montagsmenü mit Schnitzel und Salat dazu", dec),
            None
        );
        assert_eq!(day_heading("Gulasch", dec), None);
    }

    #[test]
    fn reads_prices() {
        assert_eq!(find_price("Menü 1 11,90€"), Some(11.9));
        assert_eq!(find_price("Eiernockerl im Pfandl € 10,50"), Some(10.5));
        assert_eq!(find_price("Steak 250g 24.50 EUR"), Some(24.5));
        assert_eq!(find_price("Kasnudeln (A,C,G,O)"), None);
        assert_eq!(find_price("Tel. 0676 760 6496"), None);
        assert_eq!(find_price("1,250 kg"), None);
        assert_eq!(
            price_line("Menü 1 11,90€ Menü 2 11,40€"),
            Some(vec![(1, 11.9), (2, 11.4)])
        );
        assert_eq!(
            price_line("Menü 1 + Menü 2 11,90€"),
            Some(vec![(1, 11.9), (2, 11.9)])
        );
        assert_eq!(price_line("Unsere Mittagsmenüs servieren wir ab 11"), None);
    }

    #[test]
    fn decodes_windows_1252_pages() {
        assert_eq!(decode_page("Knödel".as_bytes()), "Knödel");
        assert_eq!(decode_page(&[b'K', b'n', 0xF6, b'd']), "Knöd");
    }

    #[test]
    fn checks_sources_and_round_trips_config() {
        for source in default_sources() {
            check_source(&source).unwrap();
        }
        let mut bad = default_sources().remove(0);
        bad.id = "orlik wien".into();
        assert!(check_source(&bad).is_err());
        bad.id = "orlik".into();
        bad.url = "file:///etc/passwd".into();
        assert!(check_source(&bad).is_err());

        let root = std::env::temp_dir().join(format!("devcraft-lunch-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let fresh = load_config(&root);
        assert!(!fresh.enabled);
        assert!(fresh.sources.is_empty());
        let mut on = fresh.clone();
        on.enabled = true;
        on.sources = vienna_preset_sources();
        on.sources[1].enabled = false;
        save_config(&root, &on).unwrap();
        assert_eq!(load_config(&root), on);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn decides_when_to_refresh() {
        let root = std::env::temp_dir().join(format!("devcraft-lunch-r-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let cfg = LunchConfig {
            enabled: true,
            sources: vienna_preset_sources(),
        };
        save_config(&root, &cfg).unwrap();
        let now = Utc::now();
        let menus: Vec<SourceMenu> = vienna_preset_sources()
            .iter()
            .map(|s| SourceMenu {
                id: s.id.clone(),
                name: s.name.clone(),
                kind: s.kind,
                page: s.page.clone(),
                address: s.address.clone(),
                fetched_at: Some(now),
                days: Vec::new(),
                image_path: None,
                error: None,
            })
            .collect();
        assert!(!needs_refresh(&root, &menus, now));
        assert!(needs_refresh(
            &root,
            &menus,
            now + chrono::Duration::hours(4)
        ));
        assert!(needs_refresh(&root, &menus[..1], now));
        assert!(needs_refresh(&root, &[], now));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn today_view_keeps_images_and_errors() {
        let menus = vec![SourceMenu {
            id: "harp".into(),
            name: "Harp".into(),
            kind: SourceKind::Image,
            page: "https://example.org".into(),
            address: String::new(),
            fetched_at: None,
            days: Vec::new(),
            image_path: Some("C:\\x.jpg".into()),
            error: Some("HTTP 404".into()),
        }];
        let today = today_menus(&menus, date(2026, 12, 3));
        assert_eq!(today[0].image_path.as_deref(), Some("C:\\x.jpg"));
        assert!(!today[0].not_this_week);
        assert_eq!(today[0].error.as_deref(), Some("HTTP 404"));
    }
}
