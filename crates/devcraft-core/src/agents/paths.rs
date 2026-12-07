//! Where each agent keeps its state.
//!
//! Every path is derived from the home folder (or a platform config folder)
//! and can be overridden by an environment variable, so tests and other
//! machines never depend on this one's drive layout.

use serde::Serialize;
use std::path::{Path, PathBuf};

/// What a source is, for the presence check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    File,
    Dir,
}

/// One on-disk source an Agents tab reads.
#[derive(Debug, Clone, Serialize)]
pub struct Source {
    pub agent: &'static str,
    pub name: &'static str,
    pub path: String,
    pub kind: SourceKind,
    pub present: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentPaths {
    /// OpenCode 2.x database (`opencode.db`).
    pub opencode_db: PathBuf,
    /// OpenCode user config (`opencode.json`).
    pub opencode_config: PathBuf,
    /// Antigravity IDE home (`~/.gemini/antigravity`).
    pub agy_home: PathBuf,
    /// Antigravity CLI MCP config.
    pub agy_cli_mcp_config: PathBuf,
    /// Shared agent skills (`~/.agents`).
    pub agents_dir: PathBuf,
    /// Claude Code home (`~/.claude`).
    pub claude_home: PathBuf,
    /// Claude Desktop config file.
    pub claude_desktop_config: PathBuf,
    /// Cursor MCP config.
    pub cursor_mcp: PathBuf,
    /// cursor-mcp inter-agent inbox.
    pub cursor_inbox: PathBuf,
    /// DevCraft's own cache (search indexes). Never inside an agent store.
    pub cache_dir: PathBuf,
}

impl AgentPaths {
    /// Paths for this process's environment.
    pub fn discover() -> Self {
        Self::from_env(|key| std::env::var(key).ok().filter(|v| !v.trim().is_empty()))
    }

    /// Paths from an environment lookup. Pure, so tests pass their own map.
    ///
    /// Overrides: `DEVCRAFT_OPENCODE_DB`, `DEVCRAFT_AGY_HOME`,
    /// `DEVCRAFT_CLAUDE_HOME`, `DEVCRAFT_CACHE_DIR`. Home: `USERPROFILE`, then `HOME`. With no home
    /// at all every path is relative and reported missing.
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Self {
        let home = get("USERPROFILE")
            .or_else(|| get("HOME"))
            .map(PathBuf::from)
            .unwrap_or_default();

        let opencode_db = get("DEVCRAFT_OPENCODE_DB")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let data = get("XDG_DATA_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join(".local").join("share"));
                data.join("opencode").join("opencode.db")
            });
        let config_home = get("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"));
        let opencode_config = config_home.join("opencode").join("opencode.json");

        let agy_home = get("DEVCRAFT_AGY_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".gemini").join("antigravity"));
        let agy_cli_mcp_config = home
            .join(".gemini")
            .join("antigravity-cli")
            .join("mcp_config.json");

        let claude_home = get("DEVCRAFT_CLAUDE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".claude"));
        // Claude Desktop: %APPDATA% on Windows, Application Support on macOS,
        // the XDG config folder elsewhere.
        let claude_desktop_dir = if let Some(appdata) = get("APPDATA") {
            PathBuf::from(appdata).join("Claude")
        } else if cfg!(target_os = "macos") {
            home.join("Library")
                .join("Application Support")
                .join("Claude")
        } else {
            config_home.join("Claude")
        };

        // Cache: %LOCALAPPDATA% on Windows, Library/Caches on macOS, the XDG
        // cache folder elsewhere.
        let cache_dir = get("DEVCRAFT_CACHE_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                if let Some(local) = get("LOCALAPPDATA") {
                    PathBuf::from(local).join("DevCraft").join("cache")
                } else if cfg!(target_os = "macos") {
                    home.join("Library").join("Caches").join("DevCraft")
                } else {
                    get("XDG_CACHE_HOME")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| home.join(".cache"))
                        .join("devcraft")
                }
            });

        Self {
            opencode_db,
            opencode_config,
            agy_home,
            agy_cli_mcp_config,
            agents_dir: home.join(".agents"),
            claude_home,
            claude_desktop_config: claude_desktop_dir.join("claude_desktop_config.json"),
            cursor_mcp: home.join(".cursor").join("mcp.json"),
            cursor_inbox: home.join(".cursor-mcp").join("inbox"),
            cache_dir,
        }
    }

    /// DevCraft's search index over OpenCode prose (`oc_index`).
    pub fn opencode_index(&self) -> PathBuf {
        self.cache_dir.join("opencode_search.db")
    }

    pub fn agy_summaries_db(&self) -> PathBuf {
        self.agy_home.join("conversation_summaries.db")
    }

    pub fn agy_mcp_config(&self) -> PathBuf {
        self.agy_home.join("mcp_config.json")
    }

    pub fn agy_skills_dir(&self) -> PathBuf {
        self.agents_dir.join("skills")
    }

    pub fn claude_projects(&self) -> PathBuf {
        self.claude_home.join("projects")
    }

    /// Every source the Agents area reads, with a presence check.
    pub fn sources(&self) -> Vec<Source> {
        let entries: [(&'static str, &'static str, PathBuf, SourceKind); 11] = [
            (
                "opencode",
                "database",
                self.opencode_db.clone(),
                SourceKind::File,
            ),
            (
                "opencode",
                "config",
                self.opencode_config.clone(),
                SourceKind::File,
            ),
            (
                "antigravity",
                "conversations",
                self.agy_summaries_db(),
                SourceKind::File,
            ),
            (
                "antigravity",
                "skills",
                self.agy_skills_dir(),
                SourceKind::Dir,
            ),
            (
                "antigravity",
                "ide mcp config",
                self.agy_mcp_config(),
                SourceKind::File,
            ),
            (
                "antigravity",
                "cli mcp config",
                self.agy_cli_mcp_config.clone(),
                SourceKind::File,
            ),
            (
                "claude",
                "code projects",
                self.claude_projects(),
                SourceKind::Dir,
            ),
            (
                "claude",
                "desktop config",
                self.claude_desktop_config.clone(),
                SourceKind::File,
            ),
            (
                "cursor",
                "mcp config",
                self.cursor_mcp.clone(),
                SourceKind::File,
            ),
            (
                "cursor",
                "inbox",
                self.cursor_inbox.clone(),
                SourceKind::Dir,
            ),
            ("claude", "home", self.claude_home.clone(), SourceKind::Dir),
        ];
        entries
            .into_iter()
            .map(|(agent, name, path, kind)| Source {
                agent,
                name,
                present: present(&path, kind),
                path: crate::clean_display_path(&path),
                kind,
            })
            .collect()
    }
}

