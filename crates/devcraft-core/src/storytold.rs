//! The Storytold craft apps on this PC: which are installed, in which version,
//! and which coding agents have their MCP server configured. Read-only.

use crate::agents::mcp_matrix::{self, Client, ServerEntry};
use crate::agents::AgentPaths;
use crate::quiet::NoWindow;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// One known app. `name` is its display name in Windows, `purpose` one line.
#[derive(Debug, Clone, Copy)]
pub struct App {
    pub name: &'static str,
    pub purpose: &'static str,
}

const fn app(name: &'static str, purpose: &'static str) -> App {
    App { name, purpose }
}

/// Tab title and its apps, in tab order.
pub const GROUPS: [(&str, &[App]); 5] = [
    (
        "Documents",
        &[
            app("WordCraft", "Word documents, PDF, HTML and Markdown."),
            app("PdfCraft", "Read, combine, split, sign and check PDFs."),
            app("GridCraft", "Spreadsheets: xlsx, csv, formulas, charts."),
            app("DeckCraft", "Presentations: pptx, PDF, animated GIF."),
            app("NoteCraft", "Notes."),
        ],
    ),
    (
        "Images and design",
        &[
            app("PhotoCraft", "Layered image editing, PSD included."),
            app("LightCraft", "Photo library and raw developing."),
            app("VectorCraft", "Vector drawing."),
            app("FigCraft", "Interface design and prototypes."),
            app("DesignCraft", "Page layout for print and PDF."),
        ],
    ),
    (
        "Video and sound",
        &[
            app("FilmCraft", "Video editing."),
            app("EffectCraft", "Motion graphics and compositing."),
            app("SoundCraft", "Audio editing and mixing."),
            app("AniCraft", "Animation."),
        ],
    ),
    (
        "3D and CAD",
        &[
            app("CADCraft", "2D drawings: DWG and DXF."),
            app("SolidCraft", "Parametric solid modelling, STEP and STL."),
            app("TextureCraft", "Painting textures on 3D meshes."),
            app("MaterialCraft", "Node-based materials."),
        ],
    ),
    (
        "Code and mail",
        &[
            app("Craft Anything", "Shows how a program works."),
            app("MailCraft", "Mail, calendar and contacts."),
        ],
    ),
];

/// One coding agent that has the app's MCP server in its config.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentLink {
    pub agent: String,
    pub on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub name: String,
    pub group: String,
    pub purpose: String,
    /// The program to open; `None` when the app is not installed.
    pub exe: Option<String>,
    pub version: String,
    pub agents: Vec<AgentLink>,
}

