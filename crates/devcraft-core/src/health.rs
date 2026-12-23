//! Health of this PC: Windows PATH length, full disks, low memory and disk errors.
//!
//! Read only. The PATH is never changed: the report says what could be trimmed and the
//! person decides. `scripts/health_facts.ps1` reads the facts (this crate forbids `unsafe`,
//! and one fact needs a `shell32` call); everything that judges them is plain Rust here.
//!
//! Why the PATH has a length limit (BUG-125, 2026-12-24): when machine plus user PATH passed
//! about 4095 characters, Explorer's environment refresh dropped the whole user half without
//! an error, and nothing started from Explorer found Ollama, bun, cargo or npm. The 4095 is
//! inferred from that one case, so passing it is only an error when Explorer has really lost
//! entries or that could not be checked.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Longest joined PATH that Explorer is believed to refresh completely.
pub const PATH_LIMIT: usize = 4095;
/// Warn when fewer characters than this are left. An installer adds one to three entries of
/// 30 to 100 characters, so 300 leaves room for about one more installation.
pub const PATH_HEADROOM: usize = 300;

const GB: u64 = 1024 * 1024 * 1024;
/// Without a rule of its own a drive warns under 5% when that is also under 100 GB, or under
/// 10% when that is also under 20 GB: percent alone nags about terabytes that are free, and
/// gigabytes alone nag about small partitions.
const DISK_WARN: [(f64, u64); 2] = [(5.0, 100 * GB), (10.0, 20 * GB)];
/// Under 10% and under 5 GB is an error.
const DISK_ERROR: (f64, u64) = (10.0, 5 * GB);
/// Available RAM in percent of the total.
const RAM_WARN: f64 = 10.0;
const RAM_ERROR: f64 = 5.0;
/// Commit charge in percent of the commit limit. At 100% allocations fail, whatever RAM is free.
const COMMIT_WARN: f64 = 90.0;
const COMMIT_ERROR: f64 = 95.0;
/// How far back `health_facts.ps1` reads disk events.
pub const DISK_EVENT_DAYS: u32 = 7;

/// One half of the PATH as Windows would put it into an environment.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct PathValue {
    pub expanded: String,
    /// `REG_EXPAND_SZ`. Windows does not expand a `%VAR%` in a plain `REG_SZ` value.
    pub expandable: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PathFacts {
    pub machine: PathValue,
    pub user: PathValue,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DriveFacts {
    pub letter: String,
    #[serde(default)]
    pub label: String,
    pub total: u64,
    pub free: u64,
    /// False when no disk partition is behind the letter (Google Drive, `subst`): its numbers
    /// are those of another drive. None when that could not be read.
    #[serde(default)]
    pub partition: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Memory {
    pub total: u64,
    pub available: u64,
    pub commit_limit: u64,
    pub commit_free: u64,
}

/// Events of one kind on one disk.
#[derive(Debug, Clone, Deserialize)]
pub struct DiskEvents {
    pub disk: Option<u32>,
    pub id: u32,
    pub count: u32,
    pub last: String,
    /// Letters on that disk number now; Windows may renumber disks when one is replugged.
    #[serde(default)]
    pub letters: Vec<String>,
}

/// What was read from Windows. A `None` was not readable; `errors` says why.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Facts {
    pub path: Option<PathFacts>,
    /// The PATH Explorer would hand out after its next refresh.
    pub explorer_path: Option<String>,
    pub drives: Option<Vec<DriveFacts>>,
    pub memory: Option<Memory>,
    pub disk_events: Option<Vec<DiskEvents>>,
    #[serde(default)]
    pub errors: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, Serialize)]
