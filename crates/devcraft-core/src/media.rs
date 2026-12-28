//! The media libraries on this PC, read through MagpieCraft's command line.
//! MagpieCraft indexes the files and reads Plex, Jellyfin, Calibre and Immich;
//! DevCraft has no client for any of them and changes nothing.

use crate::quiet::NoWindow;
use serde::Serialize;
use serde_json::Value;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

const CLI: &str = "magpiecraft-mcp.exe";
const APP: &str = "magpiecraft.exe";

/// Servers shown even when they are not set up.
const SERVERS: [&str; 4] = ["plex", "calibre", "immich", "jellyfin"];

/// Most hits one search returns.
pub const HITS: usize = 50;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Kind {
    pub kind: String,
    pub items: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Server {
    pub name: String,
    pub ready: bool,
    pub version: String,
    /// What the server still needs, in MagpieCraft's words.
    pub needs: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct State {
    pub libraries: u64,
    pub items: u64,
    pub bytes: u64,
    pub last_scan: String,
    pub kinds: Vec<Kind>,
    pub servers: Vec<Server>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Hit {
    pub title: String,
    pub kind: String,
    pub library: String,
    pub folder: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Found {
    pub query: String,
    pub hits: Vec<Hit>,
    /// There are more hits than the ones listed.
    pub more: bool,
}

/// The installed program, else the one built in the checkout.
fn program(root: &Path, file: &str) -> Result<PathBuf, String> {
    let repo = root.join("magpiecraft");
    crate::storytold::bases()
        .iter()
        .map(|base| base.join("MagpieCraft"))
        .chain([repo.join("dist"), repo.join("target").join("release")])
        .map(|folder| folder.join(file))
        .find(|path| path.is_file())
        .ok_or_else(|| {
            format!(
                "{file} is neither installed nor built in {}",
                repo.display()
            )
        })
}

/// Run one read-only command and parse its JSON.
fn ask(cli: &Path, args: &[OsString]) -> Result<Value, String> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let out = std::env::temp_dir().join(format!(
        "devcraft-media-{}-{}.json",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let done = crate::export::run(cli, args, &out, true);
    let text = std::fs::read_to_string(&out).unwrap_or_default();
    let _ = std::fs::remove_file(&out);
    done?;
    serde_json::from_str(&text).map_err(|e| format!("MagpieCraft's answer is not JSON: {e}"))
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

fn parse_state(stats: &Value, onboard: &Value) -> State {
    let number = |value: &Value| value.as_u64().unwrap_or_default();
    State {
        libraries: number(&stats["libraries"]),
        items: number(&stats["items"]),
        bytes: number(&stats["bytes"]),
        last_scan: text(&stats["last_scan_at"]).chars().take(10).collect(),
        kinds: list(&stats["per_kind"])
            .map(|row| Kind {
                kind: text(&row["kind"]),
                items: number(&row["items"]),
                bytes: number(&row["bytes"]),
            })
            .collect(),
        servers: SERVERS
            .iter()
            .filter_map(|id| list(&onboard["apps"]).find(|app| app["id"] == *id))
            .map(|app| Server {
                name: text(&app["label"]),
                ready: app["state"] == "ready",
                version: text(&app["version"]),
                needs: text(&app["needs"]),
            })
            .collect(),
    }
}

fn parse_found(query: &str, answer: &Value) -> Found {
    Found {
        query: query.to_string(),
        hits: list(&answer["hits"])
            .map(|hit| Hit {
                title: text(&hit["title"]),
                kind: text(&hit["kind"]),
                library: text(&hit["library"]),
                folder: text(&hit["where_"]),
            })
            .collect(),
        more: answer["truncated"] == true,
    }
}

/// Totals per kind of media, and which media servers MagpieCraft can read.
pub fn state(root: &Path) -> Result<State, String> {
    let cli = program(root, CLI)?;
    std::thread::scope(|scope| {
        let onboard = scope.spawn(|| ask(&cli, &["onboard".into(), "--json".into()]));
        let stats = ask(&cli, &["stats".into(), "--json".into()])?;
        let onboard = onboard
            .join()
            .unwrap_or_else(|_| Err("the server check stopped".into()))?;
        Ok(parse_state(&stats, &onboard))
    })
}

/// Search titles in every library.
pub fn search(root: &Path, query: &str) -> Result<Found, String> {
    let query = query.trim();
    if query.is_empty() {
        return Err("type something to search for".into());
    }
    let args: [OsString; 6] = [
        "search".into(),
        "--json".into(),
        "--limit".into(),
        HITS.to_string().into(),
        // A query may start with a dash.
        "--".into(),
        query.into(),
    ];
    Ok(parse_found(query, &ask(&program(root, CLI)?, &args)?))
}

/// Start MagpieCraft's window.
pub fn open(root: &Path) -> Result<(), String> {
    let exe = program(root, APP)?;
    Command::new(&exe)
        .no_window()
        .current_dir(exe.parent().unwrap_or(root))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("MagpieCraft did not start: {e}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn state_has_totals_and_the_servers_in_our_order() {
        let stats = json!({ "libraries": 2, "items": 5, "bytes": 9,
            "last_scan_at": "2026-12-06T19:36:52Z",
            "per_kind": [{ "kind": "video", "items": 5, "bytes": 9, "pages": 0 }] });
        let onboard = json!({ "apps": [
            { "id": "immich", "label": "Immich", "state": "absent", "needs": "a key", "version": null },
            { "id": "komga", "label": "Komga", "state": "absent" },
            { "id": "plex", "label": "Plex", "state": "ready", "version": "1.43" }] });
        let state = parse_state(&stats, &onboard);
        assert_eq!((state.libraries, state.items), (2, 5));
        assert_eq!(state.last_scan, "2026-12-06");
        assert_eq!(state.kinds[0].kind, "video");
        let names: Vec<&str> = state.servers.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Plex", "Immich"]);
        assert!(state.servers[0].ready && !state.servers[1].ready);
        assert_eq!(state.servers[1].needs, "a key");
    }

    #[test]
    fn hits_carry_library_and_folder() {
        let found = parse_found(
            "x",
            &json!({ "truncated": true, "hits": [{ "title": "T", "kind": "comics",
                "library": "L", "where_": "A/B", "page_count": null }] }),
        );
        assert!(found.more);
        assert_eq!(found.hits[0].folder, "A/B");
        assert_eq!(parse_found("x", &json!({})).hits, Vec::new());
    }

    #[test]
    fn an_empty_search_does_not_run() {
        let error = search(Path::new("nowhere"), "  ").unwrap_err();
        assert!(error.contains("type something"));
    }

    /// Needs MagpieCraft built next to this repo.
    #[test]
    #[ignore = "needs MagpieCraft and its catalogue"]
    fn real_magpiecraft_answers() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let state = state(&root).unwrap();
        assert!(state.items > 0 && state.servers.len() == SERVERS.len());
        assert!(search(&root, "--limit").is_ok());
    }
}
