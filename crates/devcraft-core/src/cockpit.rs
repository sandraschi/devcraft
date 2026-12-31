//! The cockpit: one state object for the window, the CLI, and MCP.
//! Git, GitHub, and Docker are read from the machine. Missing sources stay empty.

use crate::activity::{self, Activity};
use crate::adn;
use crate::backup::BackupEngine;
use crate::board::{self, Facts, Move};
use crate::ci::{self, CiSnapshot};
use crate::digest::{self, Digest};
use crate::freshness;
use crate::handover;
use crate::ops::{self, OpsSnap};
use crate::ports::{LockFinding, PortAuditReport, PortSentinel};
use crate::processes;
use crate::quiet::NoWindow;
use crate::sandbox::ContainerSandbox;
use crate::services::ServiceSentinel;
use crate::setup;
use crate::skills;
use crate::stig;
use crate::todos::{self, Todo};
use crate::workflows;
use crate::{clean_display_path, resolve_workspace_root};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const SNOOZE_SECS: u64 = 24 * 3600;
/// Claims older than this threshold (hours) are flagged stale, and it is the ttl of the
/// `.stig` claim devcraft writes. 12 h, not the old 72 h (Sandra, 2026-12-14): an agent
/// cut off mid-run (agy's weekly quota) must not block everyone else for days. A holder
/// that is still working claims again, which renews it.
pub const STALE_CLAIM_HOURS: u64 = 12;
const EXTRA_CRAFTS: &[&str] = &["craft-deck", "craft-biz", "craft-sandbox-vbox"];

