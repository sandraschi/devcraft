//! What an MCP client may touch, and what counts as a failure.
//!
//! - [`lock`]: the folder lock (`--allow-path`). Paths are checked and handed on in their resolved
//!   form, so what was checked is what gets opened. The workspace itself, links in it, and places
//!   a tool uses without being told are checked too.
//! - [`failed`]: whether a result that came back as JSON is a failure.
//!
//! The lock is about files. Services, processes, network addresses and what a repository's own
//! scripts do when they are started are not limited by it. A hard link is a second name of the
//! same file and cannot be told from the first. A repository's own git settings can name further
//! places; only the pointers of worktrees and submodules are followed here. Usage meters read numbers from the coding agents'
//! folders; the sessions, skills and settings in there are only given out when the lock allows
//! those folders.

use craft_biz::confine::{lexical_safety_check, Confinement};
use devcraft_core::agents::AgentPaths;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

fn text<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn shown(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A path that may not exist yet: its nearest existing folder decides.
fn check_target(lock: &Confinement, path: &Path) -> Result<PathBuf, String> {
    let whole = shown(path);
    lexical_safety_check(&whole)?;
    if path.file_name().is_none() || path.exists() {
        return lock.check(&whole, false);
    }
    let mut missing = Vec::new();
    let mut at = path.to_path_buf();
    loop {
        let parent = match at.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        if parent.exists() {
            break;
        }
        // A `..` below a folder that does not exist cannot be resolved, so it is not guessed.
        let Some(Component::Normal(name)) = at.components().next_back() else {
            return Err(format!("refused: {whole} cannot be resolved"));
        };
        missing.push(name.to_os_string());
        at = parent;
    }
    if at.file_name().is_none() {
        return Err(format!("refused: {whole} cannot be resolved"));
    }
    let mut resolved = lock.check(&shown(&at), true)?;
    for name in missing.iter().rev() {
        resolved.push(name);
    }
    Ok(resolved)
}

/// Whether this is a web address with a host. `http://../../x` is none: Windows takes it as a
/// path that leads out of the current folder.
fn is_web_address(raw: &str) -> bool {
    let Some(rest) = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))
    else {
        return false;
    };
    if raw.contains('\\') || raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    host.starts_with(|c: char| c.is_alphanumeric() || c == '[')
}

