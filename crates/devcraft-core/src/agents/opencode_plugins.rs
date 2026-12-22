//! Read-only health check for OpenCode v2 local plugins.
//!
//! Inspects `~/.config/opencode/plugins/*.{ts,js,mts,mjs}` for the v2 default
//! definition contract (`export default Plugin.define(...)` vs legacy v1
//! `@opencode-ai/plugin` named exports) and scans the tail of
//! `~/.local/share/opencode/log/opencode.log` for recent `failed to load
//! plugin` entries that were not cleared by a later clean load.

use super::AgentPaths;
use serde::Serialize;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Maximum bytes read from the tail of `opencode.log`.
const LOG_TAIL_BYTES: u64 = 128 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PluginStatus {
    pub name: String,
    pub path: String,
    pub v2_export: bool,
    pub legacy_import: bool,
    pub last_log_error: Option<String>,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PluginHealth {
    pub plugins_dir: String,
    pub log_path: String,
    pub plugins: Vec<PluginStatus>,
    pub ok_count: usize,
    pub failed_count: usize,
    pub ok: bool,
}

/// Check OpenCode plugin health using discovered `AgentPaths`.
pub fn check(paths: &AgentPaths) -> PluginHealth {
    let plugins_dir = paths
        .opencode_config
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .join("plugins");
    let log_path = paths
        .opencode_db
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .join("log")
        .join("opencode.log");
    check_paths(&plugins_dir, &log_path)
}

/// Pure path-based check for tests and custom locations.
pub fn check_paths(plugins_dir: &Path, log_path: &Path) -> PluginHealth {
    let log_errors = parse_log_tail(log_path);
    let mut plugins = Vec::new();

    if let Ok(entries) = fs::read_dir(plugins_dir) {
        let mut files: Vec<_> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && is_plugin_file(p))
            .collect();
        files.sort();

        for path in files {
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let src = fs::read_to_string(&path).unwrap_or_default();
            let v2_export = src.contains("export default");
            let legacy_import = src.contains("@opencode-ai/plugin");
            let last_log_error = log_errors.get(&name.to_ascii_lowercase()).cloned();
            let ok = v2_export && !legacy_import && last_log_error.is_none();
            plugins.push(PluginStatus {
                name,
                path: crate::clean_display_path(&path),
                v2_export,
                legacy_import,
                last_log_error,
                ok,
            });
        }
    }

    let ok_count = plugins.iter().filter(|p| p.ok).count();
    let failed_count = plugins.len().saturating_sub(ok_count);
    PluginHealth {
        plugins_dir: crate::clean_display_path(plugins_dir),
        log_path: crate::clean_display_path(log_path),
        plugins,
        ok_count,
        failed_count,
        ok: failed_count == 0,
    }
}

fn is_plugin_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    if name.starts_with('.') || name.ends_with(".bak") {
        return false;
    }
    matches!(
        path.extension().and_then(|s| s.to_str()),
        Some("ts" | "js" | "mts" | "mjs")
    )
}

/// Read the tail of `opencode.log` and track the latest load outcome per plugin basename.
fn parse_log_tail(log_path: &Path) -> HashMap<String, String> {
    let mut errors: HashMap<String, String> = HashMap::new();
    let Ok(mut file) = File::open(log_path) else {
        return errors;
    };
    let Ok(meta) = file.metadata() else {
        return errors;
    };
    let len = meta.len();
    if len > LOG_TAIL_BYTES {
        let _ = file.seek(SeekFrom::End(-(LOG_TAIL_BYTES as i64)));
    }
    let mut buf = Vec::new();
    if file.read_to_end(&mut buf).is_err() {
        return errors;
    }
    let text = String::from_utf8_lossy(&buf);
    for line in text.lines() {
        if line.contains("msg=\"loading plugin\"") {
            if let Some(id) = extract_quoted(line, "id=\"") {
                if let Some(base) = basename_lower(&id) {
                    errors.remove(&base);
                }
            }
        } else if line.contains("message=\"failed to load plugin\"") {
            if let Some(target) = extract_quoted(line, "target=\"") {
                if let Some(base) = basename_lower(&target) {
                    let cause = extract_quoted(line, "cause=\"")
                        .unwrap_or_else(|| "failed to load plugin".to_string());
                    errors.insert(base, summarize_cause(&cause));
                }
            }
        }
    }
    errors
}