const SESSION_FIELD: (&str, &str) = (
    "session",
    "Your session id. Claude sessions pass the value of their environment variable CLAUDE_CODE_HOST_SESSION_ID (or CLAUDE_CODE_SESSION_ID), so that no other Claude session takes or releases the claim",
);
const NO_SESSION_NOTE: &str = "No session was given, so a claim of another Claude session would not have been noticed. Pass session (the value of CLAUDE_CODE_HOST_SESSION_ID).";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct Claim {
    holder: String,
    since: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaimInfo {
    pub repo: String,
    pub holder: String,
    pub since: String,
    pub age_hours: Option<u64>,
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportRow {
    pub id: String,
    pub title: String,
    pub path: String,
    pub present: bool,
    pub age_hours: Option<u64>,
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CraftRow {
    pub name: String,
    pub path: String,
    pub tagline: String,
    pub version: String,
    pub has_binary: bool,
    pub has_handover: bool,
    /// Has a `start.ps1` to run.
    #[serde(default)]
    pub can_start: bool,
}

/// One Storytold craft clone under `_upstream`. Read from the local git history.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpstreamRow {
    pub name: String,
    pub head: String,
    pub subject: String,
    pub date: String,
    pub tag: String,
    pub commits: u32,
    pub delta: String,
    pub subjects: Vec<String>,
    pub changelog: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerRow {
    pub name: String,
    pub image: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockerReport {
    pub up: bool,
    pub version: String,
    pub containers: Vec<ContainerRow>,
    pub note: String,
}

/// One checkout for a background git read. The window scans these off the UI thread.
#[derive(Clone)]
pub struct ScanJob {
    pub name: String,
    pub path: PathBuf,
    pub holder: Option<String>,
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CardView {
    pub id: String,
    pub column: String,
    pub title: String,
    pub key: String,
    pub detail: String,
    pub child: bool,
    pub holder: Option<String>,
    pub craft: bool,
    pub blocked: Option<String>,
    pub github: bool,
    pub age_hours: Option<u64>,
    pub changes: usize,
    pub ci_failed: bool,
}

pub struct Cockpit {
    pub root: PathBuf,
    repos: Vec<Facts>,
    digest: Digest,
    reports: Vec<ReportRow>,
    crafts: Vec<CraftRow>,
    upstream: Vec<UpstreamRow>,
    upstream_loaded: bool,
    docker: Option<DockerReport>,
    ports: Option<PortAuditReport>,
    claims: BTreeMap<String, Claim>,
    tasks: BTreeMap<String, String>,
    todos: Vec<Todo>,
    pins: BTreeSet<String>,
    snooze: BTreeMap<String, u64>,
    scanned: bool,
    lock: Vec<LockFinding>,
    ops: OpsSnap,
    activity: Option<Activity>,
    ci: Option<CiSnapshot>,
}

impl Cockpit {
    pub fn open(root: impl Into<PathBuf>) -> Result<Cockpit, String> {
        let root = root.into();
        let root = root.canonicalize().unwrap_or(root);
        let mut pit = Cockpit {
            root,
            repos: Vec::new(),
            digest: Digest::missing("not loaded"),
            reports: Vec::new(),
            crafts: Vec::new(),
            upstream: Vec::new(),
            upstream_loaded: false,
            docker: None,
            ports: None,
            claims: BTreeMap::new(),
            tasks: BTreeMap::new(),
            todos: Vec::new(),
            pins: BTreeSet::new(),
            snooze: BTreeMap::new(),
            scanned: false,
            lock: Vec::new(),
            ops: OpsSnap::pending(),
            activity: None,
            ci: None,
        };
        pit.reload_light()?;
        pit.ensure_registry();
        pit.activity = activity::load_cached(&pit.root);
        pit.ci = ci::load_watched(&pit.root);
        Ok(pit)
    }

    pub fn from_env() -> Result<Cockpit, String> {
        let root = match std::env::var("DEVCRAFT_ROOT") {
            Ok(p) if !p.trim().is_empty() => PathBuf::from(p),
            _ => resolve_workspace_root(),
        };
        Self::open(root)
    }

    pub fn reload_light(&mut self) -> Result<(), String> {
        // A damaged file keeps the values already in memory. Anything that
        // would write goes through `call`, which refuses in that case.
        let _ = self.load_state();
        self.load_digest();
        self.lock = PortSentinel::lock_findings(&self.root);
        self.reports = report_rows(&self.root);
        self.crafts = craft_rows(&self.root);
        self.upstream.clear();
        self.upstream_loaded = false;
        self.apply_claims_to_repos();
        Ok(())
    }

    /// Read claims, tasks, todos, pins and snoozes from disk. Every readable
    /// file is taken; the first unreadable one is reported.
    fn load_state(&mut self) -> Result<(), String> {
        fn take<T>(slot: &mut T, read: Result<T, String>, bad: &mut Option<String>) {
            match read {
                Ok(value) => *slot = value,
                Err(error) => {
                    bad.get_or_insert(error);
                }
            }
        }
        let dir = self.state_dir();
        let mut bad = None;
        take(&mut self.claims, read_state(&dir, "claims.json"), &mut bad);
        take(&mut self.tasks, read_state(&dir, "tasks.json"), &mut bad);
        take(&mut self.todos, read_state(&dir, "todos.json"), &mut bad);
        take(&mut self.pins, read_state(&dir, "pins.json"), &mut bad);
        take(&mut self.snooze, read_state(&dir, "snooze.json"), &mut bad);
        self.drop_expired_snooze();
        bad.map_or(Ok(()), Err)
    }

    /// Pick up what other DevCraft processes (the window, one MCP server per
    /// IDE, the iPad companion) and the scheduled digest wrote since the last
    /// read. Small files only: no git, no network.
    pub fn sync_from_disk(&mut self) {
        let _ = self.load_state();
        self.load_digest();
        if let Some(activity) = activity::load_cached(&self.root) {
            self.activity = Some(activity);
        }
        self.ci = ci::load_watched(&self.root);
        self.apply_claims_to_repos();
    }

    fn load_digest(&mut self) {
        let digest_path = self
            .root
            .join("mcp-central-docs")
            .join("operations")
            .join("fleet-status.md");
        self.digest = match fs::read_to_string(&digest_path) {
            Ok(text) => {
                let mut parsed = digest::parse(&text);
                parsed.age_hours = mtime_hours(&digest_path);
                parsed
            }
            Err(_) => Digest::missing(format!("missing {}", digest_path.display())),
        };
    }

    pub fn refresh(&mut self) -> Result<Value, String> {
        self.reload_light()?;
        fs::read_dir(&self.root).map_err(|e| e.to_string())?;
        self.repos = inspect_all(&self.scan_jobs(), SystemTime::now());
        self.apply_claims_to_repos();
        self.scanned = true;
        Ok(json!({
            "scanned": self.repos.len(),
            "shown": self.cards().len(),
        }))
    }

    pub fn cards(&self) -> Vec<CardView> {
        let now = unix_now();
        let mut cards = Vec::new();
        let failing: BTreeSet<String> = self.ci_failing().into_iter().collect();
        for facts in &self.repos {
            if self.snooze.get(&facts.id).is_some_and(|until| *until > now) {
                continue;
            }
            if !board::shown(facts) {
                continue;
            }
            let column = board::column(facts);
            let detail = if facts.handover_next.is_empty() {
                facts.branch.clone()
            } else {
                truncate(&facts.handover_next, 90)
            };
            cards.push(CardView {
                id: facts.id.clone(),
                column: column.to_string(),
                title: facts.name.clone(),
                key: facts.task_key.clone().unwrap_or_default(),
                detail,
                child: false,
                holder: facts.claimed_by.clone(),
                craft: facts.craft,
                blocked: board::block_reason(facts),
                github: false,
                age_hours: facts.last_commit_age_hours,
                changes: facts.changes(),
                ci_failed: failing.contains(&facts.id),
            });
            for tree in &facts.worktrees {
                cards.push(CardView {
                    id: format!("{}#{}", facts.id, tree.name),
                    column: column.to_string(),
                    title: tree.name.clone(),
                    key: String::new(),
                    detail: format!("{} / {}", facts.name, tree.branch),
                    child: true,
                    holder: None,
                    craft: false,
                    blocked: None,
                    github: false,
                    age_hours: None,
                    changes: 0,
                    ci_failed: false,
                });
            }
        }
        for (i, line) in self.digest.needs_reply.iter().enumerate() {
            let id = format!("gh:{i}");
            if self.snooze.get(&id).is_some_and(|until| *until > now) {
                continue;
            }
            let title = if line.title.is_empty() {
                line.repo.clone()
            } else {
                truncate(&line.title, 72)
            };
            cards.push(CardView {
                id,
                column: board::INBOX.to_string(),
                title,
                key: "GH".into(),
                detail: truncate(
                    &format!("{} {} #{}", line.repo, line.kind, line.number),
                    110,
                ),
                child: false,
                holder: None,
                craft: false,
                blocked: None,
                github: true,
                age_hours: None,
                changes: 0,
                ci_failed: false,
            });
        }
        cards
    }

    pub fn quiet_count(&self) -> usize {
        self.repos
            .iter()
            .filter(|f| board::column(f) == board::QUIET)
            .count()
    }

    pub fn claim_details(&self) -> Vec<ClaimInfo> {
        let mut rows: Vec<ClaimInfo> = self
            .claims
            .iter()
            .map(|(repo, claim)| {
                let age_hours = claim_age_hours(&claim.since);
                let stale = age_hours.is_some_and(|h| h >= STALE_CLAIM_HOURS);
                ClaimInfo {
                    repo: repo.clone(),
                    holder: claim.holder.clone(),
                    since: claim.since.clone(),
                    age_hours,
                    stale,
                }
            })
            .collect();
        rows.sort_by_key(|a| a.repo.to_lowercase());
        rows
    }

    pub fn stale_claims_count(&self, max_age_hours: u64) -> usize {
        self.claims
            .values()
            .filter(|c| claim_age_hours(&c.since).is_some_and(|h| h >= max_age_hours))
            .count()
    }

    pub fn status(&self) -> Value {
        let todos_open = self.todos.iter().filter(|t| !t.done).count();
        let digest_stale = self.digest.age_hours.is_some_and(|h| h > 26);
        json!({
            "version": crate::APP_VERSION,
            "transport": "stdio",
            "root": clean_display_path(&self.root),
            "serve_port": crate::CONTROL_PORT,
            "scanned": self.scanned,
            "repos": self.repos.len(),
            "shown": self.cards().len(),
            "quiet": self.quiet_count(),
            "claims": self.claims.len(),
            "stale_claims": self.stale_claims_count(STALE_CLAIM_HOURS),
            "todos_open": todos_open,
            "crafts": self.crafts.len(),
            "digest": self.digest.generated,
            "digest_present": self.digest.present,
            "digest_age_hours": self.digest.age_hours,
            "digest_stale": digest_stale,
            "digest_note": self.digest.note,
            "open_prs": self.digest.open_prs,
            "stale_prs": self.digest.stale_pr_count,
            "open_issues": self.digest.open_issues,
            "dirty_worktrees": self.digest.dirty_worktrees,
            "sync_drift": self.digest.sync_drift,
        })
    }

    pub fn call(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        if !changes_state(tool) {
            self.sync_from_disk();
            return self.dispatch(tool, args);
        }
        // Several processes share these files and each write replaces them
        // whole: hold the lock from the read to the write.
        let _lock = lock_state(&self.state_dir())?;
        self.load_state()?;
        self.dispatch(tool, args)
    }

    fn dispatch(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        match tool {
            "devcraft_status" => Ok(self.status()),
            "devcraft_refresh" => self.refresh(),
            "devcraft_board" => Ok(json!({
                "cards": self.cards(),
                "quiet": self.quiet_count(),
                "scanned": self.scanned,
            })),
            "devcraft_git" => {
                let rows: Vec<Value> = self.repos.iter().map(facts_json).collect();
                Ok(json!({ "repos": rows, "scanned": self.scanned }))
            }
            "devcraft_digest" => serde_json::to_value(&self.digest).map_err(|e| e.to_string()),
            "devcraft_reports" => serde_json::to_value(&self.reports).map_err(|e| e.to_string()),
            "devcraft_crafts" => serde_json::to_value(&self.crafts).map_err(|e| e.to_string()),
            "devcraft_storytold" => {
                serde_json::to_value(crate::storytold::scan()).map_err(|e| e.to_string())
            }
            "devcraft_media" => match args.get("query").and_then(Value::as_str) {
                Some(query) => serde_json::to_value(crate::media::search(&self.root, query)?),
                None => serde_json::to_value(crate::media::state(&self.root)?),
            }
            .map_err(|e| e.to_string()),
            "devcraft_upstream" => {
                self.load_upstream();
                serde_json::to_value(&self.upstream).map_err(|e| e.to_string())
            }
            "devcraft_brief" => {
                let repo = required_str(args, "repo")?;
                let facts = self.repo(repo)?;
                Ok(json!({
                    "repo": facts.name,
                    "next": facts.handover_next,
                    "column": board::column(facts),
                    "holder": facts.claimed_by,
                }))
            }
            "devcraft_claim" => {
                let repo = required_str(args, "repo")?;
                let holder = args
                    .get("holder")
                    .and_then(Value::as_str)
                    .unwrap_or("cursor");
                self.claim(repo, holder, session_arg(args))
            }
            "devcraft_release" => {
                let repo = required_str(args, "repo")?;
                self.release(repo, session_arg(args))
            }
            "devcraft_release_all" => self.release_all(),
            "devcraft_release_stale_claims" => {
                let hours = args
                    .get("max_age_hours")
                    .and_then(Value::as_u64)
                    .unwrap_or(STALE_CLAIM_HOURS);
                self.release_stale_claims(hours)
            }
            "devcraft_processes" => {
                let hours = args
                    .get("max_age_hours")
                    .and_then(Value::as_u64)
                    .unwrap_or(processes::DEFAULT_STALE_HOURS);
                serde_json::to_value(processes::inspect_devcraft_processes(hours))
                    .map_err(|e| e.to_string())
            }
            "devcraft_kill_stale_processes" => {
                let hours = args
                    .get("max_age_hours")
                    .and_then(Value::as_u64)
                    .unwrap_or(processes::DEFAULT_STALE_HOURS);
                processes::kill_stale_processes(hours)
            }
            "devcraft_task" => {
                let repo = required_str(args, "repo")?;
                let key = args.get("key").and_then(Value::as_str).unwrap_or("");
                self.set_task(repo, key)
            }
            "devcraft_todo_add" => {
                let title = required_str(args, "title")?;
                let due = args.get("due").and_then(Value::as_str).unwrap_or("");
                let detail = args.get("detail").and_then(Value::as_str).unwrap_or("");
                let source = args.get("source").and_then(Value::as_str).unwrap_or("mcp");
                let repo = args.get("repo").and_then(Value::as_str).unwrap_or("");
                self.todo_add(title, due, detail, source, repo)
            }
            "devcraft_todo_list" => {
                let show_done = args
                    .get("show_done")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                Ok(self.todo_list(show_done))
            }
            "devcraft_todo_done" => {
                let id = required_str(args, "id")?;
                self.todo_done(id)
            }
            "devcraft_todo_set_due" => {
                let id = required_str(args, "id")?;
                let due = args.get("due").and_then(Value::as_str).unwrap_or("");
                self.todo_set_due(id, due)
            }
            "devcraft_todo_clear" => self.todo_clear(),
            "devcraft_snapshots" => serde_json::to_value(BackupEngine::list_snapshots(&self.root))
                .map_err(|e| e.to_string()),
            "devcraft_checkpoint" => self.checkpoint_state(),
            "devcraft_sandbox" => Ok(json!({
                "docker": ContainerSandbox::is_docker_available(),
            })),
            "devcraft_sandbox_run" => {
                let repo = required_str(args, "repo")?;
                let command = required_str(args, "command")?;
                let confirm = match args.get("confirm") {
                    Some(Value::Bool(flag)) => *flag,
                    Some(Value::String(text)) => text == "true",
                    _ => false,
                };
                Self::sandbox_run_at(&self.root, repo, command, confirm)
            }
            "devcraft_checkpoint_repo" => {
                let repo = required_str(args, "repo")?;
                self.checkpoint_repo(repo)
            }
            "devcraft_craft_smoke" => {
                let repo = required_str(args, "repo")?;
                Self::craft_smoke_at(&self.root, repo)
            }
            "devcraft_craft_stats" => {
                let repo = required_str(args, "repo")?;
                Self::craft_stats_at(&self.root, repo)
            }
            "devcraft_craft_start" => {
                let repo = required_str(args, "repo")?;
                Self::craft_start_at(&self.root, repo)
            }
            "devcraft_tasks" | "devcraft_logs" | "devcraft_telemetry" => {
                self.ensure_ops();
                match tool {
                    "devcraft_tasks" => {
                        serde_json::to_value(&self.ops.tasks).map_err(|e| e.to_string())
                    }
                    "devcraft_logs" => {
                        serde_json::to_value(&self.ops.logs).map_err(|e| e.to_string())
                    }
                    _ => serde_json::to_value(&self.ops.telemetry).map_err(|e| e.to_string()),
                }
            }
            "devcraft_analyze" => self.analyze_id(required_str(args, "id")?),
            "devcraft_lock" => serde_json::to_value(&self.lock).map_err(|e| e.to_string()),
            "devcraft_skill_read" => {
                let name = args.get("name").and_then(Value::as_str).unwrap_or("");
                if name.is_empty() {
                    Ok(json!({
                        "skills": skills::skills().iter().map(|skill| json!({
                            "name": skill.name,
                            "description": skill.description,
                            "uri": format!("skill://{}/SKILL.md", skill.name),
                        })).collect::<Vec<_>>()
                    }))
                } else {
                    skills::skill(name)
                        .map(|skill| json!({"name": skill.name, "body": skill.body}))
                        .ok_or_else(|| format!("unknown skill: {name}"))
                }
            }
            "devcraft_graphs" => serde_json::to_value(crate::graphs::measure(&self.root).brief())
                .map_err(|e| e.to_string()),
            "devcraft_freshness" => {
                let rows: Vec<_> = self
                    .crafts
                    .iter()
                    .map(|craft| freshness::inspect(Path::new(&craft.path), &craft.name))
                    .collect();
                serde_json::to_value(rows).map_err(|e| e.to_string())
            }
            "devcraft_workflow" => {
                let kind = required_str(args, "kind")?;
                let repo = required_str(args, "repo")?;
                let confirm = match args.get("confirm") {
                    Some(Value::Bool(flag)) => *flag,
                    Some(Value::String(text)) => text == "true",
                    _ => false,
                };
                workflows::queue(&self.root, kind, repo, confirm)
            }
            "devcraft_craft_build" => {
                let repo = required_str(args, "repo")?;
                let profile = args
                    .get("profile")
                    .and_then(Value::as_str)
                    .unwrap_or("debug");
                let confirm = match args.get("confirm") {
                    Some(Value::Bool(flag)) => *flag,
                    Some(Value::String(text)) => text == "true",
                    _ => false,
                };
                Self::craft_build_at(&self.root, repo, profile, confirm)
            }
            "devcraft_service" => {
                let name = required_str(args, "name")?;
                serde_json::to_value(ServiceSentinel::query_service(name))
                    .map_err(|e| e.to_string())
            }
            "devcraft_restart" => {
                let name = required_str(args, "name")?;
                if name
                    .chars()
                    .any(|c| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
                {
                    return Err("service name has unexpected characters".into());
                }
                serde_json::to_value(ServiceSentinel::restart_service_safely(name, None))
                    .map_err(|e| e.to_string())
            }
            "devcraft_pin" => {
                let repo = required_str(args, "repo")?;
                self.pin(repo)
            }
            "devcraft_move" => {
                let card = required_str(args, "card")?;
                let to = required_str(args, "to")?;
                let holder = args
                    .get("holder")
                    .and_then(Value::as_str)
                    .unwrap_or("cursor")
                    .to_string();
                self.move_card(card, to, &holder, session_arg(args))
            }
            "devcraft_docker" => {
                let report = probe_docker();
                let value = serde_json::to_value(&report).map_err(|e| e.to_string())?;
                self.docker = Some(report);
                Ok(value)
            }
            "devcraft_ports" => {
                let report = PortSentinel::audit_ports(&self.root);
                let value = serde_json::to_value(&report).map_err(|e| e.to_string())?;
                self.ports = Some(report);
                Ok(value)
            }
            "devcraft_open" => {
                let repo = required_str(args, "repo")?;
                let ide = args.get("ide").and_then(Value::as_str).unwrap_or("cursor");
                self.open_ide(repo, ide)
            }
            "devcraft_reveal" => {
                let path = required_str(args, "path")?;
                self.reveal(path)
            }
            "devcraft_focus" => {
                let repo = required_str(args, "repo")?;
                let holder = args
                    .get("holder")
                    .and_then(Value::as_str)
                    .unwrap_or("cursor");
                let ide = args.get("ide").and_then(Value::as_str).unwrap_or(holder);
                self.focus(repo, holder, ide, session_arg(args))
            }
            "devcraft_find" => {
                let query = args.get("query").and_then(Value::as_str).unwrap_or("");
                Ok(self.find(query))
            }
            "devcraft_recent" => {
                let hours = args.get("hours").and_then(Value::as_u64).unwrap_or(24);
                Ok(self.recent(hours))
            }
            "devcraft_reveal_repo" => {
                let repo = required_str(args, "repo")?;
                self.reveal_repo(repo)
            }
            "devcraft_export" => {
                let made = match required_str(args, "kind")? {
                    "fleet" => {
                        if !self.scanned {
                            self.refresh()?;
                        }
                        let csv =
                            crate::export::fleet_csv(&self.repos, &self.crafts, &self.ci_failing());
                        let tools = crate::export::Tools::discover();
                        crate::export::fleet_sheet(&self.root, &csv, &tools)?
                    }
                    kind => crate::craft_jobs::run(kind, &self.root, required_str(args, "repo")?)?,
                };
                let mut answer = json!({ "file": clean_display_path(&made) });
                let failed = made.join(crate::convert_jobs::FAILED);
                if failed.is_file() {
                    answer["not_converted"] = json!(clean_display_path(&failed));
                }
                Ok(answer)
            }
            "devcraft_doctor" => Ok(self.doctor(args)),
            "devcraft_adn_status" => Ok(adn::status(&self.root)),
            "devcraft_adn_search" => {
                let query = args.get("query").and_then(Value::as_str).unwrap_or("");
                let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(8) as usize;
                Ok(adn::search(query, limit))
            }
            "devcraft_setup_get" => {
                let (setup, present) = setup::load(&self.root);
                let mut value = serde_json::to_value(&setup).map_err(|e| e.to_string())?;
                value["present"] = json!(present);
                value["path"] = json!(clean_display_path(&setup::path(&self.root)));
                Ok(value)
            }
            "devcraft_setup_set" => self.setup_set(args),
            "devcraft_github_activity" => {
                let refresh = args
                    .get("refresh")
                    .and_then(setup::parse_flag)
                    .unwrap_or(false);
                if refresh || self.activity.is_none() {
                    let login = github_login(&self.root)?;
                    self.activity = Some(activity::collect(&self.root, &login)?);
                }
                serde_json::to_value(&self.activity).map_err(|e| e.to_string())
            }
            "devcraft_ci_failures" => {
                let refresh = args
                    .get("refresh")
                    .and_then(setup::parse_flag)
                    .unwrap_or(false);
                if refresh || self.ci.is_none() {
                    let (setup, _) = setup::load(&self.root);
                    self.ci = Some(ci::collect(&self.root, &setup.ci_watch)?);
                }
                serde_json::to_value(&self.ci).map_err(|e| e.to_string())
            }
            name if name.starts_with("devcraft_nssm_") => nssm_tool(name, args),
            "devcraft_lunch" => {
                let today = chrono::Local::now().date_naive();
                let cached = crate::lunch::load_cached(&self.root);
                let fresh = flag(args, "refresh")
                    || crate::lunch::needs_refresh(&self.root, &cached, chrono::Utc::now());
                let menus = if fresh {
                    crate::lunch::refresh(&self.root, today)
                } else {
                    cached
                };
                Ok(json!({
                    "date": today.to_string(),
                    "weekday": crate::lunch::weekday_name(chrono::Datelike::weekday(&today)),
                    "fetched_now": fresh,
                    "today": crate::lunch::today_menus(&menus, today),
                }))
            }
            "devcraft_blogs" => {
                let conn = crate::blogs::open_db(&self.root)?;
                crate::blogs::ensure_seeded(&conn)?;
                let fresh =
                    flag(args, "refresh") || crate::blogs::needs_refresh(&conn, chrono::Utc::now());
                let mut errors: std::collections::BTreeMap<String, String> =
                    std::collections::BTreeMap::new();
                if fresh {
                    for (id, result) in crate::blogs::refresh_enabled(&self.root, &conn) {
                        if let Err(e) = result {
                            errors.insert(id, e);
                        }
                    }
                }
                let mut rows = crate::blogs::latest_per_source(&conn)?;
                for row in rows.iter_mut() {
                    row.error = errors.remove(&row.source.id);
                }
                let enabled = rows.iter().filter(|r| r.source.enabled).count();
                Ok(json!({
                    "fetched_now": fresh,
                    "sources": rows.len(),
                    "enabled": enabled,
                    "rows": rows,
                }))
            }
            "devcraft_claude_usage" => {
                // pull=true asks Anthropic first. A failed pull still returns
                // the stored reading, with the reason beside it.
                let asked = args["pull"].as_bool().unwrap_or(false)
                    || args["pull"].as_str() == Some("true");
                let pull_error = if asked {
                    crate::usage_pull::pull_now(&self.root)
                        .err()
                        .map(|e| e.to_string())
                } else {
                    None
                };
                let pace = crate::usage::pace_now(&self.root);
                let mut value = serde_json::to_value(&pace).map_err(|e| e.to_string())?;
                value["line"] = json!(crate::usage::summary_line(&pace));
                if let Some(error) = pull_error {
                    value["pull_error"] = json!(error);
                }
                Ok(value)
            }
            "devcraft_runway" => {
                // refresh=true reads `agy usage --json` once first (explicit
                // action only; nothing polls). Every other source is local.
                let asked = args["refresh"].as_bool().unwrap_or(false)
                    || args["refresh"].as_str() == Some("true");
                let now = chrono::Utc::now();
                let mut refresh_note = None;
                if asked {
                    refresh_note =
                        Some(match crate::agents::runway::refresh_agy(&self.root, now) {
                            Ok(msg) => msg,
                            Err(error) => format!("refresh failed: {error}"),
                        });
                }
                let runway = crate::agents::runway::build(
                    &self.root,
                    &crate::agents::AgentPaths::discover(),
                    now,
                );
                let mut value = serde_json::to_value(&runway).map_err(|e| e.to_string())?;
                if let Some(note) = refresh_note {
                    value["refresh_note"] = json!(note);
                }
                Ok(value)
            }
            crate::inventory::TOOL_NAME => crate::inventory::call(&self.root, args),
            name if crate::agents::tools::handles(name) => crate::agents::tools::call(
                name,
                args,
                &crate::agents::AgentPaths::discover(),
                &self.root,
            ),
            other => Err(format!("unknown tool: {other}")),
        }
    }

    pub fn digest(&self) -> &Digest {
        &self.digest
    }
    pub fn activity(&self) -> Option<&Activity> {
        self.activity.as_ref()
    }
    pub fn ci(&self) -> Option<&CiSnapshot> {
        self.ci.as_ref()
    }
    pub fn store_ci(&mut self, snapshot: CiSnapshot) {
        self.ci = Some(snapshot);
    }
    /// Short repo names (`owner/name` -> `name`) with at least one failed run.
    pub fn ci_failing(&self) -> Vec<String> {
        self.ci
            .as_ref()
            .map(|snap| {
                let mut names: Vec<String> = snap
                    .runs
                    .iter()
                    .map(|r| r.repo.rsplit('/').next().unwrap_or(&r.repo).to_string())
                    .collect();
                names.sort();
                names.dedup();
                names
            })
            .unwrap_or_default()
    }
    pub fn store_activity(&mut self, activity: Activity) {
        self.activity = Some(activity);
    }
    pub fn todos(&self) -> &[Todo] {
        &self.todos
    }
    pub fn reports(&self) -> &[ReportRow] {
        &self.reports
    }
    pub fn crafts(&self) -> &[CraftRow] {
        &self.crafts
    }
    pub fn upstream(&self) -> &[UpstreamRow] {
        &self.upstream
    }

    /// Read `_upstream` craft clones. Does not fetch, merge, or write.
    pub fn load_upstream(&mut self) {
        if self.upstream_loaded {
            return;
        }
        self.upstream = upstream_rows(&self.root);
        self.upstream_loaded = true;
    }
    pub fn repos(&self) -> &[Facts] {
        &self.repos
    }
    pub fn docker(&self) -> Option<&DockerReport> {
        self.docker.as_ref()
    }
    pub fn ports(&self) -> Option<&PortAuditReport> {
        self.ports.as_ref()
    }
    pub fn lock_findings(&self) -> &[LockFinding] {
        &self.lock
    }
    pub fn ops(&self) -> &OpsSnap {
        &self.ops
    }
    pub fn store_ops(&mut self, snap: OpsSnap) {
        self.ops = snap;
    }
    pub fn scanned(&self) -> bool {
        self.scanned
    }

    pub fn ensure_registry(&mut self) {
        if self.ports.is_none() {
            self.ports = Some(PortSentinel::registry(&self.root));
        }
    }

    pub fn scan_jobs(&self) -> Vec<ScanJob> {
        let Ok(entries) = fs::read_dir(&self.root) else {
            return Vec::new();
        };
        let mut jobs = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
                continue;
            };
            if name.starts_with('.') || name.starts_with('_') || name.contains(' ') {
                continue;
            }
            if crate::mirrored_upstream(&self.root, &name) {
                continue;
            }
            jobs.push(ScanJob {
                name: name.clone(),
                path,
                holder: self.claims.get(&name).map(|c| c.holder.clone()),
                pinned: self.pins.contains(&name),
            });
        }
        jobs.sort_by_key(|job| job.name.to_lowercase());
        jobs
    }

    pub fn inspect(job: &ScanJob, now: SystemTime) -> Facts {
        let path = &job.path;
        let has_git = path.join(".git").exists();
        let mut branch = "unknown".to_string();
        let mut dirty = 0;
        let mut untracked = 0;
        let mut ahead = 0;
        let mut unmerged = false;
        let mut last_commit_age_hours = None;
        if has_git {
            if let Some(text) = git(path, &["status", "-sb"]) {
                let parsed = board::parse_status_sb(&text);
                branch = parsed.0;
                ahead = parsed.1;
                dirty = parsed.2;
                untracked = parsed.3;
                unmerged = parsed.4;
            }
            if let Some(text) = git(path, &["log", "-1", "--format=%ct"]) {
                if let Ok(secs) = text.trim().parse::<u64>() {
                    let now_s = unix_of(now);
                    last_commit_age_hours = Some(now_s.saturating_sub(secs) / 3600);
                }
            }
        }
        let mut commits_14 = [0u16; 14];
        let mut worktrees = Vec::new();
        if has_git {
            if let Some(text) = git(path, &["log", "--since=14 days ago", "--pretty=%cs"]) {
                commits_14 = board::tally_iso_days(&text, &iso_day(now));
            }
            if let Some(text) = git(path, &["worktree", "list", "--porcelain"]) {
                worktrees = board::child_worktrees(&text, path);
            }
        }
        let handover_path = path.join("HANDOVER.md");
        let handover_next = fs::read_to_string(&handover_path)
            .map(|t| handover::next_step(&t))
            .unwrap_or_default();
        let handover_age_hours = if handover_path.is_file() {
            handover::age_hours(&handover_path, now)
        } else {
            None
        };
        Facts {
            id: job.name.clone(),
            name: job.name.clone(),
            path: path.display().to_string(),
            has_git,
            branch,
            dirty,
            untracked,
            ahead,
            unmerged,
            index_lock: path.join(".git").join("index.lock").is_file(),
            has_agents: path.join("AGENTS.md").is_file(),
            has_claude: path.join("CLAUDE.md").is_file(),
            handover_next,
            handover_age_hours,
            last_commit_age_hours,
            commits_14,
            worktrees,
            task_key: None,
            claimed_by: job.holder.clone(),
            pinned: job.pinned,
            craft: is_craft(&job.name),
        }
    }

    pub fn clear_live(&mut self) {
        self.repos.clear();
        self.scanned = false;
    }

    pub fn push_repo(&mut self, mut facts: Facts) {
        facts.task_key = self.tasks.get(&facts.id).cloned();
        if let Some(slot) = self.repos.iter_mut().find(|row| row.id == facts.id) {
            *slot = facts;
        } else {
            self.repos.push(facts);
        }
    }

    pub fn finish_scan(&mut self) {
        self.repos.sort_by_key(|row| row.name.to_lowercase());
        self.scanned = true;
    }

    pub fn load_docker() -> DockerReport {
        probe_docker()
    }

    pub fn store_docker(&mut self, report: DockerReport) {
        self.docker = Some(report);
    }

    fn move_card(
        &mut self,
        card: &str,
        to: &str,
        holder: &str,
        session: Option<&str>,
    ) -> Result<Value, String> {
        if card.contains('#') {
            return Err("A worktree follows its checkout.".into());
        }
        let github = card.starts_with("gh:");
        let effect = board::allow(to, github)?;
        match effect {
            Move::Snooze => self.snooze_card(card),
            Move::Pin => self.pin(card),
            Move::Claim => self.claim(card, holder, session),
            Move::Release => self.release(card, session),
        }
    }

    fn claim(&mut self, repo: &str, holder: &str, session: Option<&str>) -> Result<Value, String> {
        if !board::holder_ok(holder) {
            return Err("holder is cursor, opencode, agy, or claude".into());
        }
        if repo.starts_with("gh:") || !valid_repo_name(repo) {
            return Err("claim a repository name".into());
        }
        if !self.root.join(repo).is_dir() {
            return Err(format!(
                "{repo} is not a directory under {}",
                self.root.display()
            ));
        }
        let stig_id = self.stig_claim(repo, holder, session)?;
        self.claims.insert(
            repo.to_string(),
            Claim {
                holder: holder.to_string(),
                since: chrono_now(),
            },
        );
        self.write_state()?;
        self.apply_claims_to_repos();
        let session = session.and_then(stig::session_key);
        let mut out =
            json!({ "claimed": repo, "holder": holder, "session": session, "stig_claim": stig_id });
        if holder == "claude" && session.is_none() {
            out["note"] = json!(NO_SESSION_NOTE);
        }
        Ok(out)
    }

    /// Take the repo's `.stig` whole-repo claim for `holder`, so agents using
    /// stig.ps1 see the checkout as held and a live stig claim by another agent
    /// refuses this one. A devcraft claim by a different holder is handed over:
    /// devcraft made it, so devcraft releases it first.
    fn stig_claim(
        &self,
        repo: &str,
        holder: &str,
        session: Option<&str>,
    ) -> Result<String, String> {
        let dir = self.root.join(repo);
        if let Some(prev) = self.claims.get(repo) {
            if prev.holder != holder {
                stig::release_repo(
                    &dir,
                    &prev.holder,
                    session,
                    &format!("devcraft: {repo} handed to {holder}"),
                )?;
            }
        }
        stig::claim_repo(
            &dir,
            holder,
            session,
            &format!("devcraft checkout claim on {repo}"),
            STALE_CLAIM_HOURS as f64,
        )
    }

    /// Drop the stig claim devcraft made for this repo, if any. Best effort: a
    /// failure here must not keep the devcraft claim alive.
    fn stig_release(&self, repo: &str, holder: &str, session: Option<&str>) -> bool {
        stig::release_repo(
            &self.root.join(repo),
            holder,
            session,
            &format!("devcraft: released {repo}"),
        )
        .unwrap_or(false)
    }

    fn release(&mut self, repo: &str, session: Option<&str>) -> Result<Value, String> {
        if let Some(c) = self.claims.get(repo) {
            stig::check_release(&self.root.join(repo), &c.holder, session)?;
        }
        let removed = self.claims.remove(repo);
        let stig_released = removed
            .as_ref()
            .is_some_and(|c| self.stig_release(repo, &c.holder, session));
        self.write_state()?;
        self.apply_claims_to_repos();
        Ok(json!({ "released": removed.is_some(), "repo": repo, "stig_released": stig_released }))
    }

    fn release_all(&mut self) -> Result<Value, String> {
        let released = self.claims.len();
        let held: Vec<(String, String)> = self
            .claims
            .iter()
            .map(|(r, c)| (r.clone(), c.holder.clone()))
            .collect();
        for (repo, holder) in &held {
            self.stig_release(repo, holder, None);
        }
        self.claims.clear();
        self.write_state()?;
        self.apply_claims_to_repos();
        Ok(json!({ "released": released }))
    }

    fn release_stale_claims(&mut self, max_age_hours: u64) -> Result<Value, String> {
        let stale_repos: Vec<String> = self
            .claims
            .iter()
            .filter(|(_, c)| claim_age_hours(&c.since).is_some_and(|h| h >= max_age_hours))
            .map(|(repo, _)| repo.clone())
            .collect();
        for repo in &stale_repos {
            if let Some(c) = self.claims.remove(repo) {
                self.stig_release(repo, &c.holder, None);
            }
        }
        if !stale_repos.is_empty() {
            self.write_state()?;
            self.apply_claims_to_repos();
        }
        Ok(json!({
            "released": stale_repos.len(),
            "repos": stale_repos,
            "max_age_hours": max_age_hours,
        }))
    }

    fn checkpoint_state(&self) -> Result<Value, String> {
        let dir = self.state_dir();
        let files = [
            "claims.json",
            "pins.json",
            "snooze.json",
            "tasks.json",
            "todos.json",
        ]
        .into_iter()
        .map(|name| dir.join(name))
        .filter(|path| path.is_file())
        .collect::<Vec<_>>();
        if files.is_empty() {
            return Err("nothing in .devcraft to snapshot yet".into());
        }
        let record = BackupEngine::create_snapshot(&self.root, &files, "cockpit", "cockpit state")?;
        Ok(json!({ "id": record.id, "files": record.backed_up_files.len() }))
    }

    fn checkpoint_repo(&self, repo: &str) -> Result<Value, String> {
        if !valid_repo_name(repo) || !self.root.join(repo).is_dir() {
            return Err("snapshot a repository that exists".into());
        }
        let dir = self.root.join(repo);
        let files = ["HANDOVER.md", "CHANGELOG.md", "README.md"]
            .into_iter()
            .map(|name| dir.join(name))
            .filter(|path| path.is_file())
            .collect::<Vec<_>>();
        if files.is_empty() {
            return Err("no HANDOVER.md, CHANGELOG.md, or README.md".into());
        }
        let record = BackupEngine::create_snapshot(&self.root, &files, repo, "repo checkpoint")?;
        Ok(json!({ "id": record.id, "files": record.backed_up_files.len() }))
    }

    pub fn sandbox_run_at(
        root: &Path,
        repo: &str,
        command: &str,
        confirm: bool,
    ) -> Result<Value, String> {
        if !confirm {
            return Err("confirm the sandbox run".into());
        }
        if !valid_repo_name(repo) || !root.join(repo).is_dir() {
            return Err("run the sandbox in a repository that exists".into());
        }
        let command = command.trim();
        if command.is_empty()
            || command.len() > 180
            || command
                .chars()
                .any(|c| matches!(c, '\n' | '\r' | '&' | '|'))
        {
            return Err("command must be one short line".into());
        }
        let result = ContainerSandbox::execute(&root.join(repo), None, command)?;
        serde_json::to_value(result).map_err(|e| e.to_string())
    }

    pub fn craft_smoke_at(root: &Path, repo: &str) -> Result<Value, String> {
        if !valid_repo_name(repo) {
            return Err("bad repository name".into());
        }
        let script = root.join(repo).join("start.ps1");
        if !script.is_file() {
            return Err(format!("{repo} has no start.ps1"));
        }
        let output = Command::new("powershell.exe")
            .no_window()
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&script)
            .arg("-Smoke")
            .output()
            .map_err(|e| e.to_string())?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let tail = stdout
            .lines()
            .rev()
            .take(8)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        Ok(json!({
            "repo": repo,
            "exit": output.status.code().unwrap_or(-1),
            "tail": tail,
        }))
    }

    pub fn craft_build_at(
        root: &Path,
        repo: &str,
        profile: &str,
        confirm: bool,
    ) -> Result<Value, String> {
        if !confirm {
            return Err("confirm the build".into());
        }
        if !valid_repo_name(repo) || !root.join(repo).is_dir() {
            return Err("build a checkout that exists".into());
        }
        if profile != "debug" && profile != "release" {
            return Err("profile is debug or release".into());
        }
        let manifest = root.join(repo).join("Cargo.toml");
        if !manifest.is_file() {
            return Err(format!("{repo} has no Cargo.toml"));
        }
        let mut cmd = Command::new("cargo");
        cmd.no_window()
            .arg("build")
            .arg("--manifest-path")
            .arg(&manifest);
        if profile == "release" {
            cmd.arg("--release");
        }
        let output = cmd.output().map_err(|e| e.to_string())?;
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail = stderr
            .lines()
            .rev()
            .take(12)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        Ok(json!({
            "repo": repo,
            "profile": profile,
            "exit": output.status.code().unwrap_or(-1),
            "tail": tail,
        }))
    }

    /// Launch one craft app with its own start.ps1 (default path, no flags).
    /// Detached: returns once the child is spawned. start.ps1 itself guards
    /// against a second window when the running build is already current.
    pub fn craft_start_at(root: &Path, repo: &str) -> Result<Value, String> {
        if !valid_repo_name(repo) {
            return Err("bad repository name".into());
        }
        let dir = root.join(repo);
        if !dir.is_dir() {
            return Err(format!("{repo} is not a directory"));
        }
        let script = dir.join("start.ps1");
        if !script.is_file() {
            return Err(format!("{repo} has no start.ps1"));
        }
        // visible: the script builds first, its console shows the progress and any error.
        Command::new("powershell.exe")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&script)
            .current_dir(&dir)
            .spawn()
            .map_err(|e| format!("start.ps1 did not start: {e}"))?;
        Ok(json!({ "repo": repo, "started": true }))
    }

    /// Read-only stats for one craft checkout. No build, no window, no fetch.
    /// Kept fast on purpose: file metadata plus a few local git reads.
    pub fn craft_stats_at(root: &Path, repo: &str) -> Result<Value, String> {
        if !valid_repo_name(repo) {
            return Err("bad repository name".into());
        }
        let dir = root.join(repo);
        if !dir.is_dir() {
            return Err(format!("{repo} is not a directory"));
        }
        let cargo = fs::read_to_string(dir.join("Cargo.toml")).unwrap_or_default();
        let readme = fs::read_to_string(dir.join("README.md")).unwrap_or_default();
        let handover_path = dir.join("HANDOVER.md");
        let handover_text = fs::read_to_string(&handover_path).unwrap_or_default();
        let now = SystemTime::now();

        let release_exe = exe_stat(&dir.join("target").join("release"), repo);
        let debug_exe = exe_stat(&dir.join("target").join("debug"), repo);
        let has_binary = release_exe
            .get("exists")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let branch = git(&dir, &["branch", "--show-current"])
            .unwrap_or_default()
            .trim()
            .to_string();
        let dirty = git(&dir, &["status", "--porcelain"])
            .map(|text| text.lines().filter(|line| !line.trim().is_empty()).count() as u64)
            .unwrap_or(0);
        let last_line = git(&dir, &["log", "-1", "--format=%h%x09%as%x09%s"]).unwrap_or_default();
        let mut last_parts = last_line.trim().splitn(3, '\t');
        let last_hash = last_parts.next().unwrap_or("").trim().to_string();
        let last_date = last_parts.next().unwrap_or("").trim().to_string();
        let last_subject = last_parts.next().unwrap_or("").trim().to_string();

        Ok(json!({
            "repo": repo,
            "path": clean_display_path(&dir),
            "version": cargo_version(&cargo),
            "tagline": tagline(&readme),
            "has_binary": has_binary,
            "has_handover": handover_path.is_file(),
            "handover_next": handover::next_step(&handover_text),
            "handover_age_hours": handover::age_hours(&handover_path, now),
            "release_exe": release_exe,
            "debug_exe": debug_exe,
            "git": {
                "branch": branch,
                "dirty_files": dirty,
                "last_hash": last_hash,
                "last_date": last_date,
                "last_subject": last_subject,
            },
            "docs": {
                "readme": dir.join("README.md").is_file(),
                "changelog": dir.join("CHANGELOG.md").is_file(),
                "prd": dir.join("docs").join("PRD.md").is_file(),
                "agents": dir.join("AGENTS.md").is_file(),
            },
            "start_ps1": dir.join("start.ps1").is_file(),
            "cargo_toml": dir.join("Cargo.toml").is_file(),
        }))
    }

    fn ensure_ops(&mut self) {
        if !self.ops.ready {
            self.ops = ops::load(&self.root);
        }
    }

    fn analyze_id(&self, id: &str) -> Result<Value, String> {
        let path = if let Some(name) = id.strip_prefix("task:") {
            self.ops
                .tasks
                .iter()
                .find(|row| row.name == name)
                .map(|row| row.report_path.clone())
                .filter(|path| !path.is_empty())
        } else if let Some(index) = id
            .strip_prefix("log:")
            .and_then(|text| text.parse::<usize>().ok())
        {
            self.ops.logs.get(index).map(|file| file.path.clone())
        } else {
            None
        };
        let Some(path) = path else {
            return Err("that id has no file to read".into());
        };
        let shown = ops::show_file(Path::new(&path));
        Ok(json!({
            "path": path,
            "findings": shown.findings,
            "excerpt": shown.excerpt,
        }))
    }

    fn todo_add(
        &mut self,
        title: &str,
        due: &str,
        detail: &str,
        source: &str,
        repo: &str,
    ) -> Result<Value, String> {
        let todo = todos::add(&mut self.todos, title, due, detail, source, repo)?;
        self.write_state()?;
        serde_json::to_value(&todo).map_err(|e| e.to_string())
    }

    fn todo_list(&self, show_done: bool) -> Value {
        let today = todos::today_local();
        let rows: Vec<Value> = todos::sorted(&self.todos)
            .iter()
            .filter(|t| show_done || !t.done)
            .map(|t| {
                json!({
                    "id": t.id,
                    "title": t.title,
                    "due": todos::due_label(t, &today),
                    "done": t.done,
                    "repo": t.repo,
                })
            })
            .collect();
        json!({ "todos": rows, "open": self.todos.iter().filter(|t| !t.done).count() })
    }

    fn todo_done(&mut self, id: &str) -> Result<Value, String> {
        let todo = todos::complete(&mut self.todos, id)?;
        self.write_state()?;
        serde_json::to_value(&todo).map_err(|e| e.to_string())
    }

    fn todo_clear(&mut self) -> Result<Value, String> {
        let cleared = todos::clear_done(&mut self.todos);
        self.write_state()?;
        Ok(json!({ "cleared": cleared }))
    }

    fn todo_set_due(&mut self, id: &str, due: &str) -> Result<Value, String> {
        let todo = todos::set_due(&mut self.todos, id, due)?;
        self.write_state()?;
        serde_json::to_value(&todo).map_err(|e| e.to_string())
    }

    fn set_task(&mut self, repo: &str, key: &str) -> Result<Value, String> {
        if !valid_repo_name(repo) || !self.root.join(repo).is_dir() {
            return Err("set a key on a repository that exists".into());
        }
        let key = key.trim();
        if key.is_empty() {
            self.tasks.remove(repo);
        } else if !board::task_key_ok(key) {
            return Err("a TaskCraft key looks like BC-12".into());
        } else {
            self.tasks.insert(repo.to_string(), key.to_string());
        }
        self.write_state()?;
        self.apply_claims_to_repos();
        Ok(json!({ "repo": repo, "key": self.tasks.get(repo) }))
    }

    fn pin(&mut self, repo: &str) -> Result<Value, String> {
        if !valid_repo_name(repo) || !self.root.join(repo).is_dir() {
            return Err("pin a repository that exists".into());
        }
        let pinned = if self.pins.contains(repo) {
            self.pins.remove(repo);
            false
        } else {
            self.pins.insert(repo.to_string());
            true
        };
        self.write_state()?;
        self.apply_claims_to_repos();
        Ok(json!({ "repo": repo, "pinned": pinned }))
    }

    fn snooze_card(&mut self, card: &str) -> Result<Value, String> {
        let until = unix_now().saturating_add(SNOOZE_SECS);
        self.snooze.insert(card.to_string(), until);
        self.write_state()?;
        Ok(json!({ "snoozed": card, "until": until }))
    }

    fn reveal(&self, path: &str) -> Result<Value, String> {
        if path.starts_with("https://") || path.starts_with("http://") {
            if path.chars().any(|c| c.is_control() || c == '"') {
                return Err("refused link".into());
            }
            return match Command::new("explorer").no_window().arg(path).spawn() {
                Ok(_) => Ok(json!({ "opened": path })),
                Err(e) => Err(format!("explorer did not start: {e}")),
            };
        }
        let target = PathBuf::from(path);
        let root = self
            .root
            .canonicalize()
            .unwrap_or_else(|_| self.root.clone());
        let canon = target.canonicalize().map_err(|e| e.to_string())?;
        if !canon.starts_with(&root) {
            return Err("that path is outside the workspace".into());
        }
        // Explorer does not take the `\\?\` prefix that canonicalize adds.
        match Command::new("explorer")
            .no_window()
            .arg(clean_display_path(&canon))
            .spawn()
        {
            Ok(_) => Ok(json!({ "opened": canon.display().to_string() })),
            Err(e) => Err(format!("explorer did not start: {e}")),
        }
    }

    fn open_ide(&self, repo: &str, ide: &str) -> Result<Value, String> {
        if !board::holder_ok(ide) {
            return Err("ide is cursor, opencode, agy, or claude".into());
        }
        if repo.contains(['/', '\\', ':']) || matches!(repo, "." | "..") {
            return Err("open a repository of the workspace by its name".into());
        }
        let path = self.root.join(repo);
        if !path.is_dir() {
            return Err(format!("{repo} is not a directory"));
        }
        let program = match ide {
            "cursor" => "cursor",
            "opencode" => "opencode",
            "agy" => "agy",
            "claude" => "claude",
            _ => return Err("unknown ide".into()),
        };
        let mut cmd = Command::new(program);
        match ide {
            "cursor" => {
                cmd.no_window().arg(path.as_os_str());
            }
            // The other three run in a terminal.
            _ => {
                cmd.own_console().arg(path.as_os_str());
            }
        }
        match cmd.spawn() {
            Ok(_) => Ok(json!({ "opened": repo, "ide": ide })),
            Err(e) => Err(format!("{program} did not start: {e}")),
        }
    }

    fn focus(
        &mut self,
        repo: &str,
        holder: &str,
        ide: &str,
        session: Option<&str>,
    ) -> Result<Value, String> {
        if !board::holder_ok(holder) {
            return Err("holder is cursor, opencode, agy, or claude".into());
        }
        if !board::holder_ok(ide) {
            return Err("ide is cursor, opencode, agy, or claude".into());
        }
        if !valid_repo_name(repo) || !self.root.join(repo).is_dir() {
            return Err(format!(
                "{repo} is not a directory under {}",
                self.root.display()
            ));
        }
        self.stig_claim(repo, holder, session)?;
        self.claims.insert(
            repo.to_string(),
            Claim {
                holder: holder.to_string(),
                since: chrono_now(),
            },
        );
        self.pins.insert(repo.to_string());
        self.write_state()?;
        self.apply_claims_to_repos();
        let opened = self.open_ide(repo, ide).unwrap_or(json!({"opened": false}));
        Ok(json!({ "focused": repo, "holder": holder, "ide": ide, "opened": opened }))
    }

    fn find(&self, query: &str) -> Value {
        let q = query.trim().to_lowercase();
        let mut rows: Vec<Value> = self
            .repos
            .iter()
            .filter(|f| q.is_empty() || f.name.to_lowercase().contains(&q))
            .map(|f| {
                json!({
                    "name": f.name,
                    "branch": f.branch,
                    "column": board::column(f),
                    "holder": f.claimed_by,
                    "path": clean_display_path(Path::new(&f.path)),
                })
            })
            .collect();
        rows.sort_by_key(|v| {
            let name = v
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_lowercase();
            (if name.starts_with(&q) { 0 } else { 1 }, name)
        });
        rows.truncate(30);
        json!({ "query": query, "matches": rows })
    }

    fn recent(&self, hours: u64) -> Value {
        let mut rows: Vec<Value> = self
            .repos
            .iter()
            .filter(|f| f.last_commit_age_hours.is_some_and(|h| h <= hours))
            .map(|f| {
                json!({
                    "name": f.name,
                    "branch": f.branch,
                    "last_commit_age_hours": f.last_commit_age_hours,
                    "dirty": f.dirty,
                    "column": board::column(f),
                    "holder": f.claimed_by,
                })
            })
            .collect();
        rows.sort_by_key(|v| {
            v.get("last_commit_age_hours")
                .and_then(Value::as_u64)
                .unwrap_or(u64::MAX)
        });
        json!({ "hours": hours, "repos": rows })
    }

    fn reveal_repo(&self, repo: &str) -> Result<Value, String> {
        if !valid_repo_name(repo) {
            return Err("bad repository name".into());
        }
        let path = self.root.join(repo);
        if !path.is_dir() {
            return Err(format!("{repo} is not a directory"));
        }
        match Command::new("explorer").no_window().arg(&path).spawn() {
            Ok(_) => Ok(json!({ "opened": clean_display_path(&path) })),
            Err(e) => Err(format!("explorer did not start: {e}")),
        }
    }

    fn doctor(&self, args: &Value) -> Value {
        let bins = ["git", "cargo", "bun", "uv", "node", "powershell"];
        let rows: Vec<Value> = bins
            .iter()
            .map(|bin| {
                let found = Command::new("where")
                    .no_window()
                    .arg(bin)
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false);
                json!({ "bin": bin, "found": found })
            })
            .collect();
        let agent_paths = crate::agents::AgentPaths::discover();
        // `health=false` skips the two to three seconds it takes to read this PC.
        let health = args
            .get("health")
            .and_then(setup::parse_flag)
            .unwrap_or(true)
            .then(|| crate::health::check(&self.root));
        json!({
            "root": clean_display_path(&self.root),
            "root_present": self.root.join("mcp-central-docs").is_dir(),
            "scanned": self.scanned,
            "repos": self.repos.len(),
            "digest_present": self.digest.present,
            "digest_age_hours": self.digest.age_hours,
            "bins": rows,
            "agents": agent_paths.sources(),
            "opencode_plugins": crate::agents::opencode_plugins::check(&agent_paths),
            "health": health,
        })
    }

    fn setup_set(&mut self, args: &Value) -> Result<Value, String> {
        let (mut setup, _) = setup::load(&self.root);
        if let Some(gh) = args.get("gh_account").and_then(Value::as_str) {
            if !gh.trim().is_empty() {
                setup.gh_account = setup::validate_gh(gh)?;
            }
        }
        let scans = [
            ("scan_git", "git"),
            ("scan_digest", "digest"),
            ("scan_docker", "docker"),
            ("scan_upstream", "upstream"),
            ("scan_ports", "ports"),
            ("scan_telemetry", "telemetry"),
            ("scan_adn", "adn"),
        ];
        for (arg, field) in scans {
            if let Some(flag) = args.get(arg).and_then(setup::parse_flag) {
                match field {
                    "git" => setup.scans.git = flag,
                    "digest" => setup.scans.digest = flag,
                    "docker" => setup.scans.docker = flag,
                    "upstream" => setup.scans.upstream = flag,
                    "ports" => setup.scans.ports = flag,
                    "telemetry" => setup.scans.telemetry = flag,
                    _ => setup.scans.adn = flag,
                }
            } else if args.get(arg).is_some() {
                return Err(format!("{arg} wants true or false"));
            }
        }
        if let Some(mins) = args.get("sched_digest_mins").and_then(Value::as_u64) {
            setup.sched_digest_mins = mins.min(u32::MAX as u64) as u32;
        }
        if let Some(mins) = args.get("sched_html_mins").and_then(Value::as_u64) {
            setup.sched_html_mins = mins.min(u32::MAX as u64) as u32;
        }
        if let Some(hours) = args.get("staleness_hours").and_then(Value::as_u64) {
            if hours == 0 {
                return Err("staleness_hours must be at least 1".into());
            }
            setup.staleness_hours = hours;
        }
        if let Some(list) = args.get("ci_watch").and_then(Value::as_str) {
            let repos: Vec<String> = list
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            if repos.iter().any(|r| !r.contains('/')) {
                return Err("ci_watch entries must look like owner/repo".into());
            }
            setup.ci_watch = repos;
        }
        if let Some(rules) = args.get("health_drives").and_then(Value::as_str) {
            setup.health_drives = crate::health::parse_drive_rules(rules)?;
        }
        if let Some(roots_raw) = args.get("repo_roots").and_then(Value::as_str) {
            setup.profile.repo_roots = setup::validate_repo_roots(roots_raw)?;
        }
        if let Some(label) = args.get("machine_label").and_then(Value::as_str) {
            setup.profile.machine_label = label.trim().to_string();
        }
        if let Some(gpu) = args.get("gpu_model").and_then(Value::as_str) {
            setup.profile.gpu_model = gpu.trim().to_string();
        }
        if let Some(budget) = args.get("cloud_budget_usd").and_then(Value::as_u64) {
            setup.profile.cloud_budget_usd = budget.min(u32::MAX as u64) as u32;
        }
        if let Some(city) = args.get("locale_city").and_then(Value::as_str) {
            setup.profile.locale_city = city.trim().to_string();
        }
        if let Some(tiers) = args.get("ide_tiers").and_then(Value::as_object) {
            setup.profile.ide_tiers.clear();
            for (k, v) in tiers {
                if let Some(val) = v.as_str() {
                    let trimmed = val.trim();
                    if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("none") {
                        setup
                            .profile
                            .ide_tiers
                            .insert(k.clone(), trimmed.to_string());
                    }
                }
            }
        } else if let Some(tiers_str) = args.get("ide_tiers").and_then(Value::as_str) {
            setup.profile.ide_tiers.clear();
            for pair in tiers_str.split(',') {
                if let Some((k, v)) = pair.split_once('=') {
                    let key = k.trim().to_lowercase();
                    let val = v.trim();
                    if !key.is_empty() && !val.is_empty() && !val.eq_ignore_ascii_case("none") {
                        setup.profile.ide_tiers.insert(key, val.to_string());
                    }
                }
            }
        }
        setup::save(&self.root, &setup)?;
        let mut value = serde_json::to_value(&setup).map_err(|e| e.to_string())?;
        value["saved"] = json!(true);
        Ok(value)
    }

    fn apply_claims_to_repos(&mut self) {
        for facts in &mut self.repos {
            facts.claimed_by = self.claims.get(&facts.id).map(|c| c.holder.clone());
            facts.pinned = self.pins.contains(&facts.id);
            facts.task_key = self.tasks.get(&facts.id).cloned();
        }
    }

    fn repo(&self, name: &str) -> Result<&Facts, String> {
        self.repos
            .iter()
            .find(|f| f.id == name)
            .ok_or_else(|| format!("{name} is not in the last scan. Refresh the fleet."))
    }

    fn state_dir(&self) -> PathBuf {
        self.root.join(".devcraft")
    }

    fn write_state(&self) -> Result<(), String> {
        let dir = self.state_dir();
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        write_json(&dir.join("claims.json"), &self.claims)?;
        write_json(&dir.join("tasks.json"), &self.tasks)?;
        write_json(&dir.join("todos.json"), &self.todos)?;
        write_json(&dir.join("pins.json"), &self.pins)?;
        write_json(&dir.join("snooze.json"), &self.snooze)?;
        Ok(())
    }

    fn drop_expired_snooze(&mut self) {
        let now = unix_now();
        self.snooze.retain(|_, until| *until > now);
    }
}

fn facts_json(f: &Facts) -> Value {
    json!({
        "name": f.name,
        "branch": f.branch,
        "dirty": f.dirty,
        "untracked": f.untracked,
        "ahead": f.ahead,
        "column": board::column(f),
        "holder": f.claimed_by,
        "task": f.task_key,
        "worktrees": f.worktrees.iter().map(|tree| json!({
            "name": tree.name,
            "branch": tree.branch,
        })).collect::<Vec<_>>(),
        "next": f.handover_next,
        "craft": f.craft,
        "agents": f.has_agents,
        "claude": f.has_claude,
    })
}

pub fn tool_read_only(name: &str) -> bool {
    matches!(
        name,
        "devcraft_status"
            | "devcraft_board"
            | "devcraft_git"
            | "devcraft_digest"
            | "devcraft_reports"
            | "devcraft_crafts"
            | "devcraft_storytold"
            | "devcraft_media"
            | "devcraft_upstream"
            | "devcraft_brief"
            | "devcraft_snapshots"
            | "devcraft_docker"
            | "devcraft_service"
            | "devcraft_tasks"
            | "devcraft_logs"
            | "devcraft_telemetry"
            | "devcraft_analyze"
            | "devcraft_lock"
            | "devcraft_skill_read"
            | "devcraft_freshness"
            | "devcraft_craft_stats"
            | "devcraft_graphs"
            | "devcraft_sandbox"
            | "devcraft_todo_list"
            | "devcraft_processes"
            | "devcraft_find"
            | "devcraft_recent"
            | "devcraft_doctor"
            | "devcraft_adn_status"
            | "devcraft_adn_search"
            | "devcraft_setup_get"
            | "devcraft_github_activity"
            | "devcraft_ci_failures"
            | "devcraft_claude_usage"
            | "devcraft_runway"
            | "devcraft_nssm_list"
            | "devcraft_nssm_health"
            | "devcraft_lunch"
            | "devcraft_blogs"
            | "devcraft_inventory"
    ) || crate::agents::tools::is_read_only(name)
}

pub fn tool_specs() -> Vec<Value> {
    let mut specs = vec![
        spec(
            "devcraft_status",
            "Cockpit version, root, and whether a scan is loaded",
            &[],
        ),
        spec(
            "devcraft_refresh",
            "Scan sibling repositories and rebuild the board",
            &[],
        ),
        spec("devcraft_board", "Cards on the fleet board", &[]),
        spec(
            "devcraft_git",
            "Scanned repositories with branch and dirty counts",
            &[],
        ),
        spec(
            "devcraft_digest",
            "Totals from the morning digest file",
            &[],
        ),
        spec(
            "devcraft_reports",
            "Fleet reports with age and a stale mark",
            &[],
        ),
        spec(
            "devcraft_crafts",
            "Craft app checkouts next to this repo",
            &[],
        ),
        spec(
            "devcraft_storytold",
            "Installed Storytold craft apps by topic: version, and which coding agents have the app's MCP server on or off",
            &[],
        ),
        spec(
            "devcraft_media",
            "The user's media libraries through MagpieCraft, read-only: totals per kind and which of Plex, Calibre, Immich and Jellyfin it can read. With query, up to 50 matching titles instead",
            &[("query", "Words from a title (optional)")],
        ),
        spec(
            "devcraft_upstream",
            "Storytold craft clones under _upstream, last 24 hours",
            &[],
        ),
        spec(
            "devcraft_brief",
            "Handover next step for one repository",
            &[("repo", "Repository name")],
        ),
        spec(
            "devcraft_claim",
            "Hold a repository for one IDE. Claude sessions pass their session id: a claim belongs to one session, and another session is refused.",
            &[
                ("repo", "Repository name"),
                ("holder", "cursor, opencode, agy, or claude"),
                SESSION_FIELD,
            ],
        ),
        spec(
            "devcraft_release",
            "Release a claim. Claude sessions pass their session id: the claim of another session is not released.",
            &[("repo", "Repository name"), SESSION_FIELD],
        ),
        spec(
            "devcraft_release_all",
            "Release every claim. Pins stay.",
            &[],
        ),
        spec(
            "devcraft_release_stale_claims",
            "Release claims older than max_age_hours (default 12).",
            &[("max_age_hours", "Age threshold in hours (default 12)")],
        ),
        spec(
            "devcraft_processes",
            "Inspect running DevCraft processes and flag stale or duplicate MCP workers.",
            &[("max_age_hours", "Stale age threshold in hours (default 12)")],
        ),
        spec(
            "devcraft_kill_stale_processes",
            "Terminate stale or duplicate devcraft-mcp processes (protects current PID).",
            &[("max_age_hours", "Stale age threshold in hours (default 12)")],
        ),
        spec(
            "devcraft_todo_add",
            "Add a personal todo. This does not create a TaskCraft issue.",
            &[
                ("title", "Todo title, max 280 chars"),
                ("due", "today, tomorrow, YYYY-MM-DD, or empty"),
                ("detail", "Optional detail"),
                ("source", "desktop, ipad, mcp, or cli"),
                ("repo", "Optional checkout name"),
            ],
        ),
        spec(
            "devcraft_todo_list",
            "Personal todos, open first",
            &[("show_done", "true to include finished todos")],
        ),
        spec(
            "devcraft_todo_done",
            "Mark a personal todo done by full id or unique prefix",
            &[("id", "Todo id")],
        ),
        spec("devcraft_todo_clear", "Drop finished personal todos", &[]),
        spec(
            "devcraft_inventory",
            "Installed IDEs, terminal clients, coding-agent CLIs and LLM harnesses, plus local runtime health (Ollama, llama-server, LM Studio) with a recovery workflow when one has gone missing. Read only.",
            &[
                ("versions", "true to run --version on tools that allow it (slower)"),
                ("probe", "false to skip the loopback runtime probes (default true)"),
                ("category", "ide, terminal, coding_agent or harness"),
            ],
        ),
        spec(
            "devcraft_todo_set_due",
            "Move a personal todo to another day (drag a Gantt diamond)",
            &[("id", "Todo id"), ("due", "today, tomorrow, or YYYY-MM-DD")],
        ),
        spec(
            "devcraft_task",
            "Put a TaskCraft key on a card, or clear it. This does not create an issue.",
            &[
                ("repo", "Repository name"),
                ("key", "Key such as BC-12, or empty to clear"),
            ],
        ),
        spec(
            "devcraft_snapshots",
            "Time machine snapshots under .devcraft",
            &[],
        ),
        spec(
            "devcraft_checkpoint",
            "Snapshot claims, pins, and snoozes",
            &[],
        ),
        spec("devcraft_sandbox", "Whether Docker can run a sandbox", &[]),
        spec(
            "devcraft_sandbox_run",
            "Run one short command for a checkout. Needs confirm.",
            &[
                ("repo", "Repository name"),
                ("command", "One short command line"),
                ("confirm", "true to run"),
            ],
        ),
        spec(
            "devcraft_checkpoint_repo",
            "Snapshot HANDOVER.md and CHANGELOG.md for one checkout",
            &[("repo", "Repository name")],
        ),
        spec(
            "devcraft_craft_smoke",
            "Headless health check for one craft checkout: builds, then runs start.ps1 -Smoke (AppSmoke/CliSmoke on a throwaway DB). No window. Keeps exit plus the last lines on the row.",
            &[("repo", "Repository name")],
        ),
        spec(
            "devcraft_craft_stats",
            "Read-only stats for one craft checkout: binaries with sizes, git branch and last commit, handover next step, docs presence. No build, no window.",
            &[("repo", "Repository name")],
        ),
        spec(
            "devcraft_craft_start",
            "Launch one craft app with its own start.ps1 (default path, no flags). Returns at once; the app window opens on its own. start.ps1 refuses a second window when one is already current.",
            &[("repo", "Repository name")],
        ),
        spec(
            "devcraft_tasks",
            "Scheduled fleet tasks and their reports",
            &[],
        ),
        spec("devcraft_logs", "Fleet and IDE MCP logs", &[]),
        spec("devcraft_telemetry", "Unified monitoring stack", &[]),
        spec(
            "devcraft_analyze",
            "Extract failure lines from a task report or a log",
            &[("id", "task: or log: id from the tasks or logs page")],
        ),
        spec(
            "devcraft_lock",
            "Port lock findings from the last fleet lock build",
            &[],
        ),
        spec(
            "devcraft_skill_read",
            "List bundled skills, or return one skill body",
            &[("name", "Skill name. Empty lists them.")],
        ),
        spec(
            "devcraft_freshness",
            "Read-only craft check: release exe, debug exe, changelog, help, menu strings",
            &[],
        ),
        spec(
            "devcraft_graphs",
            "Commit days, source lines, languages, and tags for the fleet",
            &[],
        ),
        spec(
            "devcraft_workflow",
            "Queue an SOP request for one checkout. Does not edit that checkout.",
            &[
                (
                    "kind",
                    "craft-assess, assfix, gapfind, drift-scan, quality-check, or doc-sync",
                ),
                ("repo", "Checkout name"),
                ("confirm", "true to write the request"),
            ],
        ),
        spec(
            "devcraft_craft_build",
            "cargo build for one craft checkout. Needs confirm.",
            &[
                ("repo", "Checkout name"),
                ("profile", "debug or release"),
                ("confirm", "true to build"),
            ],
        ),
        spec(
            "devcraft_service",
            "Query one Windows service",
            &[("name", "Service name")],
        ),
        spec(
            "devcraft_restart",
            "Restart one Windows service with sc.exe",
            &[("name", "Service name")],
        ),
        spec(
            "devcraft_pin",
            "Pin or unpin a repository on the board",
            &[("repo", "Repository name")],
        ),
        spec(
            "devcraft_move",
            "Move a board card. Computed columns are refused.",
            &[
                ("card", "Card id"),
                ("to", "Column id"),
                ("holder", "IDE when moving to Active"),
                SESSION_FIELD,
            ],
        ),
        spec(
            "devcraft_docker",
            "Docker daemon and running containers",
            &[],
        ),
        spec("devcraft_ports", "Registered ports against listeners", &[]),
        spec(
            "devcraft_open",
            "Open a checkout in Cursor, OpenCode, Claude, or Antigravity",
            &[
                ("repo", "Repository name"),
                ("ide", "cursor, opencode, agy, or claude"),
            ],
        ),
        spec(
            "devcraft_reveal",
            "Open a fleet report or an https link",
            &[("path", "Report path or https link")],
        ),
        spec(
            "devcraft_focus",
            "Claim + pin + open a repo in one step for the current holder",
            &[
                ("repo", "Repository name"),
                ("holder", "cursor, opencode, agy, or claude"),
                ("ide", "cursor, opencode, agy, or claude"),
                SESSION_FIELD,
            ],
        ),
        spec(
            "devcraft_find",
            "Fuzzy-find repos by name substring",
            &[("query", "Substring to match, empty lists scanned repos")],
        ),
        spec(
            "devcraft_recent",
            "Repos with commits inside the last N hours",
            &[("hours", "Window in hours (default 24)")],
        ),
        spec(
            "devcraft_reveal_repo",
            "Open a checkout folder in Explorer",
            &[("repo", "Repository name")],
        ),
        spec(
            "devcraft_export",
            "Write a file or folder into .devcraft/exports with the installed craft apps. Checkouts are only read. fleet: .xlsx, one line per checkout. For one repo: manual (README, INSTALL, HELP as PDF); from the newest CHANGELOG release: slides (.pptx), release-sheet (PDF), title-clip (.mp4), mail (.eml draft, never sent); from docs/screenshots: screenshots (1200 px), avif, video (.mp4), gif; from files git tracks: diagrams (Mermaid flowcharts to SVG), svg-png, audio (FLAC, peak levelled), cad-pdf (DXF, DWG), stl (STEP), model-preview (GLB, OBJ, FBX, STL to PNG), pdf-check (JSON); exe-report (the release exe). May take minutes.",
            &[
                ("kind", "One of the names in the description"),
                ("repo", "Repository name, for every kind but fleet"),
            ],
        ),
        spec(
            "devcraft_doctor",
            "Env check: root, scan state, digest, tool bins, and `health` of this Windows PC: PATH too long for Explorer (with entries to trim), nearly full disks, low RAM or commit charge, recent disk errors. Each warning has measured, limit and action; `not_checked` names checks that could not run. Read only.",
            &[("health", "false skips the PC health part, which takes a few seconds")],
        ),
        spec(
            "devcraft_adn_status",
            "advanced-memory-mcp daemon health + workspace file probe (read-only, port 10732)",
            &[],
        ),
        spec(
            "devcraft_adn_search",
            "Search advanced-memory notes via the daemon (read-only, needs daemon up)",
            &[("query", "Search text"), ("limit", "Max hits (default 8)")],
        ),
        spec(
            "devcraft_github_activity",
            "GitHub activity, last 7 days against the 7 before, read with gh (cached snapshot unless refresh)",
            &[("refresh", "true reads GitHub now (about half a minute); otherwise the cached snapshot")],
        ),
        spec(
            "devcraft_ci_failures",
            "Failed GitHub Actions runs for the CI watchlist (cached snapshot unless refresh)",
            &[("refresh", "true reads GitHub now via gh; otherwise the cached snapshot")],
        ),
        spec(
            "devcraft_claude_usage",
            "Claude week: percent of the weekly limit used against percent of the week elapsed, with a pace verdict. Reads the stored snapshot (written by `devcraft-mcp statusline` or by a pull). pull=true asks Anthropic first through the unofficial OAuth usage endpoint with the Claude Code sign-in; a failed pull adds `pull_error`.",
            &[("pull", "true asks Anthropic now (unofficial endpoint, needs the Claude Code sign-in); otherwise the stored reading")],
        ),
        spec(
            "devcraft_runway",
            "Runway per coding agent: used percent, elapsed percent, reset, projected run-out, source, age and a pace verdict (unknown, cool, on pace, ahead, critical, limit reached). Claude from the stored week snapshot (statusline feed, pull or manual reading), Antigravity from the cached `agy usage --json` reading, OpenCode money this week (pay per token, no quota). Missing data says unknown. refresh=true runs `agy usage --json` once first (its own sign-in, like gh); without it nothing makes a network call.",
            &[("refresh", "true reads Antigravity quota now with agy usage --json; otherwise the cached reading")],
        ),
        spec(
            "devcraft_lunch",
            "Today's set lunch menus from the configured restaurants (.devcraft/lunch.json): dishes and prices for text pages, the cached picture for image sheets. Fetches when the cache is older than three hours or refresh=true.",
            &[("refresh", "true fetches every source now")],
        ),
        spec(
            "devcraft_blogs",
            "Morning reading: latest posts per enabled AI-blogger source from the SQLite cache (three-month history on the Blogs page). Fetches when the cache is older than three hours or refresh=true.",
            &[("refresh", "true fetches every enabled feed now")],
        ),
        spec(
            "devcraft_nssm_list",
            "NSSM-managed Windows services: state, start mode, application, parameters, folders, logs, listening and configured ports. Secret environment values are masked.",
            &[],
        ),
        spec(
            "devcraft_nssm_health",
            "Test one NSSM service: state, TCP and HTTP probe of every port it listens on or names, log tails, verdict (healthy, degraded, down, disabled)",
            &[("name", "Service name")],
        ),
        spec(
            "devcraft_nssm_install",
            "Create an NSSM service (not started). Runs elevated: one UAC prompt on the desktop. Needs confirm=true.",
            &[
                ("name", "Service name: letters, digits, - _ ."),
                ("application", "Absolute path of the program"),
                ("parameters", "Arguments"),
                ("directory", "Working folder (absolute)"),
                ("display_name", "Display name"),
                ("description", "Description"),
                ("start_mode", "auto (default), delayed, manual or disabled"),
                ("stdout", "Absolute path of the stdout log"),
                ("stderr", "Absolute path of the stderr log"),
                ("env_extra", "Extra environment, KEY=VALUE, one per line or a JSON array"),
                ("confirm", "true to create"),
            ],
        ),
        spec(
            "devcraft_nssm_edit",
            "Change an NSSM service. Only the fields given are changed; an empty string clears a field. Runs elevated: one UAC prompt. Needs confirm=true.",
            &[
                ("name", "Service name"),
                ("application", "Absolute path of the program"),
                ("parameters", "Arguments"),
                ("directory", "Working folder"),
                ("display_name", "Display name"),
                ("description", "Description"),
                ("start_mode", "auto, delayed, manual or disabled"),
                ("stdout", "stdout log path"),
                ("stderr", "stderr log path"),
                ("env_extra", "Replaces the whole extra environment: KEY=VALUE per line or a JSON array"),
                ("restart", "true restarts the service afterwards when it was running"),
                ("confirm", "true to change"),
            ],
        ),
        spec(
            "devcraft_nssm_remove",
            "Stop and remove an NSSM service. Runs elevated: one UAC prompt. Needs confirm set to the service name.",
            &[
                ("name", "Service name"),
                ("confirm", "The service name again"),
            ],
        ),
        spec(
            "devcraft_nssm_control",
            "Start, stop or restart an NSSM service through the service control manager (never by killing its process). Needs confirm=true; elevate=true allows a UAC prompt when access is denied.",
            &[
                ("name", "Service name"),
                ("action", "start, stop or restart"),
                ("elevate", "true allows one UAC prompt if the current user may not do this"),
                ("confirm", "true to act"),
            ],
        ),
        spec(
            "devcraft_setup_get",
            "Onboarding answers: gh account, scan flags, timetables (defaults when never onboarded)",
            &[],
        ),
        spec(
            "devcraft_setup_set",
            "Save onboarding answers. Validates the gh account via gh.",
            &[
                ("gh_account", "GitHub handle, checked against gh auth"),
                ("scan_git", "true/false: git status scan"),
                ("scan_digest", "true/false: digest watch"),
                ("scan_docker", "true/false: Docker probe"),
                ("scan_upstream", "true/false: upstream scan"),
                ("scan_ports", "true/false: port audit"),
                ("scan_telemetry", "true/false: telemetry stack"),
                ("scan_adn", "true/false: memory daemon probe"),
                ("sched_digest_mins", "Minutes between digest refresh tasks (0 = off)"),
                ("sched_html_mins", "Minutes between HTML report tasks (0 = off)"),
                ("staleness_hours", "Digest stale threshold in hours"),
                ("ci_watch", "Comma-separated owner/repo list for CI failures (empty = off)"),
                ("health_drives", "Disk warnings per drive, replaces the whole list: F=ignore, D=20GB, G=5% (empty = defaults for every drive)"),
                ("repo_roots", "Comma-separated extra repository root folders"),
                ("machine_label", "Local PC or workstation label"),
                ("gpu_model", "Local GPU and VRAM (e.g. RTX 4090 24GB, CPU only)"),
                ("cloud_budget_usd", "Monthly cloud token budget in USD (0 = unset)"),
                ("locale_city", "City or locale for local widgets such as Lunch"),
                ("ide_tiers", "IDE/harness tiers as JSON object or key=tier list"),
            ],
        ),
    ];
    for (name, description, fields) in crate::agents::tools::specs() {
        specs.push(spec(name, description, &fields));
    }
    specs
}

fn field_schema(tool_name: &str, key: &str, desc: &str) -> Value {
    match key {
        "max_age_hours" | "hours" | "limit" | "offset" | "max_messages" | "days"
        | "sched_digest_mins" | "sched_html_mins" | "staleness_hours" | "cloud_budget_usd" => {
            json!({ "type": "integer", "description": desc })
        }
        "show_done" | "versions" | "probe" | "health" | "refresh" | "pull" | "restart"
        | "elevate" | "include_archived" | "archived" | "scan_git" | "scan_digest"
        | "scan_docker" | "scan_upstream" | "scan_ports" | "scan_telemetry" | "scan_adn" => {
            json!({ "type": "boolean", "description": desc })
        }
        "confirm" if tool_name != "devcraft_nssm_remove" => {
            json!({ "type": "boolean", "description": desc })
        }
        "ide_tiers" => json!({
            "anyOf": [{ "type": "object" }, { "type": "string" }],
            "description": desc
        }),
        "env_extra" => json!({
            "anyOf": [
                { "type": "string" },
                { "type": "array", "items": { "type": "string" } }
            ],
            "description": desc
        }),
        _ => json!({ "type": "string", "description": desc }),
    }
}

fn spec(name: &str, description: &str, fields: &[(&str, &str)]) -> Value {
    let mut properties = serde_json::Map::new();
    for (key, desc) in fields {
        properties.insert((*key).to_string(), field_schema(name, key, desc));
    }
    let read_only = tool_read_only(name);
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties },
        "annotations": {
            "readOnlyHint": read_only,
            "idempotentHint": read_only
        }
    })
}