fn present(path: &Path, kind: SourceKind) -> bool {
    match kind {
        SourceKind::File => path.is_file(),
        SourceKind::Dir => path.is_dir(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k: &str| map.get(k).cloned()
    }

    #[test]
    fn windows_layout_from_userprofile_and_appdata() {
        let p = AgentPaths::from_env(env(&[
            ("USERPROFILE", r"C:\Users\joe"),
            ("APPDATA", r"C:\Users\joe\AppData\Roaming"),
        ]));
        assert_eq!(
            p.opencode_db,
            PathBuf::from(r"C:\Users\joe")
                .join(".local")
                .join("share")
                .join("opencode")
                .join("opencode.db")
        );
        assert_eq!(
            p.claude_desktop_config,
            PathBuf::from(r"C:\Users\joe\AppData\Roaming")
                .join("Claude")
                .join("claude_desktop_config.json")
        );
        assert_eq!(
            p.agy_summaries_db(),
            PathBuf::from(r"C:\Users\joe")
                .join(".gemini")
                .join("antigravity")
                .join("conversation_summaries.db")
        );
        assert_eq!(
            p.cursor_mcp,
            PathBuf::from(r"C:\Users\joe")
                .join(".cursor")
                .join("mcp.json")
        );
    }

    #[test]
    fn unix_layout_from_home_and_xdg() {
        let p = AgentPaths::from_env(env(&[("HOME", "/home/joe"), ("XDG_DATA_HOME", "/data")]));
        assert_eq!(p.opencode_db, PathBuf::from("/data/opencode/opencode.db"));
        assert_eq!(
            p.opencode_config,
            PathBuf::from("/home/joe/.config/opencode/opencode.json")
        );
        assert_eq!(
            p.claude_projects(),
            PathBuf::from("/home/joe/.claude/projects")
        );
    }

    #[test]
    fn overrides_win() {
        let p = AgentPaths::from_env(env(&[
            ("HOME", "/home/joe"),
            ("DEVCRAFT_OPENCODE_DB", "/tmp/oc.db"),
            ("DEVCRAFT_AGY_HOME", "/tmp/agy"),
            ("DEVCRAFT_CLAUDE_HOME", "/tmp/claude"),
        ]));
        assert_eq!(p.opencode_db, PathBuf::from("/tmp/oc.db"));
        assert_eq!(
            p.agy_mcp_config(),
            PathBuf::from("/tmp/agy/mcp_config.json")
        );
        assert_eq!(p.claude_projects(), PathBuf::from("/tmp/claude/projects"));
    }

    #[test]
    fn cache_dir_per_platform() {
        let win = AgentPaths::from_env(env(&[
            ("USERPROFILE", r"C:\Users\joe"),
            ("LOCALAPPDATA", r"C:\Users\joe\AppData\Local"),
        ]));
        assert_eq!(
            win.opencode_index(),
            PathBuf::from(r"C:\Users\joe\AppData\Local")
                .join("DevCraft")
                .join("cache")
                .join("opencode_search.db")
        );
        let over = AgentPaths::from_env(env(&[
            ("HOME", "/home/joe"),
            ("DEVCRAFT_CACHE_DIR", "/tmp/dc"),
        ]));
        assert_eq!(over.cache_dir, PathBuf::from("/tmp/dc"));
        if !cfg!(target_os = "macos") {
            let xdg = AgentPaths::from_env(env(&[("HOME", "/home/joe")]));
            assert_eq!(xdg.cache_dir, PathBuf::from("/home/joe/.cache/devcraft"));
        }
    }

    #[test]
    fn no_drive_letters_without_a_home() {
        let p = AgentPaths::from_env(env(&[]));
        let sources = p.sources();
        assert_eq!(sources.len(), 11);
        assert!(sources.iter().all(|s| !s.present));
        assert!(sources.iter().all(|s| !s.path.contains(':')), "{sources:?}");
    }

    #[test]
    fn sources_report_presence() {
        let dir =
            std::env::temp_dir().join(format!("devcraft-agents-paths-{}", std::process::id()));
        let oc = dir.join(".local").join("share").join("opencode");
        std::fs::create_dir_all(&oc).unwrap();
        std::fs::write(oc.join("opencode.db"), b"").unwrap();
        std::fs::create_dir_all(dir.join(".claude").join("projects")).unwrap();
        let home = dir.display().to_string();
        let p = AgentPaths::from_env(env(&[("HOME", home.as_str())]));
        let present: Vec<(&str, &str)> = p
            .sources()
            .iter()
            .filter(|s| s.present)
            .map(|s| (s.agent, s.name))
            .collect();
        assert!(present.contains(&("opencode", "database")));
        assert!(present.contains(&("claude", "code projects")));
        assert!(!present.contains(&("cursor", "mcp config")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