/// Check one call against the folder lock. Returns the arguments with their paths resolved.
///
/// # Errors
/// When a path or the workspace is outside the allowed folders, an argument is not in the tool's
/// schema, or the tool would start a program or open data the lock does not cover.
pub fn lock(
    lock: &Confinement,
    workspace: &Path,
    tool: &str,
    args: &Value,
    schema: Option<&Value>,
) -> Result<Value, String> {
    if lock.0.is_none() {
        return Ok(args.clone());
    }
    let known = schema.and_then(|s| s["properties"].as_object());
    for (key, value) in args.as_object().into_iter().flatten() {
        if !known.is_some_and(|k| k.contains_key(key)) {
            return Err(format!(
                "{tool} has no argument `{key}`; while this server is locked to folders, unknown arguments are refused"
            ));
        }
        // It would be replaced by a place the tool picks itself.
        let place = matches!(key.as_str(), "path" | "root" | "repo" | "repo_roots");
        if place && !value.is_null() && !value.is_string() {
            return Err(format!("refused: `{key}` must be text"));
        }
    }

    let mut out = args.clone();
    match tool {
        "devcraft_audit_fleet" => {
            if let Some(raw) = text(args, "root").filter(|r| *r != "..") {
                let root = lock.check(raw, false)?;
                check_scan(lock, &root)?;
                out["root"] = json!(shown(&root));
                return Ok(out);
            }
        }
        "devcraft_sandbox_run" => {
            let repo = lock.check(text(args, "repo").unwrap_or("."), false)?;
            check_links(lock, &repo, usize::MAX)?;
            if text(args, "image").is_some_and(|i| i.starts_with('-')) {
                return Err("refused: that is an option for Docker, not an image".to_string());
            }
            out["repo"] = json!(shown(&repo));
            return Ok(out);
        }
        // These work on services, not on files.
        "devcraft_restart_service" => return Ok(out),
        "devcraft_checkpoint_worktree" => {
            let mut files = Vec::new();
            for raw in file_list(args)? {
                files.push(shown(&lock.check(&raw, false)?));
            }
            out["files"] = json!(files);
        }
        "devcraft_reveal" => {
            if let Some(raw) = text(args, "path") {
                out["path"] = json!(if is_web_address(raw) {
                    raw.to_string()
                } else {
                    shown(&lock.check(raw, false)?)
                });
            }
        }
        "devcraft_setup_set" => {
            for raw in text(args, "repo_roots")
                .unwrap_or("")
                .split([',', '\n', ';'])
            {
                if !raw.trim().is_empty() {
                    lock.check(raw.trim(), false)?;
                }
            }
        }
        "devcraft_nssm_install" => return Err(service(tool)),
        "devcraft_nssm_edit" => {
            let runs = [
                "application",
                "parameters",
                "directory",
                "stdout",
                "stderr",
                "env_extra",
            ];
            if runs.iter().any(|key| !args[*key].is_null()) {
                return Err(service(tool));
            }
        }
        "devcraft_analyze" | "devcraft_logs" | "devcraft_media" | "devcraft_nssm_health" => {
            return Err(format!(
                "refused: {tool} reads logs or media all over the PC, and this server is locked to folders"
            ));
        }
        "devcraft_agy_skill_install" if text(args, "repo").is_some_and(|r| !is_web_address(r)) => {
            return Err("refused: a skill can only come from a web address while this server is locked to folders".to_string());
        }
        _ => {}
    }

    for place in agent_places(tool, args, &AgentPaths::discover()) {
        check_target(lock, &place)
            .and_then(|place| check_links(lock, &place, usize::MAX))
            .map_err(|e| format!("{tool} works with data outside the workspace: {e}"))?;
    }
    check_workspace(lock, workspace)?;
    if matches!(
        tool,
        "devcraft_release_all" | "devcraft_release_stale_claims"
    ) {
        // They write into every repository that is held.
        for repo in std::fs::read_dir(workspace).into_iter().flatten().flatten() {
            check_links(lock, &repo.path().join(".stig"), usize::MAX)?;
        }
    }
    let repo = match tool {
        // A web address, and a mere label.
        "devcraft_agy_skill_install" | "devcraft_todo_add" => None,
        // The card of a repository carries its name, and moving it can claim the repository.
        "devcraft_move" => text(args, "card").filter(|card| !card.contains([':', '/'])),
        _ => text(args, "repo"),
    };
    if let Some(repo) = repo {
        let folder = check_repo(lock, workspace, repo)?;
        if tool == "devcraft_export" {
            check_tracked(lock, &folder)?;
        }
    }
    Ok(out)
}

fn service(tool: &str) -> String {
    format!("refused: {tool} would let a service run any program with its own rights, and this server is locked to folders")
}

/// Take out of an answer what the lock does not allow. The doctor quotes the log of OpenCode and
/// lists its plugins; the rest of it is about this server.
pub fn trim(lock: &Confinement, tool: &str, value: &mut Value) {
    if tool != "devcraft_doctor" || lock.0.is_none() {
        return;
    }
    let paths = AgentPaths::discover();
    let places = [
        (&paths.opencode_config, "plugins"),
        (&paths.opencode_db, "log"),
    ];
    let allowed = places.iter().all(|(file, part)| {
        let place = file.parent().unwrap_or(file).join(part);
        check_target(lock, &place)
            .and_then(|place| check_links(lock, &place, usize::MAX))
            .is_ok()
    });
    if !allowed {
        value["opencode_plugins"] = json!("not shown: outside the allowed folders");
    }
}

/// The files a snapshot is asked to keep.
///
/// # Errors
/// When this is no list of text, or an empty one: then nothing would be saved, and that must not
/// look like success.
pub fn file_list(args: &Value) -> Result<Vec<String>, String> {
    let files = args["files"].as_array().filter(|files| !files.is_empty());
    files
        .into_iter()
        .flatten()
        .map(|file| file.as_str().map(str::to_string))
        .collect::<Option<Vec<String>>>()
        .filter(|files| !files.is_empty())
        .ok_or("refused: `files` must be a list with the paths of the files to keep".to_string())
}