fn report_rows(root: &Path) -> Vec<ReportRow> {
    let docs = root.join("mcp-central-docs");
    let specs = [
        ("fleet-daily", "Fleet daily", "operations/daily/index.html"),
        (
            "morning-digest",
            "Morning digest",
            "operations/fleet-status.md",
        ),
        ("session-log", "Session log", "operations/session-log"),
        (
            "aiwatcher",
            "AIWatcher log",
            "operations/session-log/aiwatcher",
        ),
        (
            "port-registry",
            "Port registry",
            "operations/WEBAPP_PORTS.md",
        ),
        ("status", "Fleet status", "STATUS.md"),
    ];
    specs
        .into_iter()
        .map(|(id, title, rel)| {
            let path = docs.join(rel);
            let age = mtime_hours(&path);
            ReportRow {
                id: id.into(),
                title: title.into(),
                path: path.display().to_string(),
                present: path.exists(),
                age_hours: age,
                stale: age.is_some_and(|h| h > 26) || !path.exists(),
            }
        })
        .collect()
}

fn craft_rows(root: &Path) -> Vec<CraftRow> {
    let mut rows = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        return rows;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
            continue;
        };
        if !is_craft(&name) || crate::mirrored_upstream(root, &name) {
            continue;
        }
        let readme = fs::read_to_string(path.join("README.md")).unwrap_or_default();
        let cargo = fs::read_to_string(path.join("Cargo.toml")).unwrap_or_default();
        let release = path.join("target").join("release");
        let has_binary = release.join(format!("{name}.exe")).is_file()
            || release.join(format!("{name}-app.exe")).is_file();
        rows.push(CraftRow {
            name,
            path: path.display().to_string(),
            tagline: tagline(&readme),
            version: cargo_version(&cargo),
            has_binary,
            has_handover: path.join("HANDOVER.md").is_file(),
            can_start: path.join("start.ps1").is_file(),
        });
    }
    rows.sort_by_key(|a| a.name.to_lowercase());
    rows
}

