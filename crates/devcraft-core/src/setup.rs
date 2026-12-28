//! First-run setup answers: gh account, scan flags, timetables.
//!
//! Persisted to `{workspace}/.devcraft/setup.json` (versioned, unknown fields
//! ignored). Missing or unreadable file means "not onboarded yet" and every
//! reader falls back to compiled defaults, so the cockpit keeps working.

use crate::quiet::NoWindow;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Optional environment, hardware, IDE subscription, and locale profile
/// captured during onboarding or edited in Settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserProfile {
    /// Additional repository root directories beyond the primary workspace root.
    #[serde(default)]
    pub repo_roots: Vec<String>,
    /// Friendly host label (e.g. "Workstation", "MacBook Pro M4").
    #[serde(default)]
    pub machine_label: String,
    /// Local GPU / VRAM note (e.g. "RTX 4090 24GB", "Apple M4 32GB", "CPU only").
    #[serde(default)]
    pub gpu_model: String,
    /// Optional monthly cloud token budget in USD (0 = unset).
    #[serde(default)]
    pub cloud_budget_usd: u32,
    /// IDE / agent harness subscription tiers (e.g. "claude" -> "Max", "hermes" -> "Active").
    #[serde(default)]
    pub ide_tiers: BTreeMap<String, String>,
    /// User's city / locale for local widgets such as Lunch (e.g. "Paris", "Vienna").
    #[serde(default)]
    pub locale_city: String,
}

/// Which background scans and probes the user wants. Everything defaults to
/// on, matching cockpit behaviour before onboarding existed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanFlags {
    pub git: bool,
    pub digest: bool,
    pub docker: bool,
    pub upstream: bool,
    pub ports: bool,
    pub telemetry: bool,
    pub adn: bool,
}

impl Default for ScanFlags {
    fn default() -> Self {
        Self {
            git: true,
            digest: true,
            docker: true,
            upstream: true,
            ports: true,
            telemetry: true,
            adn: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Setup {
    pub version: u32,
    #[serde(default)]
    pub gh_account: String,
    #[serde(default)]
    pub scans: ScanFlags,
    #[serde(default = "default_digest_mins")]
    pub sched_digest_mins: u32,
    #[serde(default)]
    pub sched_html_mins: u32,
    #[serde(default = "default_staleness")]
    pub staleness_hours: u64,
    /// `owner/repo` entries whose failed runs the CI section watches.
    #[serde(default = "default_ci_watch")]
    pub ci_watch: Vec<String>,
    /// User's repos, hardware, IDE tiers, and locale profile.
    #[serde(default)]
    pub profile: UserProfile,
    /// Disk warnings per drive letter: `ignore`, `20GB` or `5%` (see `health`).
    #[serde(default)]
    pub health_drives: crate::health::DriveRules,
}

fn default_ci_watch() -> Vec<String> {
    Vec::new()
}

fn default_digest_mins() -> u32 {
    120
}

fn default_staleness() -> u64 {
    26
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            version: 1,
            gh_account: String::new(),
            scans: ScanFlags::default(),
            sched_digest_mins: default_digest_mins(),
            sched_html_mins: 0,
            staleness_hours: default_staleness(),
            ci_watch: default_ci_watch(),
            profile: UserProfile::default(),
            health_drives: Default::default(),
        }
    }
}

pub fn path(root: &Path) -> PathBuf {
    root.join(".devcraft").join("setup.json")
}

/// Load the setup. Returns `(setup, present)`: missing or corrupt files yield
/// defaults with `present = false` ("not onboarded yet"), never an error.
pub fn load(root: &Path) -> (Setup, bool) {
    match std::fs::read_to_string(path(root)) {
        Ok(text) => match serde_json::from_str::<Setup>(&text) {
            Ok(setup) => (setup, true),
            Err(_) => (Setup::default(), false),
        },
        Err(_) => (Setup::default(), false),
    }
}

pub fn save(root: &Path, setup: &Setup) -> Result<(), String> {
    let dir = root.join(".devcraft");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(setup).map_err(|e| e.to_string())?;
    std::fs::write(path(root), text).map_err(|e| e.to_string())
}

/// Whether a workspace root also carries a fleet `mcp-central-docs` checkout.
pub fn has_fleet_docs(path: &Path) -> bool {
    path.join("mcp-central-docs").is_dir()
}

/// A repos root is usable when it is an existing directory.
/// Fleet-only features activate automatically when `mcp-central-docs` is present.
pub fn validate_root(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("give a folder path".into());
    }
    let candidate = PathBuf::from(trimmed);
    if !candidate.is_dir() {
        return Err(format!("not a directory: {trimmed}"));
    }
    Ok(candidate)
}

/// Validate comma- or newline-separated extra repo root directories.
pub fn validate_repo_roots(raw: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for part in raw.split([',', '\n', ';']) {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = PathBuf::from(trimmed);
        if !path.is_dir() {
            return Err(format!("extra repo folder is not a directory: {trimmed}"));
        }
        out.push(trimmed.to_string());
    }
    Ok(out)
}