/// Files and folders outside the workspace, mostly of the coding agents, that a tool gives out
/// or changes.
fn agent_places(tool: &str, args: &Value, paths: &AgentPaths) -> Vec<PathBuf> {
    let configs = [
        paths.opencode_config.clone(),
        paths.agy_mcp_config(),
        paths.agy_cli_mcp_config.clone(),
        paths.claude_desktop_config.clone(),
        paths.cursor_mcp.clone(),
    ];
    match tool {
        "devcraft_opencode_sessions"
        | "devcraft_opencode_session"
        | "devcraft_opencode_stats"
        | "devcraft_opencode_session_update"
        | "devcraft_opencode_session_delete" => vec![paths.opencode_db.clone()],
        "devcraft_opencode_search" => vec![paths.opencode_db.clone(), paths.opencode_index()],
        // A sign-in that has run out is renewed in this file.
        "devcraft_claude_usage" if args["pull"] == true || args["pull"] == "true" => {
            vec![paths.claude_home.join(".credentials.json")]
        }
        "devcraft_agy_conversations" => vec![paths.agy_home.clone()],
        "devcraft_agy_skills" | "devcraft_agy_skill_install" | "devcraft_agy_skill_delete" => {
            vec![paths.agents_dir.clone()]
        }
        "devcraft_claude_sessions" => vec![paths.claude_home.clone()],
        "devcraft_agents_overview" => vec![
            paths.opencode_db.clone(),
            paths.agy_home.clone(),
            paths.claude_home.clone(),
            paths.cursor_inbox.clone(),
        ],
        "devcraft_mcp_matrix" | "devcraft_mcp_copy_server" => configs.to_vec(),
        _ => Vec::new(),
    }
}

/// The workspace, as far as DevCraft reads it by itself, is inside the allowed folders.
///
/// # Errors
/// When it is outside, or a link in it leads outside.
pub fn check_workspace(lock: &Confinement, workspace: &Path) -> Result<(), String> {
    if lock.0.is_none() {
        return Ok(());
    }
    let root = lock
        .check(&shown(workspace), false)
        .map_err(|e| format!("the workspace: {e}"))?;
    check_scan(lock, &root)?;
    // Written to, also below folders that a tool makes itself.
    check_links(lock, &root.join(".devcraft"), usize::MAX)?;
    check_links(lock, &root.join("_upstream"), 2)?;
    // Reports, logs and the digest.
    let docs = root.join("mcp-central-docs");
    check_links(lock, &docs, 1)?;
    for part in [
        "operations",
        "fleet-gate",
        "logs",
        "patterns",
        "projects",
        "reports",
    ] {
        check_links(lock, &docs.join(part), 3)?;
    }
    Ok(())
}

/// A folder of repositories: a scan looks at each one and at the files on its top level.
fn check_scan(lock: &Confinement, root: &Path) -> Result<(), String> {
    check_links(lock, root, 2)
}

/// `repo` is the name of a folder in the workspace, or not a place at all (a board card).
fn check_repo(lock: &Confinement, workspace: &Path, repo: &str) -> Result<PathBuf, String> {
    let mut parts = Path::new(repo).components();
    let one_name = matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(_)), None)
    );
    if !one_name || repo.contains(['/', '\\']) {
        return Err(format!(
            "refused: `{repo}` is not the name of a repository in the workspace"
        ));
    }
    let folder = workspace.join(repo);
    if !folder.exists() {
        return Ok(folder);
    }
    let folder = lock.check(&shown(&folder), false)?;
    check_links(lock, &folder, usize::MAX)?;
    Ok(folder)
}

/// Folders of build output, packages and git, where a search for links would take too long.
const SKIPPED: [&str; 4] = ["target", ".git", "node_modules", ".venv"];