pub fn parse_docker_ps(text: &str) -> Vec<ContainerRow> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let name = parts.next()?.trim();
            if name.is_empty() {
                return None;
            }
            Some(ContainerRow {
                name: name.to_string(),
                image: parts.next().unwrap_or("").trim().to_string(),
                status: parts.next().unwrap_or("").trim().to_string(),
            })
        })
        .collect()
}

fn probe_docker() -> DockerReport {
    let version = Command::new("docker")
        .no_window()
        .args(["info", "--format", "{{.ServerVersion}}"])
        .output();
    let Ok(version_out) = version else {
        return DockerReport {
            up: false,
            version: String::new(),
            containers: Vec::new(),
            note: "docker is not on PATH".into(),
        };
    };
    if !version_out.status.success() {
        let err = String::from_utf8_lossy(&version_out.stderr);
        return DockerReport {
            up: false,
            version: String::new(),
            containers: Vec::new(),
            note: truncate(err.trim(), 180),
        };
    }
    let version = String::from_utf8_lossy(&version_out.stdout)
        .trim()
        .to_string();
    let ps = Command::new("docker")
        .no_window()
        .args(["ps", "--format", "{{.Names}}\t{{.Image}}\t{{.Status}}"])
        .output();
    let containers = match ps {
        Ok(out) if out.status.success() => parse_docker_ps(&String::from_utf8_lossy(&out.stdout)),
        Ok(out) => {
            return DockerReport {
                up: true,
                version,
                containers: Vec::new(),
                note: truncate(String::from_utf8_lossy(&out.stderr).trim(), 180),
            };
        }
        Err(e) => {
            return DockerReport {
                up: true,
                version,
                containers: Vec::new(),
                note: e.to_string(),
            };
        }
    };
    DockerReport {
        up: true,
        version,
        containers,
        note: String::new(),
    }
}