/// Pure comparison for `gh api user --jq .login` output vs the typed handle.
pub fn match_gh_login(output: &str, account: &str) -> bool {
    let got = output.trim().to_lowercase();
    let want = account.trim().to_lowercase();
    !want.is_empty() && got == want
}

/// Who `gh auth` says we are, without comparing to anything.
pub fn current_gh_user() -> Result<String, String> {
    let out = std::process::Command::new("gh")
        .no_window()
        .args(["api", "user", "--jq", ".login"])
        .output()
        .map_err(|e| format!("gh did not run: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("gh refused: {}", err.trim()));
    }
    let login = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if login.is_empty() {
        return Err("gh returned an empty login".into());
    }
    Ok(login)
}

/// Run `gh api user --jq .login` and compare to the typed handle.
pub fn validate_gh(account: &str) -> Result<String, String> {
    let want = account.trim();
    if want.is_empty() {
        return Err("give a GitHub handle".into());
    }
    if want
        .chars()
        .any(|c| !(c.is_ascii_alphanumeric() || c == '-'))
    {
        return Err("a GitHub handle is letters, digits and dashes".into());
    }
    let got = current_gh_user()?;
    if match_gh_login(&got, want) {
        Ok(got)
    } else {
        Err(format!("gh says {got}, not {want}"))
    }
}

/// Parse a bool-ish tool arg (`true/false/1/0`, case-insensitive).
pub fn parse_flag(value: &serde_json::Value) -> Option<bool> {
    match value {
        serde_json::Value::Bool(b) => Some(*b),
        serde_json::Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Some(true),
            "false" | "0" | "no" | "off" => Some(false),
            _ => None,
        },
        serde_json::Value::Number(n) => n.as_u64().map(|v| v != 0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("devcraft-setup-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".devcraft")).unwrap();
        dir
    }

    #[test]
    fn missing_file_means_defaults_and_not_present() {
        let root = scratch("missing");
        let (setup, present) = load(&root);
        assert!(!present);
        assert_eq!(setup.staleness_hours, 26);
        assert_eq!(setup.sched_digest_mins, 120);
        assert_eq!(setup.sched_html_mins, 0);
        assert!(setup.scans.git && setup.scans.adn);
        assert!(setup.ci_watch.is_empty());
        assert!(setup.profile.repo_roots.is_empty());
        assert!(setup.profile.locale_city.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn roundtrip_keeps_every_field() {
        let root = scratch("roundtrip");
        let mut tiers = BTreeMap::new();
        tiers.insert("claude".into(), "Max".into());
        tiers.insert("hermes".into(), "Active".into());
        let setup = Setup {
            gh_account: "alice".into(),
            sched_html_mins: 360,
            staleness_hours: 48,
            scans: ScanFlags {
                docker: false,
                ..Default::default()
            },
            ci_watch: vec!["alice/app".into(), "alice/lib".into()],
            profile: UserProfile {
                repo_roots: vec![root.display().to_string()],
                machine_label: "Studio".into(),
                gpu_model: "RTX 4090 24GB".into(),
                cloud_budget_usd: 100,
                ide_tiers: tiers,
                locale_city: "Paris".into(),
            },
            ..Default::default()
        };
        save(&root, &setup).unwrap();
        let (back, present) = load(&root);
        assert!(present);
        assert_eq!(back.gh_account, "alice");
        assert!(!back.scans.docker);
        assert_eq!(back.sched_html_mins, 360);
        assert_eq!(back.staleness_hours, 48);
        assert_eq!(back.ci_watch.len(), 2);
        assert_eq!(back.ci_watch[1], "alice/lib");
        assert_eq!(back.profile.locale_city, "Paris");
        assert_eq!(back.profile.gpu_model, "RTX 4090 24GB");
        assert_eq!(back.profile.cloud_budget_usd, 100);
        assert_eq!(
            back.profile.ide_tiers.get("hermes").map(String::as_str),
            Some("Active")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn root_accepts_any_directory_and_detects_fleet_docs() {
        let root = scratch("root");
        assert!(validate_root(root.to_str().unwrap()).is_ok());
        assert!(!has_fleet_docs(&root));
        std::fs::create_dir_all(root.join("mcp-central-docs")).unwrap();
        assert!(has_fleet_docs(&root));
        assert!(validate_root("").is_err());
        assert!(validate_repo_roots(root.to_str().unwrap()).unwrap().len() == 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn gh_login_match_is_case_insensitive() {
        assert!(match_gh_login("sandraschi\n", "SandraSchi"));
        assert!(!match_gh_login("someone-else", "sandraschi"));
        assert!(!match_gh_login("sandraschi", ""));
    }

    #[test]
    fn flag_parsing_accepts_words_and_numbers() {
        use serde_json::json;
        assert_eq!(parse_flag(&json!("true")), Some(true));
        assert_eq!(parse_flag(&json!("Off")), Some(false));
        assert_eq!(parse_flag(&json!(1)), Some(true));
        assert_eq!(parse_flag(&json!(0)), Some(false));
        assert_eq!(parse_flag(&json!("maybe")), None);
    }
}