fn extract_quoted(line: &str, prefix: &str) -> Option<String> {
    let start = line.find(prefix)? + prefix.len();
    let rest = &line[start..];
    let mut out = String::new();
    let mut escaped = false;
    for ch in rest.chars() {
        if escaped {
            match ch {
                'n' => out.push(' '),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                other => out.push(other),
            }
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '"' {
            return Some(out);
        }
        out.push(ch);
    }
    None
}

fn basename_lower(path_str: &str) -> Option<String> {
    path_str
        .rsplit(['\\', '/'])
        .next()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
}

fn summarize_cause(raw: &str) -> String {
    let compact: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.chars().count() > 160 {
        let cut: String = compact.chars().take(157).collect();
        format!("{cut}...")
    } else {
        compact
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(label: &str) -> Self {
            let p = std::env::temp_dir().join(format!(
                "devcraft-oc-plugins-{}-{label}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn healthy_v2_plugin_clears_earlier_log_error() {
        let tmp = TempDir::new("healthy");
        let plugins_dir = tmp.path().join("plugins");
        fs::create_dir_all(&plugins_dir).unwrap();
        fs::write(
            plugins_dir.join("port-guard.ts"),
            "import { Plugin } from \"@opencode/plugin\"\nexport default Plugin.define({ id: \"port-guard\", setup() {} })\n",
        )
        .unwrap();
        fs::write(plugins_dir.join("port-guard.ts.20261207.bak"), "ignored").unwrap();

        let log_path = tmp.path().join("opencode.log");
        fs::write(
            &log_path,
            concat!(
                "timestamp=2026-11-06T23:28:25Z level=WARN message=\"failed to load plugin\" target=\"C:\\\\Users\\\\s\\\\.config\\\\opencode\\\\plugins\\\\port-guard.ts\" cause=\"PluginModule.LoadError: missing default\"\n",
                "timestamp=2026-12-07T13:49:30Z level=INFO msg=\"loading plugin\" id=\"C:\\\\Users\\\\s\\\\.config\\\\opencode\\\\plugins\\\\port-guard.ts\"\n",
            ),
        )
        .unwrap();

        let health = check_paths(&plugins_dir, &log_path);
        assert!(health.ok);
        assert_eq!(health.ok_count, 1);
        assert_eq!(health.failed_count, 0);
        assert_eq!(health.plugins.len(), 1);
        assert_eq!(health.plugins[0].name, "port-guard.ts");
        assert!(health.plugins[0].last_log_error.is_none());
    }

    #[test]
    fn flags_v1_plugin_and_active_load_error() {
        let tmp = TempDir::new("broken");
        let plugins_dir = tmp.path().join("plugins");
        fs::create_dir_all(&plugins_dir).unwrap();
        fs::write(
            plugins_dir.join("old-guard.ts"),
            "import { type Plugin } from \"@opencode-ai/plugin\"\nexport const OldGuard: Plugin = async () => ({})\n",
        )
        .unwrap();

        let log_path = tmp.path().join("opencode.log");
        fs::write(
            &log_path,
            "timestamp=2026-12-07T13:49:30Z level=WARN message=\"failed to load plugin\" target=\"C:\\\\Users\\\\s\\\\.config\\\\opencode\\\\plugins\\\\old-guard.ts\" cause=\"PluginModule.LoadError: Plugin must export a default definition\"\n",
        )
        .unwrap();

        let health = check_paths(&plugins_dir, &log_path);
        assert!(!health.ok);
        assert_eq!(health.ok_count, 0);
        assert_eq!(health.failed_count, 1);
        assert!(!health.plugins[0].v2_export);
        assert!(health.plugins[0].legacy_import);
        assert!(health.plugins[0]
            .last_log_error
            .as_deref()
            .unwrap_or("")
            .contains("PluginModule.LoadError"));
    }

    #[test]
    fn missing_dirs_are_safe() {
        let tmp = TempDir::new("missing");
        let health = check_paths(&tmp.path().join("missing"), &tmp.path().join("no.log"));
        assert!(health.ok);
        assert!(health.plugins.is_empty());
    }

    #[test]
    fn a_long_cause_is_cut_on_a_character() {
        let cause = "\u{fc}".repeat(200);
        let cut = summarize_cause(&cause);
        assert_eq!(cut.chars().count(), 160);
        assert!(cut.ends_with("..."));
    }
}