fn git(path: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .no_window()
        .arg("-C")
        .arg(path)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        None
    }
}

const UPSTREAM_EXTRA: &[&str] = &["craft-anything", "craft-launcher"];

fn is_upstream_craft(name: &str) -> bool {
    if name.contains(' ') || name.starts_with('.') {
        return false;
    }
    name.ends_with("craft") || UPSTREAM_EXTRA.contains(&name)
}

/// Local history only. No fetch.
pub fn upstream_rows(root: &Path) -> Vec<UpstreamRow> {
    let Ok(entries) = fs::read_dir(root.join("_upstream")) else {
        return Vec::new();
    };
    let mut jobs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() || !path.join(".git").exists() {
            continue;
        }
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
            continue;
        };
        if is_upstream_craft(&name) {
            jobs.push((name, path));
        }
    }
    let mut rows = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for (name, path) in jobs {
            handles.push(scope.spawn(move || read_upstream(name, path)));
        }
        handles
            .into_iter()
            .filter_map(|handle| handle.join().ok())
            .collect::<Vec<_>>()
    });
    rows.sort_by(|a, b| {
        b.commits
            .cmp(&a.commits)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    rows
}

fn read_upstream(name: String, path: PathBuf) -> UpstreamRow {
    let head_line = git(&path, &["log", "-1", "--format=%h%x09%as%x09%s"]).unwrap_or_default();
    let mut parts = head_line.trim().splitn(3, '\t');
    let head = parts.next().unwrap_or("").trim().to_string();
    let date = parts.next().unwrap_or("").trim().to_string();
    let subject = parts.next().unwrap_or("").trim().to_string();
    let tag = git(
        &path,
        &[
            "for-each-ref",
            "--count=1",
            "--sort=-creatordate",
            "--format=%(refname:short)",
            "refs/tags",
        ],
    )
    .unwrap_or_default()
    .trim()
    .to_string();
    let commits = git(&path, &["rev-list", "--count", "--since=24.hours", "HEAD"])
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0);
    let subjects = git(
        &path,
        &["log", "-n", "8", "--since=24.hours", "--format=%s"],
    )
    .unwrap_or_default()
    .lines()
    .map(|line| line.trim().to_string())
    .filter(|line| !line.is_empty())
    .collect();
    let delta = if commits == 0 {
        String::new()
    } else {
        upstream_delta(&path)
    };
    let changelog_text = fs::read_to_string(path.join("CHANGELOG.md")).unwrap_or_default();
    UpstreamRow {
        name,
        head,
        subject,
        date,
        tag,
        commits,
        delta,
        subjects,
        changelog: changelog_tail(&changelog_text),
    }
}