/// `Craft Anything` to `craft-anything`, the name of its programs.
fn stem(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

fn exe_in(bases: &[PathBuf], name: &str) -> Option<PathBuf> {
    let file = format!("{}.exe", stem(name));
    bases
        .iter()
        .map(|base| base.join(name).join(&file))
        .find(|path| path.is_file())
}

/// Folders that hold app folders. AniCraft installs below `ArtCraft`.
pub(crate) fn bases() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(programs) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
        out.push(programs.clone());
        out.push(programs.join("ArtCraft"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        out.push(PathBuf::from(local).join("Programs"));
    }
    out
}

/// `(display name, version)` pairs from `reg query <Uninstall> /s`.
fn parse_uninstall(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let (mut name, mut version) = (String::new(), String::new());
    // The closing key line flushes the last entry.
    for line in text.lines().chain(["HKEY_"]) {
        if line.starts_with("HKEY_") {
            if !name.is_empty() {
                out.push((std::mem::take(&mut name), std::mem::take(&mut version)));
            }
            version.clear();
        } else if let Some((key, value)) = line.trim().split_once("REG_SZ") {
            match key.trim() {
                "DisplayName" => name = value.trim().to_string(),
                "DisplayVersion" => version = value.trim().to_string(),
                _ => {}
            }
        }
    }
    out
}

fn installed_versions() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for hive in ["HKLM", "HKCU"] {
        let mut command = Command::new("reg");
        command
            .args([
                "query",
                &format!(r"{hive}\Software\Microsoft\Windows\CurrentVersion\Uninstall"),
                "/s",
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        if let Ok(done) = command.output() {
            out.extend(parse_uninstall(&String::from_utf8_lossy(&done.stdout)));
        }
    }
    out
}

fn links(name: &str, clients: &[(Client, Vec<ServerEntry>)]) -> Vec<AgentLink> {
    let cli = format!("{}-cli", stem(name));
    clients
        .iter()
        .filter_map(|(client, entries)| {
            let mut mine = entries
                .iter()
                .filter(|e| e.command.to_lowercase().contains(&cli))
                .peekable();
            mine.peek()?;
            Some(AgentLink {
                agent: client.label().to_string(),
                on: mine.any(|e| !e.disabled),
            })
        })
        .collect()
}

fn rows(
    bases: &[PathBuf],
    versions: &[(String, String)],
    clients: &[(Client, Vec<ServerEntry>)],
) -> Vec<Row> {
    let mut out = Vec::new();
    for (group, apps) in GROUPS {
        for app in apps {
            let exe = exe_in(bases, app.name);
            let version = versions
                .iter()
                .find(|(name, _)| exe.is_some() && name == app.name)
                .map_or(String::new(), |(_, version)| version.clone());
            out.push(Row {
                name: app.name.into(),
                group: group.into(),
                purpose: app.purpose.into(),
                exe: exe.map(|path| path.display().to_string()),
                version,
                agents: links(app.name, clients),
            });
        }
    }
    out
}

/// Every known app with its state on this PC.
pub fn scan() -> Vec<Row> {
    let clients = mcp_matrix::read_clients(&AgentPaths::discover());
    rows(&bases(), &installed_versions(), &clients)
}

/// Start the window of one known app.
pub fn open(name: &str) -> Result<(), String> {
    let known = GROUPS
        .iter()
        .flat_map(|(_, apps)| apps.iter())
        .find(|app| app.name == name)
        .ok_or_else(|| format!("{name} is not a known craft app"))?;
    let exe = exe_in(&bases(), known.name).ok_or_else(|| format!("{name} is not installed"))?;
    Command::new(&exe)
        .no_window()
        .current_dir(exe.parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{name} did not start: {e}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn no_app_is_listed_twice() {
        let mut names: Vec<&str> = GROUPS
            .iter()
            .flat_map(|(_, apps)| apps.iter().map(|a| a.name))
            .collect();
        let total = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), total);
    }

    #[test]
    fn uninstall_list_gives_names_and_versions() {
        let text =
            "\r\nHKEY_LOCAL_MACHINE\\X\\{1}\r\n    DisplayName    REG_SZ    Craft Anything\r\n    \
                    DisplayVersion    REG_SZ    0.7.0\r\n    Size    REG_DWORD    0x1\r\n\r\n\
                    HKEY_LOCAL_MACHINE\\X\\{2}\r\n    DisplayVersion    REG_SZ    9\r\n\r\n\
                    HKEY_LOCAL_MACHINE\\X\\{3}\r\n    DisplayName    REG_SZ    WordCraft\r\n";
        assert_eq!(
            parse_uninstall(text),
            vec![
                ("Craft Anything".to_string(), "0.7.0".to_string()),
                ("WordCraft".to_string(), String::new()),
            ]
        );
    }

    #[test]
    fn rows_show_missing_apps_and_agent_switches() {
        let base = std::env::temp_dir().join(format!("devcraft-storytold-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Craft Anything")).unwrap();
        std::fs::write(base.join("Craft Anything").join("craft-anything.exe"), "x").unwrap();
        let config = r#"{"mcp":{
            "a":{"command":["C:\\P\\craft-anything-cli.exe","mcp"],"enabled":false},
            "w":{"command":["C:\\P\\WordCraft-cli.exe","mcp"],"enabled":false},
            "w2":{"command":["C:\\P\\wordcraft-cli.exe","mcp"]}}}"#;
        let clients = vec![(
            Client::OpenCode,
            mcp_matrix::parse_client(Client::OpenCode, config),
        )];
        let versions = vec![
            ("Craft Anything".to_string(), "0.7.0".to_string()),
            ("WordCraft".to_string(), "0.21.0".to_string()),
        ];
        let rows = rows(std::slice::from_ref(&base), &versions, &clients);
        let _ = std::fs::remove_dir_all(&base);
        let row = |name: &str| rows.iter().find(|r| r.name == name).unwrap();
        assert!(row("Craft Anything").exe.is_some());
        assert_eq!(row("Craft Anything").version, "0.7.0");
        assert!(!row("Craft Anything").agents[0].on);
        assert_eq!(row("WordCraft").exe, None);
        assert_eq!(row("WordCraft").version, "");
        assert!(row("WordCraft").agents[0].on);
        assert!(row("PdfCraft").agents.is_empty());
    }

    #[test]
    fn only_known_apps_can_be_opened() {
        assert!(open("cmd").unwrap_err().contains("not a known"));
    }
}