fn is_skipped(name: &str) -> bool {
    SKIPPED.iter().any(|skip| skip.eq_ignore_ascii_case(name))
}

/// An export reads the files git knows, also those in folders that [`check_links`] skips.
fn check_tracked(lock: &Confinement, repo: &Path) -> Result<(), String> {
    // Without git the export finds no files either.
    let files = devcraft_core::convert_jobs::tracked(repo, &["*"]).unwrap_or_default();
    for file in files {
        if file.split('/').any(is_skipped) {
            lock.check(&shown(&repo.join(file)), false)?;
        }
    }
    Ok(())
}

/// The folder of git, or the file `.git` that names it. That folder can name another one, with
/// the branches and commits.
fn check_git(lock: &Confinement, git: &Path, folder: bool) -> Result<(), String> {
    let own = if folder {
        Some(git.to_path_buf())
    } else {
        named_folder(lock, git)?
    };
    let Some(own) = own else {
        return Ok(());
    };
    let shared = named_folder(lock, &own.join("commondir"))?;
    for place in [Some(own), shared].into_iter().flatten() {
        walk(lock, &place, 1, false)?;
        walk(lock, &place.join("refs"), usize::MAX, false)?;
        walk(lock, &place.join("objects"), 1, false)?;
    }
    Ok(())
}

/// The folder that a file of git names, if both are there.
fn named_folder(lock: &Confinement, file: &Path) -> Result<Option<PathBuf>, String> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("refused: {}: {e}", file.display())),
    };
    let named = text.trim();
    // Git reads up to a zero byte, so the rest would hide what it opens.
    if named.contains(char::is_control) {
        return Err(format!("refused: {} is not one path", file.display()));
    }
    let named = named.strip_prefix("gitdir:").unwrap_or(named).trim();
    let place = file.parent().unwrap_or(file).join(named);
    lexical_safety_check(&shown(&place))?;
    if !place.exists() {
        return Ok(None);
    }
    lock.check(&shown(&place), false)
        .map(Some)
        .map_err(|e| format!("{} names another folder: {e}", file.display()))
}

/// Most entries looked at in one folder tree before giving up.
const MAX_ENTRIES: usize = 200_000;

/// Refuse a folder tree with a link that leads out of the allowed folders, `depth` levels deep.
/// Of the [`SKIPPED`] folders only build output is looked into, as far as the finished programs.
fn check_links(lock: &Confinement, folder: &Path, depth: usize) -> Result<(), String> {
    walk(lock, folder, depth, true)
}

/// `git`: also look at what a `.git` in there names.
fn walk(lock: &Confinement, folder: &Path, depth: usize, git: bool) -> Result<(), String> {
    let mut open = vec![(folder.to_path_buf(), depth)];
    let mut followed = HashSet::new();
    let mut seen = 0_usize;
    while let Some((dir, left)) = open.pop() {
        // Not a folder, not there yet, or not readable: then nothing can be reached through it.
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                return Err(format!(
                    "refused: {} holds too many files to check for links",
                    folder.display()
                ));
            }
            // On Windows this comes with the listing, so a large workspace is quick.
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_git = git && name.eq_ignore_ascii_case(".git");
            if is_link(&meta) {
                // A link to nowhere is refused too: writing through it would create its target.
                let target = lock
                    .check(&shown(&path), false)
                    .map_err(|e| format!("{} is a link: {e}", path.display()))?;
                // There may be further links behind it, also back to where it came from.
                if is_git {
                    check_git(lock, &target, target.is_dir())?;
                } else if left > 1 && target.is_dir() && followed.insert(target.clone()) {
                    open.push((target, left - 1));
                }
            } else if is_git {
                check_git(lock, &path, meta.is_dir())?;
            } else if meta.is_dir() {
                let deeper = if name.eq_ignore_ascii_case("target") {
                    2.min(left - 1)
                } else if is_skipped(&name) {
                    0
                } else {
                    left - 1
                };
                if deeper > 0 {
                    open.push((path, deeper));
                }
            }
        }
    }
    Ok(())
}

fn is_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Junctions are reparse points, not symlinks. Files kept in the cloud are too; they
        // resolve to themselves and pass.
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