fn upstream_delta(path: &Path) -> String {
    let Some(anchor) = git(
        path,
        &["rev-parse", "--verify", "--quiet", "HEAD@{24.hours.ago}"],
    ) else {
        return String::new();
    };
    let anchor = anchor.trim();
    if anchor.is_empty() {
        return String::new();
    }
    let spec = format!("{anchor}..HEAD");
    shortstat(&git(path, &["diff", "--shortstat", &spec]).unwrap_or_default())
}

pub fn changelog_tail(text: &str) -> String {
    let mut lines = Vec::new();
    let mut seen_heading = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("<!--") {
            continue;
        }
        if trimmed.starts_with("# ") {
            continue;
        }
        if trimmed.starts_with("## ") {
            if seen_heading {
                break;
            }
            seen_heading = true;
        }
        lines.push(trimmed.to_string());
        if lines.len() >= 8 {
            break;
        }
    }
    lines.join("\n")
}

pub fn shortstat(text: &str) -> String {
    let mut files = String::new();
    let mut ins = String::from("0");
    let mut del = String::from("0");
    let mut any = false;
    for part in text.split(',') {
        let trimmed = part.trim();
        if let Some(n) = trimmed
            .strip_suffix(" files changed")
            .or_else(|| trimmed.strip_suffix(" file changed"))
        {
            files = n.trim().to_string();
            any = true;
        } else if let Some(n) = trimmed
            .strip_suffix(" insertions(+)")
            .or_else(|| trimmed.strip_suffix(" insertion(+)"))
        {
            ins = n.trim().to_string();
            any = true;
        } else if let Some(n) = trimmed
            .strip_suffix(" deletions(-)")
            .or_else(|| trimmed.strip_suffix(" deletion(-)"))
        {
            del = n.trim().to_string();
            any = true;
        }
    }
    if !any {
        return String::new();
    }
    format!("{files} files, +{ins} / -{del}")
}

fn is_craft(name: &str) -> bool {
    if name.contains(' ') || name.starts_with('.') || name.starts_with('_') {
        return false;
    }
    name.ends_with("craft") || EXTRA_CRAFTS.contains(&name)
}

fn exe_stat(dir: &Path, name: &str) -> Value {
    for candidate in [format!("{name}.exe"), format!("{name}-app.exe")] {
        let path = dir.join(&candidate);
        if let Ok(meta) = path.metadata() {
            if meta.is_file() {
                let age_hours = meta
                    .modified()
                    .ok()
                    .and_then(|modified| {
                        SystemTime::now()
                            .duration_since(modified)
                            .ok()
                            .map(|d| d.as_secs() / 3600)
                    })
                    .unwrap_or(0);
                return json!({
                    "exists": true,
                    "file": candidate,
                    "size_bytes": meta.len(),
                    "modified_age_hours": age_hours,
                });
            }
        }
    }
    json!({ "exists": false })
}

/// The first paragraph of a README that says what the project is, as plain
/// text; the title when there is none. Badges, tables, code and the notices
/// that open many fleet READMEs are skipped.
fn tagline(readme: &str) -> String {
    const NOTICES: [&str; 15] = [
        "Under Construction",
        "Owner's Manual",
        "Demo Videos",
        "Sub-Guides",
        "Tell Claude",
        "Tell Cursor",
        "Or from a local",
        "Installs the Windows app",
        "License:",
        "Language:",
        "Version ",
        "Status:",
        "DISCLAIMER",
        "Disclaimer",
        "This project is not for piracy",
    ];
    let mut title = String::new();
    let mut paragraph = String::new();
    let mut in_code = false;
    // Markdown ends an HTML block at the next empty line.
    let mut in_html = false;
    // The closing empty line ends a paragraph on the last line.
    for line in readme.trim_start_matches('\u{feff}').lines().chain([""]) {
        let line = line.trim().trim_start_matches('>').trim();
        if line.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        in_html = !line.is_empty() && (in_html || line.starts_with('<'));
        let markup = line.starts_with(['#', '<', '|', '!', '-', '*']) && !line.starts_with("**")
            || line.starts_with("[!")
            || in_html;
        if line.is_empty() || markup {
            if !paragraph.is_empty() && !NOTICES.iter().any(|n| paragraph.starts_with(n)) {
                return truncate(&paragraph, 160);
            }
            paragraph.clear();
            if title.is_empty() && line.starts_with('#') {
                title = truncate(line.trim_start_matches('#').trim(), 80);
            }
            continue;
        }
        if !paragraph.is_empty() {
            paragraph.push(' ');
        }
        paragraph.push_str(&plain(line));
    }
    title
}

/// Markdown emphasis, code marks and link targets removed.
pub(crate) fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find("](") {
        let Some(end) = rest[at..].find(')') else {
            break;
        };
        out.push_str(&rest[..at]);
        rest = &rest[at + end + 1..];
    }
    out.push_str(rest);
    out.replace(['*', '`', '[', ']'], "").trim().to_string()
}
fn cargo_version(toml: &str) -> String {
    for line in toml.lines() {
        let t = line.trim();
        if t.starts_with("version.workspace") || t.starts_with('#') {
            continue;
        }
        if let Some(rest) = t.strip_prefix("version") {
            if let Some(q) = rest.split('"').nth(1) {
                if !q.is_empty() {
                    return q.to_string();
                }
            }
        }
    }
    String::new()
}

pub(crate) fn valid_repo_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['/', '\\', ':', '.'])
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn mtime_hours(path: &Path) -> Option<u64> {
    let meta = if path.is_dir() {
        newest_child(path)?
    } else {
        path.metadata().ok()?
    };
    let modified = meta.modified().ok()?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    let then = modified.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some(now.saturating_sub(then) / 3600)
}

fn newest_child(dir: &Path) -> Option<fs::Metadata> {
    let mut best: Option<(u64, fs::Metadata)> = None;
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let meta = entry.metadata().ok()?;
        let then = meta
            .modified()
            .ok()?
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_secs();
        if best.as_ref().is_none_or(|b| then > b.0) {
            best = Some((then, meta));
        }
    }
    best.map(|(_, meta)| meta)
}