pub struct Warning {
    pub id: String,
    pub severity: Severity,
    pub title: String,
    pub measured: String,
    pub limit: String,
    pub action: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TrimReason {
    Empty,
    Duplicate,
    Unexpanded,
    Missing,
}

/// A PATH entry that does nothing.
#[derive(Debug, Clone, Serialize)]
pub struct Trim {
    /// `machine` or `user`.
    pub half: String,
    pub entry: String,
    pub reason: TrimReason,
    pub detail: String,
    /// Characters the PATH gets shorter by, separator included.
    pub chars: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct PathReport {
    pub machine_chars: usize,
    pub user_chars: usize,
    pub total_chars: usize,
    pub limit_chars: usize,
    /// User entries missing from the PATH Explorer would hand out. None: could not be checked.
    pub lost_by_explorer: Option<Vec<String>>,
    pub trim: Vec<Trim>,
    pub trim_chars: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct DriveReport {
    pub letter: String,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub free_percent: f64,
    /// `default`, `ignore`, a threshold such as `20GB` or `5%`, or `virtual`.
    pub rule: String,
    pub full: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    /// Errors first.
    pub warnings: Vec<Warning>,
    /// Checks that could not run, with the reason. An empty `warnings` says nothing about them.
    pub not_checked: BTreeMap<String, String>,
    pub path: Option<PathReport>,
    pub drives: Vec<DriveReport>,
    pub memory: Option<Memory>,
}

/// Drive letter to `ignore`, `20GB` or `5%`.
pub type DriveRules = BTreeMap<String, String>;

enum DriveRule {
    Ignore,
    Bytes(f64),
    Percent(f64),
}

/// `F=ignore, K=ignore, D=20GB, G=5%`. Empty text clears every rule.
pub fn parse_drive_rules(text: &str) -> Result<DriveRules, String> {
    let mut rules = DriveRules::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let wrong = || format!("drive rule '{part}' must look like F=ignore, F=20GB or F=5%");
        let (drive, rule) = part.split_once('=').ok_or_else(wrong)?;
        let letter = drive.trim().trim_end_matches(':').to_ascii_uppercase();
        let rule: String = rule.split_whitespace().collect();
        let rule = match rule.to_ascii_uppercase() {
            word if word == "IGNORE" => "ignore".to_string(),
            word => word,
        };
        if letter.len() != 1 || !letter.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(wrong());
        }
        parse_rule(&rule).ok_or_else(wrong)?;
        rules.insert(letter, rule);
    }
    Ok(rules)
}

/// The text `parse_drive_rules` reads.
pub fn drive_rules_text(rules: &DriveRules) -> String {
    rules
        .iter()
        .map(|(letter, rule)| format!("{letter}={rule}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn parse_rule(rule: &str) -> Option<DriveRule> {
    if rule == "ignore" {
        return Some(DriveRule::Ignore);
    }
    let number = |text: &str| text.parse::<f64>().ok().filter(|n| *n > 0.0);
    if let Some(percent) = rule.strip_suffix('%') {
        return number(percent)
            .filter(|p| *p <= 100.0)
            .map(DriveRule::Percent);
    }
    number(rule.strip_suffix("GB")?).map(|gb| DriveRule::Bytes(gb * GB as f64))
}

/// Judge the facts. `is_dir` tells whether a PATH entry is an existing folder.
pub fn evaluate(facts: &Facts, rules: &DriveRules, is_dir: &dyn Fn(&str) -> bool) -> Report {
    let mut warnings = Vec::new();
    let path = facts
        .path
        .as_ref()
        .map(|p| judge_path(p, facts.explorer_path.as_deref(), is_dir, &mut warnings));
    let drives = judge_drives(facts.drives.as_deref(), rules, &mut warnings);
    if let Some(memory) = &facts.memory {
        judge_memory(memory, &mut warnings);
    }
    for events in facts.disk_events.iter().flatten() {
        warnings.push(disk_event_warning(events));
    }
    // Stable, so each severity keeps the order of the checks above.
    warnings.sort_by_key(|w| w.severity);

    let mut not_checked = facts.errors.clone();
    for (name, missing) in [
        ("path", facts.path.is_none()),
        ("explorer", facts.explorer_path.is_none()),
        ("drives", facts.drives.is_none()),
        ("memory", facts.memory.is_none()),
        ("disk_events", facts.disk_events.is_none()),
    ] {
        if missing {
            not_checked
                .entry(name.into())
                .or_insert_with(|| "no reading".into());
        }
    }
    Report {
        warnings,
        not_checked,
        path,
        drives,
        memory: facts.memory.clone(),
    }
}

/// Length as Windows counts it, in UTF-16 units.
fn chars(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The entries of one half. A trailing separator does not make an empty entry.
fn split(value: &str) -> Vec<&str> {
    let value = value.strip_suffix(';').unwrap_or(value);
    if value.is_empty() {
        return Vec::new();
    }
    value.split(';').collect()
}

/// One spelling per folder: no quotes, backslashes, no trailing one, lower case.
fn folder_key(entry: &str) -> String {
    entry
        .trim()
        .trim_matches('"')
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

fn keys(value: &str) -> BTreeSet<String> {
    split(value)
        .into_iter()
        .map(folder_key)
        .filter(|key| !key.is_empty())
        .collect()
}

fn judge_path(
    path: &PathFacts,
    explorer: Option<&str>,
    is_dir: &dyn Fn(&str) -> bool,
    warnings: &mut Vec<Warning>,
) -> PathReport {
    let (machine, user) = (&path.machine.expanded, &path.user.expanded);
    let (machine_chars, user_chars) = (chars(machine), chars(user));
    let separator = usize::from(machine_chars > 0 && user_chars > 0);
    let total = machine_chars + separator + user_chars;
    let trim = trim_list(path, is_dir);
    let trim_chars = trim.iter().map(|t| t.chars).sum();
    let advice = if trim.is_empty() {
        "Remove folders you no longer need from the PATH".to_string()
    } else {
        format!(
            "Remove what does nothing from the PATH: {} entries, {trim_chars} characters, are listed under trim",
            trim.len()
        )
    };
    let how = "Edit it in Windows under \"Edit the system environment variables\"; DevCraft never changes it.";

    // Entries that are also in the machine half stay available, so they are not evidence.
    let machine_keys = keys(machine);
    let own: Vec<&str> = split(user)
        .into_iter()
        .filter(|e| !folder_key(e).is_empty() && !machine_keys.contains(&folder_key(e)))
        .collect();
    let lost = explorer.map(|seen| {
        let seen = keys(seen);
        own.iter()
            .filter(|e| !seen.contains(&folder_key(e)))
            .map(|e| (*e).to_string())
            .collect::<Vec<_>>()
    });
    let lost_count = lost.as_ref().map_or(0, Vec::len);
    let limit = format!("{PATH_LIMIT} characters (inferred, BUG-125)");
    if lost_count > 0 {
        let all = lost_count == own.len();
        warnings.push(Warning {
            id: "path-lost".into(),
            severity: if all { Severity::Error } else { Severity::Warning },
            title: if all {
                "Explorer drops the whole user PATH".into()
            } else {
                "Explorer drops part of the user PATH".into()
            },
            measured: format!(
                "{lost_count} of {} user entries missing after an Explorer refresh; PATH is {total} characters",
                own.len()
            ),
            limit,
            action: format!(
                "Programs started from Explorer cannot find tools in those folders. {advice}. {how} Then restart Explorer and the affected programs."
            ),
        });
    } else if total + PATH_HEADROOM > PATH_LIMIT {
        let room = if total > PATH_LIMIT {
            format!("{} over the limit", total - PATH_LIMIT)
        } else {
            format!("{} left", PATH_LIMIT - total)
        };
        let blind_and_over = total > PATH_LIMIT && lost.is_none();
        warnings.push(Warning {
            id: "path-length".into(),
            severity: if blind_and_over {
                Severity::Error
            } else {
                Severity::Warning
            },
            title: "Windows PATH is nearly too long".into(),
            measured: format!("{total} characters, {room}"),
            limit: format!("{limit}; warns with fewer than {PATH_HEADROOM} left"),
            action: format!(
                "Past the limit Explorer drops the whole user PATH without an error. {advice}. {how}"
            ),
        });
    }
    PathReport {
        machine_chars,
        user_chars,
        total_chars: total,
        limit_chars: PATH_LIMIT,
        lost_by_explorer: lost,
        trim,
        trim_chars,
    }
}

/// Entries that do nothing. Windows searches in order, so of two equal entries the later goes.
fn trim_list(path: &PathFacts, is_dir: &dyn Fn(&str) -> bool) -> Vec<Trim> {
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    let mut trim = Vec::new();
    for (half, value) in [("machine", &path.machine), ("user", &path.user)] {
        for entry in split(&value.expanded) {
            let key = folder_key(entry);
            let found = if key.is_empty() {
                Some((TrimReason::Empty, "empty entry".to_string()))
            } else if let Some(first) = seen.get(&key) {
                Some((
                    TrimReason::Duplicate,
                    format!("already in the {first} PATH"),
                ))
            } else if key.split('%').count() > 2 {
                let why = if value.expandable {
                    "variable is not defined"
                } else {
                    "variable in a REG_SZ value, which Windows does not expand"
                };
                Some((TrimReason::Unexpanded, why.to_string()))
            } else if !is_dir(entry.trim_matches('"')) {
                Some((
                    TrimReason::Missing,
                    "folder not found, or its drive is not connected".to_string(),
                ))
            } else {
                None
            };
            if !key.is_empty() {
                seen.entry(key).or_insert(half);
            }
            if let Some((reason, detail)) = found {
                trim.push(Trim {
                    half: half.into(),
                    entry: entry.into(),
                    reason,
                    detail,
                    chars: chars(entry) + 1,
                });
            }
        }
    }
    trim
}

fn percent(part: u64, total: u64) -> f64 {
    if total == 0 {
        return 0.0;
    }
    part as f64 * 100.0 / total as f64
}

fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / GB as f64)
}

fn judge_drives(
    drives: Option<&[DriveFacts]>,
    rules: &DriveRules,
    warnings: &mut Vec<Warning>,
) -> Vec<DriveReport> {
    let mut rows = Vec::new();
    for drive in drives.unwrap_or_default().iter().filter(|d| d.total > 0) {
        let letter = drive.letter.to_ascii_uppercase();
        let free_percent = percent(drive.free, drive.total);
        let below = |(limit_percent, limit_bytes): (f64, u64)| {
            free_percent < limit_percent && drive.free < limit_bytes
        };
        // An unreadable hand-edited rule falls back to the default and keeps warning.
        let own = rules
            .get(&letter)
            .and_then(|text| parse_rule(text).map(|rule| (text, rule)));
        let (rule, full, limit) = match own {
            _ if drive.partition == Some(false) => ("virtual".to_string(), false, String::new()),
            Some((text, DriveRule::Bytes(bytes))) => (
                text.clone(),
                (drive.free as f64) < bytes,
                format!("{text} free (own threshold)"),
            ),
            Some((text, DriveRule::Percent(limit))) => (
                text.clone(),
                free_percent < limit,
                format!("{text} free (own threshold)"),
            ),
            other => (
                if other.is_some() { "ignore" } else { "default" }.to_string(),
                DISK_WARN.into_iter().any(below),
                "under 5% and 100 GB free, or under 10% and 20 GB".to_string(),
            ),
        };
        if full && rule != "ignore" {
            let name = if drive.label.is_empty() {
                format!("{letter}:")
            } else {
                format!("{letter}: ({})", drive.label)
            };
            let error = rule == "default" && below(DISK_ERROR);
            warnings.push(Warning {
                id: format!("disk-{letter}"),
                severity: if error { Severity::Error } else { Severity::Warning },
                title: format!("Disk {name} is nearly full"),
                measured: format!(
                    "{} free of {}, {free_percent:.1}%",
                    gb(drive.free),
                    gb(drive.total)
                ),
                limit,
                action: format!(
                    "Free some space or move data. If it is full on purpose, set the drive rule {letter}=ignore or a threshold such as {letter}=5GB (Telemetry page, or health_drives in devcraft_setup_set)."
                ),
            });
        }
        rows.push(DriveReport {
            letter,
            label: drive.label.clone(),
            total: drive.total,
            free: drive.free,
            free_percent,
            rule,
            full,
        });
    }
    rows
}

fn judge_memory(memory: &Memory, warnings: &mut Vec<Warning>) {
    let available = percent(memory.available, memory.total);
    if memory.total > 0 && available < RAM_WARN {
        warnings.push(Warning {
            id: "ram".into(),
            severity: if available < RAM_ERROR {
                Severity::Error
            } else {
                Severity::Warning
            },
            title: "Little RAM is available".into(),
            measured: format!(
                "{} available of {}, {available:.0}%",
                gb(memory.available),
                gb(memory.total)
            ),
            limit: format!("{RAM_WARN:.0}% available"),
            action: "Close programs you do not need; Task Manager, Processes, sorted by Memory shows the largest.".into(),
        });
    }
    let used = memory.commit_limit.saturating_sub(memory.commit_free);
    let charge = percent(used, memory.commit_limit);
    if charge > COMMIT_WARN {
        warnings.push(Warning {
            id: "commit".into(),
            severity: if charge > COMMIT_ERROR {
                Severity::Error
            } else {
                Severity::Warning
            },
            title: "Windows has nearly promised all its memory (commit charge)".into(),
            measured: format!(
                "{} of {} committed, {charge:.0}%, {} left",
                gb(used),
                gb(memory.commit_limit),
                gb(memory.commit_free)
            ),
            limit: format!("{COMMIT_WARN:.0}% of RAM plus page file"),
            action: "At 100% programs and builds fail with out of memory even while RAM is free. Close the programs with the largest Commit size (Task Manager, Details), or enlarge the page file.".into(),
        });
    }
}

fn disk_event_warning(events: &DiskEvents) -> Warning {
    let (kind, severity) = match events.id {
        7 => ("bad block", Severity::Error),
        11 => ("controller error", Severity::Warning),
        51 => ("error during a paging operation", Severity::Warning),
        52 => ("the disk predicts its own failure", Severity::Error),
        153 => ("read or write had to be retried", Severity::Warning),
        154 => ("hardware error", Severity::Error),
        _ => ("disk event", Severity::Warning),
    };
    let number = events
        .disk
        .map_or_else(|| "unknown".to_string(), |n| n.to_string());
    let place = if events.letters.is_empty() {
        format!("disk {number}, no drive letter now")
    } else {
        format!("disk {number}, now {}:", events.letters.join(": "))
    };
    Warning {
        id: format!("disk-event-{number}-{}", events.id),
        severity,
        title: format!("Windows logged disk errors on {place}"),
        measured: format!(
            "{} times event {} ({kind}) in {DISK_EVENT_DAYS} days, last {}",
            events.count, events.id, events.last
        ),
        limit: "none expected".into(),
        action: "Back up that disk, check its cable, port and power, then read its SMART values. Windows may have renumbered the disks since the event if one was replugged.".into(),
    }
}

/// Parse what `scripts/health_facts.ps1` prints.
pub fn parse_facts(text: &str) -> Result<Facts, String> {
    serde_json::from_str(text.trim().trim_start_matches('\u{feff}'))
        .map_err(|e| format!("health facts: {e}"))
}

/// Read the facts from Windows. Takes two to three seconds.
#[cfg(windows)]
pub fn read_facts() -> Result<Facts, String> {
    use std::os::windows::process::CommandExt;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", COLLECTOR])
            // A PowerShell 7 parent leaves its module folders here; 5.1 fails on them.
            .env_remove("PSModulePath")
            .creation_flags(0x0800_0000)
            .output();
        let _ = tx.send(output);
    });
    let output = rx
        .recv_timeout(std::time::Duration::from_secs(60))
        .map_err(|_| "the health check took over 60 seconds and was dropped".to_string())?
        .map_err(|e| format!("powershell did not start: {e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("the health check failed: {}", err.trim()));
    }
    parse_facts(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(not(windows))]
pub fn read_facts() -> Result<Facts, String> {
    Err("not_implemented: the PC health check reads Windows only".into())
}

#[cfg(windows)]
const COLLECTOR: &str = include_str!("../scripts/health_facts.ps1");

/// Read and judge this PC with the drive rules of the workspace. Blocks for a few seconds.
pub fn check(root: &Path) -> Report {
    let rules = crate::setup::load(root).0.health_drives;
    match read_facts() {
        Ok(facts) => evaluate(&facts, &rules, &|dir| Path::new(dir).is_dir()),
        Err(reason) => Report {
            not_checked: BTreeMap::from([("all".to_string(), reason)]),
            ..Default::default()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str) -> PathValue {
        PathValue {
            expanded: text.into(),
            expandable: true,
        }
    }

    /// `count` different entries of 40 characters, so `count * 41 - 1` in one value.
    fn entries(prefix: &str, count: usize) -> String {
        (0..count)
            .map(|n| format!("{prefix}{n:0>width$}", width = 40 - prefix.len()))
            .collect::<Vec<_>>()
            .join(";")
    }

    fn path_facts(machine: &str, user: &str, explorer: Option<&str>) -> Facts {
        Facts {
            path: Some(PathFacts {
                machine: value(machine),
                user: value(user),
            }),
            explorer_path: explorer.map(str::to_string),
            ..Default::default()
        }
    }

    fn judge(facts: &Facts) -> Report {
        evaluate(facts, &DriveRules::new(), &|_| true)
    }

    fn ids(report: &Report) -> Vec<&str> {
        report.warnings.iter().map(|w| w.id.as_str()).collect()
    }

    fn drive(letter: &str, total_gb: u64, free_gb: u64) -> DriveFacts {
        DriveFacts {
            letter: letter.into(),
            label: "Media".into(),
            total: total_gb * GB,
            free: free_gb * GB,
            partition: Some(true),
        }
    }

    fn drive_facts(drives: Vec<DriveFacts>) -> Facts {
        Facts {
            drives: Some(drives),
            ..Default::default()
        }
    }

    #[test]
    fn a_short_path_that_explorer_keeps_is_fine() {
        let report = judge(&path_facts(r"C:\a;C:\b", r"C:\c", Some(r"C:\a;C:\b;C:\c")));
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        let path = report.path.unwrap();
        assert_eq!(
            (path.machine_chars, path.user_chars, path.total_chars),
            (9, 4, 14)
        );
        assert_eq!(path.lost_by_explorer, Some(vec![]));
    }

    #[test]
    fn a_path_whose_user_half_explorer_dropped_is_an_error() {
        let (machine, user) = (entries(r"C:\m", 50), entries(r"C:\u", 51));
        let report = judge(&path_facts(&machine, &user, Some(&machine)));
        assert_eq!(ids(&report), ["path-lost"]);
        let warning = &report.warnings[0];
        assert_eq!(warning.severity, Severity::Error);
        // 50 * 41 - 1 + 1 + 51 * 41 - 1
        assert!(warning.measured.contains("4140"), "{}", warning.measured);
        assert!(
            warning.measured.contains("51 of 51"),
            "{}",
            warning.measured
        );
        assert!(warning.limit.contains("4095"), "{}", warning.limit);
        assert!(!warning.action.is_empty());
    }

    #[test]
    fn a_machine_entry_repeated_in_the_user_half_does_not_hide_a_loss() {
        let report = judge(&path_facts(r"C:\a", r"C:\A\;C:\c", Some(r"C:\a")));
        assert_eq!(ids(&report), ["path-lost"]);
        assert!(report.warnings[0].measured.contains("1 of 1"));
    }

    #[test]
    fn losing_only_some_entries_is_a_warning() {
        let report = judge(&path_facts(r"C:\a", r"C:\b;C:\c", Some(r"C:\a;C:\b")));
        assert_eq!(ids(&report), ["path-lost"]);
        assert_eq!(report.warnings[0].severity, Severity::Warning);
    }

    #[test]
    fn a_path_near_the_limit_warns_at_the_documented_headroom() {
        // Total is the machine value, one separator and the user value.
        let machine = "m".repeat(3000);
        let at = |left: usize| {
            let user = "u".repeat(PATH_LIMIT - left - 3001);
            let both = format!("{machine};{user}");
            judge(&path_facts(&machine, &user, Some(&both)))
        };
        assert!(ids(&at(PATH_HEADROOM)).is_empty());
        let near = at(PATH_HEADROOM - 1);
        assert_eq!(ids(&near), ["path-length"]);
        assert_eq!(near.warnings[0].severity, Severity::Warning);
        assert!(near.warnings[0].measured.contains("3796"));
        assert!(near.warnings[0].measured.contains("299"));
    }

    #[test]
    fn over_the_limit_is_an_error_only_when_explorer_was_not_checked() {
        let (machine, user) = (entries(r"C:\m", 50), entries(r"C:\u", 51));
        let kept = format!("{machine};{user}");
        let checked = judge(&path_facts(&machine, &user, Some(&kept)));
        assert_eq!(ids(&checked), ["path-length"]);
        assert_eq!(checked.warnings[0].severity, Severity::Warning);
        let blind = judge(&path_facts(&machine, &user, None));
        assert_eq!(ids(&blind), ["path-length"]);
        assert_eq!(blind.warnings[0].severity, Severity::Error);
    }

    #[test]
    fn duplicates_are_found_within_and_across_the_halves() {
        let report = judge(&path_facts(
            r"C:\Windows\System32;C:\WINDOWS\system32\;C:\tools",
            r#""C:/Tools";C:\mine"#,
            None,
        ));
        let path = report.path.unwrap();
        let found: Vec<_> = path
            .trim
            .iter()
            .map(|t| (t.half.as_str(), t.entry.as_str(), t.reason))
            .collect();
        assert_eq!(
            found,
            [
                ("machine", r"C:\WINDOWS\system32\", TrimReason::Duplicate),
                ("user", r#""C:/Tools""#, TrimReason::Duplicate),
            ]
        );
        assert_eq!(path.trim_chars, 21 + 11);
    }

    #[test]
    fn missing_and_empty_entries_are_listed_without_a_warning() {
        let facts = path_facts(r"C:\Program ;;C:\ok", "", Some(r"C:\Program ;;C:\ok"));
        let report = evaluate(&facts, &DriveRules::new(), &|dir| dir == r"C:\ok");
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        let reasons: Vec<_> = report.path.unwrap().trim.iter().map(|t| t.reason).collect();
        assert_eq!(reasons, [TrimReason::Missing, TrimReason::Empty]);
    }

    #[test]
    fn an_unset_half_and_a_trailing_separator_are_not_empty_entries() {
        let report = judge(&path_facts(r"C:\ok;", "", Some(r"C:\ok;")));
        assert!(report.path.unwrap().trim.is_empty());
    }

    #[test]
    fn a_variable_in_a_plain_string_value_is_unexpanded() {
        let mut facts = path_facts(r"C:\ok", "", None);
        facts.path.as_mut().unwrap().user = PathValue {
            expanded: r"%USERPROFILE%\bin".into(),
            expandable: false,
        };
        let path = judge(&facts).path.unwrap();
        assert_eq!(path.trim.len(), 1);
        assert_eq!(path.trim[0].reason, TrimReason::Unexpanded);
        assert!(path.trim[0].detail.contains("REG_SZ"));
    }

    #[test]
    fn full_disks_need_both_a_low_percentage_and_little_space() {
        let report = judge(&drive_facts(vec![
            drive("C", 2000, 300), // plenty
            drive("E", 5000, 18),  // 0.4%
            drive("F", 5000, 0),
            drive("L", 20000, 400), // 2%, but 400 GB
            drive("S", 16, 4),      // 4 GB, but 25%
            drive("D", 200, 19),    // 9.5% and under 20 GB
        ]));
        assert_eq!(ids(&report), ["disk-F", "disk-E", "disk-D"]);
        assert_eq!(report.warnings[0].severity, Severity::Error);
        assert_eq!(report.warnings[1].severity, Severity::Warning);
        assert!(report.warnings[1].measured.contains("18.0 GB"));
        assert!(report.warnings[1].measured.contains("0.4%"));
        assert_eq!(report.drives.len(), 6);
    }

    #[test]
    fn an_ignored_disk_is_listed_but_does_not_warn() {
        let rules = parse_drive_rules("F=ignore").unwrap();
        let facts = drive_facts(vec![drive("F", 5000, 0), drive("K", 2000, 0)]);
        let report = evaluate(&facts, &rules, &|_| true);
        assert_eq!(ids(&report), ["disk-K"]);
        assert_eq!(report.drives[0].rule, "ignore");
        assert!(report.drives[0].full);
    }

    #[test]
    fn a_drive_can_have_its_own_threshold() {
        let rules = parse_drive_rules("E=10GB, C=20%").unwrap();
        let facts = drive_facts(vec![drive("E", 5000, 18), drive("C", 2000, 300)]);
        let report = evaluate(&facts, &rules, &|_| true);
        assert_eq!(ids(&report), ["disk-C"]);
        assert!(report.warnings[0].limit.contains("20%"));
        let less = evaluate(&drive_facts(vec![drive("E", 5000, 9)]), &rules, &|_| true);
        assert_eq!(ids(&less), ["disk-E"]);
    }

    #[test]
    fn a_letter_without_a_partition_is_not_judged() {
        let mut google = drive("H", 2000, 1);
        google.partition = Some(false);
        let mut unknown = drive("K", 2000, 1);
        unknown.partition = None;
        let report = judge(&drive_facts(vec![google, unknown]));
        assert_eq!(ids(&report), ["disk-K"]);
        assert_eq!(report.drives[0].rule, "virtual");
    }

    #[test]
    fn drive_rules_round_trip_and_refuse_nonsense() {
        let rules = parse_drive_rules(" f: = Ignore ,D=20 gb, g=2.5%").unwrap();
        assert_eq!(drive_rules_text(&rules), "D=20GB, F=ignore, G=2.5%");
        assert!(parse_drive_rules("").unwrap().is_empty());
        for bad in [
            "F",
            "F=",
            "F=20",
            "FF=ignore",
            "1=ignore",
            "F=-5%",
            "F=101%",
            "F=xGB",
        ] {
            assert!(parse_drive_rules(bad).is_err(), "{bad}");
        }
    }

    fn memory(available_gb: u64, commit_free_gb: u64) -> Facts {
        Facts {
            memory: Some(Memory {
                total: 64 * GB,
                available: available_gb * GB,
                commit_limit: 200 * GB,
                commit_free: commit_free_gb * GB,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn low_ram_and_high_commit_warn_separately() {
        assert!(judge(&memory(10, 100)).warnings.is_empty());
        let low = judge(&memory(5, 100));
        assert_eq!(ids(&low), ["ram"]);
        assert_eq!(low.warnings[0].severity, Severity::Warning);
        assert!(low.warnings[0].measured.contains("5.0 GB"));
        assert_eq!(judge(&memory(2, 100)).warnings[0].severity, Severity::Error);
        let commit = judge(&memory(20, 15));
        assert_eq!(ids(&commit), ["commit"]);
        assert_eq!(commit.warnings[0].severity, Severity::Warning);
        assert_eq!(judge(&memory(20, 5)).warnings[0].severity, Severity::Error);
    }

    #[test]
    fn disk_events_name_the_drive_and_grade_by_kind() {
        let event = |disk, id, letters: &[&str]| DiskEvents {
            disk,
            id,
            count: 5,
            last: "2026-12-23 23:28".into(),
            letters: letters.iter().map(|l| (*l).to_string()).collect(),
        };
        let facts = Facts {
            disk_events: Some(vec![
                event(Some(3), 51, &["J"]),
                event(Some(9), 7, &[]),
                event(None, 153, &[]),
            ]),
            ..Default::default()
        };
        let report = judge(&facts);
        assert_eq!(
            ids(&report),
            [
                "disk-event-9-7",
                "disk-event-3-51",
                "disk-event-unknown-153"
            ]
        );
        assert_eq!(report.warnings[0].severity, Severity::Error);
        assert!(report.warnings[1].title.contains("J:"));
        assert!(report.warnings[1].measured.contains("5 "));
        assert!(report.warnings[0].title.contains("disk 9"));
    }

    #[test]
    fn a_check_that_could_not_run_is_named() {
        let mut facts = memory(20, 100);
        facts.errors.insert("explorer".into(), "no answer".into());
        let report = judge(&facts);
        assert!(report.warnings.is_empty());
        let names: Vec<_> = report.not_checked.keys().map(String::as_str).collect();
        assert_eq!(names, ["disk_events", "drives", "explorer", "path"]);
        assert_eq!(report.not_checked["explorer"], "no answer");
    }

    #[test]
    fn the_collector_json_is_understood() {
        let facts = parse_facts(
            r#"{"path":{"machine":{"expanded":"C:\\a","expandable":true},"user":{"expanded":"","expandable":false}},
            "explorer_path":"C:\\a","drives":[{"letter":"C","label":"","total":10,"free":5,"partition":true}],
            "memory":null,"disk_events":[{"disk":null,"id":51,"count":1,"last":"x","letters":[]}],"errors":{"memory":"denied"}}"#,
        )
        .unwrap();
        assert_eq!(facts.drives.as_ref().unwrap().len(), 1);
        assert_eq!(judge(&facts).not_checked["memory"], "denied");
        assert!(parse_facts("not json").is_err());
    }

    /// Runs the real collector. Asserts shape only: the values belong to the machine.
    #[cfg(windows)]
    #[test]
    fn the_collector_answers_on_this_machine() {
        let facts = read_facts().unwrap();
        assert!(facts.drives.is_some_and(|d| !d.is_empty()));
        assert!(facts.path.is_some_and(|p| !p.machine.expanded.is_empty()));
        assert!(facts.memory.is_some_and(|m| m.total > 0));
    }
}