/// Whether a result means the call did not do what it was asked.
#[must_use]
pub fn failed(tool: &str, args: &Value, value: &Value) -> bool {
    let told = |key: &str| value.get(key).is_some_and(|v| !v.is_null());
    match tool {
        "devcraft_sandbox_run" => value["exit_code"] != 0,
        "devcraft_craft_smoke" | "devcraft_craft_build" => {
            value["exit"].as_i64().is_some_and(|code| code != 0)
        }
        // A stop that fails is normal: the service was not running.
        "devcraft_restart" | "devcraft_restart_service" => {
            value["start_success"] == false
                || value["final_state"] != "RUNNING"
                || (told_number(args, "expected_port") && value["port_listening"] == false)
        }
        "devcraft_nssm_install"
        | "devcraft_nssm_edit"
        | "devcraft_nssm_remove"
        | "devcraft_nssm_control" => value["ok"] == false,
        "devcraft_kill_stale_processes" => {
            value["failed"].as_array().is_some_and(|f| !f.is_empty())
        }
        "devcraft_checkpoint_worktree" => {
            value["not_saved"].as_array().is_some_and(|f| !f.is_empty())
        }
        "devcraft_adn_search" => {
            value["up"] == false
                || !value["result"]["error"].is_null()
                || value["result"]["result"]["isError"] == true
        }
        "devcraft_focus" => value["opened"]["opened"] == false,
        "devcraft_claude_usage" => told("pull_error"),
        "devcraft_runway" => value["refresh_note"]
            .as_str()
            .is_some_and(|note| note.starts_with("refresh failed")),
        _ => false,
    }
}

fn told_number(args: &Value, key: &str) -> bool {
    args.get(key).is_some_and(Value::is_number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_web_address_has_a_host() {
        for good in [
            "https://example.com",
            "http://127.0.0.1:1/x",
            "http://[::1]/",
        ] {
            assert!(is_web_address(good), "{good}");
        }
        for bad in [
            "http://",
            "http://..",
            "https:///x",
            "https://a\\..\\b",
            "HTTP://a",
            "https://a b",
            "ftp://a",
            "C:/a",
        ] {
            assert!(!is_web_address(bad), "{bad}");
        }
    }

    #[test]
    fn a_failure_with_details_is_a_failure() {
        let no = json!({});
        let restarted = |start: bool, state: &str, port: bool| json!({"start_success": start, "final_state": state, "port_listening": port});
        let port = json!({"expected_port": 1234});
        let tool = "devcraft_restart_service";
        assert!(!failed(tool, &no, &restarted(true, "RUNNING", false)));
        assert!(failed(tool, &port, &restarted(true, "RUNNING", false)));
        assert!(!failed(tool, &port, &restarted(true, "RUNNING", true)));
        assert!(failed(tool, &no, &restarted(false, "STOPPED", false)));
        assert!(failed("devcraft_nssm_control", &no, &json!({"ok": false})));
        assert!(failed("devcraft_craft_build", &no, &json!({"exit": 101})));
        assert!(!failed("devcraft_craft_build", &no, &json!({"exit": 0})));
        // The window answers at once and builds in the background.
        assert!(!failed(
            "devcraft_craft_build",
            &no,
            &json!({"started": "craft_build"})
        ));
        assert!(failed(
            "devcraft_kill_stale_processes",
            &no,
            &json!({"killed_count": 1, "failed": ["PID 7"]})
        ));
        assert!(failed(
            "devcraft_runway",
            &no,
            &json!({"refresh_note": "refresh failed: no agy"})
        ));
        assert!(failed(
            "devcraft_claude_usage",
            &no,
            &json!({"pull_error": "401"})
        ));
        let search = "devcraft_adn_search";
        let said = |error: bool| json!({"up": true, "result": {"result": {"isError": error}}});
        assert!(failed(search, &no, &said(true)));
        assert!(!failed(search, &no, &said(false)));
        // Asking whether something is there is answered, not failed.
        assert!(!failed("devcraft_adn_status", &no, &json!({"up": false})));
    }
}