fn truncate(text: &str, max: usize) -> String {
    let mut out = String::new();
    for (i, ch) in text.chars().enumerate() {
        if i >= max {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn unix_of(now: SystemTime) -> u64 {
    now.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn chrono_now() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Age of an RFC-3339 claim timestamp in whole hours.
pub fn claim_age_hours(since: &str) -> Option<u64> {
    let parsed = chrono::DateTime::parse_from_rfc3339(since).ok()?;
    let delta = chrono::Utc::now().signed_duration_since(parsed.with_timezone(&chrono::Utc));
    Some(delta.num_hours().max(0) as u64)
}

fn iso_day(now: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(now)
        .format("%Y-%m-%d")
        .to_string()
}

fn flag(args: &Value, key: &str) -> bool {
    match args.get(key) {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => text.trim().eq_ignore_ascii_case("true"),
        _ => false,
    }
}

/// A string argument that may be absent (None) or present, possibly empty.
fn opt_string(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::to_string)
}

/// `env_extra` as a JSON array or one KEY=VALUE per line.
fn env_list(args: &Value) -> Option<Vec<String>> {
    match args.get("env_extra")? {
        Value::Array(items) => Some(
            items
                .iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
        ),
        Value::String(text) => {
            let text = text.trim();
            if text.starts_with('[') {
                serde_json::from_str::<Vec<String>>(text).ok()
            } else {
                Some(
                    text.lines()
                        .map(|l| l.trim().to_string())
                        .filter(|l| !l.is_empty())
                        .collect(),
                )
            }
        }
        _ => None,
    }
}

fn nssm_tool(name: &str, args: &Value) -> Result<Value, String> {
    use crate::nssm;
    match name {
        "devcraft_nssm_list" => {
            let list: Vec<nssm::NssmService> = nssm::list()?
                .iter()
                .map(nssm::NssmService::redacted)
                .collect();
            Ok(json!({ "count": list.len(), "services": list }))
        }
        "devcraft_nssm_health" => {
            let svc = nssm::find(required_str(args, "name")?)?;
            serde_json::to_value(nssm::health(&svc)).map_err(|e| e.to_string())
        }
        "devcraft_nssm_install" => {
            if !flag(args, "confirm") {
                return Err("confirm=true creates the service (one UAC prompt)".into());
            }
            let spec = nssm::ServiceSpec {
                name: required_str(args, "name")?.to_string(),
                application: required_str(args, "application")?.to_string(),
                parameters: opt_string(args, "parameters").unwrap_or_default(),
                directory: opt_string(args, "directory").unwrap_or_default(),
                display_name: opt_string(args, "display_name").unwrap_or_default(),
                description: opt_string(args, "description").unwrap_or_default(),
                start_mode: opt_string(args, "start_mode").unwrap_or_default(),
                stdout: opt_string(args, "stdout").unwrap_or_default(),
                stderr: opt_string(args, "stderr").unwrap_or_default(),
                env_extra: env_list(args).unwrap_or_default(),
            };
            serde_json::to_value(nssm::install(&spec)?).map_err(|e| e.to_string())
        }
        "devcraft_nssm_edit" => {
            if !flag(args, "confirm") {
                return Err("confirm=true changes the service (one UAC prompt)".into());
            }
            let edit = nssm::ServiceEdit {
                name: required_str(args, "name")?.to_string(),
                application: opt_string(args, "application"),
                parameters: opt_string(args, "parameters"),
                directory: opt_string(args, "directory"),
                display_name: opt_string(args, "display_name"),
                description: opt_string(args, "description"),
                start_mode: opt_string(args, "start_mode"),
                stdout: opt_string(args, "stdout"),
                stderr: opt_string(args, "stderr"),
                env_extra: env_list(args),
            };
            serde_json::to_value(nssm::edit(&edit, flag(args, "restart"))?)
                .map_err(|e| e.to_string())
        }
        "devcraft_nssm_remove" => {
            let target = required_str(args, "name")?;
            let confirm = args.get("confirm").and_then(Value::as_str).unwrap_or("");
            if confirm != target {
                return Err("confirm must be the service name to remove it".into());
            }
            serde_json::to_value(nssm::remove(target)?).map_err(|e| e.to_string())
        }
        "devcraft_nssm_control" => {
            if !flag(args, "confirm") {
                return Err("confirm=true acts on the service".into());
            }
            let action = nssm::Control::parse(required_str(args, "action")?)?;
            let done = nssm::control(required_str(args, "name")?, action, flag(args, "elevate"))?;
            serde_json::to_value(done).map_err(|e| e.to_string())
        }
        other => Err(format!("unknown tool: {other}")),
    }
}

/// Which session of the holder is calling. The server cannot tell by itself: one server may
/// serve several sessions, and an open window runs the calls of all of them.
fn session_arg(args: &Value) -> Option<&str> {
    args.get("session").and_then(Value::as_str)
}

fn required_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("{key} is required"))
}

/// Tools that rewrite the shared state files (claims, tasks, todos, pins,
/// snoozes). A new tool that calls `write_state` belongs here.
fn changes_state(tool: &str) -> bool {
    matches!(
        tool,
        "devcraft_claim"
            | "devcraft_release"
            | "devcraft_release_all"
            | "devcraft_release_stale_claims"
            | "devcraft_move"
            | "devcraft_focus"
            | "devcraft_pin"
            | "devcraft_task"
            | "devcraft_todo_add"
            | "devcraft_todo_done"
            | "devcraft_todo_clear"
            | "devcraft_todo_set_due"
    )
}

/// Inspect every checkout, a few at a time: each one waits on several git
/// commands. The result keeps the order of `jobs`.
fn inspect_all(jobs: &[ScanJob], now: SystemTime) -> Vec<Facts> {
    const WORKERS: usize = 8;
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut found: Vec<(usize, Facts)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..WORKERS.min(jobs.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(job) = jobs.get(i) else {
                            return mine;
                        };
                        mine.push((i, Cockpit::inspect(job, now)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_default())
            .collect()
    });
    found.sort_by_key(|(i, _)| *i);
    found.into_iter().map(|(_, facts)| facts).collect()
}

/// Take the lock that serializes state writes between DevCraft processes. The
/// operating system drops it when the file closes, also after a crash.
fn lock_state(dir: &Path) -> Result<fs::File, String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("state.lock"))
        .map_err(|e| format!("state.lock: {e}"))?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(e) => return Err(format!("another DevCraft process holds the state: {e}")),
        }
    }
}

/// One state file. Missing or empty reads as the default; a damaged file is an
/// error, so nobody replaces it with an empty one.
fn read_state<T: for<'de> Deserialize<'de> + Default>(dir: &Path, name: &str) -> Result<T, String> {
    let path = dir.join(name);
    match fs::read_to_string(&path) {
        Ok(text) if text.trim().is_empty() => Ok(T::default()),
        Ok(text) => serde_json::from_str(&text).map_err(|e| {
            format!(
                "{} is damaged ({e}). Nothing was changed: repair or move the file, then retry.",
                path.display()
            )
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Write through a temporary file, so a reader never sees half a file.
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// The GitHub account for activity: the setup answer, else whoever `gh auth` is.
pub fn github_login(root: &Path) -> Result<String, String> {
    let (cfg, _) = setup::load(root);
    let typed = cfg.gh_account.trim().to_string();
    if !typed.is_empty() {
        return Ok(typed);
    }
    setup::current_gh_user()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "devcraft-{name}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn nssm_writes_need_confirmation() {
        let root = scratch("nssm-confirm");
        let mut pit = Cockpit::open(&root).unwrap();
        for (tool, args) in [
            (
                "devcraft_nssm_install",
                json!({"name": "x", "application": "C:\\x.exe"}),
            ),
            (
                "devcraft_nssm_edit",
                json!({"name": "x", "parameters": "--port 1"}),
            ),
            (
                "devcraft_nssm_control",
                json!({"name": "x", "action": "stop"}),
            ),
        ] {
            let err = pit.call(tool, &args).unwrap_err();
            assert!(err.contains("confirm"), "{tool}: {err}");
        }
        let err = pit
            .call(
                "devcraft_nssm_remove",
                &json!({"name": "x", "confirm": "true"}),
            )
            .unwrap_err();
        assert!(err.contains("service name"), "{err}");
        let err = pit
            .call(
                "devcraft_nssm_control",
                &json!({"name": "x", "action": "kill", "confirm": true}),
            )
            .unwrap_err();
        assert!(err.contains("unknown action"), "{err}");
        let err = pit
            .call(
                "devcraft_nssm_install",
                &json!({"name": "bad name", "application": "C:\\x.exe", "confirm": "true"}),
            )
            .unwrap_err();
        assert!(err.contains("service name"), "{err}");
        assert!(tool_read_only("devcraft_nssm_list"));
        assert!(tool_read_only("devcraft_nssm_health"));
        assert!(!tool_read_only("devcraft_nssm_install"));
        assert!(!tool_read_only("devcraft_nssm_remove"));
    }

    #[test]
    fn env_lists_take_lines_or_json() {
        assert_eq!(
            env_list(&json!({"env_extra": "A=1\n\nB=2 "})),
            Some(vec!["A=1".to_string(), "B=2".to_string()])
        );
        assert_eq!(
            env_list(&json!({"env_extra": "[\"A=1\", \"B=x;y\"]"})),
            Some(vec!["A=1".to_string(), "B=x;y".to_string()])
        );
        assert_eq!(env_list(&json!({"env_extra": []})), Some(Vec::new()));
        assert_eq!(env_list(&json!({})), None);
    }

    #[test]
    fn lunch_tool_answers_from_the_cache() {
        let root = scratch("lunch");
        let mut pit = Cockpit::open(&root).unwrap();
        // Cache two fresh sources so nothing is fetched.
        let now = chrono::Utc::now();
        let menus: Vec<crate::lunch::SourceMenu> = crate::lunch::default_sources()
            .iter()
            .map(|s| crate::lunch::SourceMenu {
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
        std::fs::create_dir_all(crate::lunch::dir(&root)).unwrap();
        crate::lunch::save_config(
            &root,
            &crate::lunch::LunchConfig {
                enabled: true,
                sources: crate::lunch::vienna_preset_sources(),
            },
        )
        .unwrap();
        std::fs::write(
            crate::lunch::dir(&root).join("menus.json"),
            serde_json::to_string(&menus).unwrap(),
        )
        .unwrap();
        let value = pit.call("devcraft_lunch", &json!({})).unwrap();
        assert_eq!(value["fetched_now"], false);
        assert_eq!(value["today"].as_array().unwrap().len(), 2);
        assert_eq!(value["today"][0]["name"], "Gasthaus Orlik");
        assert!(tool_read_only("devcraft_lunch"));
    }

    #[test]
    fn blogs_tool_answers_from_the_cache() {
        let root = scratch("blogs");
        let mut pit = Cockpit::open(&root).unwrap();
        // Seed one source with a fresh post so nothing is fetched.
        let conn = crate::blogs::open_db(&root).unwrap();
        crate::blogs::upsert_source(
            &conn,
            &crate::blogs::BlogSource {
                id: "demo".into(),
                name: "Demo".into(),
                feed_url: "https://example.com/feed".into(),
                page_url: "https://example.com/".into(),
                enabled: true,
            },
        )
        .unwrap();
        crate::blogs::upsert_posts(
            &conn,
            "demo",
            &[crate::blogs::BlogPost {
                source_id: "demo".into(),
                guid: "https://example.com/a".into(),
                title: "First post".into(),
                url: "https://example.com/a".into(),
                published: "2026-12-09".into(),
                summary: "Hello".into(),
            }],
        )
        .unwrap();
        let value = pit.call("devcraft_blogs", &json!({})).unwrap();
        assert_eq!(value["fetched_now"], false);
        assert!(!value["rows"].as_array().unwrap().is_empty());
        let demo = value["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["source"]["id"] == "demo")
            .unwrap();
        assert_eq!(demo["latest"]["title"], "First post");
        assert!(tool_read_only("devcraft_blogs"));
        assert!(tool_specs()
            .iter()
            .any(|spec| spec["name"] == "devcraft_blogs"));
    }

    #[test]
    fn claude_usage_reads_the_stored_snapshot() {
        let root = scratch("claude-usage");
        let mut pit = Cockpit::open(&root).unwrap();
        let empty = pit.call("devcraft_claude_usage", &json!({})).unwrap();
        assert_eq!(empty["verdict"], "time_only");
        assert!(empty["line"]
            .as_str()
            .unwrap()
            .ends_with("(no usage reading)"));

        let now = chrono::Utc::now();
        crate::usage::save(
            &root,
            &crate::usage::UsageSnapshot {
                captured_at: now,
                seven_day: Some(crate::usage::Limit {
                    used_pct: 100.0,
                    resets_at: Some(now + chrono::Duration::days(2)),
                }),
                five_hour: None,
                source: None,
            },
        )
        .unwrap();
        let full = pit.call("devcraft_claude_usage", &json!({})).unwrap();
        assert_eq!(full["verdict"], "out");
        assert_eq!(full["used_pct"], 100.0);
        assert_eq!(full["from_feed"], true);
        assert!(full["line"].as_str().unwrap().contains("limit reached"));
        assert!(tool_specs()
            .iter()
            .any(|spec| spec["name"] == "devcraft_claude_usage"));
    }

    #[test]
    fn claim_roundtrip_and_board_move() {
        let root = scratch("claim");
        fs::create_dir_all(root.join("celcraft")).unwrap();
        fs::write(
            root.join("celcraft").join("HANDOVER.md"),
            "## Next step\n- paint the board\n",
        )
        .unwrap();
        let mut pit = Cockpit::open(&root).unwrap();
        pit.refresh().unwrap();
        let claimed = pit
            .call(
                "devcraft_claim",
                &json!({"repo": "celcraft", "holder": "claude"}),
            )
            .unwrap();
        assert_eq!(claimed["holder"], "claude");
        let brief = pit
            .call("devcraft_brief", &json!({"repo": "celcraft"}))
            .unwrap();
        assert_eq!(brief["next"], "paint the board");
        assert_eq!(brief["column"], "active");
        pit.call("devcraft_move", &json!({"card": "celcraft", "to": "done"}))
            .unwrap();
        let mut reloaded = Cockpit::open(&root).unwrap();
        reloaded.refresh().unwrap();
        assert!(reloaded.repos().iter().all(|r| r.claimed_by.is_none()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn docker_ps_lines() {
        let rows = parse_docker_ps("web\tnginx:1\tUp 2 hours\n");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "web");
        assert_eq!(rows[0].image, "nginx:1");
    }

    #[test]
    fn inspect_all_returns_every_checkout_once_in_order() {
        let jobs: Vec<ScanJob> = (0..30)
            .map(|i| ScanJob {
                name: format!("repo{i:02}"),
                path: std::env::temp_dir().join(format!("devcraft-none-{i}")),
                holder: None,
                pinned: false,
            })
            .collect();
        let names: Vec<String> = inspect_all(&jobs, SystemTime::now())
            .into_iter()
            .map(|f| f.name)
            .collect();
        let want: Vec<String> = jobs.iter().map(|j| j.name.clone()).collect();
        assert_eq!(names, want);
        assert!(inspect_all(&[], SystemTime::now()).is_empty());
    }

    #[test]
    fn craft_version_and_tagline() {
        assert_eq!(
            cargo_version("version.workspace = true\nversion = \"0.2.0\"\n"),
            "0.2.0"
        );
        assert_eq!(
            tagline("# DevCraft\n\n![badge](x)\n\nSovereign\ncockpit.\n"),
            "Sovereign cockpit."
        );
        assert_eq!(
            tagline("# A\n\n> **Under Construction:** soon.\n\n```sh\nrun\n```\n\n**A** is a [thing](x) for `b`.\n"),
            "A is a thing for b."
        );
        assert_eq!(tagline("<p>\nlogo\n</p>\n\nReal text.\n"), "Real text.");
        assert_eq!(tagline("# Only a title\n"), "Only a title");
    }

    #[test]
    fn craft_stats_reads_a_checkout_without_building() {
        let root = scratch("craft-stats");
        let dir = root.join("soundcraft");
        fs::create_dir_all(dir.join("target").join("release")).unwrap();
        fs::write(
            dir.join("Cargo.toml"),
            "[package]\nname = \"soundcraft\"\nversion = \"0.3.0\"\n",
        )
        .unwrap();
        fs::write(dir.join("README.md"), "# SoundCraft\n\nMake noise.\n").unwrap();
        fs::write(
            dir.join("HANDOVER.md"),
            "# Handover\n\n## Next\n\n- ship the mixer\n",
        )
        .unwrap();
        fs::write(
            dir.join("target").join("release").join("soundcraft.exe"),
            vec![0u8; 2048],
        )
        .unwrap();
        let stats = Cockpit::craft_stats_at(&root, "soundcraft").unwrap();
        assert_eq!(stats["version"], "0.3.0");
        assert_eq!(stats["tagline"], "Make noise.");
        assert_eq!(stats["has_binary"], true);
        assert_eq!(stats["release_exe"]["file"], "soundcraft.exe");
        assert_eq!(stats["release_exe"]["size_bytes"], 2048);
        assert_eq!(stats["debug_exe"]["exists"], false);
        assert_eq!(stats["has_handover"], true);
        assert_eq!(stats["handover_next"], "ship the mixer");
        assert_eq!(stats["docs"]["readme"], true);
        assert_eq!(stats["docs"]["changelog"], false);
        assert!(tool_read_only("devcraft_craft_stats"));
        assert!(!tool_read_only("devcraft_craft_start"));
        let err = Cockpit::craft_stats_at(&root, "bad/name").unwrap_err();
        assert!(err.contains("bad repository name"), "{err}");
        let err = Cockpit::craft_start_at(&root, "soundcraft").unwrap_err();
        assert!(err.contains("no start.ps1"), "{err}");
    }

    #[test]
    fn changelog_tail_stops_at_the_next_release() {
        let text = "# Changelog\n\n## 0.2.0\n\n- moved parsers\n\n## 0.1.0\n\n- old\n";
        assert_eq!(changelog_tail(text), "## 0.2.0\n- moved parsers");
        assert_eq!(
            shortstat(" 3 files changed, 1 insertion(+), 4 deletions(-)\n"),
            "3 files, +1 / -4"
        );
    }

    #[test]
    fn a_root_copy_of_an_upstream_craft_is_not_scanned() {
        let root = scratch("mirror");
        fs::create_dir_all(root.join("_upstream").join("soundcraft").join(".git")).unwrap();
        fs::create_dir_all(root.join("soundcraft").join(".git")).unwrap();
        fs::create_dir_all(root.join("devcraft").join(".git")).unwrap();
        let pit = Cockpit::open(&root).unwrap();
        let names: Vec<_> = pit.scan_jobs().into_iter().map(|job| job.name).collect();
        assert!(!names.iter().any(|name| name == "soundcraft"));
        assert!(names.iter().any(|name| name == "devcraft"));
        assert!(craft_rows(&root).iter().all(|row| row.name != "soundcraft"));
        assert_eq!(crate::graphs::measure(&root).repos, 1);
    }

    #[test]
    fn upstream_reads_a_local_clone_only() {
        let root = scratch("upstream");
        let repo = root.join("_upstream").join("pdfcraft");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(root.join("_upstream").join("democraft")).unwrap();
        fs::create_dir_all(root.join("_upstream").join("buzz")).unwrap();
        let run = |args: &[&str]| {
            let out = Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run(&["init"]);
        run(&["config", "user.email", "devcraft@example.com"]);
        run(&["config", "user.name", "devcraft"]);
        fs::write(repo.join("CHANGELOG.md"), "## 0.2.0\n\n- moved parsers\n").unwrap();
        run(&["add", "CHANGELOG.md"]);
        run(&["commit", "-m", "cut over parsers"]);
        let mut pit = Cockpit::open(&root).unwrap();
        let value = pit.call("devcraft_upstream", &json!({})).unwrap();
        let rows = value.as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["name"], "pdfcraft");
        assert_eq!(rows[0]["commits"], 1);
        assert_eq!(rows[0]["subject"], "cut over parsers");
        assert!(rows[0]["changelog"]
            .as_str()
            .unwrap()
            .contains("moved parsers"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn two_claude_sessions_cannot_take_each_others_claim() {
        let root = scratch("two-sessions");
        fs::create_dir_all(root.join("celcraft")).unwrap();
        let mut pit = Cockpit::open(&root).unwrap();
        let a = json!({"repo": "celcraft", "holder": "claude", "session": "local_aaaaaaaa-1"});
        let b = json!({"repo": "celcraft", "holder": "claude", "session": "local_bbbbbbbb-1"});
        let claimed = pit.call("devcraft_claim", &a).unwrap();
        assert_eq!(claimed["session"], "aaaaaaaa");
        // Not by claiming, focus or a board move, and not under another holder's name.
        let as_cursor = json!({"repo": "celcraft", "holder": "cursor", "session": "bbbbbbbb"});
        let to_active =
            json!({"card": "celcraft", "to": "active", "holder": "claude", "session": "bbbbbbbb"});
        let to_done = json!({"card": "celcraft", "to": "done", "session": "bbbbbbbb"});
        for (tool, args) in [
            ("devcraft_claim", &b),
            ("devcraft_release", &b),
            ("devcraft_claim", &as_cursor),
            ("devcraft_move", &to_active),
            ("devcraft_move", &to_done),
        ] {
            let err = pit.call(tool, args).unwrap_err();
            assert!(err.contains("claude-aaaaaaaa"), "{tool}: {err}");
        }
        // Not through `call`: if this were not refused, it would start the IDE.
        let err = pit
            .stig_claim("celcraft", "claude", Some("bbbbbbbb"))
            .unwrap_err();
        assert!(err.contains("claude-aaaaaaaa"), "{err}");
        // A refused release leaves the board card held.
        let status = pit.call("devcraft_status", &json!({})).unwrap();
        assert_eq!(status["claims"], 1);
        let out = pit.call("devcraft_release", &a).unwrap();
        assert_eq!(out["stig_released"], true);
        let claimed = pit.call("devcraft_claim", &b).unwrap();
        assert_eq!(claimed["session"], "bbbbbbbb");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_claude_claim_without_a_session_says_so() {
        let root = scratch("session-note");
        fs::create_dir_all(root.join("celcraft")).unwrap();
        let mut pit = Cockpit::open(&root).unwrap();
        let mut claim = |args: Value| pit.call("devcraft_claim", &args).unwrap();
        let bare = claim(json!({"repo": "celcraft", "holder": "claude"}));
        assert!(bare["note"].as_str().is_some_and(|n| n.contains("session")));
        let named = claim(json!({"repo": "celcraft", "holder": "claude", "session": "aaaaaaaa"}));
        assert!(named["note"].is_null());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn claiming_tools_tell_claude_sessions_to_pass_their_id() {
        for tool in [
            "devcraft_claim",
            "devcraft_release",
            "devcraft_focus",
            "devcraft_move",
        ] {
            let spec = tool_specs()
                .into_iter()
                .find(|t| t["name"] == tool)
                .unwrap();
            let hint = &spec["inputSchema"]["properties"]["session"]["description"];
            assert!(
                hint.as_str()
                    .is_some_and(|h| h.contains("CLAUDE_CODE_HOST_SESSION_ID")),
                "{tool}"
            );
        }
    }

    #[test]
    fn refuses_a_bad_holder() {
        let root = scratch("holder");
        fs::create_dir_all(root.join("celcraft")).unwrap();
        let mut pit = Cockpit::open(&root).unwrap();
        let err = pit
            .call(
                "devcraft_claim",
                &json!({"repo": "celcraft", "holder": "vim"}),
            )
            .unwrap_err();
        assert!(err.contains("holder"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn devcraft_claims_are_stig_claims_and_respect_other_agents() {
        let root = scratch("stig-claims");
        fs::create_dir_all(root.join("celcraft")).unwrap();
        let mut pit = Cockpit::open(&root).unwrap();
        let claimed = pit
            .call(
                "devcraft_claim",
                &json!({"repo": "celcraft", "holder": "cursor"}),
            )
            .unwrap();
        assert!(claimed["stig_claim"]
            .as_str()
            .unwrap()
            .contains("-cursor-claim-"));
        let live = stig::live_claims(&root.join("celcraft"));
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].author, "cursor");
        // Handing the card to claude moves the stig claim with it.
        pit.call(
            "devcraft_claim",
            &json!({"repo": "celcraft", "holder": "claude"}),
        )
        .unwrap();
        let live = stig::live_claims(&root.join("celcraft"));
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].author, "claude");
        let out = pit
            .call("devcraft_release", &json!({"repo": "celcraft"}))
            .unwrap();
        assert_eq!(out["stig_released"], true);
        assert!(stig::live_claims(&root.join("celcraft")).is_empty());
        // A claim agy took with stig.ps1 refuses a devcraft claim on the repo.
        stig::claim_repo(&root.join("celcraft"), "agy", None, "manual", 4.0).unwrap();
        let sticky = root.join("celcraft/.stig/claims/_.json");
        let text = fs::read_to_string(&sticky)
            .unwrap()
            .replace("\"devcraft\"", "null");
        fs::write(&sticky, text).unwrap();
        let err = pit
            .call(
                "devcraft_claim",
                &json!({"repo": "celcraft", "holder": "claude"}),
            )
            .unwrap_err();
        assert!(err.contains("agy"), "{err}");
        assert!(pit.call("devcraft_status", &json!({})).unwrap()["claims"] == 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn release_all_clears_claims_and_checkpoint_needs_state() {
        let root = scratch("release-all");
        fs::create_dir_all(root.join("celcraft")).unwrap();
        let mut pit = Cockpit::open(&root).unwrap();
        let err = pit.call("devcraft_checkpoint", &json!({})).unwrap_err();
        assert!(err.contains("nothing"));
        pit.call(
            "devcraft_claim",
            &json!({"repo": "celcraft", "holder": "cursor"}),
        )
        .unwrap();
        let cleared = pit.call("devcraft_release_all", &json!({})).unwrap();
        assert_eq!(cleared["released"], 1);
        pit.call(
            "devcraft_claim",
            &json!({"repo": "celcraft", "holder": "opencode"}),
        )
        .unwrap();
        let shot = pit.call("devcraft_checkpoint", &json!({})).unwrap();
        assert_eq!(shot["files"], 5);
        let listed = pit.call("devcraft_snapshots", &json!({})).unwrap();
        assert_eq!(listed.as_array().map(Vec::len), Some(1));
        let bad = pit
            .call("devcraft_restart", &json!({"name": "bad name"}))
            .unwrap_err();
        assert!(bad.contains("unexpected"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn release_stale_claims_removes_old_and_keeps_fresh() {
        let root = scratch("stale-claims");
        fs::create_dir_all(root.join("celcraft")).unwrap();
        fs::create_dir_all(root.join("djcraft")).unwrap();
        let mut pit = Cockpit::open(&root).unwrap();
        pit.claims.insert(
            "celcraft".into(),
            Claim {
                holder: "claude".into(),
                since: "2020-01-01T00:00:00Z".into(),
            },
        );
        pit.claims.insert(
            "djcraft".into(),
            Claim {
                holder: "agy".into(),
                since: chrono_now(),
            },
        );
        pit.write_state().unwrap();
        assert_eq!(pit.stale_claims_count(72), 1);
        let res = pit
            .call(
                "devcraft_release_stale_claims",
                &json!({"max_age_hours": 72}),
            )
            .unwrap();
        assert_eq!(res["released"], 1);
        assert_eq!(pit.claims.len(), 1);
        assert!(pit.claims.contains_key("djcraft"));
        let st = pit.status();
        assert_eq!(st["stale_claims"], 0);
        assert!(!st["root"].as_str().unwrap_or("").starts_with(r"\\?\"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn task_key_shows_on_the_card_and_a_worktree_is_a_child() {
        let root = scratch("task-key");
        fs::create_dir_all(root.join("celcraft")).unwrap();
        let mut pit = Cockpit::open(&root).unwrap();
        pit.push_repo(Facts {
            id: "celcraft".into(),
            name: "celcraft".into(),
            path: root.join("celcraft").display().to_string(),
            has_git: true,
            branch: "main".into(),
            dirty: 0,
            untracked: 0,
            ahead: 0,
            unmerged: false,
            index_lock: false,
            has_agents: true,
            has_claude: false,
            handover_next: String::new(),
            handover_age_hours: None,
            last_commit_age_hours: Some(3),
            commits_14: [0; 14],
            worktrees: vec![board::Worktree {
                name: "celcraft-fix".into(),
                branch: "fix".into(),
            }],
            task_key: None,
            claimed_by: None,
            pinned: false,
            craft: true,
        });
        let bad = pit
            .call(
                "devcraft_task",
                &json!({"repo": "celcraft", "key": "bc-12"}),
            )
            .unwrap_err();
        assert!(bad.contains("BC-12"));
        pit.call(
            "devcraft_task",
            &json!({"repo": "celcraft", "key": "BC-12"}),
        )
        .unwrap();
        let cards = pit.cards();
        let parent = cards.iter().find(|card| card.id == "celcraft").unwrap();
        assert_eq!(parent.key, "BC-12");
        assert!(!parent.child);
        let child = cards
            .iter()
            .find(|card| card.id == "celcraft#celcraft-fix")
            .unwrap();
        assert!(child.child);
        assert_eq!(child.column, parent.column);
        let moved = pit
            .call(
                "devcraft_move",
                &json!({"card": "celcraft#celcraft-fix", "to": "ready"}),
            )
            .unwrap_err();
        assert!(moved.contains("worktree"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sandbox_refuses_until_confirmed_and_repo_snapshot_copies_handover() {
        let root = scratch("ops-actions");
        fs::create_dir_all(root.join("celcraft")).unwrap();
        fs::write(root.join("celcraft").join("HANDOVER.md"), "next\n").unwrap();
        let mut pit = Cockpit::open(&root).unwrap();
        let err = pit
            .call(
                "devcraft_sandbox_run",
                &json!({"repo": "celcraft", "command": "echo ok", "confirm": false}),
            )
            .unwrap_err();
        assert!(err.contains("confirm"));
        let snap = pit
            .call("devcraft_checkpoint_repo", &json!({"repo": "celcraft"}))
            .unwrap();
        assert!(snap["files"].as_u64().unwrap() >= 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn two_open_cockpits_do_not_overwrite_each_other() {
        // The window, one MCP server per IDE and the iPad companion all keep
        // a Cockpit open on the same state files.
        let root = scratch("two-cockpits");
        fs::create_dir_all(root.join("celcraft")).unwrap();
        let mut window = Cockpit::open(&root).unwrap();
        let mut server = Cockpit::open(&root).unwrap();
        window
            .call("devcraft_todo_add", &json!({"title": "from the window"}))
            .unwrap();
        window
            .call("devcraft_pin", &json!({"repo": "celcraft"}))
            .unwrap();
        server
            .call("devcraft_todo_add", &json!({"title": "from the server"}))
            .unwrap();
        let on_disk = Cockpit::open(&root).unwrap();
        let titles: Vec<&str> = on_disk.todos().iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, vec!["from the window", "from the server"]);
        assert!(on_disk.pins.contains("celcraft"));
        // Reads follow the disk as well, without a fleet refresh.
        let seen = window.call("devcraft_todo_list", &json!({})).unwrap();
        assert!(seen.to_string().contains("from the server"), "{seen}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_damaged_state_file_is_never_overwritten() {
        let root = scratch("damaged-state");
        let state = root.join(".devcraft");
        fs::create_dir_all(&state).unwrap();
        fs::write(state.join("todos.json"), "[{\"id\": \"t1\", ").unwrap();
        let mut pit = Cockpit::open(&root).unwrap();
        let err = pit
            .call("devcraft_todo_add", &json!({"title": "new"}))
            .unwrap_err();
        assert!(err.contains("todos.json"), "{err}");
        assert_eq!(
            fs::read_to_string(state.join("todos.json")).unwrap(),
            "[{\"id\": \"t1\", "
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_snapshot_of_unwatched_repos_is_not_red() {
        let root = scratch("ci-unwatched");
        let state = root.join(".devcraft");
        fs::create_dir_all(&state).unwrap();
        let run = |repo: &str| {
            json!({"repo": repo, "name": "CI", "head_branch": "main", "conclusion": "failure",
                "created_at": "2026-12-14T03:26:09Z", "url": "https://x/1"})
        };
        let snap = json!({"fetched_at": "2026-12-14T10:19:04Z", "runs": [run("o/a"), run("o/b")]});
        fs::write(state.join("ci.json"), snap.to_string()).unwrap();
        // No watchlist: the old snapshot says nothing.
        let mut pit = Cockpit::open(&root).unwrap();
        assert!(pit.ci().is_none());
        // Watching one repo: only that one counts.
        let mut setup = setup::load(&root).0;
        setup.ci_watch = vec!["o/a".into()];
        setup::save(&root, &setup).unwrap();
        pit.sync_from_disk();
        assert_eq!(pit.ci_failing(), vec!["a".to_string()]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_open_cockpit_sees_a_new_digest() {
        let root = scratch("new-digest");
        let ops = root.join("mcp-central-docs").join("operations");
        let mut pit = Cockpit::open(&root).unwrap();
        assert_eq!(pit.status()["digest_present"], false);
        fs::create_dir_all(&ops).unwrap();
        fs::write(
            ops.join("fleet-status.md"),
            "Generated: 2026-12-22T05:09:59+00:00\n",
        )
        .unwrap();
        let status = pit.call("devcraft_status", &json!({})).unwrap();
        assert_eq!(status["digest_present"], true);
        let _ = fs::remove_dir_all(&root);
    }
}
