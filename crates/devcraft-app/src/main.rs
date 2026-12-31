//! DevCraft window: fleet board on the shared craft shell.
// No console window beside the app. Debug builds keep it for messages.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

/// `tl!(loc, "Text")` with an explicit locale.
macro_rules! tl {
    ($loc:expr, $key:literal) => {
        devcraft_core::i18n::t($loc, $key)
    };
}

/// `tla!("Text")` uses the frame's active locale. Page modules have no
/// `DevApp` reference, so they translate against `i18n::active()`.
macro_rules! tla {
    ($key:literal) => {
        devcraft_core::i18n::t(devcraft_core::i18n::active(), $key)
    };
}

/// `tlf!(loc, "Hi {name}", "name" => value)` fills placeholders.
/// Allowed to be unused until a screen needs placeholders; the standard
/// requires the helper to exist so feature work never invents a second shape.
#[allow(unused_macros)]
macro_rules! tlf {
    ($loc:expr, $key:literal, $($name:literal => $value:expr),* $(,)?) => {
        devcraft_core::i18n::fmt(
            &devcraft_core::i18n::t($loc, $key),
            &[$(($name, $value)),*],
        )
    };
}

/// `tln!(loc, "{n} item", "{n} items", n)` picks the locale's plural form.
#[allow(unused_macros)]
macro_rules! tln {
    ($loc:expr, $one:literal, $other:literal, $n:expr) => {
        devcraft_core::i18n::trn($loc, $one, $other, $n)
    };
}

mod agents_ui;
mod antigravity_ui;
mod blogs_ui;
mod cards;
mod chat_dock;
mod claude_ui;
mod crafts_ui;
mod cursor_ui;
mod export_ui;
mod graphs_ui;
mod health_ui;
mod inventory_ui;
mod lunch_ui;
mod media_ui;
mod onboard;
mod opencode_ui;
mod runway_ui;
mod services_ui;
mod sky_map;
mod sky_ui;
mod storytold_ui;
use craft_biz_ui::a11y::AutomationId;
use craft_biz_ui::skins;
mod welcome;

use craft_biz::bus::Bus;
use craft_biz_ui::app::{self, AppMenus, Frame, NavEntry, SuiteApp};
use craft_biz_ui::gantt::egui_gantt::{Gantt, GanttEvent, GanttModel, GanttState, Row as GanttRow};
use craft_biz_ui::help::{AppInfo, Doc, HelpTab};
use craft_biz_ui::kanban::{self, Column};
use craft_biz_ui::menu::{Item, Menu};
use craft_biz_ui::shell::{self, UiSettings};
use craft_biz_ui::table::{Cell, Col, Table, TableEvent};
use craft_biz_ui::theme::Tone;
use craft_biz_ui::widgets::{self, Kpi};
use devcraft_core::activity::Activity;
use devcraft_core::board::{self, Facts};
use devcraft_core::cockpit::{tool_specs, CardView, Cockpit, DockerReport, ReportRow, ScanJob};
use devcraft_core::digest::{DirtyLine, DriftLine, GhLine};
use eframe::egui::{self, RichText, ScrollArea};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, SystemTime};

const APP_NAME: &str = "DevCraft";
const V_TODAY: usize = 0;
const V_GRAPHS: usize = 1;
const V_BOARD: usize = 2;
const V_GIT: usize = 3;
const V_GITHUB: usize = 4;
const V_DOCKER: usize = 5;
const V_REPORTS: usize = 6;
const V_CRAFTS: usize = 7;
const V_UPSTREAM: usize = 8;
const V_CLAIMS: usize = 9;
const V_PORTS: usize = 10;
const V_TIME: usize = 11;
const V_SANDBOX: usize = 12;
const V_SERVICE: usize = 13;
const V_TASKS: usize = 14;
const V_LOGS: usize = 15;
const V_TELEMETRY: usize = 16;
const V_WORKFLOWS: usize = 17;
const V_LLM: usize = 18;
const V_MEMORY: usize = 19;
const V_WEEK: usize = 20;
const V_AGENTS: usize = 21;
// Lunch and Blogs are optional and must stay the last ids, past VIEWS: nav()
// counts VIEWS rail entries plus one while each is switched on.
const V_INVENTORY: usize = 22;
const V_STORYTOLD: usize = 23;
const V_LUNCH: usize = 24;
const V_BLOGS: usize = 25;
const VIEWS: usize = 24;

fn settings_db() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    base.join("devcraft").join("devcraft.json")
}

fn num(value: Option<u32>) -> String {
    value.map(|n| n.to_string()).unwrap_or_else(|| "n/a".into())
}

/// 1_234_567 tokens to "1.2M", 987 to "987".
fn compact_tokens(n: i64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.max(0).to_string()
    }
}

/// Short byte size for the craft detail drawer (12.4 MB, 900 KB, 12 B).
fn fit_bytes(size: u64) -> String {
    const MB: u64 = 1_048_576;
    const KB: u64 = 1_024;
    if size >= MB {
        format!("{:.1} MB", size as f64 / MB as f64)
    } else if size >= KB {
        format!("{} KB", size / KB)
    } else {
        format!("{size} B")
    }
}

/// Ids of the dashboard cards that can be folded (see `cards::section`).
const DASH_CARDS: &[&str] = &[
    "todos",
    "reading",
    "morning",
    "columns",
    "age",
    "holders",
    "fortnight",
];

/// The day choice on the Todos card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TodoDue {
    Today,
    Tomorrow,
    NextWeek,
    Date,
    None,
}

enum Live {
    Repo(Box<Facts>),
    Done,
}

struct DevApp {
    pit: Cockpit,
    bus: Bus,
    selected: Option<String>,
    booted: bool,
    scan_rx: Option<Receiver<Live>>,
    scan_done: usize,
    scan_total: usize,
    docker_rx: Option<Receiver<DockerReport>>,
    docker_up: Option<bool>,
    service_name: String,
    service_note: String,
    services: services_ui::ServicesPage,
    lunch: lunch_ui::LunchPage,
    blogs: blogs_ui::BlogsPage,
    agents: agents_ui::AgentsPage,
    export: export_ui::ExportCard,
    craft_tabs: crafts_ui::CraftTabs,
    storytold: storytold_ui::StorytoldPage,
    media: media_ui::MediaTab,
    inventory: inventory_ui::InventoryPage,
    health: health_ui::HealthBlock,
    /// Which dashboard cards are folded (persisted in `.devcraft/ui.json`).
    folded: cards::Collapsed,
    /// Todos card: the new todo's due choice, date, note, and last error.
    todo_due: TodoDue,
    todo_date: String,
    todo_detail: String,
    todo_note: String,
    task_repo: Option<String>,
    task_edit: String,
    todo_input: String,
    holder_filter: Option<String>,
    column_filter: Option<String>,
    smoke_notes: std::collections::HashMap<String, String>,
    smoke_rx: Option<Receiver<(String, String)>>,
    craft_stats: Option<(String, Value)>,
    craft_stats_rx: Option<Receiver<(String, Value)>>,
    repo_snap: String,
    sandbox_repo: String,
    sandbox_cmd: String,
    sandbox_arm: bool,
    sandbox_note: String,
    sandbox_rx: Option<Receiver<String>>,
    ops_rx: Option<Receiver<devcraft_core::ops::OpsSnap>>,
    chat: chat_dock::ChatState,
    fresh_rows: Vec<devcraft_core::freshness::FreshRow>,
    fresh_rx: Option<Receiver<Vec<devcraft_core::freshness::FreshRow>>>,
    graph: Option<devcraft_core::graphs::GraphSnap>,
    graph_rx: Option<Receiver<devcraft_core::graphs::GraphSnap>>,
    sky: sky_ui::Sky,
    graph_cache_loaded: bool,
    build_note: String,
    build_rx: Option<Receiver<String>>,
    build_arm: bool,
    welcome: welcome::WelcomeState,
    skin: skins::SkinState,
    proc_report: Option<devcraft_core::processes::ProcessReport>,
    proc_note: String,
    adn_query: String,
    adn_out: String,
    onboard: onboard::OnboardState,
    setup_draft: onboard::SetupDraft,
    auto_mins: u64,
    last_auto: Option<std::time::Instant>,
    gantt_state: GanttState,
    week_input: String,
    week_pick: Option<String>,
    activity_rx: Option<Receiver<Result<Activity, String>>>,
    activity_note: String,
    activity_auto: bool,
    ci_rx: Option<Receiver<Result<devcraft_core::ci::CiSnapshot, String>>>,
    ci_note: String,
    ci_auto: bool,
    /// Claude week pace and when it was last computed (see `claude_pace`).
    /// The third part is the UTC offset the card prints its times in.
    claude_pace: Option<(
        std::time::Instant,
        devcraft_core::usage::Pace,
        chrono::FixedOffset,
    )>,
    /// The on-demand pull of the Claude limits behind Today's card.
    claude_pull: ClaudePull,
    /// The workspace root as shown on Today's console line.
    root_label: String,
    /// "auto" follows the system language; anything else is an explicit code.
    locale: String,
}

impl DevApp {
    fn loc(&self) -> devcraft_core::i18n::Lang {
        use devcraft_core::i18n::Lang;
        let setting = self.locale.trim().to_ascii_lowercase();
        let lang = if setting.is_empty() || setting == "auto" {
            devcraft_core::i18n::system_lang()
        } else {
            Lang::from_code(&setting)
        };
        // A CJK locale on a machine with no CJK face would draw boxes;
        // fall back to English rather than offering what cannot render.
        if matches!(lang, Lang::Ja | Lang::Ko | Lang::Zh)
            && craft_biz_ui::theme::cjk_fonts_found().is_empty()
        {
            Lang::En
        } else {
            lang
        }
    }

    /// Locales the picker offers: complete catalogs, minus any whose script
    /// this machine cannot draw.
    fn offered_locales() -> Vec<devcraft_core::i18n::Lang> {
        use devcraft_core::i18n::Lang;
        let has_cjk = !craft_biz_ui::theme::cjk_fonts_found().is_empty();
        devcraft_core::i18n::offered()
            .iter()
            .copied()
            .filter(|lang| !matches!(lang, Lang::Ja | Lang::Ko | Lang::Zh) || has_cjk)
            .collect()
    }

    fn open() -> Result<DevApp, String> {
        let pit = Cockpit::from_env()?;
        let bus = Bus::new(pit.root.join(".devcraft"));
        let root_display = devcraft_core::clean_display_path(&pit.root);
        let onboard = onboard::OnboardState::new(&pit.root, &root_display);
        let setup = devcraft_core::setup::load(&pit.root).0;
        let auto_mins = setup.sched_digest_mins as u64;
        let setup_draft = onboard::SetupDraft::from_setup(&setup);
        let lunch = lunch_ui::LunchPage::new(&pit.root);
        let blogs = blogs_ui::BlogsPage::new(&pit.root);
        let inventory = inventory_ui::InventoryPage::new(&pit.root);
        let health = health_ui::HealthBlock::new(&pit.root);
        let agents = agents_ui::AgentsPage::new(&pit.root);
        let folded = cards::Collapsed::load(&pit.root);
        Ok(DevApp {
            pit,
            bus,
            selected: None,
            booted: false,
            scan_rx: None,
            scan_done: 0,
            scan_total: 0,
            docker_rx: None,
            docker_up: None,
            service_name: String::new(),
            service_note: String::new(),
            services: services_ui::ServicesPage::default(),
            lunch,
            blogs,
            agents,
            inventory,
            health,
            folded,
            todo_due: TodoDue::Today,
            todo_date: String::new(),
            todo_detail: String::new(),
            todo_note: String::new(),
            task_repo: None,
            task_edit: String::new(),
            todo_input: String::new(),
            holder_filter: None,
            column_filter: None,
            smoke_notes: std::collections::HashMap::new(),
            smoke_rx: None,
            craft_stats: None,
            craft_stats_rx: None,
            repo_snap: String::new(),
            sandbox_repo: String::new(),
            sandbox_cmd: String::new(),
            sandbox_arm: false,
            sandbox_note: String::new(),
            sandbox_rx: None,
            ops_rx: None,
            chat: chat_dock::ChatState::default(),
            fresh_rows: Vec::new(),
            fresh_rx: None,
            graph: None,
            graph_rx: None,
            sky: sky_ui::Sky::default(),
            graph_cache_loaded: false,
            build_note: String::new(),
            build_rx: None,
            build_arm: false,
            welcome: welcome::WelcomeState::default(),
            skin: skins::SkinState::load("devcraft"),
            proc_report: None,
            proc_note: String::new(),
            adn_query: String::new(),
            adn_out: String::new(),
            onboard,
            setup_draft,
            auto_mins,
            last_auto: Some(std::time::Instant::now()),
            gantt_state: GanttState::default(),
            week_input: String::new(),
            week_pick: None,
            activity_rx: None,
            activity_note: String::new(),
            activity_auto: false,
            ci_rx: None,
            ci_note: String::new(),
            ci_auto: false,
            claude_pace: None,
            claude_pull: ClaudePull::default(),
            export: export_ui::ExportCard::default(),
            craft_tabs: crafts_ui::CraftTabs::default(),
            storytold: storytold_ui::StorytoldPage::default(),
            media: media_ui::MediaTab::default(),
            root_label: root_display,
            locale: "auto".to_string(),
        })
    }

    fn kick_ops(&mut self) -> Result<Value, String> {
        let root = self.pit.root.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(devcraft_core::ops::load(&root));
        });
        self.ops_rx = Some(rx);
        Ok(json!({ "started": "ops" }))
    }

    fn kick_smoke(&mut self, args: &Value) -> Result<Value, String> {
        let repo = args
            .get("repo")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let root = self.pit.root.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let note = match Cockpit::craft_smoke_at(&root, &repo) {
                Ok(value) => format!(
                    "exit {} {}",
                    value.get("exit").and_then(Value::as_i64).unwrap_or(-1),
                    value.get("tail").and_then(Value::as_str).unwrap_or("")
                ),
                Err(err) => err,
            };
            let _ = tx.send((repo, note));
        });
        self.smoke_rx = Some(rx);
        Ok(json!({ "started": "smoke" }))
    }

    fn kick_craft_start(&mut self, args: &Value) -> Result<Value, String> {
        let repo = args
            .get("repo")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        Cockpit::craft_start_at(&self.pit.root, &repo)
    }

    fn kick_craft_stats(&mut self, repo: &str) {
        if self.craft_stats_rx.is_some() {
            return;
        }
        if self
            .craft_stats
            .as_ref()
            .is_some_and(|(name, _)| name == repo)
        {
            return;
        }
        let owned = repo.to_string();
        let root = self.pit.root.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let value = Cockpit::craft_stats_at(&root, &owned)
                .unwrap_or_else(|err| json!({ "repo": owned, "error": err }));
            let _ = tx.send((owned, value));
        });
        self.craft_stats_rx = Some(rx);
    }

    fn kick_sandbox(&mut self, args: &Value) -> Result<Value, String> {
        let confirm = match args.get("confirm") {
            Some(Value::Bool(flag)) => *flag,
            Some(Value::String(text)) => text == "true",
            _ => false,
        };
        if !confirm {
            return Err("confirm the sandbox run".into());
        }
        let repo = args
            .get("repo")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let command = args
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let root = self.pit.root.clone();
        let started = repo.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let note = match Cockpit::sandbox_run_at(&root, &repo, &command, true) {
                Ok(value) => value.to_string(),
                Err(err) => err,
            };
            let _ = tx.send(note);
        });
        self.sandbox_rx = Some(rx);
        Ok(json!({ "started": started }))
    }

    fn kick_freshness(&mut self) -> Result<Value, String> {
        let jobs: Vec<(String, std::path::PathBuf)> = self
            .pit
            .crafts()
            .iter()
            .map(|craft| (craft.name.clone(), std::path::PathBuf::from(&craft.path)))
            .collect();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let rows = jobs
                .iter()
                .map(|(name, path)| devcraft_core::freshness::inspect(path, name))
                .collect();
            let _ = tx.send(rows);
        });
        self.fresh_rx = Some(rx);
        Ok(json!({ "started": "freshness" }))
    }

    fn kick_graphs(&mut self) -> Result<Value, String> {
        let root = self.pit.root.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(devcraft_core::graphs::measure(&root));
        });
        self.graph_rx = Some(rx);
        Ok(json!({ "started": "graphs" }))
    }

    fn kick_build(&mut self, args: &Value) -> Result<Value, String> {
        let confirm = match args.get("confirm") {
            Some(Value::Bool(flag)) => *flag,
            Some(Value::String(text)) => text == "true",
            _ => false,
        };
        if !confirm {
            return Err("confirm the build".into());
        }
        let repo = args
            .get("repo")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let profile = args
            .get("profile")
            .and_then(Value::as_str)
            .unwrap_or("debug")
            .to_string();
        let root = self.pit.root.clone();
        let started = repo.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let note = match Cockpit::craft_build_at(&root, &repo, &profile, true) {
                Ok(value) => value.to_string(),
                Err(err) => err,
            };
            let _ = tx.send(note);
        });
        self.build_rx = Some(rx);
        Ok(json!({ "started": started }))
    }

    fn kick_scan(&mut self) -> Result<Value, String> {
        self.scan_rx = None;
        let jobs = self.pit.scan_jobs();
        let total = jobs.len();
        self.pit.clear_live();
        self.scan_done = 0;
        self.scan_total = total;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || scan_thread(jobs, tx));
        self.scan_rx = Some(rx);
        Ok(json!({ "started": total }))
    }

    fn kick_activity(&mut self) -> Result<Value, String> {
        if self.activity_rx.is_some() {
            return Ok(json!({ "started": "already running" }));
        }
        let root = self.pit.root.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = devcraft_core::cockpit::github_login(&root)
                .and_then(|login| devcraft_core::activity::collect(&root, &login));
            let _ = tx.send(res);
        });
        self.activity_rx = Some(rx);
        self.activity_note.clear();
        Ok(json!({ "started": "github activity" }))
    }

    fn kick_ci(&mut self) -> Result<Value, String> {
        if self.ci_rx.is_some() {
            return Ok(json!({ "started": "already running" }));
        }
        let root = self.pit.root.clone();
        let watch = devcraft_core::setup::load(&root).0.ci_watch;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let res = devcraft_core::ci::collect(&root, &watch);
            let _ = tx.send(res);
        });
        self.ci_rx = Some(rx);
        self.ci_note.clear();
        Ok(json!({ "started": "ci failures" }))
    }

    fn kick_docker(&mut self) -> Result<Value, String> {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(Cockpit::load_docker());
        });
        self.docker_rx = Some(rx);
        Ok(json!({ "started": "docker" }))
    }

    fn pump(&mut self, ctx: &egui::Context) {
        if !self.booted {
            self.booted = true;
            let _ = self.kick_scan();
            let _ = self.kick_docker();
        }
        let mut finished = false;
        let mut batch = 0;
        if let Some(rx) = &self.scan_rx {
            while batch < 8 {
                match rx.try_recv() {
                    Ok(Live::Repo(facts)) => {
                        self.pit.push_repo(*facts);
                        self.scan_done += 1;
                        batch += 1;
                    }
                    Ok(Live::Done) => {
                        finished = true;
                        break;
                    }
                    Err(_) => break,
                }
            }
        }
        if finished {
            self.pit.finish_scan();
            self.scan_rx = None;
        }
        if let Some(rx) = &self.docker_rx {
            if let Ok(report) = rx.try_recv() {
                self.pit.store_docker(report);
                self.docker_rx = None;
            }
        }
        if let Some(rx) = &self.activity_rx {
            match rx.try_recv() {
                Ok(Ok(found)) => {
                    self.pit.store_activity(found);
                    self.activity_note.clear();
                    self.activity_rx = None;
                }
                Ok(Err(e)) => {
                    self.activity_note = e;
                    self.activity_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(400))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.activity_note = "the GitHub read stopped without an answer".into();
                    self.activity_rx = None;
                }
            }
        }
        if let Some(rx) = &self.ci_rx {
            match rx.try_recv() {
                Ok(Ok(found)) => {
                    self.pit.store_ci(found);
                    self.ci_note.clear();
                    self.ci_rx = None;
                }
                Ok(Err(e)) => {
                    self.ci_note = e;
                    self.ci_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(400))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.ci_note = "the CI read stopped without an answer".into();
                    self.ci_rx = None;
                }
            }
        }
        if let Some(rx) = &self.ops_rx {
            if let Ok(snap) = rx.try_recv() {
                self.pit.store_ops(snap);
                self.ops_rx = None;
            }
        }
        if let Some(rx) = &self.smoke_rx {
            if let Ok((repo, note)) = rx.try_recv() {
                self.smoke_notes.insert(repo, note);
                self.smoke_rx = None;
            }
        }
        if let Some(rx) = &self.craft_stats_rx {
            match rx.try_recv() {
                Ok((repo, value)) => {
                    self.craft_stats = Some((repo, value));
                    self.craft_stats_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.craft_stats_rx = None,
            }
        }
        if let Some(rx) = &self.sandbox_rx {
            if let Ok(note) = rx.try_recv() {
                self.sandbox_note = note;
                self.sandbox_rx = None;
            }
        }
        if let Some(rx) = &self.fresh_rx {
            if let Ok(rows) = rx.try_recv() {
                self.fresh_rows = rows;
                self.fresh_rx = None;
            }
        }
        if let Some(rx) = &self.graph_rx {
            match rx.try_recv() {
                Ok(snap) => {
                    devcraft_core::graphs::save_cache(&self.pit.root, &snap);
                    self.graph = Some(snap);
                    self.graph_rx = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.graph_rx = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if let Some(rx) = &self.build_rx {
            if let Ok(note) = rx.try_recv() {
                self.build_note = note;
                self.build_rx = None;
            }
        }
        if self.scan_rx.is_some()
            || self.docker_rx.is_some()
            || self.ops_rx.is_some()
            || self.smoke_rx.is_some()
            || self.craft_stats_rx.is_some()
            || self.sandbox_rx.is_some()
            || self.fresh_rx.is_some()
            || self.build_rx.is_some()
            || self.graph_rx.is_some()
            || self.chat.busy
        {
            ctx.request_repaint_after(Duration::from_millis(90));
        }
        // Hilltop mode: refresh on the setup timetable while the window runs
        // all day. The heartbeat repaint keeps the timer alive while idle;
        // capped at a minute so an idle window stays cheap.
        if self.auto_mins > 0 && self.scan_rx.is_none() && self.docker_rx.is_none() {
            let now = std::time::Instant::now();
            if auto_due(self.last_auto, self.auto_mins, now) {
                self.last_auto = Some(now);
                let _ = self.kick_scan();
            } else {
                ctx.request_repaint_after(
                    auto_wait(self.last_auto, self.auto_mins, now)
                        .min(std::time::Duration::from_secs(60)),
                );
            }
        }
    }

    fn progress(&self, ui: &mut egui::Ui) {
        if self.scan_rx.is_none() && self.docker_rx.is_none() {
            return;
        }
        if self.scan_total > 0 {
            ui.label(
                RichText::new(format!(
                    "Reading git  {} / {}",
                    self.scan_done, self.scan_total
                ))
                .size(13.5),
            );
            widgets::meter(
                ui,
                self.scan_done as f32 / self.scan_total as f32,
                ui.available_width(),
                Tone::Accent,
            );
        }
        if self.docker_rx.is_some() {
            ui.label(RichText::new(tla!("Asking Docker")).size(13.0));
        }
        ui.add_space(8.0);
    }

    fn nav_entries(&self) -> Vec<NavEntry> {
        let loc = self.loc();
        let (health_warnings, health_error) = self.health.attention();
        let shown = self.pit.cards().len();
        let claims = self
            .pit
            .repos()
            .iter()
            .filter(|r| r.claimed_by.is_some())
            .count();
        let mut entries = vec![
            NavEntry::new("\u{25C6}", tl!(loc, "Today"))
                .group(tl!(loc, "Fleet"))
                .view(V_TODAY),
            NavEntry::new("\u{25CB}", tl!(loc, "Week")).view(V_WEEK),
            NavEntry::new("\u{25C8}", tl!(loc, "Graphs")).view(V_GRAPHS),
            NavEntry::new("\u{25A6}", tl!(loc, "Checkouts"))
                .badge(shown, Tone::Accent)
                .view(V_BOARD),
            NavEntry::new("\u{25CF}", tl!(loc, "Git")).view(V_GIT),
            NavEntry::new("\u{25B2}", tl!(loc, "GitHub"))
                .badge(self.pit.digest().needs_reply.len(), Tone::Warn)
                .view(V_GITHUB),
            NavEntry::new("\u{25A3}", tl!(loc, "Docker")).view(V_DOCKER),
            NavEntry::new("\u{2261}", tl!(loc, "Reports"))
                .group(tl!(loc, "Library"))
                .view(V_REPORTS),
            NavEntry::new("\u{00A7}", tl!(loc, "My Crafts")).view(V_CRAFTS),
            NavEntry::new("\u{25C6}", tl!(loc, "Storytold Apps")).view(V_STORYTOLD),
            NavEntry::new("\u{2191}", tl!(loc, "Upstream")).view(V_UPSTREAM),
            NavEntry::new("\u{20AC}", tl!(loc, "Claims"))
                .badge(claims, Tone::Info)
                .view(V_CLAIMS),
            NavEntry::new("\u{2699}", tl!(loc, "Ports"))
                .group(tl!(loc, "Host"))
                .view(V_PORTS),
            NavEntry::new("\u{23F1}", tl!(loc, "Time machine")).view(V_TIME),
            NavEntry::new("\u{25A1}", tl!(loc, "Sandbox")).view(V_SANDBOX),
            NavEntry::new("\u{21BB}", tl!(loc, "Services")).view(V_SERVICE),
            NavEntry::new("\u{29D6}", tl!(loc, "Tasks"))
                .group(tl!(loc, "Ops"))
                .view(V_TASKS),
            NavEntry::new("\u{2263}", tl!(loc, "Logs")).view(V_LOGS),
            NavEntry::new("\u{25CE}", tl!(loc, "Telemetry"))
                .badge(
                    health_warnings,
                    if health_error {
                        Tone::Danger
                    } else {
                        Tone::Warn
                    },
                )
                .view(V_TELEMETRY),
            NavEntry::new("\u{25B6}", tl!(loc, "Workflows"))
                .group(tl!(loc, "Craft"))
                .view(V_WORKFLOWS),
            NavEntry::new("\u{25C9}", tl!(loc, "Memory"))
                .group(tl!(loc, "Ops"))
                .view(V_MEMORY),
            NavEntry::new("\u{2318}", tl!(loc, "Agents"))
                .group(tl!(loc, "Agents"))
                .view(V_AGENTS),
            NavEntry::new("\u{25A4}", tl!(loc, "Inventory"))
                .badge(self.inventory.attention(), Tone::Danger)
                .view(V_INVENTORY),
            NavEntry::new("\u{2699}", tl!(loc, "LLM & Settings"))
                .group(tl!(loc, "Chat"))
                .view(V_LLM),
        ];
        if self.lunch.enabled() {
            entries.push(
                NavEntry::new("\u{2615}", tl!(loc, "Lunch"))
                    .group(tl!(loc, "QoL"))
                    .view(V_LUNCH),
            );
        }
        if self.blogs.enabled() {
            entries.push(
                NavEntry::new("\u{25C7}", tl!(loc, "Blogs"))
                    .group(tl!(loc, "QoL"))
                    .view(V_BLOGS),
            );
        }
        entries
    }

    fn header(&mut self, ui: &mut egui::Ui, title: &str, subtitle: &str, f: &mut Frame) {
        widgets::page_header(ui, title, subtitle, |ui| {
            let refresh =
                widgets::primary(ui, "Refresh fleet").automation_id("devcraft.refresh_fleet");
            if refresh.clicked() {
                f.run(tla!("Fleet refreshed"), "devcraft_refresh", json!({}));
            }
        });
    }

    fn view_today(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Today",
            "The morning digest, the live checkouts, and the reports already on disk.",
            f,
        );
        self.progress(ui);
        let palette = self.skin.palette();
        let d = self.pit.digest().clone();
        let stale = d.age_hours.is_some_and(|hours| hours > 26);
        let stale_claims = self
            .pit
            .stale_claims_count(devcraft_core::cockpit::STALE_CLAIM_HOURS);
        let root_display = self.root_label.clone();
        let health_led = if !d.present || stale || !d.needs_reply.is_empty() {
            palette.accent_b
        } else if stale_claims > 0 || d.stale_pr_count.unwrap_or(0) > 0 {
            palette.accent_warn
        } else {
            palette.accent_ok
        };

        skins::skin_card(ui, &palette, |ui| {
            ui.horizontal_wrapped(|ui| {
                skins::status_led(ui, health_led);
                ui.label(
                    RichText::new(format!("Fleet Console - {}", root_display))
                        .strong()
                        .color(palette.text_primary),
                );
                ui.separator();
                let digest_text = if !d.present {
                    format!("Digest missing ({})", d.note)
                } else if stale {
                    format!("Digest stale ({}h old)", d.age_hours.unwrap_or(0))
                } else {
                    format!("Digest {}", d.generated)
                };
                ui.label(RichText::new(digest_text).color(palette.text_secondary));
            });
            ui.label(
                RichText::new(
                    tla!("DevCraft is the local fleet cockpit: one window over the checkouts, the morning digest, and the port registry."),
                )
                .color(palette.text_secondary),
            );
            ui.label(
                RichText::new(
                    tla!("Today shows the digest totals, the live checkout state, and the reports already on disk. The git scan fills in the board as it finishes."),
                )
                .color(palette.text_secondary),
            );
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                if stale_claims > 0
                    && ui
                        .button(format!("Release {} stale claim(s)", stale_claims))
                        .clicked()
                {
                    f.run(
                        "Released stale claims",
                        "devcraft_release_stale_claims",
                        json!({ "max_age_hours": devcraft_core::cockpit::STALE_CLAIM_HOURS }),
                    );
                }
                if ui.button(tla!("Processes")).clicked() {
                    f.goto(V_SERVICE);
                }
                if ui.button(tla!("Copy Status JSON")).clicked() {
                    if let Ok(text) = serde_json::to_string_pretty(&self.pit.status()) {
                        ui.ctx().copy_text(text);
                    }
                }
            });
        });
        ui.add_space(6.0);
        // Opening Today pulls the limits once; Refresh pulls again.
        self.claude_pull
            .opened(ui.ctx().cumulative_pass_nr(), &self.pit.root);
        if self.claude_pull.poll() {
            // A pull finished: drop the cached pace so the file is re-read.
            self.claude_pace = None;
            self.agents.runway.reload();
        }
        if self.claude_pull.busy() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
        if self.health.warning(ui, &palette) {
            f.goto(V_TELEMETRY);
        }
        if self.agents.runway.warning(ui, &palette) {
            self.agents.tab = agents_ui::Tab::Overview;
            f.goto(V_AGENTS);
        }
        let (pace, offset) = self.claude_pace();
        let mut claude_refresh = false;
        let mut claude_sessions = false;
        // Claude, OpenCode and Antigravity usage share one foldable block.
        cards::section(
            ui,
            &palette,
            &mut self.folded,
            "agents",
            "Agent usage",
            None,
            |ui| {
                let clicks = claude_week_card(
                    ui,
                    &palette,
                    &pace,
                    offset,
                    self.claude_pull.busy(),
                    self.claude_pull.note(),
                    true,
                );
                claude_refresh = clicks.refresh;
                claude_sessions = clicks.sessions;
                ui.add_space(6.0);
                if self.agents.opencode.has_database() {
                    self.agents.opencode.start();
                    if self.agents.opencode.poll() {
                        ui.ctx().request_repaint_after(Duration::from_millis(300));
                    }
                    skins::skin_card(ui, &palette, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            skins::status_led(ui, palette.accent_a);
                            ui.label(
                                RichText::new(tla!("OpenCode this week"))
                                    .strong()
                                    .color(palette.text_primary),
                            );
                            ui.separator();
                            match self.agents.opencode.week() {
                                Some((sessions, cost)) => {
                                    let tokens = self
                                        .agents
                                        .opencode
                                        .week_tokens()
                                        .map(|(tin, tout)| {
                                            format!(
                                                ", {} in / {} out",
                                                compact_tokens(tin),
                                                compact_tokens(tout)
                                            )
                                        })
                                        .unwrap_or_default();
                                    ui.label(
                                        RichText::new(format!(
                                            "{sessions} sessions, ${cost:.2}{tokens}"
                                        ))
                                        .strong()
                                        .color(palette.text_primary),
                                    );
                                }
                                None => {
                                    ui.spinner();
                                }
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button(tla!("Sessions")).clicked() {
                                        self.agents.tab = agents_ui::Tab::OpenCode;
                                        f.goto(V_AGENTS);
                                    }
                                },
                            );
                        });
                    });
                    ui.add_space(6.0);
                }
                if self.agents.agy.has_database() {
                    self.agents.agy.start();
                    if self.agents.agy.poll() {
                        ui.ctx().request_repaint_after(Duration::from_millis(300));
                    }
                    skins::skin_card(ui, &palette, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            skins::status_led(ui, palette.accent_a);
                            ui.label(
                                RichText::new(tla!("Antigravity this week"))
                                    .strong()
                                    .color(palette.text_primary),
                            );
                            ui.separator();
                            match self.agents.agy.week() {
                                Some((conversations, steps, busy)) => {
                                    let mut text =
                                        format!("{conversations} conversations, {steps} steps");
                                    if busy > 0 {
                                        text.push_str(&format!(", {busy} busy now"));
                                    }
                                    if let Some((count, over)) = self.agents.agy.mcp_budget() {
                                        text.push_str(&format!(
                                            ", MCP {count}/{}{}",
                                            devcraft_core::agents::antigravity::MCP_BUDGET,
                                            if over { " over budget" } else { "" }
                                        ));
                                    }
                                    ui.label(
                                        RichText::new(text).strong().color(palette.text_primary),
                                    );
                                }
                                None => {
                                    ui.spinner();
                                }
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button(tla!("Sessions")).clicked() {
                                        self.agents.tab = agents_ui::Tab::Antigravity;
                                        f.goto(V_AGENTS);
                                    }
                                },
                            );
                        });
                    });
                    ui.add_space(6.0);
                }
            },
        );
        if claude_sessions {
            self.agents.tab = agents_ui::Tab::Claude;
            f.goto(V_AGENTS);
        }
        if claude_refresh {
            self.claude_pull.start(&self.pit.root);
            self.claude_pace = None;
            ui.ctx().request_repaint();
        }
        self.todo_section(ui);
        cards::section(
            ui,
            &palette,
            &mut self.folded,
            "reading",
            "Morning reading",
            None,
            |ui| {
                skins::skin_card(ui, &palette, |ui| {
                    ui.set_min_width(ui.available_width());
                    self.blogs.today_body(ui, &palette);
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(tla!(
                                "The full three-month history lives on the Blogs page."
                            ))
                            .color(palette.text_secondary),
                        );
                        if ui.small_button(tla!("Open Blogs")).clicked() {
                            if !self.blogs.enabled() {
                                let _ = self.blogs.set_enabled(true);
                            }
                            f.goto(V_BLOGS);
                        }
                    });
                });
            },
        );
        let note = if !d.present {
            d.note.clone()
        } else if stale {
            format!("{} - {}h old", d.generated, d.age_hours.unwrap_or(0))
        } else {
            d.generated.clone()
        };
        let kpis = [
            skins::HeroKpi {
                label: "OPEN PRS",
                value: num(d.open_prs),
                sub: note,
                accent: if d.present && !stale {
                    palette.accent_a
                } else {
                    palette.accent_warn
                },
                target_view: Some(V_GITHUB),
                hint: "Open GitHub PRs and issues",
            },
            skins::HeroKpi {
                label: "OPEN ISSUES",
                value: num(d.open_issues),
                sub: format!("{} stale", num(d.stale_issue_count)),
                accent: palette.accent_a,
                target_view: Some(V_GITHUB),
                hint: "Open GitHub PRs and issues",
            },
            skins::HeroKpi {
                label: "DIRTY TREES",
                value: num(d.dirty_worktrees),
                sub: format!("{} listed", d.dirty.len()),
                accent: palette.accent_warn,
                target_view: Some(V_GIT),
                hint: "Open Git worktree status",
            },
            skins::HeroKpi {
                label: "SYNC DRIFT",
                value: num(d.sync_drift),
                sub: "ahead/behind origin".into(),
                accent: if d.sync_drift.unwrap_or(0) > 0 {
                    palette.accent_b
                } else {
                    palette.accent_ok
                },
                target_view: Some(V_GIT),
                hint: "Open Git sync drift",
            },
            skins::HeroKpi {
                label: "NEEDS REPLY",
                value: d.needs_reply.len().to_string(),
                sub: "first reply queue".into(),
                accent: if d.needs_reply.is_empty() {
                    palette.accent_ok
                } else {
                    palette.accent_b
                },
                target_view: Some(V_GITHUB),
                hint: "Open GitHub first-reply queue",
            },
            skins::HeroKpi {
                label: "STALE PRS",
                value: num(d.stale_pr_count),
                sub: "quiet >= 7d".into(),
                accent: if d.stale_pr_count.unwrap_or(0) > 0 {
                    palette.accent_warn
                } else {
                    palette.accent_ok
                },
                target_view: Some(V_GITHUB),
                hint: "Open stale GitHub PRs",
            },
            skins::HeroKpi {
                label: "CRAFT APPS",
                value: self.pit.crafts().len().to_string(),
                sub: format!("{} stale claims", stale_claims),
                accent: palette.accent_ok,
                target_view: Some(V_CRAFTS),
                hint: "Open My Crafts",
            },
            skins::HeroKpi {
                label: "CHECKOUTS",
                value: self.pit.cards().len().to_string(),
                sub: format!("{} quiet", self.pit.quiet_count()),
                accent: palette.accent_a,
                target_view: Some(V_BOARD),
                hint: "Open live checkouts",
            },
            {
                let red = self.pit.ci().map(|snap| snap.runs.len()).unwrap_or(0);
                skins::HeroKpi {
                    label: "CI RED",
                    value: red.to_string(),
                    sub: "failed runs on watch".into(),
                    accent: if red > 0 {
                        palette.accent_b
                    } else {
                        palette.accent_ok
                    },
                    target_view: Some(V_GITHUB),
                    hint: "Open failed CI runs",
                }
            },
        ];
        if let Some(view) = skins::luminous_kpi_grid(ui, &palette, &kpis) {
            f.goto(view);
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tla!("Cards")).color(palette.text_secondary));
            if ui.small_button(tla!("Collapse all")).clicked() {
                self.folded.set_all(DASH_CARDS, true);
            }
            if ui.small_button(tla!("Expand all")).clicked() {
                self.folded.set_all(DASH_CARDS, false);
            }
        });
        ui.add_space(4.0);
        let repo_count = self.pit.repos().len();
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                cards::section(
                    ui,
                    &palette,
                    &mut self.folded,
                    "morning",
                    "This morning",
                    None,
                    |ui| {
                        skins::skin_card(ui, &palette, |ui| {
                            bars(
                                ui,
                                &[
                                    ("PRs", opt_f(d.open_prs), Tone::Info),
                                    ("Issues", opt_f(d.open_issues), Tone::Neutral),
                                    ("Dirty", opt_f(d.dirty_worktrees), Tone::Warn),
                                    ("Drift", opt_f(d.sync_drift), Tone::Danger),
                                    ("Stale PRs", opt_f(d.stale_pr_count), Tone::Warn),
                                    ("Stale issues", opt_f(d.stale_issue_count), Tone::Warn),
                                    ("Needs reply", d.needs_reply.len() as f32, Tone::Danger),
                                    ("Discussions", opt_f(d.discussion_count), Tone::Info),
                                ],
                            );
                        });
                    },
                );
            });
            cols[1].vertical(|ui| {
                cards::section(
                    ui,
                    &palette,
                    &mut self.folded,
                    "columns",
                    "Checkout columns",
                    Some(repo_count),
                    |ui| {
                        skins::skin_card(ui, &palette, |ui| {
                            if self.pit.repos().is_empty() {
                                ui.label(
                                    tla!("Git status is still arriving. The bars fill as each checkout is read."),
                                );
                            } else {
                                column_bars(ui, self.pit.repos());
                            }
                        });
                    },
                );
            });
        });
        ui.add_space(8.0);
        ui.columns(2, |cols| {
            cols[0].vertical(|ui| {
                cards::section(
                    ui,
                    &palette,
                    &mut self.folded,
                    "age",
                    "Commit age",
                    Some(repo_count),
                    |ui| {
                        skins::skin_card(ui, &palette, |ui| age_bars(ui, self.pit.repos()));
                    },
                );
            });
            cols[1].vertical(|ui| {
                cards::section(
                    ui,
                    &palette,
                    &mut self.folded,
                    "holders",
                    "Holders",
                    None,
                    |ui| {
                        skins::skin_card(ui, &palette, |ui| holder_bars(ui, self.pit.repos()));
                    },
                );
            });
        });
        ui.add_space(8.0);
        cards::section(
            ui,
            &palette,
            &mut self.folded,
            "fortnight",
            "14 days",
            None,
            |ui| {
                skins::skin_card(ui, &palette, |ui| activity_bars(ui, self.pit.repos()));
            },
        );
        ui.add_space(8.0);
        self.gh_section(ui, f, "Needs a first reply", "reply", &d.needs_reply);
        self.dirty_section(ui, f, &d);
        self.drift_section(ui, f, &d.drift);
    }

    /// The Claude week pace and the local UTC offset, re-read from
    /// `.devcraft/claude_usage.json` and recomputed against the clock at most
    /// every 30 seconds.
    fn claude_pace(&mut self) -> (devcraft_core::usage::Pace, chrono::FixedOffset) {
        const REFRESH: std::time::Duration = std::time::Duration::from_secs(30);
        if let Some((at, pace, offset)) = &self.claude_pace {
            if at.elapsed() < REFRESH {
                return (pace.clone(), *offset);
            }
        }
        let pace = devcraft_core::usage::pace_now(&self.pit.root);
        let offset = *chrono::Local::now().offset();
        self.claude_pace = Some((std::time::Instant::now(), pace.clone(), offset));
        (pace, offset)
    }

    /// The Todos card: add with an optional day and note, move or finish what is
    /// open. This is a plain list. There are no notes pages and no calendar
    /// entries here; a todo is a title, an optional day and an optional note.
    fn todo_section(&mut self, ui: &mut egui::Ui) {
        use devcraft_core::todos::{date_for_offset, due_label, sorted, today_local};
        let palette = self.skin.palette();
        let today = today_local();
        let open: Vec<_> = sorted(self.pit.todos())
            .into_iter()
            .filter(|t| !t.done)
            .collect();
        let finished = self.pit.todos().iter().filter(|t| t.done).count();

        let mut add: Option<(String, String, String)> = None;
        let mut done_id: Option<String> = None;
        let mut move_due: Option<(String, String)> = None;
        let mut clear = false;

        cards::section(
            ui,
            &palette,
            &mut self.folded,
            "todos",
            "Todos",
            Some(open.len()),
            |ui| {
                skins::skin_card(ui, &palette, |ui| {
                    ui.set_min_width(ui.available_width());
                    let mut enter = false;
                    ui.horizontal(|ui| {
                        let edit = ui.add(
                            egui::TextEdit::singleline(&mut self.todo_input)
                                .hint_text("What needs doing")
                                .desired_width(ui.available_width() - 90.0),
                        );
                        let edit = edit.automation_id("devcraft.todo_input");
                        enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if widgets::primary(ui, "Add")
                            .automation_id("devcraft.todo_add")
                            .clicked()
                        {
                            enter = true;
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tla!("Due")).color(palette.text_secondary));
                        for (choice, label, id) in [
                            (TodoDue::Today, "Today", "devcraft.todo_due_today"),
                            (TodoDue::Tomorrow, "Tomorrow", "devcraft.todo_due_tomorrow"),
                            (TodoDue::NextWeek, "In a week", "devcraft.todo_due_week"),
                            (TodoDue::Date, "Date", "devcraft.todo_due_date"),
                            (TodoDue::None, "No day", "devcraft.todo_due_none"),
                        ] {
                            ui.selectable_value(&mut self.todo_due, choice, label)
                                .automation_id(id);
                        }
                        if self.todo_due == TodoDue::Date {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.todo_date)
                                    .hint_text("YYYY-MM-DD")
                                    .desired_width(100.0),
                            )
                            .automation_id("devcraft.todo_date");
                        }
                    });
                    ui.add(
                        egui::TextEdit::singleline(&mut self.todo_detail)
                            .hint_text("Note (optional)")
                            .desired_width(ui.available_width()),
                    )
                    .automation_id("devcraft.todo_note");
                    if enter {
                        let due = match self.todo_due {
                            TodoDue::Today => "today".to_string(),
                            TodoDue::Tomorrow => "tomorrow".to_string(),
                            TodoDue::NextWeek => date_for_offset(7),
                            TodoDue::Date => self.todo_date.trim().to_string(),
                            TodoDue::None => String::new(),
                        };
                        add = Some((self.todo_input.clone(), due, self.todo_detail.clone()));
                    }
                    if !self.todo_note.is_empty() {
                        ui.label(RichText::new(&self.todo_note).color(palette.accent_b));
                    }
                    ui.separator();
                    if open.is_empty() {
                        ui.label(
                            tla!("Nothing open. A todo is a title, an optional day and an optional note. There is no calendar or notes page here."),
                        );
                    }
                    for todo in &open {
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(tla!("Done")).clicked() {
                                done_id = Some(todo.id.clone());
                            }
                            ui.label(
                                RichText::new(&todo.title)
                                    .strong()
                                    .color(palette.text_primary),
                            );
                            let due = due_label(todo, &today);
                            let overdue =
                                todo.due.len() == 10 && todo.due.as_str() < today.as_str();
                            if !due.is_empty() {
                                let color = if overdue {
                                    palette.accent_b
                                } else {
                                    palette.text_secondary
                                };
                                let text = if overdue {
                                    format!("overdue, {due}")
                                } else {
                                    due
                                };
                                ui.label(RichText::new(text).color(color));
                            }
                            ui.menu_button(tla!("Move"), |ui| {
                                for (label, value) in [
                                    ("Today", "today".to_string()),
                                    ("Tomorrow", "tomorrow".to_string()),
                                    ("In a week", date_for_offset(7)),
                                    ("No day", String::new()),
                                ] {
                                    if ui.button(label).clicked() {
                                        move_due = Some((todo.id.clone(), value));
                                        ui.close();
                                    }
                                }
                            });
                        });
                        if !todo.detail.is_empty() {
                            ui.label(RichText::new(&todo.detail).color(palette.text_secondary));
                        }
                    }
                    if finished > 0 {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(format!("{finished} finished"));
                            if ui
                                .button(tla!("Clear finished"))
                                .automation_id("devcraft.todo_clear_finished")
                                .clicked()
                            {
                                clear = true;
                            }
                        });
                    }
                });
            },
        );

        if let Some((title, due, detail)) = add {
            match self.pit.call(
                "devcraft_todo_add",
                &json!({"title": title, "due": due, "detail": detail, "source": "desktop"}),
            ) {
                Ok(_) => {
                    self.todo_input.clear();
                    self.todo_detail.clear();
                    self.todo_note.clear();
                }
                Err(err) => self.todo_note = err,
            }
        }
        if let Some(id) = done_id {
            if let Err(err) = self.pit.call("devcraft_todo_done", &json!({"id": id})) {
                self.todo_note = err;
            }
        }
        if let Some((id, due)) = move_due {
            if let Err(err) = self
                .pit
                .call("devcraft_todo_set_due", &json!({"id": id, "due": due}))
            {
                self.todo_note = err;
            }
        }
        if clear {
            if let Err(err) = self.pit.call("devcraft_todo_clear", &json!({})) {
                self.todo_note = err;
            }
        }
        ui.add_space(8.0);
    }

    fn view_board(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Checkouts",
            "Every checkout and worktree, placed by git state. Digest replies ride along in Inbox. Drag is a command.",
            f,
        );
        self.progress(ui);
        if !self.pit.repos().is_empty() {
            if let Some(id) = column_chart(ui, self.pit.repos(), self.column_filter.as_deref()) {
                self.column_filter = if self.column_filter.as_deref() == Some(id) {
                    None
                } else {
                    Some(id.to_string())
                };
            }
            ui.add_space(8.0);
        }
        let mut next_holder = self.holder_filter.clone();
        ui.horizontal(|ui| {
            for choice in [
                None,
                Some("cursor"),
                Some("opencode"),
                Some("agy"),
                Some("claude"),
            ] {
                let label = choice.unwrap_or("All");
                if ui
                    .selectable_label(self.holder_filter.as_deref() == choice, label)
                    .clicked()
                {
                    next_holder = choice.map(str::to_string);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(tla!("Release all claims")).clicked() {
                    f.run("Claims released", "devcraft_release_all", json!({}));
                }
            });
        });
        self.holder_filter = next_holder;
        let search = f.search.clone();
        let mut columns = vec![
            Column::new(board::INBOX, "Inbox", Tone::Danger).wip(20),
            Column::new(board::READY, "Ready", Tone::Info),
            Column::new(board::ACTIVE, "Active", Tone::Accent).wip(3),
            Column::new(board::REVIEW, "Review", Tone::Warn).wip(10),
            Column::new(board::BLOCKED, "Blocked", Tone::Danger),
            Column::new(board::DONE, "Done today", Tone::Ok),
            Column::new(board::QUIET, "Quiet", Tone::Neutral),
        ];
        let lanes = vec![
            kanban::Lane {
                id: board::UNCLAIMED.to_string(),
                title: "Unclaimed".to_string(),
            },
            kanban::Lane {
                id: "cursor".to_string(),
                title: "Cursor".to_string(),
            },
            kanban::Lane {
                id: "opencode".to_string(),
                title: "OpenCode".to_string(),
            },
            kanban::Lane {
                id: "agy".to_string(),
                title: "Antigravity".to_string(),
            },
            kanban::Lane {
                id: "claude".to_string(),
                title: "Claude".to_string(),
            },
        ];
        if let Some(id) = &self.column_filter {
            columns.retain(|column| column.id == *id);
        }
        let views = if self.column_filter.as_deref() == Some(board::QUIET) {
            let failing = self.pit.ci_failing();
            cards_for_column(self.pit.repos(), board::QUIET, &failing)
        } else {
            let mut views = self.pit.cards();
            if let Some(id) = &self.column_filter {
                views.retain(|card| card.column == *id);
            }
            views
        };
        let cards: Vec<kanban::Card> = {
            self.agents.ensure_overview();
            if self.agents.poll_overview() {
                ui.ctx().request_repaint_after(Duration::from_millis(300));
            }
            let newest = self.agents.newest_dirs();
            let now_ms = chrono::Utc::now().timestamp_millis();
            views
                .iter()
                .filter(|card| self.card_visible(card, &search))
                .map(|card| {
                    let badge = agent_badge(&card.id, self.pit.repos(), newest, now_ms);
                    to_card(card, badge.as_deref())
                })
                .collect()
        };
        let rule = |card: &kanban::Card, to: &str| {
            if card.id.contains('#') {
                return Err("A worktree follows its checkout.".into());
            }
            board::allow(to, card.id.starts_with("gh:")).map(|_| ())
        };
        let wide = (ui.available_width() - 24.0).clamp(280.0, 720.0);
        let mut board = kanban::Board::new("fleet", &columns, &cards)
            .add_buttons(false)
            .lanes(&lanes)
            .rule(&rule)
            .selected(self.selected.as_deref());
        if self.column_filter.is_some() {
            board = board.column_width(wide);
        }
        let events = board.show(ui);
        for event in events {
            match event {
                kanban::Event::Moved {
                    card,
                    from,
                    to,
                    from_lane,
                    to_lane,
                    ..
                } => {
                    match lane_op(&from_lane, &to_lane, &card) {
                        Some(LaneOp::Claim(holder)) => {
                            f.run(
                                "Claimed",
                                "devcraft_claim",
                                json!({ "repo": card.clone(), "holder": holder }),
                            );
                        }
                        Some(LaneOp::Release) => {
                            f.run(
                                "Claim released",
                                "devcraft_release",
                                json!({ "repo": card.clone() }),
                            );
                        }
                        None => {}
                    }
                    if from != to {
                        let holder = if board::holder_ok(&to_lane) {
                            to_lane
                        } else {
                            "cursor".to_string()
                        };
                        f.run(
                            "Card moved",
                            "devcraft_move",
                            json!({ "card": card, "to": to, "holder": holder }),
                        );
                    }
                }
                kanban::Event::Refused { reason, .. } => f.toast(reason, Tone::Warn),
                kanban::Event::Select(id) | kanban::Event::Open(id) => self.selected = Some(id),
                kanban::Event::Add { .. } | kanban::Event::Undo => {}
            }
        }
    }

    fn view_git(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Git",
            "The digest lists dirty trees now. Live status fills the table underneath.",
            f,
        );
        self.progress(ui);
        let d = self.pit.digest().clone();
        widgets::kpi_row(
            ui,
            &[
                Kpi::new("Digest dirty", num(d.dirty_worktrees)),
                Kpi::new("Listed", d.dirty.len().to_string()),
                Kpi::new("Drift", d.drift.len().to_string()),
                Kpi::new("Live repos", self.pit.repos().len().to_string()).note(
                    if self.pit.scanned() {
                        "scan finished"
                    } else {
                        "scan running"
                    },
                    Tone::Accent,
                ),
            ],
        );
        if !self.pit.repos().is_empty() {
            widgets::section(ui, "Live columns", Some(self.pit.repos().len()));
            widgets::card(ui, |ui| column_bars(ui, self.pit.repos()));
        }
        self.dirty_section(ui, f, &d);
        widgets::section(ui, &tla!("Live checkouts"), Some(self.pit.repos().len()));
        let cols = [
            Col::new(tla!("Repo"), 1.4),
            Col::new("Branch", 1.0),
            Col::new("Dirty", 0.5),
            Col::new("Ahead", 0.5),
            Col::new("Column", 0.8),
            Col::new("Holder", 0.7),
        ];
        let rows: Vec<(String, Vec<Cell>)> = self
            .pit
            .repos()
            .iter()
            .filter(|r| {
                r.has_git && app::search_hit(&f.search, &[&r.name, &r.branch, &r.handover_next])
            })
            .map(git_row)
            .collect();
        if rows.is_empty() {
            widgets::empty_state(
                ui,
                "Waiting for git",
                &tla!("Rows appear as each checkout is read."),
            );
        }
        self.show_table(ui, "git", &cols, &rows);
    }

    fn view_github(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "GitHub",
            "Activity is read with gh (Refresh, or once a day). The queues below come from operations/fleet-status.md.",
            f,
        );
        self.github_activity(ui, f);
        self.github_ci(ui, f);
        let d = self.pit.digest().clone();
        if !d.present {
            widgets::empty_state(ui, "No morning digest", &d.note);
            return;
        }
        ui.label(RichText::new(format!("Generated {}", d.generated)).size(13.5));
        widgets::kpi_row(
            ui,
            &[
                Kpi::new("Repos in the digest", num(d.repos_scanned)),
                Kpi::new("Open PRs", num(d.open_prs)),
                Kpi::new("Open issues", num(d.open_issues)),
                Kpi::new("Discussions", num(d.discussion_count)),
            ],
        );
        widgets::card(ui, |ui| {
            bars(
                ui,
                &[
                    ("PRs", opt_f(d.open_prs), Tone::Info),
                    ("Issues", opt_f(d.open_issues), Tone::Neutral),
                    ("Stale PRs", opt_f(d.stale_pr_count), Tone::Warn),
                    ("Stale issues", opt_f(d.stale_issue_count), Tone::Warn),
                    ("Needs reply", d.needs_reply.len() as f32, Tone::Danger),
                    ("Unanswered", d.unanswered.len() as f32, Tone::Warn),
                ],
            );
        });
        self.gh_section(ui, f, "Needs a first reply", "reply", &d.needs_reply);
        self.gh_section(ui, f, "Stale pull requests", "stalepr", &d.stale_prs);
        self.gh_section(ui, f, "Stale issues", "staleissue", &d.stale_issues);
        self.gh_section(ui, f, "Unanswered questions", "qa", &d.unanswered);
        if !d.errors.is_empty() {
            widgets::section(ui, "Scan errors", Some(d.errors.len()));
            widgets::card(ui, |ui| {
                for line in &d.errors {
                    ui.label(line);
                }
            });
        }
    }

    fn github_activity(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        if !self.activity_auto && self.activity_rx.is_none() {
            self.activity_auto = true;
            let now = chrono::Utc::now();
            let stale = self
                .pit
                .activity()
                .and_then(|a| a.age_hours(now))
                .is_none_or(|h| h >= 20);
            if stale {
                let _ = self.kick_activity();
            }
        }
        widgets::section(ui, &tla!("This week vs last week"), None);
        let busy = self.activity_rx.is_some();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, egui::Button::new(tla!("Refresh from GitHub")))
                .clicked()
            {
                f.run(
                    "GitHub activity",
                    "devcraft_github_activity",
                    json!({ "refresh": true }),
                );
            }
            if busy {
                ui.spinner();
                ui.label(tla!("Reading GitHub through gh, about half a minute"));
            } else if !self.activity_note.is_empty() {
                ui.label(RichText::new(&self.activity_note).color(ui.visuals().warn_fg_color));
            }
        });
        let Some(a) = self.pit.activity().cloned() else {
            widgets::empty_state(
                ui,
                &tla!("No activity snapshot yet"),
                &tla!("Refresh reads two rolling 7-day windows from GitHub with gh."),
            );
            return;
        };
        ui.label(
            RichText::new(format!(
                "{}: the 7 days from {} against the 7 before. Taken {}.",
                a.login,
                short_dt(&a.this_from),
                short_dt(&a.generated)
            ))
            .size(13.5),
        );
        let kpi = |p: &devcraft_core::activity::Pair| {
            let c = p.change();
            let tone = if p.key == "issues_opened" || c == 0 {
                Tone::Neutral
            } else if c > 0 {
                Tone::Ok
            } else {
                Tone::Danger
            };
            Kpi::new(p.label.clone(), p.this_week.to_string())
                .note(format!("{} vs {} last week", signed(c), p.last_week), tone)
        };
        let mut top: Vec<Kpi> = a
            .kpis
            .iter()
            .filter(|p| p.group != "Issues & PRs")
            .map(kpi)
            .collect();
        let (fnote, ftone) = match a.follower_change() {
            Some((c, at)) => (
                format!("{} since {}", signed(c), short_day(&at)),
                if c > 0 {
                    Tone::Ok
                } else if c < 0 {
                    Tone::Danger
                } else {
                    Tone::Neutral
                },
            ),
            None => (
                "history starts with this snapshot".to_string(),
                Tone::Neutral,
            ),
        };
        top.push(Kpi::new("Followers".to_string(), a.followers.to_string()).note(fnote, ftone));
        widgets::kpi_row(ui, &top);
        let issues: Vec<Kpi> = a
            .kpis
            .iter()
            .filter(|p| p.group == "Issues & PRs")
            .map(kpi)
            .collect();
        widgets::kpi_row(ui, &issues);
        widgets::card(ui, |ui| {
            ui.label(RichText::new(tla!("Contributions per day")).strong());
            ui.label(RichText::new(tla!("Accent bars are this week.")).size(12.0));
            let labels: Vec<(String, f32, Tone)> = a
                .daily
                .iter()
                .map(|d| {
                    (
                        weekday_label(&d.day),
                        d.count as f32,
                        if d.this_week {
                            Tone::Accent
                        } else {
                            Tone::Neutral
                        },
                    )
                })
                .collect();
            let rows: Vec<(&str, f32, Tone)> = labels
                .iter()
                .map(|(l, v, t)| (l.as_str(), *v, *t))
                .collect();
            bars(ui, &rows);
        });
        widgets::card(ui, |ui| {
            ui.label(RichText::new("Commits by repo, this week / last week").strong());
            let max = a
                .repos
                .iter()
                .take(12)
                .fold(1.0_f32, |hi, r| hi.max(r.this_week.max(r.last_week) as f32));
            for r in a.repos.iter().take(12) {
                ui.horizontal(|ui| {
                    ui.set_min_width(168.0);
                    ui.label(&r.repo);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(format!("{} / {}", r.this_week, r.last_week));
                    });
                });
                widgets::meter(
                    ui,
                    r.this_week as f32 / max,
                    ui.available_width(),
                    Tone::Accent,
                );
                widgets::meter(
                    ui,
                    r.last_week as f32 / max,
                    ui.available_width(),
                    Tone::Neutral,
                );
                ui.add_space(4.0);
            }
        });
        widgets::card(ui, |ui| {
            ui.label(
                RichText::new(format!("Releases in both weeks ({})", a.releases.len())).strong(),
            );
            if a.releases.is_empty() {
                ui.label(tla!("None."));
            }
            egui::Grid::new("gh-activity-releases")
                .striped(true)
                .num_columns(4)
                .show(ui, |ui| {
                    for rel in &a.releases {
                        ui.label(&rel.repo);
                        ui.label(&rel.tag);
                        ui.label(short_day(&rel.published));
                        ui.label(if rel.this_week {
                            tla!("this week")
                        } else {
                            tla!("last week")
                        });
                        ui.end_row();
                    }
                });
        });
        widgets::card(ui, |ui| {
            ui.label(RichText::new(tla!("Followers at each snapshot")).strong());
            ui.label(
                RichText::new(tla!(
                    "GitHub keeps no follow dates, so each refresh adds one point."
                ))
                .size(12.0),
            );
            follower_line(ui, &a.followers_history);
        });
        for note in &a.notes {
            ui.label(RichText::new(note).size(12.0));
        }
    }

    fn github_ci(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        if !self.ci_auto && self.ci_rx.is_none() {
            self.ci_auto = true;
            let stale = self
                .pit
                .ci()
                .and_then(|c| {
                    chrono::Utc::now()
                        .signed_duration_since(
                            chrono::DateTime::parse_from_rfc3339(&c.fetched_at)
                                .map(|t| t.with_timezone(&chrono::Utc))
                                .ok()?,
                        )
                        .num_hours()
                        .into()
                })
                .is_none_or(|h: i64| h >= 24);
            if stale {
                let _ = self.kick_ci();
            }
        }
        widgets::section(ui, "Failed runs on the watchlist", None);
        let busy = self.ci_rx.is_some();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!busy, egui::Button::new(tla!("Refresh failed runs")))
                .clicked()
            {
                f.run(
                    "CI failures",
                    "devcraft_ci_failures",
                    json!({ "refresh": true }),
                );
            }
            if busy {
                ui.spinner();
                ui.label(tla!("Asking GitHub about failed runs."));
            } else if !self.ci_note.is_empty() {
                ui.label(RichText::new(&self.ci_note).color(ui.visuals().warn_fg_color));
            }
        });
        let Some(snap) = self.pit.ci().cloned() else {
            widgets::empty_state(
                ui,
                &tla!("No CI snapshot yet"),
                &tla!("Refresh reads failed runs for the Setup watchlist with gh."),
            );
            return;
        };
        ui.label(RichText::new(format!("Checked {}.", short_dt(&snap.fetched_at))).size(13.5));
        if snap.runs.is_empty() {
            ui.label(tla!("Green across the watchlist."));
            return;
        }
        widgets::card(ui, |ui| {
            for run in &snap.runs {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&run.repo).strong());
                    ui.label(&run.name);
                    ui.label(RichText::new(&run.head_branch).monospace());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.hyperlink_to(tla!("open run"), &run.url);
                    });
                });
            }
        });
    }

    fn view_docker(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(ui, "Docker", "Daemon version and running containers.", f);
        self.progress(ui);
        if ui.button(tla!("Probe Docker again")).clicked() {
            f.run("Docker", "devcraft_docker", json!({}));
        }
        let Some(report) = self.pit.docker().cloned() else {
            widgets::empty_state(
                ui,
                "Asking the daemon",
                &tla!("The first probe starts with the window."),
            );
            return;
        };
        let tone = if report.up { Tone::Ok } else { Tone::Warn };
        widgets::kpi_row(
            ui,
            &[Kpi::new("Daemon", if report.up { "up" } else { "down" })
                .note(report.version.clone(), tone)],
        );
        if !report.note.is_empty() {
            ui.label(&report.note);
        }
        let cols = [
            Col::new(tla!("Name"), 1.0),
            Col::new("Image", 1.2),
            Col::new("Status", 1.0),
        ];
        let rows: Vec<(String, Vec<Cell>)> = report
            .containers
            .iter()
            .map(|c| {
                (
                    c.name.clone(),
                    vec![
                        Cell::Strong(c.name.clone()),
                        Cell::Mono(c.image.clone()),
                        Cell::Text(c.status.clone()),
                    ],
                )
            })
            .collect();
        self.show_table(ui, "docker", &cols, &rows);
    }

    fn view_reports(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Reports",
            "The daily page, the digest, and the session log.",
            f,
        );
        let palette = self.skin.palette();
        let reports = self.pit.reports();
        let (fresh, stale, missing, oldest) = report_summary(reports);
        let oldest_title = reports
            .iter()
            .filter(|r| r.present && r.age_hours.is_some())
            .max_by_key(|r| r.age_hours.unwrap_or(0))
            .map(|r| r.title.clone());
        widgets::section(ui, "Overview", Some(reports.len()));
        skins::skin_card(ui, &palette, |ui| {
            report_strip(ui, reports, &palette);
        });
        ui.add_space(4.0);
        if let Some(file) = self.export.ui(ui, &palette, &self.pit) {
            f.run(
                "Opened",
                "devcraft_reveal",
                json!({ "path": file.display().to_string() }),
            );
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(format!("{} reports", self.pit.reports().len()))
                    .size(14.0)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.separator();
            ui.label(egui::RichText::new(format!("{fresh} fresh")).color(palette.accent_ok));
            ui.label(egui::RichText::new(format!("{stale} stale")).color(palette.accent_warn));
            ui.label(egui::RichText::new(format!("{missing} missing")).color(palette.accent_b));
            if let Some(h) = oldest {
                ui.separator();
                let what = oldest_title
                    .as_deref()
                    .map(|t| format!("oldest {t} ({h}h)"))
                    .unwrap_or_else(|| format!("oldest {h}h"));
                ui.label(egui::RichText::new(what).color(palette.text_secondary));
            }
        });
        ui.add_space(8.0);
        widgets::section(ui, &tla!("Open a report"), Some(self.pit.reports().len()));
        ui.label(tla!("Click a card to open it."));
        // 264 wide, or the page width less the card frame when that is narrower.
        let card_width = (ui.available_width() - 24.0).clamp(120.0, 264.0);
        // A framed card does not wrap inside `horizontal_wrapped`, so lay the
        // rows out by hand: as many cards per row as the page width holds.
        let gap = ui.spacing().item_spacing.x;
        let per_row = report_cards_per_row(ui.available_width(), card_width, gap);
        for row in self.pit.reports().chunks(per_row) {
            ui.horizontal(|ui| {
                for r in row {
                    let state = if !r.present {
                        ("missing", Tone::Danger)
                    } else if r.stale {
                        ("stale", Tone::Warn)
                    } else {
                        ("fresh", Tone::Ok)
                    };
                    let age = match r.age_hours {
                        Some(h) => format!("{h}h old"),
                        None => "unknown age".to_string(),
                    };
                    let resp = skins::skin_card(ui, &palette, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(card_width);
                            let state_color = match state.1 {
                                Tone::Danger => palette.accent_b,
                                Tone::Warn => palette.accent_warn,
                                Tone::Ok => palette.accent_ok,
                                _ => palette.text_secondary,
                            };
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(r.title.clone())
                                        .size(15.0)
                                        .strong()
                                        .color(palette.text_primary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(state.0)
                                                .size(11.5)
                                                .strong()
                                                .color(state_color),
                                        );
                                    },
                                );
                            });
                            ui.label(
                                egui::RichText::new(age)
                                    .size(12.0)
                                    .color(palette.text_secondary),
                            );
                            ui.label(
                                egui::RichText::new(short_path(&r.path))
                                    .size(11.5)
                                    .color(palette.text_secondary),
                            );
                        });
                    });
                    let id = egui::Id::unique(("report-card", r.id.clone()));
                    let click = ui.interact(resp.response.rect, id, egui::Sense::click());
                    if click.hovered() && r.present {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if click.clicked() {
                        self.selected = Some(r.id.clone());
                        if r.present {
                            f.run(
                                "Report opened",
                                "devcraft_reveal",
                                json!({ "path": r.path }),
                            );
                        } else {
                            f.toast("Report file is missing", Tone::Warn);
                        }
                    }
                }
            });
        }
    }

    fn view_crafts(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "My Crafts",
            "Our own craft apps by domain. Install and update stay in CraftDeck.",
            f,
        );
        let (craft_count, built) = {
            let crafts = self.pit.crafts();
            (crafts.len(), crafts.iter().filter(|c| c.has_binary).count())
        };
        let total = craft_count.max(1) as f32;
        let pct = (built * 100 / craft_count.max(1)) as u32;
        let smoke_name = self
            .selected
            .clone()
            .filter(|name| self.pit.crafts().iter().any(|craft| &craft.name == name));
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} apps - {} release binary ({}%) - {} source-only",
                    craft_count,
                    built,
                    pct,
                    craft_count.saturating_sub(built)
                ))
                .small(),
            );
            widgets::meter(ui, built as f32 / total, 110.0, Tone::Ok);
            if let Some(name) = &smoke_name {
                if let Some(note) = self.smoke_notes.get(name) {
                    ui.label(RichText::new(note).small().weak());
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(tla!("Open workflows"))
                    .on_hover_text(
                        "Freshness, debug and release builds, and SOP requests live on Workflows.",
                    )
                    .clicked()
                {
                    f.goto(V_WORKFLOWS);
                }
                if let Some(name) = smoke_name.clone() {
                    if ui
                        .button("Run smoke check")
                        .on_hover_text(
                            "Headless health check: builds, then runs start.ps1 -Smoke (AppSmoke/CliSmoke on a throwaway DB). No window.",
                        )
                        .clicked()
                    {
                        f.run(
                            "Smoke",
                            "devcraft_craft_smoke",
                            json!({ "repo": name.clone() }),
                        );
                    }
                }
            });
        });
        ui.add_space(2.0);
        let palette = self.skin.palette();
        self.craft_tabs.bar(ui, self.pit.crafts());
        ui.add_space(4.0);
        let file = self.export.status(ui, &palette);
        if let Some(file) = file {
            f.run(
                "Opened",
                "devcraft_reveal",
                json!({ "path": file.display().to_string() }),
            );
        }
        if self.craft_tabs.tab.is_some() {
            let ask = self.craft_tabs.cards(
                ui,
                &palette,
                self.pit.crafts(),
                &self.smoke_notes,
                self.export.busy(),
            );
            self.craft_ask(ask, f);
            return;
        }
        let cols = [
            Col::new("App", 1.0),
            Col::new("Group", 1.0),
            Col::new("Version", 0.5),
            Col::new("Binary", 0.5),
            Col::new("Handover", 0.6),
            Col::new("Smoke", 0.8),
            Col::new("Tagline", 2.0),
        ];
        let notes = self.smoke_notes.clone();
        let rows: Vec<(String, Vec<Cell>)> = self
            .pit
            .crafts()
            .iter()
            .map(|c| {
                (
                    c.name.clone(),
                    vec![
                        Cell::Strong(c.name.clone()),
                        Cell::Weak(devcraft_core::craft_groups::label(&c.name).into()),
                        Cell::Mono(c.version.clone()),
                        Cell::Pill(
                            if c.has_binary { "yes" } else { "no" }.into(),
                            if c.has_binary {
                                Tone::Ok
                            } else {
                                Tone::Neutral
                            },
                        ),
                        Cell::Text(if c.has_handover { "yes" } else { "no" }.into()),
                        Cell::Weak(notes.get(&c.name).cloned().unwrap_or_else(|| "-".into())),
                        Cell::Weak(c.tagline.clone()),
                    ],
                )
            })
            .collect();
        self.show_table(ui, "crafts", &cols, &rows);
    }

    fn view_storytold(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Storytold Apps",
            "The installed craft apps by topic. Install and update them in the ArtCraft Launcher.",
            f,
        );
        self.storytold.poll(ui.ctx());
        let palette = self.skin.palette();
        self.storytold.bar(ui);
        if self.storytold.on_media() {
            self.media.ui(ui, &palette, &self.pit.root);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tla!("Jobs work on"));
            self.export.picker(ui, &self.pit);
            if self.pit.repos().is_empty() {
                ui.label(tla!("Refresh the fleet first to list the checkouts."));
            }
        });
        if let Some(file) = self.export.status(ui, &palette) {
            f.run(
                "Opened",
                "devcraft_reveal",
                json!({ "path": file.display().to_string() }),
            );
        }
        match &self.storytold.note {
            Some(Ok(note)) => {
                ui.label(RichText::new(note).color(palette.text_secondary));
            }
            Some(Err(error)) => {
                ui.label(RichText::new(error).color(palette.accent_warn));
            }
            None => {}
        }
        ui.add_space(4.0);
        let ask = self
            .storytold
            .cards(ui, &palette, |job| self.export.can_run(job, &self.pit));
        match ask {
            Some(storytold_ui::Ask::Open(app)) => self.storytold.open(app),
            Some(storytold_ui::Ask::Run(job)) => self.export.run(job, &self.pit),
            None => {}
        }
    }

    fn craft_ask(&mut self, ask: Option<crafts_ui::Ask>, f: &mut Frame) {
        use crafts_ui::Ask;
        match ask {
            Some(Ask::Open(repo)) => {
                f.run("Starting", "devcraft_craft_start", json!({ "repo": repo }));
            }
            Some(Ask::Smoke(repo)) => {
                f.run("Smoke", "devcraft_craft_smoke", json!({ "repo": repo }));
            }
            Some(Ask::Reveal(repo)) => {
                f.run("Revealed", "devcraft_reveal_repo", json!({ "repo": repo }));
            }
            Some(Ask::Manual(repo)) => self.export.start_manual(&self.pit.root, &repo),
            Some(Ask::Details(repo)) => self.selected = Some(repo),
            None => {}
        }
    }

    fn view_upstream(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Upstream",
            "Storytold clones in _upstream. The last 24 hours already in the local checkout. This page does not fetch.",
            f,
        );
        self.pit.load_upstream();
        let clones = self.pit.upstream().len();
        let moved = self
            .pit
            .upstream()
            .iter()
            .filter(|row| row.commits > 0)
            .count();
        let commits: u32 = self.pit.upstream().iter().map(|row| row.commits).sum();
        widgets::kpi_row(
            ui,
            &[
                Kpi::new("Clones", clones.to_string()),
                Kpi::new("Moved", moved.to_string()),
                Kpi::new("Commits", commits.to_string()),
            ],
        );
        if clones == 0 {
            widgets::empty_state(
                ui,
                "No clones",
                &tla!("_upstream has no Storytold craft checkout."),
            );
            return;
        }
        let cols = [
            Col::new("App", 0.9),
            Col::new("Tag", 0.6),
            Col::new("24h", 0.4),
            Col::new("Delta", 1.1),
            Col::new("Latest", 1.6),
            Col::new("Changelog", 1.6),
        ];
        let rows: Vec<(String, Vec<Cell>)> = self
            .pit
            .upstream()
            .iter()
            .map(|row| {
                let latest = row
                    .subjects
                    .first()
                    .cloned()
                    .unwrap_or_else(|| row.subject.clone());
                (
                    row.name.clone(),
                    vec![
                        Cell::Strong(row.name.clone()),
                        Cell::Mono(row.tag.clone()),
                        Cell::Pill(
                            row.commits.to_string(),
                            if row.commits > 0 {
                                Tone::Warn
                            } else {
                                Tone::Neutral
                            },
                        ),
                        Cell::Text(row.delta.clone()),
                        Cell::Text(latest),
                        Cell::Weak(changelog_line(&row.changelog)),
                    ],
                )
            })
            .collect();
        self.show_table(ui, "upstream", &cols, &rows);
    }

    fn view_claims(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Claims",
            "Who holds a checkout: cursor, opencode, agy, claude. Claims older than 12h are marked stale.",
            f,
        );
        let details = self.pit.claim_details();
        let stale_count = details.iter().filter(|c| c.stale).count();
        let cols = [
            Col::new("Repo", 1.1),
            Col::new("Holder", 0.6),
            Col::new("Age", 0.5),
            Col::new("Status", 0.6),
        ];
        let rows: Vec<(String, Vec<Cell>)> = details
            .iter()
            .map(|c| {
                let age_text = match c.age_hours {
                    Some(h) if h >= 24 => format!("{}d {}h", h / 24, h % 24),
                    Some(h) => format!("{}h", h),
                    None => "n/a".into(),
                };
                let (pill, tone) = if c.stale {
                    ("Stale (>72h)".into(), Tone::Warn)
                } else {
                    ("Active".into(), Tone::Ok)
                };
                (
                    c.repo.clone(),
                    vec![
                        Cell::Strong(c.repo.clone()),
                        Cell::Text(c.holder.clone()),
                        Cell::Text(age_text),
                        Cell::Pill(pill, tone),
                    ],
                )
            })
            .collect();
        ui.horizontal(|ui| {
            if widgets::primary(ui, "Release every claim").clicked() {
                f.run(tla!("Claims released"), "devcraft_release_all", json!({}));
            }
            if stale_count > 0
                && ui
                    .button(format!("Release stale ({})", stale_count))
                    .clicked()
            {
                f.run(
                    "Stale claims released",
                    "devcraft_release_stale_claims",
                    json!({ "max_age_hours": devcraft_core::cockpit::STALE_CLAIM_HOURS }),
                );
            }
        });
        ui.add_space(6.0);
        if rows.is_empty() {
            widgets::empty_state(
                ui,
                "No claims",
                &tla!("Claim a card from the detail drawer."),
            );
        }
        self.show_table(ui, "claims", &cols, &rows);
    }

    fn view_time(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Time machine",
            "Snapshots of cockpit state, or of one checkout's handover and changelog.",
            f,
        );
        if widgets::primary(ui, "Snapshot cockpit state").clicked() {
            f.run(tla!("Snapshot written"), "devcraft_checkpoint", json!({}));
        }
        ui.add_space(6.0);
        ui.label(tla!("Repository"));
        ui.text_edit_singleline(&mut self.repo_snap);
        if ui.button(tla!("Snapshot this repo")).clicked() {
            f.run(
                "Repo snapshot",
                "devcraft_checkpoint_repo",
                json!({ "repo": self.repo_snap }),
            );
        }
        let snaps = match self.pit.call("devcraft_snapshots", &json!({})) {
            Ok(value) => value,
            Err(err) => {
                ui.label(err);
                return;
            }
        };
        let rows = snaps.as_array().cloned().unwrap_or_default();
        if rows.is_empty() {
            widgets::empty_state(
                ui,
                &tla!("No snapshots"),
                &tla!("The button writes the first one."),
            );
            return;
        }
        let cols = [
            Col::new("Id", 1.4),
            Col::new("Tag", 0.6),
            Col::new("Files", 0.4),
        ];
        let table: Vec<(String, Vec<Cell>)> = rows
            .iter()
            .filter_map(|row| {
                let id = row.get("id")?.as_str()?.to_string();
                let tag = row
                    .get("tag")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let files = row
                    .get("backed_up_files")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0);
                Some((
                    id.clone(),
                    vec![
                        Cell::Mono(id),
                        Cell::Text(tag),
                        Cell::Text(files.to_string()),
                    ],
                ))
            })
            .collect();
        self.show_table(ui, "snapshots", &cols, &table);
    }

    fn view_sandbox(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Sandbox",
            "A confirmed command runs in Docker when the daemon answers, otherwise on the host.",
            f,
        );
        if widgets::primary(ui, "Check Docker").clicked() {
            self.docker_up = self
                .pit
                .call("devcraft_sandbox", &json!({}))
                .ok()
                .and_then(|value| value.get("docker").and_then(Value::as_bool));
            let _ = f;
        }
        let (label, tone) = match self.docker_up {
            Some(true) => ("up", Tone::Ok),
            Some(false) => ("down", Tone::Warn),
            None => ("not checked", Tone::Neutral),
        };
        widgets::kpi_row(
            ui,
            &[Kpi::new("Daemon", label).note("checked only when the button is pressed", tone)],
        );
        ui.add_space(6.0);
        ui.label(tla!("Repository"));
        ui.text_edit_singleline(&mut self.sandbox_repo);
        ui.label(tla!("Command"));
        ui.text_edit_singleline(&mut self.sandbox_cmd);
        ui.checkbox(&mut self.sandbox_arm, "I mean to run this");
        if widgets::primary(ui, &tla!("Run")).clicked() {
            f.run(
                tla!("Sandbox"),
                "devcraft_sandbox_run",
                json!({
                    "repo": self.sandbox_repo,
                    "command": self.sandbox_cmd,
                    "confirm": self.sandbox_arm,
                }),
            );
        }
        if self.sandbox_rx.is_some() {
            ui.label(tla!("Running"));
        }
        if !self.sandbox_note.is_empty() {
            ui.label(&self.sandbox_note);
        }
    }

    fn view_service(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            &tla!("Services"),
            "NSSM services: list, test, start, stop, create, edit, remove. Changes show one UAC prompt.",
            f,
        );
        let palette = self.skin.palette();
        self.services.ui(ui, &palette);
        ui.add_space(12.0);
        widgets::section(ui, "Any Windows service", None);
        ui.label(tla!(
            "sc.exe query and restart. Nothing restarts until the button is pressed."
        ));
        ui.label(tla!("Service name"));
        ui.text_edit_singleline(&mut self.service_name);
        ui.horizontal(|ui| {
            if widgets::primary(ui, "Query").clicked() {
                match self
                    .pit
                    .call("devcraft_service", &json!({ "name": self.service_name }))
                {
                    Ok(value) => self.service_note = value.to_string(),
                    Err(err) => self.service_note = err,
                }
                let _ = f;
            }
            if ui.button(tla!("Restart")).clicked() {
                match self
                    .pit
                    .call("devcraft_restart", &json!({ "name": self.service_name }))
                {
                    Ok(value) => self.service_note = value.to_string(),
                    Err(err) => self.service_note = err,
                }
            }
        });
        if !self.service_note.is_empty() {
            ui.label(&self.service_note);
        }
        ui.add_space(12.0);
        let palette = self.skin.palette();
        widgets::section(ui, &tla!("DevCraft Processes & Stale MCP Workers"), None);
        skins::skin_card(ui, &palette, |ui| {
            ui.horizontal(|ui| {
                if widgets::primary(ui, &tla!("Inspect processes")).clicked() {
                    let report = devcraft_core::processes::inspect_devcraft_processes(
                        devcraft_core::processes::DEFAULT_STALE_HOURS,
                    );
                    self.proc_note = format!(
                        "{} running, {} stale (current PID {})",
                        report.total, report.stale_count, report.current_pid
                    );
                    self.proc_report = Some(report);
                }
                if ui.button(tla!("Kill stale MCP workers")).clicked() {
                    match self.pit.call("devcraft_kill_stale_processes", &json!({})) {
                        Ok(val) => {
                            let killed =
                                val.get("killed_count").and_then(Value::as_u64).unwrap_or(0);
                            self.proc_note = format!("Stopped {} stale process(es).", killed);
                            self.proc_report =
                                Some(devcraft_core::processes::inspect_devcraft_processes(
                                    devcraft_core::processes::DEFAULT_STALE_HOURS,
                                ));
                        }
                        Err(err) => self.proc_note = err,
                    }
                }
            });
            if !self.proc_note.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(&self.proc_note).color(palette.text_secondary));
            }
            if let Some(report) = &self.proc_report {
                ui.add_space(6.0);
                for entry in &report.entries {
                    ui.horizontal(|ui| {
                        let led_color = if entry.stale {
                            palette.accent_b
                        } else {
                            palette.accent_ok
                        };
                        skins::status_led(ui, led_color);
                        ui.monospace(format!("PID {}", entry.pid));
                        ui.label(RichText::new(&entry.name).strong());
                        if let Some(h) = entry.age_hours {
                            ui.label(format!("{}h", h));
                        }
                        if !entry.reason.is_empty() {
                            ui.label(RichText::new(&entry.reason).color(palette.text_secondary));
                        }
                    });
                }
            }
        });
    }

    fn view_lunch(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            &tla!("Lunch"),
            "Today's set lunch menus. Restaurants are listed in .devcraft/lunch.json.",
            f,
        );
        let palette = self.skin.palette();
        if !self.lunch.enabled() {
            ui.label(tla!("The Lunch page is off; it is not in the sidebar."));
            if widgets::primary(ui, "Turn it on").clicked() {
                if let Err(e) = self.lunch.set_enabled(true) {
                    ui.label(e);
                }
            }
        }
        self.lunch.ui(ui, &palette);
    }

    fn view_blogs(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            &tla!("Blogs"),
            "Morning reading from configurable AI-blogger feeds. Sources live in .devcraft/devcraft.db.",
            f,
        );
        let palette = self.skin.palette();
        if !self.blogs.enabled() {
            ui.label(tla!("The Blogs page is off; it is not in the sidebar."));
            if widgets::primary(ui, "Turn it on").clicked() {
                if let Err(e) = self.blogs.set_enabled(true) {
                    ui.label(e);
                }
            }
        }
        self.blogs.ui(ui, &palette);
    }

    fn view_agents(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        let found = self.agents.found();
        self.header(
            ui,
            &tla!("Agents"),
            &format!("OpenCode, Antigravity, Claude and Cursor, read from their own files ({found} of 11 sources found)."),
            f,
        );
        let palette = self.skin.palette();
        match self.agents.ui(ui, &palette) {
            Some(agents_ui::Action::Reveal(path)) => {
                f.run("Revealed", "devcraft_reveal", json!({ "path": path }));
            }
            None => {}
        }
    }

    fn view_inventory(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Inventory",
            "IDEs, terminal clients, coding-agent CLIs and LLM harnesses installed here, and whether the local LLM servers are up.",
            f,
        );
        let palette = self.skin.palette();
        if let Some(inventory_ui::Go::Services) = self.inventory.ui(ui, &palette) {
            f.goto(V_SERVICE);
        }
    }

    fn view_ports(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Ports",
            "Registered ports in WEBAPP_PORTS.md. Listening means the bind failed.",
            f,
        );
        if ui.button(tla!("Audit listeners")).clicked() {
            f.run("Ports", "devcraft_ports", json!({}));
        }
        let findings = self.pit.lock_findings().to_vec();
        if !findings.is_empty() {
            widgets::section(ui, "Lock findings", Some(findings.len()));
            let cols = [
                Col::new(tla!("Code"), 0.4),
                Col::new("Severity", 0.5),
                Col::new("Finding", 2.4),
            ];
            let rows: Vec<(String, Vec<Cell>)> = findings
                .iter()
                .map(|item| {
                    let tone = if item.severity == "error" {
                        Tone::Danger
                    } else {
                        Tone::Warn
                    };
                    (
                        item.code.clone(),
                        vec![
                            Cell::Mono(item.code.clone()),
                            Cell::Pill(item.severity.clone(), tone),
                            Cell::Text(item.message.clone()),
                        ],
                    )
                })
                .collect();
            self.show_table(ui, "lock", &cols, &rows);
            ui.add_space(6.0);
        }
        let Some(report) = self.pit.ports().cloned() else {
            widgets::empty_state(ui, "No registry", "WEBAPP_PORTS.md was not read.");
            return;
        };
        let listening_note = if report.checked {
            format!("{} listening", report.active_listeners)
        } else {
            "not probed yet".into()
        };
        widgets::kpi_row(
            ui,
            &[
                Kpi::new("Registered", report.total_registered.to_string())
                    .note(listening_note, Tone::Info),
                Kpi::new(
                    "Listening",
                    if report.checked {
                        report.active_listeners.to_string()
                    } else {
                        "-".into()
                    },
                ),
            ],
        );
        if report.checked && report.total_registered > 0 {
            widgets::card(ui, |ui| {
                ui.label(tla!("Listeners among registered ports"));
                widgets::meter(
                    ui,
                    report.active_listeners as f32 / report.total_registered as f32,
                    ui.available_width(),
                    Tone::Ok,
                );
            });
        }
        let cols = [
            Col::new("Port", 0.4),
            Col::new("Repo", 1.0),
            Col::new("Listening", 0.6),
            Col::new("What it is", 1.6),
        ];
        let rows: Vec<(String, Vec<Cell>)> = report
            .entries
            .iter()
            .filter(|e| app::search_hit(&f.search, &[&e.repo, &e.description, &e.port.to_string()]))
            .map(|e| {
                let listen = if !report.checked {
                    Cell::Pill("not checked".into(), Tone::Neutral)
                } else if e.is_listening {
                    Cell::Pill("yes".into(), Tone::Ok)
                } else {
                    Cell::Pill("no".into(), Tone::Neutral)
                };
                (
                    e.port.to_string(),
                    vec![
                        Cell::Mono(e.port.to_string()),
                        Cell::Strong(e.repo.clone()),
                        listen,
                        Cell::Weak(e.description.clone()),
                    ],
                )
            })
            .collect();
        self.show_table(ui, "ports", &cols, &rows);
    }

    fn gh_section(
        &mut self,
        ui: &mut egui::Ui,
        f: &Frame,
        title: &str,
        prefix: &str,
        rows: &[GhLine],
    ) {
        let shown: Vec<(usize, &GhLine)> = rows
            .iter()
            .enumerate()
            .filter(|(_, g)| app::search_hit(&f.search, &[&g.repo, &g.title, &g.kind, &g.number]))
            .collect();
        widgets::section(ui, title, Some(shown.len()));
        if shown.is_empty() {
            widgets::empty_state(
                ui,
                "None in this list",
                &tla!("The morning digest has no rows here."),
            );
            return;
        }
        let cols = [
            Col::new("Repo", 1.2),
            Col::new("Kind", 0.5),
            Col::new("#", 0.4),
            Col::new("Title", 2.2),
        ];
        let table: Vec<(String, Vec<Cell>)> = shown
            .into_iter()
            .map(|(i, g)| {
                (
                    format!("{prefix}:{i}"),
                    vec![
                        Cell::Strong(g.repo.clone()),
                        Cell::Pill(g.kind.clone(), Tone::Warn),
                        Cell::Mono(format!("#{}", g.number)),
                        Cell::Text(g.title.clone()),
                    ],
                )
            })
            .collect();
        self.show_table(ui, prefix, &cols, &table);
    }

    fn dirty_section(&mut self, ui: &mut egui::Ui, f: &Frame, d: &devcraft_core::digest::Digest) {
        let rows: Vec<&DirtyLine> = d
            .dirty
            .iter()
            .filter(|row| app::search_hit(&f.search, &[&row.repo, &row.detail]))
            .collect();
        let extra = if d.dirty_more > 0 {
            format!("+{} more in the digest", d.dirty_more)
        } else {
            String::new()
        };
        widgets::section(ui, "Dirty worktrees", Some(rows.len()));
        if !extra.is_empty() {
            ui.label(RichText::new(extra).size(13.0));
        }
        if rows.is_empty() {
            return;
        }
        let max = rows.iter().map(|r| r.files).max().unwrap_or(1).max(1) as f32;
        widgets::card(ui, |ui| {
            for row in rows.iter().take(12) {
                ui.label(format!("{}   {}", row.repo, row.files));
                widgets::meter(ui, row.files as f32 / max, ui.available_width(), Tone::Warn);
            }
        });
        let cols = [
            Col::new("Repo", 1.0),
            Col::new("Files", 0.4),
            Col::new("What changed", 2.2),
        ];
        let table: Vec<(String, Vec<Cell>)> = rows
            .into_iter()
            .map(|row| {
                (
                    format!("dirty:{}", row.repo),
                    vec![
                        Cell::Strong(row.repo.clone()),
                        Cell::Text(row.files.to_string()),
                        Cell::Weak(row.detail.clone()),
                    ],
                )
            })
            .collect();
        self.show_table(ui, "dirty", &cols, &table);
    }

    fn drift_section(&mut self, ui: &mut egui::Ui, f: &Frame, rows: &[DriftLine]) {
        let shown: Vec<&DriftLine> = rows
            .iter()
            .filter(|row| app::search_hit(&f.search, &[&row.repo]))
            .collect();
        widgets::section(ui, "Sync drift", Some(shown.len()));
        if shown.is_empty() {
            return;
        }
        let cols = [
            Col::new(tla!("Repo"), 1.4),
            Col::new("Ahead", 0.5),
            Col::new("Behind", 0.5),
        ];
        let table: Vec<(String, Vec<Cell>)> = shown
            .into_iter()
            .map(|row| {
                (
                    format!("drift:{}", row.repo),
                    vec![
                        Cell::Strong(row.repo.clone()),
                        Cell::Text(row.ahead.to_string()),
                        Cell::Text(row.behind.to_string()),
                    ],
                )
            })
            .collect();
        self.show_table(ui, "drift", &cols, &table);
    }

    fn show_table(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        cols: &[Col],
        rows: &[(String, Vec<Cell>)],
    ) {
        if rows.is_empty() {
            return;
        }
        for event in Table::new(id, cols, rows)
            .selected(self.selected.as_deref())
            .show(ui)
        {
            match event {
                TableEvent::Select(id) | TableEvent::Open(id) => self.selected = Some(id),
            }
        }
    }

    fn view_graphs(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Graphs",
            "Commit weather, code tide, languages, and releases. Hidden folders stay out.",
            f,
        );
        if !self.graph_cache_loaded {
            self.graph_cache_loaded = true;
            self.graph = devcraft_core::graphs::load_cache(&self.pit.root);
        }
        let label = if self.graph.is_some() {
            "Measure again"
        } else {
            "Measure the fleet"
        };
        let measure = ui.button(label).automation_id("graphs.measure");
        if measure.clicked() {
            f.run(tla!("Graphs"), "devcraft_graphs", json!({}));
        }
        if self.graph_rx.is_some() {
            ui.add_space(6.0);
            ui.label(tla!("Reading git history and line counts."));
        }
        ui.add_space(10.0);
        if let Some(snap) = &self.graph {
            self.sky.still = self.folded.is_collapsed(sky_ui::STILL);
            let opened = graphs_ui::show(ui, snap, &mut self.sky);
            if self.sky.still != self.folded.is_collapsed(sky_ui::STILL) {
                self.folded.toggle(sky_ui::STILL);
            }
            if opened.is_some() {
                self.selected = opened;
            }
        } else if self.graph_rx.is_none() {
            graphs_ui::empty(ui);
        }
    }

    fn view_workflows(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Workflows",
            "Craft-app freshness, builds, and SOP requests. A request does not edit the checkout.",
            f,
        );
        widgets::section(ui, "Craft apps", None);
        if ui.button(tla!("Scan freshness")).clicked() {
            f.run("Freshness", "devcraft_freshness", json!({}));
        }
        if self.fresh_rx.is_some() {
            ui.label(tla!("Scanning craft checkouts"));
        }
        if !self.fresh_rows.is_empty() {
            let release = self.fresh_rows.iter().filter(|row| row.release_exe).count();
            let debug = self.fresh_rows.iter().filter(|row| row.debug_exe).count();
            let help = self.fresh_rows.iter().filter(|row| row.help).count();
            let menu = self.fresh_rows.iter().filter(|row| row.menu_bar).count();
            widgets::kpi_row(
                ui,
                &[
                    Kpi::new("Release exe", release.to_string()),
                    Kpi::new("Debug exe", debug.to_string()),
                    Kpi::new("Help docs", help.to_string()),
                    Kpi::new("Menu strings", menu.to_string()),
                ],
            );
            let cols = [
                Col::new("App", 1.0),
                Col::new("Release", 0.5),
                Col::new("Debug", 0.5),
                Col::new("Help", 0.5),
                Col::new("Menu", 0.5),
            ];
            let rows: Vec<(String, Vec<Cell>)> = self
                .fresh_rows
                .iter()
                .map(|row| {
                    (
                        row.name.clone(),
                        vec![
                            Cell::Strong(row.name.clone()),
                            Cell::Pill(
                                yes_no(row.release_exe),
                                if row.release_exe {
                                    Tone::Ok
                                } else {
                                    Tone::Warn
                                },
                            ),
                            Cell::Pill(
                                yes_no(row.debug_exe),
                                if row.debug_exe {
                                    Tone::Ok
                                } else {
                                    Tone::Neutral
                                },
                            ),
                            Cell::Pill(
                                yes_no(row.help),
                                if row.help { Tone::Ok } else { Tone::Warn },
                            ),
                            Cell::Pill(
                                yes_no(row.menu_bar),
                                if row.menu_bar { Tone::Ok } else { Tone::Warn },
                            ),
                        ],
                    )
                })
                .collect();
            self.show_table(ui, "fresh", &cols, &rows);
        }
        ui.add_space(8.0);
        widgets::section(ui, "Build the selected craft app", None);
        ui.checkbox(&mut self.build_arm, tla!("I mean to build"));
        ui.horizontal(|ui| {
            if ui.button(tla!("Debug")).clicked() {
                self.queue_build(f, "debug");
            }
            if ui.button(tla!("Release")).clicked() {
                self.queue_build(f, "release");
            }
        });
        if self.build_rx.is_some() {
            ui.label(tla!("Building"));
        }
        if !self.build_note.is_empty() {
            ui.label(&self.build_note);
        }
        ui.add_space(8.0);
        widgets::section(ui, &tla!("Queue an SOP"), None);
        ui.label(tla!(
            "Writes a request under .devcraft/workflows for the selected checkout."
        ));
        ui.horizontal_wrapped(|ui| {
            for kind in [
                "craft-assess",
                "assfix",
                "gapfind",
                "drift-scan",
                "quality-check",
                "doc-sync",
            ] {
                if ui.button(kind).clicked() {
                    let Some(repo) = self.selected.clone() else {
                        f.toast(tla!("Select a checkout first"), Tone::Warn);
                        continue;
                    };
                    f.run(
                        "Workflow queued",
                        "devcraft_workflow",
                        json!({ "kind": kind, "repo": repo, "confirm": true }),
                    );
                }
            }
        });
    }

    fn view_memory(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Memory",
            "advanced-memory-mcp over 127.0.0.1:10732. Read-only probe, never the DB file.",
            f,
        );
        widgets::section(ui, "Dev focus", Some(self.pit.repos().len()));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tla!("Doctor")).clicked() {
                // The PC part runs on a worker and shows on Telemetry.
                self.health.start();
                f.run("Doctor", "devcraft_doctor", json!({ "health": false }));
            }
            if ui.button(tla!("Recent 24h")).clicked() {
                f.run("Recent", "devcraft_recent", json!({"hours": 24}));
            }
            if ui.button(tla!("Reveal selected folder")).clicked() {
                if let Some(repo) = self.selected.clone() {
                    f.run("Revealed", "devcraft_reveal_repo", json!({"repo": repo}));
                } else {
                    f.toast("Select a checkout first", Tone::Warn);
                }
            }
            if ui.button(tla!("Focus selected here")).clicked() {
                if let Some(repo) = self.selected.clone() {
                    f.run(
                        "Focused",
                        "devcraft_focus",
                        json!({"repo": repo, "holder": "opencode", "ide": "opencode"}),
                    );
                } else {
                    f.toast("Select a checkout first", Tone::Warn);
                }
            }
        });
        ui.add_space(8.0);
        widgets::section(ui, "Daemon", None);
        ui.horizontal_wrapped(|ui| {
            if ui.button(tla!("Probe daemon")).clicked() {
                match self.pit.call("devcraft_adn_status", &json!({})) {
                    Ok(v) => {
                        self.adn_out = serde_json::to_string_pretty(&v).unwrap_or_default();
                    }
                    Err(e) => {
                        self.adn_out = e;
                    }
                }
            }
            if ui.button(tla!("Copy endpoint")).clicked() {
                ui.ctx().copy_text("http://127.0.0.1:10732/mcp".to_string());
            }
        });
        ui.label(tla!("Service: advanced-memory-mcp-daemon. Start it with NSSM when down; DevCraft never opens the DB directly."));
        ui.add_space(8.0);
        widgets::section(ui, "Search notes", None);
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut self.adn_query);
            if ui.button(tla!("Search")).clicked() {
                let q = self.adn_query.clone();
                match self
                    .pit
                    .call("devcraft_adn_search", &json!({"query": q, "limit": 8}))
                {
                    Ok(v) => {
                        self.adn_out = serde_json::to_string_pretty(&v).unwrap_or_default();
                    }
                    Err(e) => {
                        self.adn_out = e;
                    }
                }
            }
        });
        if !self.adn_out.is_empty() {
            ui.add_space(4.0);
            ui.code(&self.adn_out);
        }
    }

    fn queue_build(&mut self, f: &mut Frame, profile: &str) {
        let Some(repo) = self.selected.clone() else {
            f.toast("Select a craft app first", Tone::Warn);
            return;
        };
        f.run(
            "Build",
            "devcraft_craft_build",
            json!({ "repo": repo, "profile": profile, "confirm": self.build_arm }),
        );
    }

    fn view_week(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Week",
            "The next 7 days from your todos. Drag a diamond to reschedule, double-click to tick off.",
            f,
        );
        let palette = self.skin.palette();
        ui.horizontal_wrapped(|ui| {
            ui.label(tla!("New:"));
            ui.text_edit_singleline(&mut self.week_input);
            for days in 0..7u64 {
                let label = if days == 0 {
                    "Today".to_string()
                } else {
                    devcraft_core::todos::date_for_offset(days)[5..].to_string()
                };
                if ui.small_button(label).clicked() && !self.week_input.trim().is_empty() {
                    let due = devcraft_core::todos::date_for_offset(days);
                    f.run(
                        tla!("Todo added"),
                        "devcraft_todo_add",
                        json!({ "title": self.week_input.trim(), "due": due, "source": "desktop" }),
                    );
                    self.week_input.clear();
                }
            }
        });
        ui.add_space(4.0);
        let today = chrono::Local::now().date_naive();
        let (items, backlog) =
            devcraft_core::week::week_items(&devcraft_core::todos::sorted(self.pit.todos()), today);
        let mut row_todo: std::collections::HashMap<u64, String> = std::collections::HashMap::new();
        for item in &items {
            row_todo.insert(item.row_id, item.id.clone());
        }
        let model = week_model(&items, today);
        let style = gantt_style(&palette);
        let out = Gantt::new(&model)
            .style(&style)
            .id_salt("devcraft-week")
            .show(ui, &mut self.gantt_state);
        for event in out.events {
            match event {
                GanttEvent::Opened(id) => {
                    if let Some(todo_id) = row_todo.get(&id) {
                        f.run("Todo done", "devcraft_todo_done", json!({ "id": todo_id }));
                    }
                }
                GanttEvent::Moved { id, start, .. } => {
                    if let Some(todo_id) = row_todo.get(&id) {
                        let due = start.format("%Y-%m-%d").to_string();
                        f.run(
                            "Todo moved",
                            "devcraft_todo_set_due",
                            json!({ "id": todo_id, "due": due }),
                        );
                    }
                }
                _ => {}
            }
        }
        if !backlog.is_empty() {
            ui.add_space(8.0);
            widgets::section(ui, "Backlog (no date this week)", Some(backlog.len()));
            for todo in &backlog {
                let selected = self.week_pick.as_deref() == Some(todo.id.as_str());
                let label = if todo.due.is_empty() {
                    todo.title.clone()
                } else {
                    format!("{} ({})", todo.title, todo.due)
                };
                if ui.selectable_label(selected, label).clicked() {
                    self.week_pick = Some(todo.id.clone());
                }
            }
            if self.week_pick.is_some() {
                ui.horizontal(|ui| {
                    ui.label(tla!("Put selected on:"));
                    for days in 0..7u64 {
                        let label = if days == 0 {
                            tla!("Today").to_string()
                        } else {
                            devcraft_core::todos::date_for_offset(days)[5..].to_string()
                        };
                        if ui.small_button(label).clicked() {
                            let due = devcraft_core::todos::date_for_offset(days);
                            f.run(
                                tla!("Todo moved"),
                                "devcraft_todo_set_due",
                                json!({ "id": self.week_pick.clone(), "due": due }),
                            );
                        }
                    }
                });
            }
        }
    }

    fn view_llm(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "LLM & Settings",
            "Cockpit skin engine, card frames, and local Ollama settings.",
            f,
        );
        skins::skin_settings_card(ui, &mut self.skin);
        ui.add_space(10.0);
        widgets::section(ui, "Setup & onboarding", None);
        ui.label(tla!(
            "Workspace root, GitHub account, and which scans run. Same answers as first-run setup."
        ));
        ui.horizontal(|ui| {
            ui.label(tla!("GitHub account"));
            ui.text_edit_singleline(&mut self.setup_draft.gh_account);
            if ui.button(tla!("Validate")).clicked() {
                match self.pit.call(
                    "devcraft_setup_set",
                    &json!({"gh_account": self.setup_draft.gh_account.trim()}),
                ) {
                    Ok(_) => {
                        self.setup_draft.gh_ok = true;
                        self.setup_draft.note = "Handle matches gh auth.".into();
                    }
                    Err(e) => {
                        self.setup_draft.gh_ok = false;
                        self.setup_draft.note = e;
                    }
                }
            }
            if ui.button(tla!("Reload")).clicked() {
                let (setup, _) = devcraft_core::setup::load(&self.pit.root);
                self.setup_draft = onboard::SetupDraft::from_setup(&setup);
            }
        });
        let mut lunch_on = self.lunch.enabled();
        if ui
            .checkbox(&mut lunch_on, "Lunch page (QoL): today's set lunch menus")
            .changed()
        {
            if let Err(e) = self.lunch.set_enabled(lunch_on) {
                self.setup_draft.note = e;
            }
        }
        let mut blogs_on = self.blogs.enabled();
        if ui
            .checkbox(&mut blogs_on, "Blogs page (QoL): morning reading")
            .changed()
        {
            if let Err(e) = self.blogs.set_enabled(blogs_on) {
                self.setup_draft.note = e;
            }
        }
        ui.add_space(6.0);
        onboard::OnboardState::draw_profile(ui, &mut self.setup_draft);
        ui.add_space(6.0);
        if onboard::OnboardState::draw_features(ui, &mut self.pit, &mut self.setup_draft) {
            self.auto_mins = self.setup_draft.sched_mins();
        }
        ui.add_space(10.0);
        if self.chat.discover_rx.is_none() && self.chat.discovered.is_empty() {
            self.chat.kick_discover();
        }
        widgets::section(ui, "Installed Ollama models", None);
        if ui.button(tla!("Scan again")).clicked() {
            self.chat.kick_discover();
        }
        if !self.chat.discover_note.is_empty() {
            ui.label(&self.chat.discover_note);
        }
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            for model in self.chat.discovered.clone() {
                if ui
                    .selectable_label(self.chat.model == model, &model)
                    .clicked()
                {
                    picked = Some(model);
                }
            }
        });
        if let Some(model) = picked {
            self.chat.model = model;
            self.chat.save();
        }
        ui.label(tla!("Model"));
        ui.text_edit_singleline(&mut self.chat.model);
        ui.label(tla!("Extra instructions"));
        ui.text_edit_multiline(&mut self.chat.user_extra);
        ui.checkbox(&mut self.chat.tools_on, "Tools on");
        ui.checkbox(&mut self.chat.save_transcripts, tla!("Save transcripts"));
        if ui.button(tla!("Save")).clicked() {
            self.chat.save();
        }
        if ui.button(tla!("Test connection")).clicked() {
            self.chat.input = "Reply with the single word pong.".into();
            self.chat_send();
            self.chat.open = true;
        }
        ui.add_space(8.0);
        widgets::section(ui, "Agentic DE coop", None);
        ui.label(tla!(
            "Cursor, Claude, and Antigravity call the same tools over stdio."
        ));
        ui.label(tla!("devcraft-mcp --mcp"));
        ui.label(".\\start.ps1 -Mcp");
        ui.label(".\\start.ps1 -Smoke");
    }

    fn handle_chat_turn(&mut self) {
        let Some(result) = self.chat.poll() else {
            return;
        };
        match result {
            Err(err) => self.chat.error = Some(err),
            Ok(turn) => {
                if !turn.content.is_empty() {
                    self.chat.messages.push(chat_dock::ChatMessage {
                        role: "assistant".into(),
                        content: turn.content,
                    });
                }
                if let Some(call) = turn.calls.into_iter().next() {
                    if self.chat.rounds >= 6 {
                        self.chat.error = Some("Stopped after 6 tool rounds.".into());
                        return;
                    }
                    if chat_dock::is_read_only(&call.name) {
                        self.run_chat_tool(call);
                    } else {
                        self.chat.pending = Some(call);
                    }
                }
            }
        }
    }

    fn chat_send(&mut self) {
        let text = self.chat.input.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.chat.input.clear();
        self.chat.rounds = 0;
        self.chat.pending = None;
        self.chat.messages.push(chat_dock::ChatMessage {
            role: "user".into(),
            content: text,
        });
        let status = self
            .pit
            .call("devcraft_status", &json!({}))
            .map(|value| value.to_string())
            .unwrap_or_default();
        let selection = self
            .selected
            .clone()
            .unwrap_or_else(|| "nothing selected".into());
        self.chat
            .refresh_prompt(self.version(), &status, &selection);
        self.chat.kick_turn();
    }

    fn chat_allow(&mut self) {
        let Some(call) = self.chat.pending.take() else {
            return;
        };
        self.run_chat_tool(call);
    }

    fn run_chat_tool(&mut self, call: chat_dock::PendingCall) {
        self.chat.rounds += 1;
        let result = match self.call(&call.name, &call.arguments) {
            Ok(value) => value.to_string(),
            Err(err) => err,
        };
        self.chat.messages.push(chat_dock::ChatMessage {
            role: "tool".into(),
            content: format!("{} {}", call.name, result),
        });
        self.chat.kick_turn();
    }

    fn card_visible(&self, card: &CardView, search: &str) -> bool {
        let holder = card.holder.clone().unwrap_or_default();
        if !app::search_hit(search, &[&card.title, &card.detail, &card.key, &holder]) {
            return false;
        }
        let Some(want) = &self.holder_filter else {
            return true;
        };
        if card.holder.as_deref() == Some(want.as_str()) {
            return true;
        }
        if let Some((parent, _)) = card.id.split_once('#') {
            return self.pit.repos().iter().any(|repo| {
                repo.id == parent && repo.claimed_by.as_deref() == Some(want.as_str())
            });
        }
        false
    }

    fn ensure_ops_view(&mut self) {
        if !self.pit.ops().ready && self.ops_rx.is_none() {
            let _ = self.kick_ops();
        }
    }

    fn view_tasks(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Tasks",
            "Scheduled fleet jobs and the report each one writes.",
            f,
        );
        self.ensure_ops_view();
        if ui.button(tla!("Read again")).clicked() {
            f.run("Tasks", "devcraft_tasks", json!({}));
        }
        let snap = self.pit.ops().clone();
        if !snap.ready {
            widgets::empty_state(
                ui,
                "Reading tasks",
                &tla!("The scheduler query is running."),
            );
            return;
        }
        if !snap.note.is_empty() {
            ui.label(&snap.note);
        }
        let cols = [
            Col::new(tla!("Task"), 1.3),
            Col::new("State", 0.6),
            Col::new("Last", 0.9),
            Col::new("Result", 0.5),
            Col::new("Report", 0.5),
        ];
        let rows: Vec<(String, Vec<Cell>)> = snap
            .tasks
            .iter()
            .filter(|row| app::search_hit(&f.search, &[&row.name, &row.summary, &row.schedule]))
            .map(|row| {
                let tone = match row.result.as_str() {
                    "ok" => Tone::Ok,
                    "failed" => Tone::Danger,
                    _ => Tone::Neutral,
                };
                (
                    row.id.clone(),
                    vec![
                        Cell::Strong(row.name.clone()),
                        Cell::Text(row.state.clone()),
                        Cell::Weak(row.last_run.clone()),
                        Cell::Pill(row.result.clone(), tone),
                        Cell::Text(if row.report_present { "yes" } else { "no" }.into()),
                    ],
                )
            })
            .collect();
        self.show_table(ui, "tasks", &cols, &rows);
    }

    fn view_logs(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Logs",
            "Fleet gate, sync, NSSM, and MCP logs from Cursor, Claude, Codex, and OpenCode.",
            f,
        );
        self.ensure_ops_view();
        if ui.button(tla!("Read again")).clicked() {
            f.run("Logs", "devcraft_logs", json!({}));
        }
        let snap = self.pit.ops().clone();
        if !snap.ready {
            widgets::empty_state(
                ui,
                "Reading logs",
                &tla!("The file list is still being built."),
            );
            return;
        }
        let cols = [
            Col::new("Source", 0.7),
            Col::new("Bytes", 0.4),
            Col::new("Path", 2.2),
        ];
        let rows: Vec<(String, Vec<Cell>)> = snap
            .logs
            .iter()
            .filter(|file| app::search_hit(&f.search, &[&file.source, &file.path]))
            .map(|file| {
                (
                    file.id.clone(),
                    vec![
                        Cell::Text(file.source.clone()),
                        Cell::Mono(file.bytes.to_string()),
                        Cell::Weak(file.path.clone()),
                    ],
                )
            })
            .collect();
        if rows.is_empty() {
            widgets::empty_state(
                ui,
                "No logs",
                &tla!("None of the known log folders had a file."),
            );
            return;
        }
        self.show_table(ui, "logs", &cols, &rows);
    }

    fn view_telemetry(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        self.header(
            ui,
            "Telemetry",
            "The unified monitoring stack on ports 12000-12008.",
            f,
        );
        let palette = self.skin.palette();
        if let Some(rules) = self.health.ui(ui, &palette) {
            f.run(
                "Drive rule saved",
                "devcraft_setup_set",
                json!({ "health_drives": rules }),
            );
        }
        self.ensure_ops_view();
        if ui.button(tla!("Probe again")).clicked() {
            f.run("Telemetry", "devcraft_telemetry", json!({}));
        }
        let snap = self.pit.ops().clone();
        if !snap.ready {
            widgets::empty_state(ui, "Probing", &tla!("Checking which ports answer."));
            return;
        }
        let up = snap.telemetry.iter().filter(|row| row.listening).count();
        widgets::kpi_row(
            ui,
            &[
                Kpi::new("Up", up.to_string()),
                Kpi::new("Down", (snap.telemetry.len() - up).to_string()),
            ],
        );
        let cols = [
            Col::new("Service", 1.0),
            Col::new("Port", 0.4),
            Col::new("Role", 1.0),
            Col::new("State", 0.5),
        ];
        let rows: Vec<(String, Vec<Cell>)> = snap
            .telemetry
            .iter()
            .map(|row| {
                (
                    row.id.clone(),
                    vec![
                        Cell::Strong(row.name.clone()),
                        Cell::Mono(row.port.to_string()),
                        Cell::Text(row.role.clone()),
                        Cell::Pill(
                            if row.listening { "up" } else { "down" }.into(),
                            if row.listening { Tone::Ok } else { Tone::Warn },
                        ),
                    ],
                )
            })
            .collect();
        self.show_table(ui, "telemetry", &cols, &rows);
    }

    fn detail_ops(&mut self, ui: &mut egui::Ui, f: &mut Frame, id: &str) -> bool {
        let snap = self.pit.ops().clone();
        if let Some(name) = id.strip_prefix("task:") {
            let Some(row) = snap.tasks.iter().find(|row| row.name == name).cloned() else {
                return false;
            };
            ui.heading(&row.name);
            ui.label(&row.summary);
            ui.label(format!(
                "{}  last {}  next {}",
                row.schedule, row.last_run, row.next_run
            ));
            if row.report_present {
                let shown = devcraft_core::ops::show_file(std::path::Path::new(&row.report_path));
                ui.label(&row.report_path);
                if ui.button(tla!("Open report")).clicked() {
                    f.run(
                        "Opened",
                        "devcraft_reveal",
                        json!({ "path": row.report_path }),
                    );
                }
                if !shown.findings.is_empty() {
                    widgets::section(ui, "Findings", Some(shown.findings.len()));
                }
                ui.label(shown.excerpt);
            } else {
                ui.label(tla!("This task does not write a report file."));
            }
            return true;
        }
        if let Some(rest) = id.strip_prefix("log:") {
            let index = rest.parse::<usize>().unwrap_or(usize::MAX);
            let Some(file) = snap.logs.get(index).cloned() else {
                return false;
            };
            ui.heading(&file.source);
            ui.label(&file.path);
            let shown = devcraft_core::ops::show_file(std::path::Path::new(&file.path));
            if ui.button(tla!("Scan")).clicked() {
                f.run("Scan", "devcraft_analyze", json!({ "id": id }));
            }
            if !shown.findings.is_empty() {
                widgets::section(ui, "Findings", Some(shown.findings.len()));
            }
            ui.label(shown.excerpt);
            return true;
        }
        if let Some(port) = id.strip_prefix("tele:") {
            let Some(row) = snap
                .telemetry
                .iter()
                .find(|row| row.port.to_string() == port)
                .cloned()
            else {
                return false;
            };
            ui.heading(&row.name);
            ui.label(format!("{}  {}", row.role, row.url));
            ui.label(if row.listening {
                "listening"
            } else {
                "not answering"
            });
            if ui.button(tla!("Open")).clicked() {
                f.run("Opened", "devcraft_reveal", json!({ "path": row.url }));
            }
            return true;
        }
        false
    }

    fn detail_body(&mut self, ui: &mut egui::Ui, f: &mut Frame) -> bool {
        let Some(id) = self.selected.clone() else {
            return false;
        };
        if id.starts_with("task:") || id.starts_with("log:") || id.starts_with("tele:") {
            return self.detail_ops(ui, f, &id);
        }
        if let Some(line) = self.gh_line(&id) {
            ui.heading(if line.title.is_empty() {
                line.repo.clone()
            } else {
                line.title.clone()
            });
            ui.label(format!("{}  {}  #{}", line.repo, line.kind, line.number));
            if !line.url.is_empty() && ui.button(tla!("Open on GitHub")).clicked() {
                f.run("Opened", "devcraft_reveal", json!({ "path": line.url }));
            }
            if id.starts_with("gh:") && ui.button(tla!("Snooze 24 hours")).clicked() {
                f.run(
                    "Snoozed",
                    "devcraft_move",
                    json!({ "card": id, "to": "inbox" }),
                );
            }
            return true;
        }
        if let Some(repo) = id
            .strip_prefix("dirty:")
            .or_else(|| id.strip_prefix("drift:"))
        {
            ui.heading(repo);
            ui.label(tla!(
                "From the morning digest. Refresh reads the checkout itself."
            ));
            self.ide_row(ui, repo, f);
            return true;
        }
        if let Some((parent, name)) = id.split_once('#') {
            ui.heading(name);
            let branch = self
                .pit
                .repos()
                .iter()
                .find(|repo| repo.id == parent)
                .and_then(|repo| repo.worktrees.iter().find(|tree| tree.name == name))
                .map(|tree| tree.branch.clone())
                .unwrap_or_default();
            ui.label(format!("Worktree of {parent} on {branch}"));
            ui.label(tla!("It follows the checkout. A drag is refused."));
            return true;
        }
        let Some(facts) = self.pit.repos().iter().find(|r| r.id == id).cloned() else {
            if let Some(report) = self.pit.reports().iter().find(|r| r.id == id).cloned() {
                ui.heading(&report.title);
                ui.label(&report.path);
                return true;
            }
            if let Some(craft) = self.pit.crafts().iter().find(|c| c.name == id).cloned() {
                let name = craft.name.clone();
                ui.heading(&name);
                if craft.tagline.is_empty() {
                    ui.label(
                        RichText::new(format!("v{} - {}", craft.version, craft.path))
                            .small()
                            .weak(),
                    );
                } else {
                    ui.label(&craft.tagline);
                    ui.label(
                        RichText::new(format!("v{} - {}", craft.version, craft.path))
                            .small()
                            .weak(),
                    );
                }
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if widgets::primary(ui, "Start app")
                        .on_hover_text("Launch with its own start.ps1 (default path). Refuses a second window when the running build is already current.")
                        .clicked()
                    {
                        f.run(
                            "Starting",
                            "devcraft_craft_start",
                            json!({ "repo": name.clone() }),
                        );
                    }
                    if ui
                        .button("Run smoke check")
                        .on_hover_text("Headless health check: builds, then runs start.ps1 -Smoke on a throwaway DB. No window.")
                        .clicked()
                    {
                        f.run(
                            "Smoke",
                            "devcraft_craft_smoke",
                            json!({ "repo": name.clone() }),
                        );
                    }
                    if ui.button(tla!("Reveal folder")).clicked() {
                        f.run(
                            "Revealed",
                            "devcraft_reveal_repo",
                            json!({ "repo": name.clone() }),
                        );
                    }
                    if ui.button(tla!("Open workflows")).clicked() {
                        f.goto(V_WORKFLOWS);
                    }
                });
                self.ide_row(ui, &name, f);
                if let Some(note) = self.smoke_notes.get(&name) {
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("Last smoke check: {note}")).small());
                }
                ui.add_space(4.0);
                ui.label(RichText::new(tla!("Stats")).strong());
                self.kick_craft_stats(&name);
                match &self.craft_stats {
                    Some((cached, value)) if cached == &name => {
                        Self::craft_stats_view(ui, value);
                    }
                    _ => {
                        ui.label(RichText::new(tla!("Reading stats...")).small().weak());
                    }
                }
                return true;
            }
            return false;
        };
        ui.heading(&facts.name);
        ui.label(format!("{}  |  {}", facts.branch, board::column(&facts)));
        if facts.handover_next.is_empty() {
            ui.label(tla!("No next step in HANDOVER.md."));
        } else {
            ui.label(&facts.handover_next);
        }
        if let Some(reason) = board::block_reason(&facts) {
            ui.label(reason);
        }
        self.ide_row(ui, &facts.id, f);
        if self.task_repo.as_deref() != Some(facts.id.as_str()) {
            self.task_edit = facts.task_key.clone().unwrap_or_default();
            self.task_repo = Some(facts.id.clone());
        }
        ui.label(tla!("TaskCraft key"));
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut self.task_edit);
            if ui.button(tla!("Set key")).clicked() {
                f.run(
                    "Key set",
                    "devcraft_task",
                    json!({ "repo": facts.id, "key": self.task_edit }),
                );
            }
        });
        ui.label(tla!("A key such as BC-12. This does not create an issue."));
        if ui.button(tla!("Release")).clicked() {
            f.run("Released", "devcraft_release", json!({ "repo": facts.id }));
        }
        if ui.button(tla!("Pin")).clicked() {
            f.run("Pin", "devcraft_pin", json!({ "repo": facts.id }));
        }
        true
    }

    fn detail_upstream(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(id) = self.selected.clone() else {
            return false;
        };
        let Some(row) = self
            .pit
            .upstream()
            .iter()
            .find(|row| row.name == id)
            .cloned()
        else {
            return false;
        };
        ui.heading(&row.name);
        ui.label(format!("{}   {}   {}", row.head, row.date, row.subject));
        if !row.tag.is_empty() {
            ui.label(format!("Latest tag   {}", row.tag));
        }
        if row.delta.is_empty() {
            ui.label(tla!(
                "No tree change against the checkout from 24 hours ago."
            ));
        } else {
            ui.label(format!("Since 24 hours ago   {}", row.delta));
        }
        ui.add_space(6.0);
        ui.label(tla!("Commits in the last 24 hours"));
        if row.subjects.is_empty() {
            ui.label(tla!("None."));
        }
        for subject in &row.subjects {
            ui.label(format!("- {subject}"));
        }
        ui.add_space(6.0);
        ui.label(tla!("Changelog"));
        if row.changelog.is_empty() {
            ui.label(tla!("No CHANGELOG.md in this clone."));
        }
        for line in row.changelog.lines() {
            ui.label(line);
        }
        true
    }

    fn gh_line(&self, id: &str) -> Option<GhLine> {
        let (kind, rest) = id.split_once(':')?;
        let idx: usize = rest.parse().ok()?;
        let digest = self.pit.digest();
        let list = match kind {
            "gh" | "reply" => &digest.needs_reply,
            "stalepr" => &digest.stale_prs,
            "staleissue" => &digest.stale_issues,
            "qa" => &digest.unanswered,
            _ => return None,
        };
        list.get(idx).cloned()
    }

    fn ide_row(&mut self, ui: &mut egui::Ui, repo: &str, f: &mut Frame) {
        ui.horizontal(|ui| {
            for ide in ["cursor", "opencode", "agy", "claude"] {
                if ui.button(format!("Open {ide}")).clicked() {
                    f.run(
                        "Opened",
                        "devcraft_open",
                        json!({ "repo": repo, "ide": ide }),
                    );
                    f.run(
                        "Claimed",
                        "devcraft_claim",
                        json!({ "repo": repo, "holder": ide }),
                    );
                }
            }
        });
    }

    /// Render one cached `devcraft_craft_stats` value in the detail drawer.
    fn craft_stats_view(ui: &mut egui::Ui, value: &Value) {
        if let Some(err) = value.get("error").and_then(Value::as_str) {
            ui.label(RichText::new(err).small());
            return;
        }
        let exe_line = |label: &str, exe: Option<&Value>| -> String {
            match exe {
                Some(v) if v.get("exists").and_then(Value::as_bool).unwrap_or(false) => {
                    let file = v.get("file").and_then(Value::as_str).unwrap_or("app.exe");
                    let size = v.get("size_bytes").and_then(Value::as_u64).unwrap_or(0);
                    let age = v
                        .get("modified_age_hours")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    format!("{label}: {file}, {} ({}h old)", fit_bytes(size), age)
                }
                _ => format!("{label}: not built"),
            }
        };
        ui.label(
            RichText::new(exe_line("release", value.get("release_exe")))
                .small()
                .monospace(),
        );
        ui.label(
            RichText::new(exe_line("debug", value.get("debug_exe")))
                .small()
                .monospace(),
        );
        let branch = value
            .get("git")
            .and_then(|g| g.get("branch"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let dirty = value
            .get("git")
            .and_then(|g| g.get("dirty_files"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let last_hash = value
            .get("git")
            .and_then(|g| g.get("last_hash"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let last_date = value
            .get("git")
            .and_then(|g| g.get("last_date"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let last_subject = value
            .get("git")
            .and_then(|g| g.get("last_subject"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let git_line = if last_hash.is_empty() {
            format!(
                "git: {} - {} dirty",
                if branch.is_empty() {
                    "(no branch)"
                } else {
                    branch
                },
                dirty
            )
        } else {
            format!("git: {branch} - {dirty} dirty - {last_hash} {last_date} {last_subject}")
        };
        ui.label(RichText::new(git_line).small());
        let next = value
            .get("handover_next")
            .and_then(Value::as_str)
            .unwrap_or("");
        if next.is_empty() {
            ui.label(RichText::new("handover: no next step in HANDOVER.md.").small());
        } else {
            ui.label(RichText::new(format!("next: {next}")).small());
        }
        let doc = |key: &str| -> &'static str {
            if value
                .get("docs")
                .and_then(|d| d.get(key))
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                "yes"
            } else {
                "no"
            }
        };
        ui.label(
            RichText::new(format!(
                "docs: README {} / CHANGELOG {} / PRD {} / AGENTS {}",
                doc("readme"),
                doc("changelog"),
                doc("prd"),
                doc("agents"),
            ))
            .small()
            .weak(),
        );
    }
}

fn changelog_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| line.starts_with('-') || line.starts_with('*'))
        .map(|line| line.trim_start_matches(['-', '*']).trim().to_string())
        .filter(|line| !line.is_empty())
        .unwrap_or_else(|| {
            text.lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .unwrap_or("")
                .to_string()
        })
}

fn opt_f(n: Option<u32>) -> f32 {
    n.unwrap_or(0) as f32
}

/// Where the base colour of a pace bar ends and the "over pace" colour starts:
/// the fill up to the marker is on pace, whatever lies past it is ahead of an
/// even burn. Without a marker the whole fill is the base colour.
fn pace_split(pct: f64, marker: Option<f64>) -> (f64, f64) {
    let end = pct.clamp(0.0, 100.0);
    let base = marker.map_or(end, |at| end.min(at.clamp(0.0, 100.0)));
    (base, end)
}

/// One labelled bar of the Claude week card. `marker` draws a tick at that
/// percentage (where an even burn would be). The fill is `fill` up to the
/// marker and `over` beyond it, so overspending shows as a second colour.
fn pace_bar(
    ui: &mut egui::Ui,
    palette: &skins::SkinPalette,
    label: &str,
    pct: f64,
    marker: Option<f64>,
    fill: egui::Color32,
    over: egui::Color32,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .size(12.0)
                .color(palette.text_secondary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{}%", pct.round() as i64))
                    .size(13.0)
                    .strong()
                    .monospace()
                    .color(palette.text_primary),
            );
        });
    });
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 16.0), egui::Sense::hover());
    let track = rect.shrink2(egui::vec2(0.0, 3.0));
    let painter = ui.painter();
    // The track follows the text colour, so it reads on light and dark skins
    // alike (the card border is nearly invisible on several of them).
    let radius = egui::CornerRadius::same(4);
    painter.rect_filled(track, radius, palette.text_secondary.gamma_multiply(0.22));
    painter.rect_stroke(
        track,
        radius,
        egui::Stroke::new(1.0, palette.text_secondary.gamma_multiply(0.5)),
        egui::StrokeKind::Inside,
    );
    let (base_end, end) = pace_split(pct, marker);
    let x_at = |at: f64| track.left() + track.width() * (at / 100.0) as f32;
    if end > 0.0 {
        let base = egui::Rect::from_min_max(track.min, egui::pos2(x_at(base_end), track.bottom()));
        painter.rect_filled(base, radius, fill);
        if end > base_end {
            let beyond = egui::Rect::from_min_max(
                egui::pos2(x_at(base_end), track.top()),
                egui::pos2(x_at(end), track.bottom()),
            );
            painter.rect_filled(beyond, radius, over);
        }
    }
    if let Some(at) = marker {
        let x = x_at(at.clamp(0.0, 100.0));
        let line = |width: f32, color: egui::Color32| {
            painter.line_segment(
                [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                egui::Stroke::new(width, color),
            );
        };
        // A halo in the card colour keeps the tick visible over any fill.
        line(4.0, palette.card_fill);
        line(2.0, palette.text_primary);
    }
    ui.add_space(2.0);
}

/// A background pull of the Claude limits (`devcraft_core::usage_pull`) and
/// what the last one said. The pull runs curl, so it stays off the UI thread.
#[derive(Default)]
pub(crate) struct ClaudePull {
    rx: Option<Receiver<Result<(), String>>>,
    /// Why the last pull failed; `None` after a good one.
    note: Option<String>,
    last_auto: Option<std::time::Instant>,
    /// The egui pass in which the card was last drawn.
    last_seen_pass: Option<u64>,
}

impl ClaudePull {
    /// Opening the page again within this time does not pull again.
    const AUTO_GAP: std::time::Duration = std::time::Duration::from_secs(60);
    /// More passes than this without the card means the page was closed.
    const PASS_GAP: u64 = 4;

    pub(crate) fn busy(&self) -> bool {
        self.rx.is_some()
    }

    pub(crate) fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// Start a pull unless one is running.
    pub(crate) fn start(&mut self, root: &std::path::Path) {
        if self.rx.is_some() {
            return;
        }
        let root = root.to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = devcraft_core::usage_pull::pull_now(&root)
                .map(|_| ())
                .map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
        self.rx = Some(rx);
    }

    /// Call in every pass that draws the card. Pulls when the page has just
    /// been opened. Tests and `DEVCRAFT_NO_USAGE_PULL` never pull on their own.
    pub(crate) fn opened(&mut self, pass: u64, root: &std::path::Path) {
        let fresh = self
            .last_seen_pass
            .is_none_or(|seen| pass.saturating_sub(seen) > Self::PASS_GAP);
        self.last_seen_pass = Some(pass);
        if !fresh || cfg!(test) || std::env::var_os("DEVCRAFT_NO_USAGE_PULL").is_some() {
            return;
        }
        if self
            .last_auto
            .is_none_or(|at| at.elapsed() >= Self::AUTO_GAP)
        {
            self.last_auto = Some(std::time::Instant::now());
            self.start(root);
        }
    }

    /// Collect a finished pull. True when one finished in this pass.
    pub(crate) fn poll(&mut self) -> bool {
        let Some(rx) = &self.rx else {
            return false;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.note = result.err();
                self.rx = None;
                true
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.note = Some("The usage pull stopped without an answer.".to_string());
                self.rx = None;
                true
            }
        }
    }
}

/// Today's "Claude week" card: how far through the week, how much of the
/// weekly limit is used, and whether that is ahead of an even burn. Sets
/// `refresh` when the person asks for a fresh pull from Anthropic. `busy`
/// shows a pull in flight; `pull_note` is why the last pull failed.
fn claude_week_card(
    ui: &mut egui::Ui,
    palette: &skins::SkinPalette,
    pace: &devcraft_core::usage::Pace,
    offset: chrono::FixedOffset,
    busy: bool,
    pull_note: Option<&str>,
    with_sessions: bool,
) -> ClaudeCardClicks {
    use devcraft_core::usage::{format_remaining, verdict_text, Verdict};
    let mut clicks = ClaudeCardClicks::default();
    let tone = match pace.verdict {
        Verdict::Out => palette.accent_b,
        Verdict::Hot => palette.accent_warn,
        Verdict::OnPace | Verdict::Cool => palette.accent_ok,
        Verdict::TimeOnly => palette.text_secondary,
    };
    let reset_local = pace.reset_at.with_timezone(&offset);
    skins::skin_card(ui, palette, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            skins::status_led(ui, tone);
            ui.label(
                RichText::new(tla!("Claude week"))
                    .strong()
                    .color(palette.text_primary),
            );
            ui.separator();
            // An old reading is a lower bound, so its verdict is dated.
            let verdict = match pace.age_minutes {
                Some(age) if pace.stale => format!(
                    "{} as of {} ago",
                    verdict_text(pace),
                    format_remaining(age * 60)
                ),
                _ => verdict_text(pace),
            };
            ui.label(RichText::new(verdict).strong().color(tone));
            ui.separator();
            ui.label(
                RichText::new(format!(
                    "resets {} in {}",
                    reset_local.format("%a %H:%M"),
                    format_remaining(pace.remaining_secs)
                ))
                .color(palette.text_secondary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if with_sessions && ui.button(tla!("Sessions")).clicked() {
                    clicks.sessions = true;
                }
                if ui
                    .add_enabled(!busy, egui::Button::new(tla!("Refresh")).small())
                    .on_hover_text("Ask Anthropic for the limits now")
                    .clicked()
                {
                    clicks.refresh = true;
                }
                if busy {
                    ui.spinner();
                }
            });
        });
        ui.add_space(4.0);
        pace_bar(
            ui,
            palette,
            "Week elapsed",
            pace.elapsed_pct,
            None,
            palette.accent_a,
            palette.accent_a,
        );
        if let Some(used) = pace.used_pct {
            let label = if pace.stale {
                "Limit used (at least)"
            } else {
                "Limit used"
            };
            // On pace is green; what runs ahead of an even burn takes the
            // verdict's colour (amber when hot, red when out).
            let over = match pace.verdict {
                Verdict::Out => palette.accent_b,
                Verdict::Hot => palette.accent_warn,
                Verdict::OnPace | Verdict::Cool | Verdict::TimeOnly => palette.accent_ok,
            };
            pace_bar(
                ui,
                palette,
                label,
                used,
                Some(pace.elapsed_pct),
                palette.accent_ok,
                over,
            );
        }
        ui.label(
            RichText::new(claude_week_note(pace, offset))
                .size(11.5)
                .color(palette.text_secondary),
        );
        if let Some(note) = pull_note {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("Pull failed: {note}"))
                        .size(11.5)
                        .color(palette.accent_warn),
                )
                .wrap(),
            );
        }
    });
    clicks
}

/// What a click on the Claude week card asked for.
#[derive(Default)]
struct ClaudeCardClicks {
    /// Pull the limits from Anthropic now.
    refresh: bool,
    /// Jump to the Claude tab of the Agents page.
    sessions: bool,
}

/// What the status bar shows, as plain numbers; `status_text` makes the line.
struct StatusFacts {
    checkouts: usize,
    /// Checkouts with uncommitted changes.
    dirty: usize,
    /// Checkouts with commits that are not pushed.
    ahead: usize,
    claims: usize,
    /// Repos with a failed CI run; `None` until the watchlist has been read.
    ci_red: Option<usize>,
    /// Percent of the weekly limit used, percent of the week gone, and the verdict.
    claude: Option<(f64, f64, devcraft_core::usage::Verdict)>,
    /// When the digest was written, already formatted; empty when unknown.
    digest: String,
    auto_mins: u64,
}

/// The status line: what needs attention first, housekeeping last.
fn status_text(s: &StatusFacts) -> String {
    use devcraft_core::usage::Verdict;
    let mut parts = vec![format!("{} checkouts", s.checkouts)];
    parts.push(if s.dirty > 0 {
        format!("{} dirty", s.dirty)
    } else {
        "all clean".to_string()
    });
    if s.ahead > 0 {
        parts.push(format!("{} unpushed", s.ahead));
    }
    match s.ci_red {
        Some(0) => parts.push("CI green".to_string()),
        Some(n) => parts.push(format!("CI {n} red")),
        None => {}
    }
    if let Some((used, elapsed, verdict)) = s.claude {
        let note = match verdict {
            Verdict::Hot => " hot",
            Verdict::OnPace => " on pace",
            Verdict::Cool => " cool",
            Verdict::Out => " limit reached",
            Verdict::TimeOnly => "",
        };
        parts.push(format!("Claude {used:.0}% used, week {elapsed:.0}%{note}"));
    }
    if s.claims > 0 {
        parts.push(format!("{} claimed", s.claims));
    }
    if !s.digest.is_empty() {
        parts.push(format!("digest {}", s.digest));
    }
    parts.push(if s.auto_mins > 0 {
        format!("auto {}m", s.auto_mins)
    } else {
        "manual refresh".to_string()
    });
    parts.join(" | ")
}

/// "08:12" for a digest written today, "13.12. 08:12" for an older one, empty
/// when the stamp does not parse.
fn digest_stamp(generated: &str, now: chrono::DateTime<chrono::Local>) -> String {
    let Ok(at) = chrono::DateTime::parse_from_rfc3339(generated.trim()) else {
        return String::new();
    };
    let at = at.with_timezone(&chrono::Local);
    if at.date_naive() == now.date_naive() {
        at.format("%H:%M").to_string()
    } else {
        at.format("%d.%m. %H:%M").to_string()
    }
}
/// The small print under the Claude week bars.
fn claude_week_note(pace: &devcraft_core::usage::Pace, offset: chrono::FixedOffset) -> String {
    use devcraft_core::usage::format_remaining;
    let Some(age) = pace.age_minutes else {
        let end = if pace.from_feed {
            ""
        } else {
            " Week end assumed Saturday 10:00."
        };
        return format!(
            "No usage reading for this week yet. Refresh asks Anthropic for it; that needs a Claude Code sign-in on this machine.{end}"
        );
    };
    let mut parts = Vec::new();
    if let Some(per_day) = pace.per_day_left_pct.filter(|left| *left > 0.0) {
        if pace.remaining_secs >= 86_400 {
            parts.push(format!("{per_day:.1}% per day left"));
        } else {
            parts.push(format!("{per_day:.0}% left until the reset"));
        }
    }
    if let Some(at) = pace.runs_out_at {
        parts.push(format!(
            "runs out {} at this rate",
            at.with_timezone(&offset).format("%a %H:%M")
        ));
    }
    if let Some(five) = pace.five_hour_pct {
        parts.push(format!("5-hour window {}%", five.round() as i64));
    }
    parts.push(if age < 1 {
        "reading just now".to_string()
    } else {
        format!("reading {} old", format_remaining(age * 60))
    });
    parts.join(" | ")
}

fn bars(ui: &mut egui::Ui, rows: &[(&str, f32, Tone)]) {
    let max = rows.iter().fold(1.0_f32, |hi, row| hi.max(row.1)).max(1.0);
    for (label, value, tone) in rows {
        ui.horizontal(|ui| {
            ui.set_min_width(ui.available_width().min(168.0));
            ui.label(*label);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(format!("{}", *value as u32));
            });
        });
        widgets::meter(ui, *value / max, ui.available_width(), *tone);
        ui.add_space(3.0);
    }
}

fn age_bars(ui: &mut egui::Ui, repos: &[Facts]) {
    let bands = board::age_bands(repos);
    let rows = [
        ("Under a day", bands[0] as f32, Tone::Ok),
        ("1 to 7 days", bands[1] as f32, Tone::Info),
        ("8 to 30 days", bands[2] as f32, Tone::Warn),
        ("31 to 60 days", bands[3] as f32, Tone::Danger),
        ("Older", bands[4] as f32, Tone::Neutral),
    ];
    bars(ui, &rows);
}

fn holder_bars(ui: &mut egui::Ui, repos: &[Facts]) {
    let counts = board::holder_counts(repos);
    let rows = [
        ("Cursor", counts[0] as f32, Tone::Accent),
        ("OpenCode", counts[1] as f32, Tone::Info),
        ("Antigravity", counts[2] as f32, Tone::Warn),
        ("Claude", counts[3] as f32, Tone::Ok),
    ];
    bars(ui, &rows);
}

fn activity_bars(ui: &mut egui::Ui, repos: &[Facts]) {
    let days = board::activity(repos);
    let mut labels = Vec::new();
    for index in 0..14 {
        let label = if index == 13 {
            "today".to_string()
        } else {
            format!("{}d", 13 - index)
        };
        labels.push(label);
    }
    let rows: Vec<(&str, f32, Tone)> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| (label.as_str(), days[index] as f32, Tone::Accent))
        .collect();
    bars(ui, &rows);
}

fn column_chart(
    ui: &mut egui::Ui,
    repos: &[Facts],
    selected: Option<&str>,
) -> Option<&'static str> {
    let names = [
        (board::READY, "Ready", Tone::Info),
        (board::ACTIVE, "Active", Tone::Accent),
        (board::REVIEW, "Review", Tone::Warn),
        (board::BLOCKED, "Blocked", Tone::Danger),
        (board::DONE, "Done today", Tone::Ok),
        (board::QUIET, "Quiet", Tone::Neutral),
    ];
    let counts: Vec<u32> = names
        .iter()
        .map(|(id, _, _)| {
            repos
                .iter()
                .filter(|repo| board::column(repo) == *id)
                .count() as u32
        })
        .collect();
    let max = counts.iter().copied().max().unwrap_or(1).max(1) as f32;
    let tokens = craft_biz_ui::theme::current(ui.ctx());
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 96.0), egui::Sense::hover());
    let gap = 8.0;
    let slot = ((rect.width() - gap * (names.len() as f32 - 1.0)) / names.len() as f32).max(48.0);
    let mut chosen = None;
    for (index, (id, label, tone)) in names.iter().enumerate() {
        let x = rect.left() + index as f32 * (slot + gap);
        let hit =
            egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(slot, rect.height()));
        let response = ui.interact(
            hit,
            ui.scope_id().with(("board-column", *id)),
            egui::Sense::click(),
        );
        let count = counts[index];
        let bar_h = (count as f32 / max) * 52.0;
        let bar = egui::Rect::from_min_size(
            egui::pos2(x, rect.bottom() - 22.0 - bar_h.max(2.0)),
            egui::vec2(slot, bar_h.max(2.0)),
        );
        let color = craft_biz_ui::theme::tone_solid(*tone, tokens.dark);
        ui.painter().rect_filled(
            bar,
            egui::CornerRadius::same(6),
            if selected == Some(*id) {
                color
            } else {
                color.gamma_multiply(0.72)
            },
        );
        if selected == Some(*id) || response.hovered() {
            ui.painter().rect_stroke(
                hit,
                egui::CornerRadius::same(8),
                egui::Stroke::new(1.5, color),
                egui::StrokeKind::Inside,
            );
        }
        ui.painter().text(
            egui::pos2(x + 4.0, rect.bottom() - 2.0),
            egui::Align2::LEFT_BOTTOM,
            format!("{label}  {count}"),
            egui::FontId::proportional(12.0),
            tokens.text,
        );
        if response.clicked() {
            chosen = Some(*id);
        }
        let _ = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    chosen
}

fn cards_for_column(repos: &[Facts], column: &str, ci_failed: &[String]) -> Vec<CardView> {
    let mut cards = Vec::new();
    for facts in repos {
        if board::column(facts) != column {
            continue;
        }
        let detail = if facts.handover_next.is_empty() {
            facts.branch.clone()
        } else {
            let mut text = facts.handover_next.clone();
            if text.len() > 90 {
                text.truncate(90);
            }
            text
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
            ci_failed: ci_failed.iter().any(|r| r == &facts.id),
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
    cards
}

fn column_bars(ui: &mut egui::Ui, repos: &[Facts]) {
    let names = [
        (board::READY, "Ready", Tone::Info),
        (board::ACTIVE, "Active", Tone::Accent),
        (board::REVIEW, "Review", Tone::Warn),
        (board::BLOCKED, "Blocked", Tone::Danger),
        (board::DONE, "Done today", Tone::Ok),
        (board::QUIET, "Quiet", Tone::Neutral),
    ];
    let rows: Vec<(&str, f32, Tone)> = names
        .iter()
        .map(|(id, label, tone)| {
            let n = repos
                .iter()
                .filter(|repo| board::column(repo) == *id)
                .count();
            (*label, n as f32, *tone)
        })
        .collect();
    bars(ui, &rows);
}

fn scan_thread(jobs: Vec<ScanJob>, tx: mpsc::Sender<Live>) {
    let now = SystemTime::now();
    for job in jobs {
        let facts = Cockpit::inspect(&job, now);
        if tx.send(Live::Repo(Box::new(facts))).is_err() {
            return;
        }
    }
    let _ = tx.send(Live::Done);
}

const GUIDE: &str = "\
DevCraft is the fleet cockpit.

The menu bar is File, Edit, View, Fleet, Window, Help.
View and Fleet both open the twenty-three pages. Help holds the command palette, shortcuts, these docs, licenses, and About.
Graphs draws commit weather, the code tide, languages, the heaviest checkouts, and a release spine. Measure reads git. It does not edit a checkout.
Window > Chat (Ctrl+J) opens the right-hand chat. Its prompt is the bundled skills plus the live status.
Workflows scans craft-app freshness and queues SOP requests. Memory probes the advanced-memory daemon (read-only) and hosts the dev-focus tools. LLM & Settings picks an Ollama model.
Tasks lists the scheduled fleet jobs. Selecting a row shows the report in the drawer.
Logs lists fleet, NSSM, and IDE MCP logs. The drawer shows the tail and the failure lines.
Telemetry shows the health of this PC (PATH length, disks, memory, disk errors) and probes Grafana and the rest of the monitoring stack on 12000-12008. \"Full on purpose\" stops the warning for one drive. DevCraft never changes the PATH.
Inventory lists the IDEs, terminal clients, coding-agent CLIs, and LLM harnesses installed on this machine, and shows whether Ollama, llama-server, and LM Studio are up. It looks along PATH and the usual installer folders; \"Where DevCraft looked\" at the bottom lists them, and DEVCRAFT_INVENTORY_DIRS adds more. It starts nothing. A runtime that was answering and has vanished gets a red rail badge and a recovery workflow with copyable commands.\nOn the dashboard, the Todos card takes a title, a day (Today, Tomorrow, In a week, a date, or none), and a note. Every dashboard card folds from its header; Collapse all and Expand all sit above them.\nUpstream reads the Storytold clones under _upstream: commits and the diff from the last 24 hours, the newest tag, and the top of CHANGELOG.md. It does not fetch.
Refresh in the top bar reads every sibling checkout. The morning digest tables are already filled.
Drag a checkout card only where the column allows it. Blocked, Review, and Quiet are computed.
Open in the detail drawer starts Cursor, OpenCode, Antigravity, or Claude and claims the checkout.
Claims, pins, snoozes, and TaskCraft keys are stored in .devcraft at the workspace root.
A card key is a TaskCraft key such as BC-12. It does not create an issue.
A git worktree is a child card. It stays with its checkout, and a drag on it is refused.
";

/// One milestone per open todo in the 7-day window. Overdue todos sit on
/// today, marked critical with the lateness in the tooltip.
fn week_model(items: &[devcraft_core::week::WeekItem], today: chrono::NaiveDate) -> GanttModel {
    let rows = items
        .iter()
        .map(|item| {
            let mut detail = format!("due {}", item.date.format("%a %Y-%m-%d"));
            if item.overdue_days > 0 {
                detail = format!("{detail}, {}d late", item.overdue_days);
            }
            if !item.repo.is_empty() {
                detail = format!("{} [{}]", detail, item.repo);
            }
            GanttRow::milestone(item.row_id, "", item.title.clone(), item.date)
                .critical(item.overdue_days > 0)
                .detail(detail)
        })
        .collect();
    GanttModel {
        rows,
        today: Some(today),
        ..GanttModel::default()
    }
}

/// DevCraft palette dressed onto the shared Gantt widget. Kept local (rather
/// than the kit theme) so the chart matches the active cockpit skin.
fn gantt_style(palette: &skins::SkinPalette) -> craft_biz_ui::gantt::egui_gantt::GanttStyle {
    use craft_biz_ui::gantt::egui_gantt::GanttStyle;
    let mut style = if palette.is_light {
        GanttStyle::light()
    } else {
        GanttStyle::dark()
    };
    style.background = palette.canvas;
    style.row_alt = palette.card_fill;
    style.header_background = palette.canvas;
    style.grid = palette.card_border;
    style.text = palette.text_primary;
    style.text_weak = palette.text_secondary;
    style.bar = palette.accent_a;
    style.bar_progress = palette.accent_a;
    style.bar_border = palette.text_primary;
    style.critical = palette.accent_b;
    style.milestone = palette.accent_warn;
    style.summary = palette.text_primary;
    style.selection = palette.card_fill;
    style.selection_stroke = palette.accent_a;
    style.link = palette.text_secondary;
    style
}

fn to_card(view: &CardView, agent_badge: Option<&str>) -> kanban::Card {
    let accent = if view.blocked.is_some() {
        Tone::Danger
    } else if view.craft {
        Tone::Accent
    } else if view.github {
        Tone::Warn
    } else {
        Tone::Neutral
    };
    let mut tags = Vec::new();
    if view.child {
        tags.push(("worktree".into(), Tone::Info));
    }
    if view.craft && !view.child {
        tags.push(("craft".into(), Tone::Accent));
    }
    if view.github {
        tags.push(("gh".into(), Tone::Warn));
    }
    if view.ci_failed {
        tags.push(("ci-red".into(), Tone::Danger));
    }
    if let Some(badge) = agent_badge.filter(|b| !b.is_empty()) {
        tags.push((badge.into(), Tone::Info));
    }
    let mut meta = vec![view.detail.clone()];
    let mut facts = Vec::new();
    if let Some(age) = age_label(view.age_hours) {
        facts.push(age);
    }
    if view.changes > 0 {
        facts.push(format!("{} changes", view.changes));
    }
    if !facts.is_empty() {
        meta.push(facts.join(" · "));
    }
    kanban::Card {
        id: view.id.clone(),
        column: view.column.clone(),
        lane: view
            .holder
            .clone()
            .unwrap_or_else(|| board::UNCLAIMED.to_string()),
        key: view.key.clone(),
        title: view.title.clone(),
        tags,
        accent,
        badge: view.holder.as_ref().map(|h| (h.clone(), Tone::Info)),
        assignee: view.holder.clone(),
        meta,
        blocked: view.blocked.clone(),
        done: view.column == board::DONE,
    }
}

fn auto_interval(mins: u64) -> std::time::Duration {
    std::time::Duration::from_secs(mins.saturating_mul(60))
}

/// How long until the next hilltop refresh. Zero means refresh now.
fn auto_wait(
    last: Option<std::time::Instant>,
    mins: u64,
    now: std::time::Instant,
) -> std::time::Duration {
    match last {
        None => std::time::Duration::ZERO,
        Some(t) => auto_interval(mins)
            .checked_sub(now.duration_since(t))
            .unwrap_or(std::time::Duration::ZERO),
    }
}

fn auto_due(last: Option<std::time::Instant>, mins: u64, now: std::time::Instant) -> bool {
    mins > 0 && auto_wait(last, mins, now).is_zero()
}

fn age_label(hours: Option<u64>) -> Option<String> {
    let h = hours?;
    Some(if h < 1 {
        "just now".into()
    } else if h < 48 {
        format!("{h}h ago")
    } else {
        format!("{}d ago", h / 24)
    })
}

/// Newest-agent badge for one Checkouts card: the newest session whose
/// directory is that checkout, as `"opencode 2h"`. Worktree cards (`parent`
/// `#child`) map to their parent; digest cards (`gh:`) never match.
fn agent_badge(
    card_id: &str,
    repos: &[board::Facts],
    newest: &[devcraft_core::agents::overview::DirActivity],
    now_ms: i64,
) -> Option<String> {
    use devcraft_core::agents::overview::{ago_label, norm_dir};
    let key = card_id.split('#').next().unwrap_or(card_id);
    if key.starts_with("gh:") {
        return None;
    }
    let repo = repos.iter().find(|r| r.id == key)?;
    let want = norm_dir(&repo.path);
    newest
        .iter()
        .find(|hit| hit.dir == want)
        .map(|hit| format!("{} {}", hit.agent, ago_label(hit.last_ms, now_ms)))
}

/// Fresh / stale / missing counts plus the oldest present age, for the
/// compact Reports summary line.
fn report_summary(reports: &[ReportRow]) -> (usize, usize, usize, Option<u64>) {
    let mut fresh = 0;
    let mut stale = 0;
    let mut missing = 0;
    let mut oldest: Option<u64> = None;
    for r in reports {
        if !r.present {
            missing += 1;
            continue;
        }
        if r.stale {
            stale += 1;
        } else {
            fresh += 1;
        }
        if let Some(h) = r.age_hours {
            oldest = Some(oldest.map_or(h, |o| o.max(h)));
        }
    }
    (fresh, stale, missing, oldest)
}

/// Packed mini-column overview for Reports: one fixed-width bar per report,
/// log-scaled so one ancient file cannot flatten the rest into empty trails.
/// Report cards per row: a card is `card_width` plus its frame (margin 10
/// and a 1.3 stroke on each side).
fn report_cards_per_row(available: f32, card_width: f32, gap: f32) -> usize {
    let outer = card_width + 22.6;
    (((available + gap) / (outer + gap)).floor() as usize).max(1)
}

fn report_strip(ui: &mut egui::Ui, reports: &[ReportRow], palette: &skins::SkinPalette) {
    let max_age = reports
        .iter()
        .filter_map(|r| if r.present { r.age_hours } else { None })
        .max()
        .unwrap_or(0);
    // Wrapped, and each bar gets a fixed slot: `vertical_centered` here took
    // the whole remaining row per bar and pushed the strip past the page edge.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        for r in reports {
            let color = if !r.present {
                palette.text_secondary
            } else if r.stale {
                palette.accent_warn
            } else {
                palette.accent_ok
            };
            let frac = match r.age_hours {
                Some(h) if max_age > 0 => {
                    ((1.0 + h as f32).ln() / (1.0 + max_age as f32).ln()).clamp(0.0, 1.0)
                }
                Some(_) => 1.0,
                None => 0.0,
            };
            let height = 6.0 + 50.0 * frac;
            let age_text = match r.age_hours {
                Some(h) if h < 48 => format!("{h}h"),
                Some(h) => format!("{}d", h / 24),
                None => "-".to_string(),
            };
            let slot = egui::vec2(40.0, 78.0);
            ui.allocate_ui_with_layout(slot, egui::Layout::top_down(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(age_text)
                        .size(11.0)
                        .color(palette.text_secondary),
                );
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(30.0, 58.0), egui::Sense::hover());
                let bar = egui::Rect::from_min_max(
                    egui::pos2(rect.min.x, rect.max.y - height),
                    egui::pos2(rect.max.x, rect.max.y),
                );
                ui.painter()
                    .rect_filled(bar, egui::CornerRadius::same(3), color);
                let state = if !r.present {
                    "missing"
                } else if r.stale {
                    "stale"
                } else {
                    "fresh"
                };
                resp.on_hover_text(format!("{}\n{state}, {}", r.title, r.path));
            });
        }
    });
}

/// Last two path segments for compact cards: `…/operations/fleet-status.md`.
fn short_path(path: &str) -> String {
    let parts: Vec<&str> = path.split(['\\', '/']).filter(|s| !s.is_empty()).collect();
    if parts.len() <= 2 {
        path.to_string()
    } else {
        format!("…/{}/{}", parts[parts.len() - 2], parts[parts.len() - 1])
    }
}

/// A lane drop maps to a claim or a release. Worktree children and digest
/// lines have no holder, so their lane drops are ignored.
#[derive(Debug, PartialEq, Eq)]
enum LaneOp {
    Claim(String),
    Release,
}

fn lane_op(from_lane: &str, to_lane: &str, card: &str) -> Option<LaneOp> {
    if from_lane == to_lane || card.contains('#') || card.starts_with("gh:") {
        return None;
    }
    if to_lane == board::UNCLAIMED {
        Some(LaneOp::Release)
    } else if board::holder_ok(to_lane) {
        Some(LaneOp::Claim(to_lane.to_string()))
    } else {
        None
    }
}

fn git_row(facts: &Facts) -> (String, Vec<Cell>) {
    (
        facts.id.clone(),
        vec![
            Cell::Strong(facts.name.clone()),
            Cell::Mono(facts.branch.clone()),
            Cell::Text(facts.changes().to_string()),
            Cell::Text(facts.ahead.to_string()),
            Cell::Pill(board::column(facts).into(), Tone::Neutral),
            Cell::Text(facts.claimed_by.clone().unwrap_or_default()),
        ],
    )
}

fn tools_json() -> Vec<Value> {
    tool_specs()
}

#[cfg_attr(not(test), allow(dead_code))]
const COVERAGE: &[(&str, &str)] = &[
    ("devcraft_status", "Today page and smoke"),
    ("devcraft_refresh", "Page header and Fleet menu"),
    ("devcraft_board", "Checkouts page"),
    ("devcraft_git", "Git page"),
    ("devcraft_digest", "GitHub page and Today"),
    ("devcraft_github_activity", "GitHub page"),
    ("devcraft_reports", "Reports page"),
    ("devcraft_crafts", "My Crafts page"),
    ("devcraft_storytold", "Storytold Apps page"),
    ("devcraft_media", "Storytold Apps page, Media libraries tab"),
    ("devcraft_upstream", "Upstream page"),
    ("devcraft_brief", "Detail drawer"),
    ("devcraft_claim", "Detail drawer, Open in IDE"),
    ("devcraft_release", "Detail drawer"),
    ("devcraft_release_all", "Claims page"),
    (
        "devcraft_release_stale_claims",
        "Claims page and Today console",
    ),
    ("devcraft_processes", "Services page process inspector"),
    (
        "devcraft_kill_stale_processes",
        "Services page stale MCP cleanup",
    ),
    ("devcraft_task", "Detail drawer, TaskCraft key"),
    ("devcraft_snapshots", "Time machine page"),
    ("devcraft_checkpoint", "Time machine page"),
    ("devcraft_sandbox", "Sandbox page"),
    ("devcraft_service", "Services page"),
    ("devcraft_restart", "Services page"),
    ("devcraft_pin", "Detail drawer"),
    ("devcraft_move", "Checkouts drag and snooze"),
    ("devcraft_docker", "Docker page and Fleet menu"),
    ("devcraft_ports", "Ports page and Fleet menu"),
    ("devcraft_open", "Detail drawer"),
    ("devcraft_reveal", "Reports page"),
    ("devcraft_sandbox_run", "Sandbox page"),
    ("devcraft_checkpoint_repo", "Time machine page"),
    ("devcraft_craft_smoke", "My Crafts page"),
    ("devcraft_craft_stats", "Craft detail drawer"),
    ("devcraft_craft_start", "Craft detail drawer"),
    ("devcraft_tasks", "Tasks page and Fleet menu"),
    ("devcraft_logs", "Logs page"),
    ("devcraft_telemetry", "Telemetry page"),
    ("devcraft_analyze", "Log and task detail"),
    ("devcraft_lock", "Ports page"),
    ("devcraft_skill_read", "Chat and Help docs"),
    ("devcraft_freshness", "Workflows page"),
    ("devcraft_graphs", "Graphs page"),
    ("devcraft_workflow", "Workflows page"),
    ("devcraft_craft_build", "Workflows page"),
    ("devcraft_todo_add", "Today Todos card"),
    ("devcraft_todo_list", "Today Todos card"),
    ("devcraft_todo_done", "Today Todos card"),
    ("devcraft_todo_clear", "Today Todos card"),
    ("devcraft_todo_set_due", "Week page drag + backlog dating"),
    ("devcraft_setup_get", "Onboarding wizard and Setup card"),
    ("devcraft_setup_set", "Onboarding wizard and Setup card"),
    ("devcraft_focus", "Memory page and detail drawer"),
    ("devcraft_find", "Memory page and command palette"),
    ("devcraft_recent", "Memory page"),
    ("devcraft_reveal_repo", "Memory page and detail drawer"),
    (
        "devcraft_doctor",
        "Memory page; Telemetry page and Today, This PC",
    ),
    ("devcraft_adn_status", "Memory page"),
    ("devcraft_adn_search", "Memory page"),
    ("devcraft_ci_failures", "GitHub page, failed runs"),
    ("devcraft_claude_usage", "Today, Claude week"),
    ("devcraft_runway", "Agents page, Overview, Runway"),
    (
        "devcraft_export",
        "Storytold Apps page; Reports page, Export card",
    ),
    (
        "devcraft_opencode_sessions",
        "Agents page, OpenCode sessions",
    ),
    (
        "devcraft_opencode_session",
        "Agents page, OpenCode transcript drawer",
    ),
    ("devcraft_opencode_search", "Agents page, OpenCode search"),
    (
        "devcraft_agy_conversations",
        "Agents page, Antigravity conversations",
    ),
    ("devcraft_agy_skills", "Agents page, Antigravity skills"),
    ("devcraft_claude_sessions", "Agents page, Claude sessions"),
    ("devcraft_agents_overview", "Agents page, Overview"),
    ("devcraft_mcp_matrix", "Agents page, MCP configs"),
    (
        "devcraft_opencode_session_update",
        "Agents page, OpenCode rename and archive",
    ),
    (
        "devcraft_opencode_session_delete",
        "Agents page, OpenCode delete",
    ),
    (
        "devcraft_agy_skill_install",
        "Agents page, Antigravity skill install",
    ),
    (
        "devcraft_agy_skill_delete",
        "Agents page, Antigravity skill delete",
    ),
    ("devcraft_mcp_copy_server", "Agents page, MCP configs copy"),
    (
        "devcraft_opencode_stats",
        "Agents page, OpenCode last 7 days; Today, OpenCode this week",
    ),
    ("devcraft_lunch", "Lunch page (QoL)"),
    ("devcraft_blogs", "Blogs page (QoL), Today morning reading"),
    ("devcraft_inventory", "Inventory page"),
    ("devcraft_nssm_list", "Services page, NSSM services"),
    ("devcraft_nssm_health", "Services page, Test and Test all"),
    ("devcraft_nssm_install", "Services page, New service"),
    ("devcraft_nssm_edit", "Services page, Edit"),
    ("devcraft_nssm_remove", "Services page, Remove service"),
    (
        "devcraft_nssm_control",
        "Services page, Start, Stop, Restart",
    ),
];

impl SuiteApp for DevApp {
    fn name(&self) -> &'static str {
        APP_NAME
    }
    fn id(&self) -> &'static str {
        "devcraft"
    }
    fn icon_png(&self) -> Option<&'static [u8]> {
        Some(include_bytes!("../assets/icon-256.png"))
    }
    fn tone(&self) -> Tone {
        Tone::Accent
    }
    fn version(&self) -> &'static str {
        env!("CARGO_PKG_VERSION")
    }
    fn tools(&self) -> Vec<Value> {
        tools_json()
    }
    fn call(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        match tool {
            "devcraft_refresh" => self.kick_scan(),
            "devcraft_docker" => self.kick_docker(),
            "devcraft_github_activity"
                if args
                    .get("refresh")
                    .and_then(devcraft_core::setup::parse_flag)
                    .unwrap_or(false) =>
            {
                self.kick_activity()
            }
            "devcraft_tasks" | "devcraft_logs" | "devcraft_telemetry" => self.kick_ops(),
            "devcraft_craft_smoke" => self.kick_smoke(args),
            "devcraft_craft_start" => self.kick_craft_start(args),
            "devcraft_craft_stats" => {
                let repo = args
                    .get("repo")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                self.kick_craft_stats(&repo);
                Ok(json!({ "started": "craft_stats", "repo": repo }))
            }
            "devcraft_setup_set" => {
                let saved = self.pit.call(tool, args);
                if args.get("health_drives").is_some() {
                    self.health.start();
                }
                saved
            }
            "devcraft_sandbox_run" => self.kick_sandbox(args),
            "devcraft_freshness" => self.kick_freshness(),
            "devcraft_graphs" => self.kick_graphs(),
            "devcraft_craft_build" => self.kick_build(args),
            _ => self.pit.call(tool, args),
        }
    }
    fn reload(&mut self) -> Result<(), String> {
        self.pit.reload_light()
    }
    fn nav(&self, _f: &Frame) -> Vec<NavEntry> {
        let entries = self.nav_entries();
        // Lunch and Blogs are optional pages (past VIEWS), so each adds one
        // rail entry only while it is switched on.
        debug_assert_eq!(
            entries.len(),
            VIEWS + usize::from(self.lunch.enabled()) + usize::from(self.blogs.enabled())
        );
        debug_assert_eq!(V_TODAY, 0);
        entries
    }
    fn view(&mut self, ui: &mut egui::Ui, view: usize, f: &mut Frame) {
        // Page modules draw without a DevApp reference; stamp the locale once
        // per frame so their `tla!` calls resolve to the chosen language.
        devcraft_core::i18n::set_active(self.loc());
        // The status bar shows the Claude week on every page; this re-reads the
        // stored snapshot at most every 30 seconds.
        let _ = self.claude_pace();
        paint_skin(&self.skin, ui.ctx());
        let palette = self.skin.palette();
        // The backdrop paints only inside this Ui (the central panel), behind
        // the page content. It must never reach the shell chrome, so the rect
        // comes from the panel, not the full window.
        let animate = self.skin.animate_backdrop && self.skin.backdrop.animated();
        let time = if animate {
            ui.ctx().input(|input| input.time) as f32
        } else {
            skins::FROZEN_BACKDROP_TIME
        };
        skins::paint_backdrop(
            ui,
            &palette,
            self.skin.backdrop,
            time,
            0.5,
            self.skin.backdrop_intensity,
        );
        if animate {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(120));
        }
        self.pump(ui.ctx());
        // One background scan at start so the rail badge is right before the
        // Inventory page is ever opened.
        self.inventory.warm_up();
        self.health.warm_up();
        if self.health.poll() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }
        if self.inventory.poll() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }
        if self.chat.want_settings {
            self.chat.want_settings = false;
            f.goto(V_LLM);
        }
        if view == V_BOARD {
            self.view_board(ui, f);
        } else {
            ScrollArea::vertical().show(ui, |ui| match view {
                V_GRAPHS => self.view_graphs(ui, f),
                V_GIT => self.view_git(ui, f),
                V_GITHUB => self.view_github(ui, f),
                V_DOCKER => self.view_docker(ui, f),
                V_REPORTS => self.view_reports(ui, f),
                V_CRAFTS => self.view_crafts(ui, f),
                V_STORYTOLD => self.view_storytold(ui, f),
                V_UPSTREAM => self.view_upstream(ui, f),
                V_CLAIMS => self.view_claims(ui, f),
                V_PORTS => self.view_ports(ui, f),
                V_TIME => self.view_time(ui, f),
                V_SANDBOX => self.view_sandbox(ui, f),
                V_SERVICE => self.view_service(ui, f),
                V_TASKS => self.view_tasks(ui, f),
                V_LOGS => self.view_logs(ui, f),
                V_TELEMETRY => self.view_telemetry(ui, f),
                V_WORKFLOWS => self.view_workflows(ui, f),
                V_MEMORY => self.view_memory(ui, f),
                V_WEEK => self.view_week(ui, f),
                V_LUNCH => self.view_lunch(ui, f),
                V_BLOGS => self.view_blogs(ui, f),
                V_AGENTS => self.view_agents(ui, f),
                V_INVENTORY => self.view_inventory(ui, f),
                V_LLM => self.view_llm(ui, f),
                _ => self.view_today(ui, f),
            });
        }
        let skills_count = devcraft_core::skills::skills().len();
        if self.onboard.active {
            match self.onboard.draw(ui.ctx(), &mut self.pit) {
                onboard::OnboardAction::Finished => {
                    self.onboard.active = false;
                    self.auto_mins = self.onboard.draft.sched_mins();
                    self.last_auto = Some(std::time::Instant::now());
                }
                onboard::OnboardAction::Skipped => {
                    self.onboard.active = false;
                }
                onboard::OnboardAction::None => {}
            }
        } else {
            let ready = welcome::Readiness {
                checkouts: self
                    .pit
                    .scanned()
                    .then(|| self.pit.repos().iter().filter(|r| r.has_git).count()),
                reading: self
                    .scan_rx
                    .is_some()
                    .then_some((self.scan_done, self.scan_total)),
                skills: skills_count,
                chat_model: self.chat.model.clone(),
            };
            let palette = self.skin.palette();
            match self.welcome.draw(ui.ctx(), &palette, &ready) {
                welcome::WelcomeAction::RefreshDigest => {
                    f.goto(V_TODAY);
                    f.run("Refreshing fleet digest", "devcraft_refresh", json!({}));
                }
                welcome::WelcomeAction::OpenBoard => {
                    f.goto(V_BOARD);
                }
                welcome::WelcomeAction::OpenHelpCenter => {
                    f.open_help(HelpTab::GetStarted);
                }
                welcome::WelcomeAction::EnterWorkspace | welcome::WelcomeAction::None => {}
            }
        }
    }
    fn detail(&mut self, ui: &mut egui::Ui, view: usize, f: &mut Frame) -> bool {
        if view == V_UPSTREAM {
            return self.detail_upstream(ui);
        }
        self.detail_body(ui, f)
    }
    fn has_detail(&self, _view: usize) -> bool {
        self.selected.is_some()
    }
    fn bus(&self) -> &Bus {
        &self.bus
    }
    fn wiring(
        &self,
    ) -> (
        Vec<(&'static str, &'static str)>,
        Vec<(&'static str, &'static str)>,
    ) {
        (Vec::new(), Vec::new())
    }
    fn status_info(&self) -> String {
        use devcraft_core::usage::Verdict;
        if self.scan_rx.is_some() {
            return format!("reading git {}/{}", self.scan_done, self.scan_total);
        }
        if !self.pit.scanned() {
            return "git not read yet".to_string();
        }
        let repos: Vec<_> = self.pit.repos().iter().filter(|r| r.has_git).collect();
        let claude = self.claude_pace.as_ref().and_then(|(_, pace, _)| {
            let used = pace.used_pct?;
            (pace.verdict != Verdict::TimeOnly && !pace.stale).then_some((
                used,
                pace.elapsed_pct,
                pace.verdict,
            ))
        });
        status_text(&StatusFacts {
            checkouts: repos.len(),
            dirty: repos.iter().filter(|r| r.dirty > 0).count(),
            ahead: repos.iter().filter(|r| r.ahead > 0).count(),
            claims: repos.iter().filter(|r| r.claimed_by.is_some()).count(),
            ci_red: self.pit.ci().map(|_| self.pit.ci_failing().len()),
            claude,
            digest: digest_stamp(&self.pit.digest().generated, chrono::Local::now()),
            auto_mins: self.auto_mins,
        })
    }
    fn smoke_tool(&self) -> &'static str {
        "devcraft_status"
    }
    fn menus(&self, _f: &Frame) -> AppMenus {
        let loc = self.loc();
        let language: Vec<Item> = Self::offered_locales()
            .iter()
            .map(|lang| Item::action(lang.display_name(), lang.code()))
            .chain(std::iter::once(Item::action(
                tl!(loc, "Auto (system)"),
                "auto",
            )))
            .collect();
        AppMenus {
            theme: self.skin.menu_items(),
            language,
            file_new: vec![Item::run(
                tl!(loc, "Refresh fleet"),
                "devcraft_refresh",
                json!({}),
            )],
            export: vec![Item::run(
                tl!(loc, "Show checkouts JSON"),
                "devcraft_board",
                json!({}),
            )],
            middle: vec![Menu::new(
                tl!(loc, "Fleet"),
                vec![
                    Item::view(tl!(loc, "Today"), V_TODAY),
                    Item::view(tl!(loc, "Week"), V_WEEK),
                    Item::view(tl!(loc, "Graphs"), V_GRAPHS),
                    Item::view(tl!(loc, "Checkouts"), V_BOARD),
                    Item::view(tl!(loc, "Git"), V_GIT),
                    Item::view(tl!(loc, "GitHub"), V_GITHUB),
                    Item::view(tl!(loc, "Docker"), V_DOCKER),
                    Item::view(tl!(loc, "Reports"), V_REPORTS),
                    Item::view(tl!(loc, "My Crafts"), V_CRAFTS),
                    Item::view(tl!(loc, "Storytold Apps"), V_STORYTOLD),
                    Item::view(tl!(loc, "Upstream"), V_UPSTREAM),
                    Item::view(tl!(loc, "Claims"), V_CLAIMS),
                    Item::view(tl!(loc, "Ports"), V_PORTS),
                    Item::view(tl!(loc, "Time machine"), V_TIME),
                    Item::view(tl!(loc, "Sandbox"), V_SANDBOX),
                    Item::view(tl!(loc, "Services"), V_SERVICE),
                    Item::view(tl!(loc, "Tasks"), V_TASKS),
                    Item::view(tl!(loc, "Logs"), V_LOGS),
                    Item::view(tl!(loc, "Telemetry"), V_TELEMETRY),
                    Item::view(tl!(loc, "Workflows"), V_WORKFLOWS),
                    Item::view(tl!(loc, "Memory"), V_MEMORY),
                    Item::view(tl!(loc, "Agents"), V_AGENTS),
                    Item::view(tl!(loc, "Inventory"), V_INVENTORY),
                    Item::view(tl!(loc, "LLM & Settings"), V_LLM),
                    Item::sep(),
                    Item::run(tl!(loc, "Refresh fleet"), "devcraft_refresh", json!({})),
                    Item::run(tl!(loc, "Probe Docker"), "devcraft_docker", json!({})),
                    Item::run(tl!(loc, "Audit ports"), "devcraft_ports", json!({})),
                    Item::run(tl!(loc, "Morning digest"), "devcraft_digest", json!({})),
                ],
            )
            .id("fleet")],
            window: vec![Item::action(tl!(loc, "Chat"), "devcraft.chat")
                .key(egui::Modifiers::COMMAND, egui::Key::J)
                .checked(self.chat.open)],
            help: vec![
                Item::action(tl!(loc, "Welcome Screen..."), "devcraft.welcome"),
                Item::action("User Guide...", "devcraft.user_guide"),
            ],
            ..AppMenus::default()
        }
    }
    fn menu_action(&mut self, id: &str, _f: &mut Frame) {
        if self.skin.apply_menu_action(id) {
            return;
        }
        match id {
            "devcraft.chat" => self.chat.open = !self.chat.open,
            "devcraft.welcome" => self.welcome.open = true,
            "devcraft.user_guide" => open_user_guide_external(&devcraft_user_guide_url()),
            "auto" => self.locale = "auto".to_string(),
            code if devcraft_core::i18n::Lang::ALL
                .iter()
                .any(|l| l.code() == code) =>
            {
                self.locale = code.to_string();
            }
            _ => {}
        }
    }
    fn preferences_view(&self) -> Option<usize> {
        Some(V_LLM)
    }
    fn chat_panel(&mut self, ui: &mut egui::Ui) {
        self.handle_chat_turn();
        if !self.chat.open {
            return;
        }
        let ctx = ui.ctx().clone();
        let status = self
            .pit
            .call("devcraft_status", &json!({}))
            .map(|v| v.to_string())
            .unwrap_or_default();
        let selection = self
            .selected
            .clone()
            .unwrap_or_else(|| "nothing selected".into());
        self.chat
            .refresh_prompt(self.version(), &status, &selection);
        let mut header_action = chat_dock::HeaderAction::None;
        let mut transcript_action = chat_dock::TranscriptAction::None;
        let mut send = false;
        let half = ui.ctx().content_rect().width() * 0.5;
        let max = if self.chat.maximized {
            half.clamp(480.0, 960.0)
        } else {
            480.0
        };
        let width = if self.chat.maximized { max } else { 360.0 };
        egui::Panel::right("chat_dock")
            .resizable(true)
            .default_size(width)
            .min_size(280.0)
            .max_size(max)
            .show(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                header_action = self.chat.header(ui);
                transcript_action = self.chat.transcript(ui);
                send = self.chat.input_bar(ui);
            });
        if send {
            self.chat_send();
        }
        match header_action {
            chat_dock::HeaderAction::Settings => self.chat.want_settings = true,
            chat_dock::HeaderAction::Clear => {
                self.chat.messages.clear();
                self.chat.pending = None;
                self.chat.error = None;
            }
            chat_dock::HeaderAction::None => {}
        }
        match transcript_action {
            chat_dock::TranscriptAction::Allow => self.chat_allow(),
            chat_dock::TranscriptAction::Deny => {
                self.chat.pending = None;
                self.chat.messages.push(chat_dock::ChatMessage {
                    role: "assistant".into(),
                    content: "Denied. Nothing changed.".into(),
                });
            }
            chat_dock::TranscriptAction::Settings => self.chat.want_settings = true,
            chat_dock::TranscriptAction::Cancel => {
                self.chat
                    .cancel
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            chat_dock::TranscriptAction::None => {}
        }
        if self.chat.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
    }
    fn info(&self) -> AppInfo {
        AppInfo {
            name: APP_NAME.into(),
            version: self.version().into(),
            description: "Fleet cockpit for one developer and four IDEs.".into(),
            license: "MIT OR Apache-2.0".into(),
            repository: "https://github.com/sandraschi/devcraft".into(),
            commit: option_env!("GIT_COMMIT").unwrap_or("unknown").into(),
            built: option_env!("BUILD_DATE").unwrap_or("").into(),
            safety: "Pure Rust. The window calls the core in-process. MCP is stdio.".into(),
            third_party: Vec::new(),
        }
    }
    fn top_actions(&mut self, ui: &mut egui::Ui, f: &mut Frame) {
        skins::skin_toolbar_controls(ui, &mut self.skin);
        if ui
            .add(egui::Button::new("Chat").selected(self.chat.open))
            .on_hover_text("Open the chat dock (also Window > Chat, Ctrl+J)")
            .clicked()
        {
            self.chat.open = !self.chat.open;
        }
        if ui.button(tla!("Refresh")).clicked() {
            f.run("Scanning the fleet", "devcraft_refresh", json!({}));
        }
    }
    fn help_md(&self) -> Option<&'static str> {
        Some(include_str!("../../../HELP.md"))
    }
    fn help_skills(&self) -> Vec<Doc> {
        devcraft_core::skills::skills()
            .iter()
            .map(|skill| {
                Doc::embedded(
                    skill.name,
                    PathBuf::from(format!("skills/{}/SKILL.md", skill.name)),
                    skill.body,
                )
            })
            .collect()
    }
    fn docs(&self) -> Vec<Doc> {
        vec![
            Doc::embedded(
                "HELP.md",
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../HELP.md"),
                include_str!("../../../HELP.md"),
            ),
            Doc::embedded("Using DevCraft", PathBuf::from("using-devcraft.md"), GUIDE),
            Doc::embedded(
                "README",
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../README.md"),
                include_str!("../../../README.md"),
            ),
            Doc::embedded(
                "PRD",
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/PRD.md"),
                include_str!("../../../docs/PRD.md"),
            ),
            Doc::embedded(
                "Tier Plan",
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/TIERED_PLAN.md"),
                include_str!("../../../docs/TIERED_PLAN.md"),
            ),
            Doc::embedded(
                "Skill: workflow",
                PathBuf::from("skills/devcraft-workflow/SKILL.md"),
                include_str!("../../../skills/devcraft-workflow/SKILL.md"),
            ),
            Doc::embedded(
                "Skill: sops",
                PathBuf::from("skills/devcraft-sops/SKILL.md"),
                include_str!("../../../skills/devcraft-sops/SKILL.md"),
            ),
            Doc::embedded(
                "Changelog",
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../CHANGELOG.md"),
                include_str!("../../../CHANGELOG.md"),
            ),
        ]
    }
    fn copy_text(&self, _view: usize) -> Option<String> {
        self.selected.clone()
    }
    fn save(&mut self) -> Result<String, String> {
        Ok("claims, pins, and snoozes are written when they change".into())
    }
}

/// Paint the window in DevCraft's own skin. The shell can hold a skin of its
/// own (`--skin` stores one); its colours are dropped, or the sidebar would
/// stay light beside a dark page.
fn paint_skin(skin: &skins::SkinState, ctx: &egui::Context) {
    skin.apply_to_ctx(ctx);
    craft_biz_ui::theme::clear_tokens(ctx);
}

fn main() -> std::process::ExitCode {
    use std::process::ExitCode;
    // Install the translation catalogs before anything draws.
    devcraft_core::i18n::init();
    let args = match app::Args::parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            return if e == app::HELP {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            };
        }
    };
    let db = args.db.clone().unwrap_or_else(settings_db);
    if let Some(parent) = db.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let settings_file = shell::settings_path(&db);
    if !settings_file.exists() {
        let prefs = UiSettings {
            lang: "en".into(),
            ..UiSettings::default()
        };
        let _ = prefs.save(&settings_file);
    }
    let mut application = match DevApp::open() {
        Ok(app) => app,
        Err(e) => {
            return start_failed(&format!("cannot open cockpit: {e}"), args.smoke);
        }
    };
    if let Some(skin) = args.skin.as_deref().and_then(shell::skin_by_name) {
        application.skin.select(skin);
    }
    let mut sh = app::Shell::new(application, Some(settings_file)).with_args(&args);
    if args.smoke {
        return match sh.smoke() {
            Ok(v) => {
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("smoke: {e}");
                ExitCode::FAILURE
            }
        };
    }
    match sh.run(args.size) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => start_failed(&e, false),
    }
}

/// Say why the window did not open. The release build has no console, so from
/// the Start menu a printed message would be lost: show it.
fn start_failed(reason: &str, unattended: bool) -> std::process::ExitCode {
    eprintln!("{reason}");
    if cfg!(all(windows, not(debug_assertions))) && !unattended {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("DevCraft")
            .set_description(reason)
            .show();
    }
    std::process::ExitCode::FAILURE
}

fn yes_no(flag: bool) -> String {
    if flag {
        "yes".into()
    } else {
        "no".into()
    }
}

fn signed(n: i64) -> String {
    if n > 0 {
        format!("+{n}")
    } else {
        n.to_string()
    }
}

fn short_day(ts: &str) -> String {
    chrono::NaiveDate::parse_from_str(ts.get(..10).unwrap_or(ts), "%Y-%m-%d")
        .map(|d| d.format("%-d %b").to_string())
        .unwrap_or_else(|_| ts.to_string())
}

fn short_dt(ts: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(ts)
        .map(|t| {
            t.with_timezone(&chrono::Utc)
                .format("%-d %b %H:%M UTC")
                .to_string()
        })
        .unwrap_or_else(|_| ts.to_string())
}

fn weekday_label(day: &str) -> String {
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .map(|d| d.format("%a %-d").to_string())
        .unwrap_or_else(|_| day.to_string())
}

/// Follower count at each snapshot, evenly spaced, first and last labelled.
fn follower_line(ui: &mut egui::Ui, pts: &[devcraft_core::activity::FollowerPoint]) {
    let width = ui.available_width().max(120.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 80.0), egui::Sense::hover());
    if pts.is_empty() {
        return;
    }
    let painter = ui.painter_at(rect);
    let lo = pts.iter().map(|p| p.followers).min().unwrap_or(0) as f32;
    let hi = pts.iter().map(|p| p.followers).max().unwrap_or(0) as f32;
    let span = (hi - lo).max(1.0);
    let (left, right) = (rect.left() + 30.0, rect.right() - 30.0);
    let (top, bottom) = (rect.top() + 18.0, rect.bottom() - 20.0);
    let n = pts.len();
    let xy: Vec<egui::Pos2> = pts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let x = if n == 1 {
                (left + right) / 2.0
            } else {
                left + (right - left) * i as f32 / (n - 1) as f32
            };
            let y = bottom - (bottom - top) * (p.followers as f32 - lo) / span;
            egui::pos2(x, y)
        })
        .collect();
    let color = ui.visuals().selection.bg_fill;
    let ink = ui.visuals().text_color();
    if xy.len() > 1 {
        painter.add(egui::Shape::line(xy.clone(), egui::Stroke::new(2.0, color)));
    }
    for p in &xy {
        painter.circle_filled(*p, 3.5, color);
    }
    let font = egui::FontId::proportional(11.0);
    let ends: Vec<usize> = if n == 1 { vec![0] } else { vec![0, n - 1] };
    for i in ends {
        let (above, below) = if n == 1 {
            (egui::Align2::CENTER_BOTTOM, egui::Align2::CENTER_TOP)
        } else if i == 0 {
            (egui::Align2::LEFT_BOTTOM, egui::Align2::LEFT_TOP)
        } else {
            (egui::Align2::RIGHT_BOTTOM, egui::Align2::RIGHT_TOP)
        };
        let at = xy[i];
        painter.text(
            egui::pos2(at.x, at.y - 5.0),
            above,
            pts[i].followers.to_string(),
            font.clone(),
            ink,
        );
        painter.text(
            egui::pos2(at.x, bottom + 6.0),
            below,
            short_day(&pts[i].at),
            font.clone(),
            ink,
        );
    }
}

fn devcraft_user_guide_url() -> String {
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent();
        for _ in 0..4 {
            if let Some(d) = dir {
                let candidate = d.join("docs").join("guide").join("index.md");
                if candidate.is_file() {
                    let normalized = candidate.to_string_lossy().replace('\\', "/");
                    return format!("file:///{normalized}");
                }
                dir = d.parent();
            } else {
                break;
            }
        }
    }
    "https://github.com/sandraschi/devcraft/blob/main/docs/guide/index.md".to_string()
}

fn open_user_guide_external(url: &str) {
    use devcraft_core::quiet::NoWindow;
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .no_window()
        .spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open")
        .arg(url)
        .no_window()
        .spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open")
        .arg(url)
        .no_window()
        .spawn();
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn pace_bar_splits_at_the_even_burn_marker() {
        // Behind the marker: all on pace.
        assert_eq!(pace_split(30.0, Some(50.0)), (30.0, 30.0));
        // Ahead of the marker: on pace up to it, over beyond it.
        assert_eq!(pace_split(72.0, Some(60.0)), (60.0, 72.0));
        // No marker (the elapsed bar): one colour.
        assert_eq!(pace_split(40.0, None), (40.0, 40.0));
        // Out-of-range input stays inside the bar.
        assert_eq!(pace_split(130.0, Some(60.0)), (60.0, 100.0));
        assert_eq!(pace_split(-5.0, Some(60.0)), (0.0, 0.0));
    }
    /// A locale is offered only when the fonts draw its script. This is the
    /// standard's rule made executable.
    #[test]
    fn every_offered_locale_has_a_font() {
        use devcraft_core::i18n::Lang;
        let ctx = egui::Context::default();
        craft_biz_ui::theme::install_fonts(&ctx);
        let mut out = ctx.run_ui(Default::default(), |_ctx| {});
        out.textures_delta.clear();
        let font = egui::FontId::proportional(16.0);
        for lang in DevApp::offered_locales() {
            let sample = match lang {
                Lang::En | Lang::De | Lang::Fr | Lang::Es => "Aaß€",
                Lang::Ja => "漢字かな",
                Lang::Ko => "한글",
                Lang::Zh => "漢字中文",
            };
            let ok = ctx.fonts_mut(|fonts| fonts.has_glyphs(&font, sample));
            assert!(
                ok,
                "{lang:?} is offered but the fonts have no glyph for {sample:?}"
            );
        }
    }

    #[test]
    fn every_tool_has_a_place_in_the_window() {
        craft_biz_ui::coverage::check(&tools_json(), COVERAGE).unwrap();
    }

    #[test]
    fn bundled_window_icon_decodes() {
        let png: &[u8] = include_bytes!("../assets/icon-256.png");
        assert!(eframe::icon_data::from_png_bytes(png).is_ok());
    }

    #[test]
    fn chat_menu_toggles_the_dock() {
        let mut app = today_app();
        let mut frame = Frame::idle();
        let menus = app.menus(&frame);
        assert!(menus.window.iter().any(|item| {
            item.label == "Chat"
                && matches!(
                    &item.kind,
                    craft_biz_ui::menu::Kind::Action(id) if id == "devcraft.chat"
                )
        }));
        assert!(!app.chat.open);
        app.menu_action("devcraft.chat", &mut frame);
        assert!(app.chat.open);
        let open = app.menus(&frame);
        assert_eq!(open.window[0].checked, Some(true));
        app.menu_action("devcraft.chat", &mut frame);
        assert!(!app.chat.open);
    }

    #[test]
    fn help_menu_opens_welcome_screen() {
        let mut app = today_app();
        let mut frame = Frame::idle();
        let menus = app.menus(&frame);
        assert!(menus.help.iter().any(|item| {
            item.label == "Welcome Screen..."
                && matches!(
                    &item.kind,
                    craft_biz_ui::menu::Kind::Action(id) if id == "devcraft.welcome"
                )
        }));
        app.welcome.open = false;
        app.menu_action("devcraft.welcome", &mut frame);
        assert!(app.welcome.open);
    }

    #[test]
    fn help_center_has_sections_skills_and_docs() {
        let app = today_app();
        let md = app.help_md().expect("HELP.md must be embedded");
        let parsed = craft_biz_ui::help::parse_help_md(md);
        assert!(!parsed.get_started.is_empty());
        assert!(!parsed.functions.is_empty());
        assert!(!parsed.usage.is_empty());
        assert!(!parsed.tips_tricks.is_empty());
        assert!(!parsed.pitfalls_safety.is_empty());
        assert!(!parsed.planned_extensions.is_empty());
        assert!(!parsed.other_crafts.is_empty());

        let skills = app.help_skills();
        assert_eq!(skills.len(), 2);
        assert!(app.docs().iter().any(|d| d.title == "HELP.md"));
    }

    #[test]
    fn nineteen_pages() {
        // Agents joined as 21 (2026-12-06). Lunch and Blogs stay last, past
        // VIEWS. Inventory joined as 22 (2026-12-09), Storytold Apps as 23
        // (2026-12-22).
        assert_eq!(VIEWS, 24);
        assert_eq!(V_AGENTS, 21);
        assert_eq!(V_INVENTORY, 22);
        assert_eq!(V_STORYTOLD, 23);
        assert_eq!(V_LUNCH, 24);
        assert_eq!(V_BLOGS, 25);
        assert_eq!(V_TODAY, 0);
        assert_eq!(V_GRAPHS, 1);
        assert_eq!(V_UPSTREAM, 8);
        assert_eq!(V_PORTS, 10);
        assert_eq!(V_TIME, 11);
        assert_eq!(V_SANDBOX, 12);
        assert_eq!(V_SERVICE, 13);
        assert_eq!(V_TASKS, 14);
        assert_eq!(V_LOGS, 15);
        assert_eq!(V_TELEMETRY, 16);
        assert_eq!(V_WORKFLOWS, 17);
        assert_eq!(V_LLM, 18);
        assert_eq!(V_MEMORY, 19);
        assert_eq!(V_WEEK, 20);
    }

    fn card_view() -> CardView {
        CardView {
            id: "devcraft".into(),
            column: board::ACTIVE.into(),
            title: "devcraft".into(),
            key: "BC-12".into(),
            detail: "ship the wizard".into(),
            child: false,
            holder: Some("agy".into()),
            craft: true,
            blocked: None,
            github: false,
            age_hours: Some(3),
            changes: 4,
            ci_failed: false,
        }
    }

    #[test]
    fn cards_carry_holder_lanes_and_rich_meta() {
        let card = to_card(&card_view(), None);
        assert_eq!(card.lane, "agy");
        assert_eq!(card.assignee.as_deref(), Some("agy"));
        assert!(card.tags.iter().any(|(t, _)| t == "craft"));
        assert!(card.meta.iter().any(|m| m.contains("3h ago")));
        assert!(card.meta.iter().any(|m| m.contains("4 changes")));

        let mut bare = card_view();
        bare.holder = None;
        bare.age_hours = None;
        bare.changes = 0;
        bare.github = true;
        let plain = to_card(&bare, None);
        assert_eq!(plain.lane, board::UNCLAIMED);
        assert_eq!(plain.meta, vec!["ship the wizard".to_string()]);
        assert!(plain.tags.iter().any(|(t, _)| t == "gh"));
    }

    #[test]
    fn failed_runs_flag_their_board_card() {
        let mut red = card_view();
        red.ci_failed = true;
        let card = to_card(&red, None);
        assert!(card.tags.iter().any(|(t, _)| t == "ci-red"));
        let plain = to_card(&card_view(), None);
        assert!(!plain.tags.iter().any(|(t, _)| t == "ci-red"));
    }

    #[test]
    fn agent_badges_match_dirs_not_digests() {
        use devcraft_core::agents::overview::DirActivity;
        let repo = board::Facts {
            id: "demo".to_string(),
            name: "demo".to_string(),
            path: "C:\\fleet\\demo".to_string(),
            has_git: true,
            branch: "main".to_string(),
            dirty: 0,
            untracked: 0,
            ahead: 0,
            unmerged: false,
            index_lock: false,
            has_agents: false,
            has_claude: false,
            handover_next: String::new(),
            handover_age_hours: None,
            last_commit_age_hours: None,
            commits_14: [0; 14],
            worktrees: Vec::new(),
            task_key: None,
            claimed_by: None,
            pinned: false,
            craft: false,
        };
        let newest = vec![DirActivity {
            dir: "c:/fleet/demo".to_string(),
            agent: "opencode".to_string(),
            last_ms: 1_796_126_400_000,
        }];
        let now = 1_796_126_400_000 + 2 * 3_600_000;
        assert_eq!(
            agent_badge("demo", std::slice::from_ref(&repo), &newest, now),
            Some("opencode 2h 0m".to_string())
        );
        // Worktree cards map to their parent checkout.
        assert!(agent_badge("demo#wt", std::slice::from_ref(&repo), &newest, now).is_some());
        // Digest cards never match; unknown repos neither.
        assert_eq!(
            agent_badge("gh:3", std::slice::from_ref(&repo), &newest, now),
            None
        );
        assert_eq!(
            agent_badge("other", std::slice::from_ref(&repo), &newest, now),
            None
        );
        assert_eq!(agent_badge("demo", &[], &newest, now), None);
        // ... and the badge lands on the card as a tag.
        let card = to_card(&card_view(), Some("opencode 2h 0m"));
        assert!(card.tags.iter().any(|(t, _)| t == "opencode 2h 0m"));
    }

    #[test]
    fn lane_drops_map_to_claim_or_release() {
        assert_eq!(
            lane_op("unclaimed", "agy", "devcraft"),
            Some(LaneOp::Claim("agy".into()))
        );
        assert_eq!(
            lane_op("cursor", "unclaimed", "devcraft"),
            Some(LaneOp::Release)
        );
        assert_eq!(lane_op("agy", "agy", "devcraft"), None);
        assert_eq!(lane_op("unclaimed", "cursor", "devcraft#wt"), None);
        assert_eq!(lane_op("unclaimed", "cursor", "gh:3"), None);
        assert_eq!(lane_op("unclaimed", "nobody", "devcraft"), None);
    }

    #[test]
    fn age_labels_stay_short() {
        assert_eq!(age_label(None), None);
        assert_eq!(age_label(Some(0)).as_deref(), Some("just now"));
        assert_eq!(age_label(Some(3)).as_deref(), Some("3h ago"));
        assert_eq!(age_label(Some(72)).as_deref(), Some("3d ago"));
    }

    #[test]
    fn hilltop_timer_fires_once_per_interval() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        assert!(auto_due(None, 120, t0));
        assert!(!auto_due(Some(t0), 120, t0));
        assert!(!auto_due(Some(t0), 120, t0 + Duration::from_secs(60)));
        assert!(auto_due(Some(t0), 120, t0 + Duration::from_secs(120 * 60)));
        assert!(!auto_due(Some(t0), 0, t0 + Duration::from_secs(10_000)));
        assert_eq!(auto_wait(None, 120, t0), Duration::ZERO);
        assert!(auto_wait(Some(t0), 120, t0 + Duration::from_secs(60)) > Duration::ZERO);
    }

    #[test]
    fn nav_entries_carry_exact_view_ids() {
        // Clicking a rail, quick-row or embedded entry must land on its view,
        // whatever position the entry sits at. Resolved ids cover every view
        // exactly once, so reordering the rail can never shift pages again.
        let app = today_app();
        let entries = app.nav_entries();
        assert_eq!(entries.len(), super::VIEWS);
        let mut ids: Vec<usize> = entries
            .iter()
            .enumerate()
            .map(|(i, n)| craft_biz_ui::app::nav_target(n, i))
            .collect();
        ids.sort_unstable();
        let expected: Vec<usize> = (0..super::VIEWS).collect();
        assert_eq!(ids, expected);
    }

    #[test]
    fn report_paths_stay_compact() {
        assert_eq!(
            short_path("C:\\fleet\\mcp-central-docs\\operations\\fleet-status.md"),
            "…/operations/fleet-status.md"
        );
        assert_eq!(short_path("a/b"), "a/b");
        assert_eq!(short_path("fleet-status.md"), "fleet-status.md");
    }

    #[test]
    fn report_summary_counts_and_oldest() {
        let row = |present: bool, stale: bool, age: Option<u64>| ReportRow {
            id: "x".into(),
            title: "X".into(),
            path: "x".into(),
            present,
            age_hours: age,
            stale,
        };
        let rows = vec![
            row(true, false, Some(2)),
            row(true, true, Some(30)),
            row(false, false, None),
            row(true, false, None),
        ];
        assert_eq!(report_summary(&rows), (2, 1, 1, Some(30)));
        assert_eq!(report_summary(&[]), (0, 0, 0, None));
    }

    #[test]
    fn week_model_is_milestones_and_valid() {
        use devcraft_core::week::{row_id, WeekItem};
        let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 29).unwrap();
        let items = vec![
            WeekItem {
                id: "t1".into(),
                title: "Ship it".into(),
                repo: "devcraft".into(),
                date: today,
                overdue_days: 0,
                row_id: row_id("t1"),
            },
            WeekItem {
                id: "t2".into(),
                title: "Late thing".into(),
                repo: String::new(),
                date: today,
                overdue_days: 2,
                row_id: row_id("t2"),
            },
        ];
        let model = week_model(&items, today);
        assert!(model.validate().is_empty());
        assert_eq!(model.rows.len(), 2);
        assert!(model
            .rows
            .iter()
            .all(|r| r.kind == craft_biz_ui::gantt::egui_gantt::RowKind::Milestone));
        assert!(model.rows[1].critical);
        assert!(!model.rows[0].critical);
        let style = gantt_style(&skins::SkinState::default().palette());
        assert_eq!(
            style.background,
            skins::SkinState::default().palette().canvas
        );
    }

    fn today_app() -> DevApp {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!(
            "devcraft-today-golden-{}-{}",
            std::process::id(),
            n
        ));
        let _ = std::fs::remove_dir_all(&root);
        let docs = root.join("mcp-central-docs").join("operations");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::write(
            docs.join("fleet-status.md"),
            "\
Generated: 2026-11-14T05:08:49+00:00
Repos scanned: 2
- Open PRs: **3**
- Open issues: **1**
- Stale PRs (14d): **0**
- Stale issues: **0**
- Open discussions: **0**
- Unanswered: **0**
- Dirty worktrees (uncommitted/untracked): **0**
- Sync drift: **0**
",
        )
        .unwrap();
        std::env::set_var("DEVCRAFT_ROOT", &root);
        let mut app = DevApp::open().unwrap();
        std::env::remove_var("DEVCRAFT_ROOT");
        // Animated backdrops use wall-clock time, so screenshots pin Solid.
        app.skin.backdrop = skins::BackdropStyle::Solid;
        app
    }

    /// Today as the window paints it, with everything that moves pinned: the
    /// skin (not the one saved on this machine), the root label (the temp
    /// folder name changes per run) and the Claude week reading (wall clock).
    fn snap_today(dark: bool, name: &str) -> egui_kittest::Harness<'static, DevApp> {
        let mut app = today_app();
        let skin = if dark {
            skins::SkinId::BattleConsole
        } else {
            skins::SkinId::DaylightStudio
        };
        app.skin = skins::SkinState {
            skin,
            decor: skin.recommended_decor(),
            last_dark: skins::SkinId::BattleConsole,
            backdrop: skins::BackdropStyle::Solid,
            backdrop_intensity: 1.0,
            animate_backdrop: false,
            app: "devcraft".to_string(),
        };
        app.root_label = r"C:\fleet".to_string();
        app.claude_pace = Some((
            std::time::Instant::now(),
            sample_pace(Some(60.0), 0),
            vienna(),
        ));
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1100.0, 1680.0))
            .with_pixels_per_point(1.0)
            .with_theme(if dark {
                egui::Theme::Dark
            } else {
                egui::Theme::Light
            })
            .with_accessibility_check(false)
            .build_ui_state(
                move |ui, app: &mut DevApp| {
                    craft_biz_ui::theme::install_fonts(ui.ctx());
                    // The skin sets the visuals, as `DevApp::view` does. Kit
                    // visuals alone put dark text on the skin's dark cards.
                    app.skin.apply_to_ctx(ui.ctx());
                    let mut frame = Frame::idle();
                    app.view_today(ui, &mut frame);
                },
                app,
            );
        harness.run_steps(4);
        harness.snapshot(name);
        harness
    }

    /// Content right edge minus allowed right edge for one page at one width.
    fn page_overflow(view: usize, width: f32) -> f32 {
        let app = today_app();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(0.0_f32));
        let sink = seen.clone();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(width, 1700.0))
            .with_pixels_per_point(1.0)
            .with_accessibility_check(false)
            .build_ui_state(
                move |ui, app: &mut DevApp| {
                    craft_biz_ui::theme::install_fonts(ui.ctx());
                    ui.ctx().set_visuals(craft_biz_ui::theme::visuals(true));
                    let mut frame = Frame::idle();
                    let allowed = ui.max_rect().right();
                    ScrollArea::vertical().show(ui, |ui| {
                        match view {
                            V_GRAPHS => app.view_graphs(ui, &mut frame),
                            V_GIT => app.view_git(ui, &mut frame),
                            V_GITHUB => app.view_github(ui, &mut frame),
                            V_DOCKER => app.view_docker(ui, &mut frame),
                            V_REPORTS => app.view_reports(ui, &mut frame),
                            V_CRAFTS => app.view_crafts(ui, &mut frame),
                            V_STORYTOLD => app.view_storytold(ui, &mut frame),
                            V_UPSTREAM => app.view_upstream(ui, &mut frame),
                            V_CLAIMS => app.view_claims(ui, &mut frame),
                            V_PORTS => app.view_ports(ui, &mut frame),
                            V_TIME => app.view_time(ui, &mut frame),
                            V_SANDBOX => app.view_sandbox(ui, &mut frame),
                            V_SERVICE => app.view_service(ui, &mut frame),
                            V_TASKS => app.view_tasks(ui, &mut frame),
                            V_LOGS => app.view_logs(ui, &mut frame),
                            V_TELEMETRY => app.view_telemetry(ui, &mut frame),
                            V_WORKFLOWS => app.view_workflows(ui, &mut frame),
                            V_MEMORY => app.view_memory(ui, &mut frame),
                            V_WEEK => app.view_week(ui, &mut frame),
                            V_LUNCH => app.view_lunch(ui, &mut frame),
                            V_BLOGS => app.view_blogs(ui, &mut frame),
                            V_AGENTS => app.view_agents(ui, &mut frame),
                            V_INVENTORY => app.view_inventory(ui, &mut frame),
                            V_LLM => app.view_llm(ui, &mut frame),
                            _ => app.view_today(ui, &mut frame),
                        }
                        *sink.lock().unwrap() = ui.min_rect().right() - allowed;
                    });
                },
                app,
            );
        // Pages with a spinner never settle, so step a fixed number of frames.
        harness.run_steps(4);
        // `DEVCRAFT_DUMP_PAGES=1 cargo test -p devcraft-app pages_fit` writes
        // each render to the temp folder, for looking at a layout by eye.
        if std::env::var("DEVCRAFT_DUMP_PAGES").is_ok() {
            let path =
                std::env::temp_dir().join(format!("devcraft-page-{view}-{}.png", width as u32));
            harness.render().unwrap().save(path).unwrap();
        }
        let over = *seen.lock().unwrap();
        over
    }

    /// Regression: cards ran past the right edge of the page instead of
    /// resizing (Reports at every width; Today, Week and Settings once the
    /// page got narrow, which is what zooming in or opening the chat dock
    /// does). No page may lay out wider than it is given.
    #[test]
    fn pages_fit_their_width() {
        let mut wide = Vec::new();
        for view in 0..=V_BLOGS {
            if view == V_BOARD {
                continue;
            }
            for width in [1100.0_f32, 800.0, 600.0] {
                let over = page_overflow(view, width);
                if over > 1.0 {
                    wide.push(format!("page {view} at {width}: {over:.1} too wide"));
                }
            }
        }
        // These three also hold at phone-like widths. GitHub and Settings do
        // not yet: their KPI row and form rows come from the shared kit.
        for view in [
            V_TODAY,
            V_REPORTS,
            V_WEEK,
            V_SERVICE,
            V_LUNCH,
            V_BLOGS,
            V_AGENTS,
            V_INVENTORY,
        ] {
            let over = page_overflow(view, 450.0);
            if over > 1.0 {
                wide.push(format!("page {view} at 450: {over:.1} too wide"));
            }
        }
        assert!(wide.is_empty(), "{}", wide.join("\n"));
    }

    /// Render one page body (no header) at a width; returns how far it lays
    /// out past its right edge, and writes a PNG when DEVCRAFT_DUMP_PAGES is
    /// set.
    fn body_overflow(
        name: &str,
        width: f32,
        mut draw: impl FnMut(&mut egui::Ui, &skins::SkinPalette) + 'static,
    ) -> f32 {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(0.0_f32));
        let sink = seen.clone();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(width, 1400.0))
            .with_pixels_per_point(1.0)
            .with_accessibility_check(false)
            .build_ui(move |ui| {
                craft_biz_ui::theme::install_fonts(ui.ctx());
                let skin = skins::SkinState {
                    skin: skins::SkinId::DaylightStudio,
                    decor: skins::SkinId::DaylightStudio.recommended_decor(),
                    last_dark: skins::SkinId::BattleConsole,
                    backdrop: skins::BackdropStyle::Solid,
                    backdrop_intensity: 1.0,
                    animate_backdrop: false,
                    app: "devcraft".to_string(),
                };
                skin.apply_to_ctx(ui.ctx());
                let palette = skin.palette();
                let allowed = ui.max_rect().right();
                ScrollArea::vertical().show(ui, |ui| {
                    draw(ui, &palette);
                    *sink.lock().unwrap() = ui.min_rect().right() - allowed;
                });
            });
        harness.run_steps(4);
        if std::env::var("DEVCRAFT_DUMP_PAGES").is_ok() {
            let path = std::env::temp_dir().join(format!("devcraft-{name}-{}.png", width as u32));
            harness.render().unwrap().save(path).unwrap();
        }
        let over = *seen.lock().unwrap();
        over
    }

    fn sample_services() -> Vec<devcraft_core::nssm::NssmService> {
        devcraft_core::nssm::parse_list(
            r#"[{"name":"advanced-memory-mcp-daemon","display_name":"advanced-memory-mcp-daemon","state":"Running","start_mode":"Auto","account":"LocalSystem","pid":6400,"app_pids":[34212,75752,85340],"application":"C:\\fleet\\advanced-memory-mcp\\.venv\\Scripts\\python.exe","parameters":"-m advanced_memory.cli.main mcp --transport streamable-http --host 127.0.0.1 --port 10732 --rest-port 10705","directory":"C:\\fleet\\advanced-memory-mcp","stdout":"C:\\fleet\\advanced-memory-mcp\\logs\\daemon-service-stdout.log","stderr":"","exit_action":"Restart","env_extra":["VIRTUAL_ENV=C:\\dev\\repos\\advanced-memory-mcp\\.venv","INTEL_REPORTS_HUB_PASS=intel"],"listening":[10705,10732]},
            {"name":"advanced-memory-mcp","state":"Stopped","start_mode":"Disabled","pid":0,"app_pids":[],"application":"D:\\Dev\\x\\uvicorn.exe","parameters":"app --port 10705","listening":[]}]"#,
        )
        .unwrap()
    }

    #[test]
    fn services_page_fits_and_masks_secrets() {
        for width in [1100.0_f32, 600.0, 450.0] {
            let mut page = services_ui::ServicesPage::with_list(
                sample_services(),
                "advanced-memory-mcp-daemon",
                width < 1000.0,
            );
            let over = body_overflow("services", width, move |ui, palette| page.ui(ui, palette));
            assert!(over <= 1.0, "services at {width}: {over:.1} too wide");
        }
        // The masked environment is what the page and the edit form show.
        let daemon = sample_services()
            .into_iter()
            .find(|s| s.name == "advanced-memory-mcp-daemon")
            .unwrap();
        let shown = devcraft_core::nssm::masked_env(&daemon.env_extra);
        assert_eq!(shown[1], "INTEL_REPORTS_HUB_PASS=***");
    }

    /// The sidebar takes its colours from the shell's tokens, the page from the skin.
    #[test]
    fn sidebar_follows_the_skin_whatever_the_shell_stored() {
        for skin in skins::SkinId::ALL {
            for stored in skins::SkinId::ALL {
                let ctx = egui::Context::default();
                let mut prefs = UiSettings::default();
                assert!(shell::select_skin(&ctx, &mut prefs, &format!("{stored:?}")));
                let mine = skins::SkinState {
                    skin,
                    app: String::new(),
                    ..skins::SkinState::default()
                };
                paint_skin(&mine, &ctx);
                assert_eq!(
                    craft_biz_ui::theme::current(&ctx).dark,
                    !skin.is_light(),
                    "{skin:?} with {stored:?} stored"
                );
            }
        }
    }

    /// The whole window, menus included. The sidebar is drawn before the page,
    /// so it shows a new skin one frame later: that frame has to be asked for.
    #[test]
    fn sidebar_follows_every_skin_change_in_the_window() {
        use craft_biz_ui::menu::Picked;
        let mut app = today_app();
        // An empty app name never writes this machine's skin.json.
        app.skin.app = String::new();
        app.skin.animate_backdrop = false;
        app.welcome.open = false;
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1100.0, 800.0))
            .with_accessibility_check(false)
            .build_ui_state(
                |ui, sh: &mut app::Shell<DevApp>| sh.show(ui),
                app::Shell::new(app, None),
            );
        harness.run_steps(3);
        let follows = |h: &egui_kittest::Harness<'_, app::Shell<DevApp>>, what: &str| {
            let light = h.state().app.skin.skin.is_light();
            assert_eq!(
                craft_biz_ui::theme::current(&h.ctx).dark,
                !light,
                "{what}: sidebar and page differ"
            );
        };
        for skin in skins::SkinId::ALL {
            let id = format!("skin.{skin:?}");
            harness.state_mut().trigger(Picked::Action(id.clone()));
            harness.step();
            assert!(harness.ctx.has_requested_repaint(), "{id}: no new frame");
            harness.run_steps(2);
            assert_eq!(harness.state().app.skin.skin, skin);
            follows(&harness, &id);
            for shell_theme in ["shell.theme_light", "shell.theme_dark"] {
                harness
                    .state_mut()
                    .trigger(Picked::Action(shell_theme.into()));
                harness.run_steps(3);
                follows(&harness, shell_theme);
            }
        }
    }

    #[test]
    fn health_block_fits() {
        use devcraft_core::health::{
            self, DiskEvents, DriveFacts, Facts, Memory, PathFacts, PathValue,
        };
        let value = |text: String| PathValue {
            expanded: text,
            expandable: true,
        };
        let drive = |letter: &str, label: &str, free: u64| DriveFacts {
            letter: letter.into(),
            label: label.into(),
            total: 5_000 << 30,
            free,
            partition: Some(true),
        };
        let machine = format!(
            r"C:\Windows;C:\WINDOWS;{}",
            r"C:\Program Files\Tool;".repeat(180)
        );
        let facts = Facts {
            path: Some(PathFacts {
                machine: value(machine.clone()),
                user: value(r"C:\Users\someone\AppData\Local\Programs\Ollama".into()),
            }),
            explorer_path: Some(machine),
            drives: Some(vec![
                drive("C", "", 900 << 30),
                drive("F", "Video archive with a long label", 190 << 20),
                drive("K", "Media", 190 << 20),
            ]),
            memory: Some(Memory {
                total: 64 << 30,
                available: 10 << 30,
                commit_limit: 256 << 30,
                commit_free: 3 << 30,
            }),
            disk_events: Some(vec![DiskEvents {
                disk: Some(3),
                id: 51,
                count: 5,
                last: "2026-12-23 23:28".into(),
                letters: vec!["J".into()],
            }]),
            errors: Default::default(),
        };
        let rules = health::parse_drive_rules("K=ignore").unwrap();
        for width in [1100.0_f32, 600.0, 450.0] {
            let report = health::evaluate(&facts, &rules, &|_| true);
            assert_eq!(report.warnings.len(), 4);
            let mut block = health_ui::HealthBlock::with_report(report);
            let over = body_overflow("health", width, move |ui, palette| {
                block.warning(ui, palette);
                block.ui(ui, palette);
            });
            assert!(over <= 1.0, "health at {width}: {over:.1} too wide");
        }
    }

    #[test]
    fn lunch_page_fits() {
        use devcraft_core::lunch::{MenuDay, MenuItem, SourceKind, SourceMenu};
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let day = MenuDay {
            weekday: "Donnerstag".into(),
            label: "Donnerstag 03.Dezember".into(),
            date: Some(today),
            soup: vec!["Tagessuppe oder Rindssuppe mit Nudeln".into()],
            items: vec![
                MenuItem {
                    text: "Gegrilltes Schweinsrückensteak/Speckfisolen/Pfeffersauce/Braterdäpfel"
                        .into(),
                    price_eur: Some(11.9),
                },
                MenuItem {
                    text: "Hausgemachter Erdäpfelpuffer/Blattsalat/Kräuterdip".into(),
                    price_eur: Some(11.4),
                },
            ],
        };
        let menus = vec![
            SourceMenu {
                id: "orlik".into(),
                name: "Gasthaus Orlik".into(),
                kind: SourceKind::HtmlDays,
                page: "https://www.gasthaus-orlik.at/mittagmenues.html".into(),
                address: "Spittelauer Platz 1, 1090 Wien".into(),
                fetched_at: None,
                days: vec![day],
                image_path: None,
                error: None,
            },
            SourceMenu {
                id: "golden-harp-1090".into(),
                name: "The Golden Harp Alsergrund".into(),
                kind: SourceKind::Image,
                page: "https://www.goldenharp1090.at/wochenempfehlung.html".into(),
                address: "Alserbachstraße 37, 1090 Wien".into(),
                fetched_at: None,
                days: Vec::new(),
                image_path: None,
                error: Some("HTTP 404".into()),
            },
        ];
        let root = std::env::temp_dir().join(format!("devcraft-lunch-ui-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        // `DEVCRAFT_LUNCH_IMAGE=<jpg>` renders a real weekly sheet in the picture card.
        let mut menus = menus;
        if let Ok(path) = std::env::var("DEVCRAFT_LUNCH_IMAGE") {
            menus[1].image_path = Some(path);
            menus[1].error = None;
        }
        for width in [1100.0_f32, 450.0] {
            let mut page = lunch_ui::LunchPage::with_menus(&root, menus.clone(), today);
            let over = body_overflow("lunch", width, move |ui, palette| page.ui(ui, palette));
            assert!(over <= 1.0, "lunch at {width}: {over:.1} too wide");
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn blogs_page_fits() {
        use devcraft_core::blogs::{BlogPost, BlogSource, SourceWithLatest};
        use std::collections::HashMap;
        let root = std::env::temp_dir().join(format!("devcraft-blogs-ui-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let source = BlogSource {
            id: "simon-willison".into(),
            name: "Simon Willison".into(),
            feed_url: "https://simonwillison.net/atom/everything/".into(),
            page_url: "https://simonwillison.net/".into(),
            enabled: true,
        };
        let post = |title: &str| BlogPost {
            source_id: "simon-willison".into(),
            guid: title.into(),
            title: title.into(),
            url: "https://simonwillison.net/2026/example/".into(),
            published: "2026-12-09".into(),
            summary: "A short summary of the example post.".into(),
        };
        let rows = vec![SourceWithLatest {
            source,
            post_count: 3,
            latest: Some(post("Latest post with a fairly long title")),
            error: None,
        }];
        let mut history = HashMap::new();
        history.insert(
            "simon-willison".to_string(),
            vec![
                post("Latest post with a fairly long title"),
                post("Second post"),
                post("Third post"),
            ],
        );
        for width in [1100.0_f32, 800.0, 600.0] {
            let mut page = blogs_ui::BlogsPage::with_rows(&root, rows.clone(), history.clone());
            let over = body_overflow("blogs", width, move |ui, palette| {
                page.ui(ui, palette);
            });
            assert!(over <= 1.0, "blogs at {width}: {over:.1} too wide");
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn kpi_and_report_grids_shrink_with_the_page() {
        assert_eq!(skins::kpi_columns(1092.0, 8.0), 4);
        assert_eq!(skins::kpi_columns(700.0, 8.0), 4);
        assert_eq!(skins::kpi_columns(600.0, 8.0), 3);
        assert_eq!(skins::kpi_columns(442.0, 8.0), 2);
        assert_eq!(skins::kpi_columns(100.0, 8.0), 1);
        assert_eq!(report_cards_per_row(1092.0, 264.0, 8.0), 3);
        assert_eq!(report_cards_per_row(592.0, 264.0, 8.0), 2);
        assert_eq!(report_cards_per_row(200.0, 176.0, 8.0), 1);
    }

    /// UTC+1, so times print the same on every machine.
    fn vienna() -> chrono::FixedOffset {
        chrono::FixedOffset::east_opt(3600).unwrap()
    }

    fn sample_pace(used: Option<f64>, age_minutes: i64) -> devcraft_core::usage::Pace {
        use chrono::TimeZone;
        use devcraft_core::usage::{pace, Limit, UsageSnapshot};
        // Tue 2026-12-01 11:34 UTC; the week ends Sat 2026-12-05 09:00 UTC.
        let now = chrono::Utc
            .with_ymd_and_hms(2026, 12, 1, 11, 34, 0)
            .unwrap();
        let reset = chrono::Utc.with_ymd_and_hms(2026, 12, 5, 9, 0, 0).unwrap();
        let snapshot = used.map(|used_pct| UsageSnapshot {
            captured_at: now - chrono::Duration::minutes(age_minutes),
            seven_day: Some(Limit {
                used_pct,
                resets_at: Some(reset),
            }),
            five_hour: None,
            source: None,
        });
        pace(snapshot.as_ref(), now, reset)
    }

    #[test]
    fn status_line_says_what_needs_attention() {
        use devcraft_core::usage::Verdict;
        let busy = StatusFacts {
            checkouts: 38,
            dirty: 7,
            ahead: 3,
            claims: 2,
            ci_red: Some(1),
            claude: Some((72.4, 60.1, Verdict::Hot)),
            digest: "08:12".into(),
            auto_mins: 5,
        };
        assert_eq!(
            status_text(&busy),
            "38 checkouts | 7 dirty | 3 unpushed | CI 1 red | Claude 72% used, week 60% hot | 2 claimed | digest 08:12 | auto 5m"
        );
        let quiet = StatusFacts {
            checkouts: 4,
            dirty: 0,
            ahead: 0,
            claims: 0,
            ci_red: Some(0),
            claude: None,
            digest: String::new(),
            auto_mins: 0,
        };
        assert_eq!(
            status_text(&quiet),
            "4 checkouts | all clean | CI green | manual refresh"
        );
        let unread = StatusFacts {
            checkouts: 4,
            dirty: 0,
            ahead: 0,
            claims: 0,
            ci_red: None,
            claude: None,
            digest: String::new(),
            auto_mins: 15,
        };
        assert_eq!(status_text(&unread), "4 checkouts | all clean | auto 15m");
    }

    #[test]
    fn digest_stamp_is_short_for_today_and_dated_for_older() {
        let now = chrono::Local::now();
        assert_eq!(
            digest_stamp(&now.to_rfc3339(), now),
            now.format("%H:%M").to_string()
        );
        let old = now - chrono::Duration::days(2);
        let stamp = digest_stamp(&old.to_rfc3339(), now);
        assert!(stamp.contains(". "), "{stamp}");
        assert_eq!(digest_stamp("not a time", now), "");
    }

    #[test]
    fn status_line_has_no_root_path_and_no_language_toggle_text() {
        let app = today_app();
        let line = app.status_info();
        assert!(
            !line.contains(&app.pit.root.display().to_string()),
            "{line}"
        );
        assert!(!line.contains("Deutsch"), "{line}");
    }
    #[test]
    fn claude_week_note_says_what_it_knows() {
        let hot = claude_week_note(&sample_pace(Some(60.0), 0), vienna());
        assert_eq!(
            hot,
            "10.3% per day left | runs out Thu 14:16 at this rate | reading just now"
        );
        let old = claude_week_note(&sample_pace(Some(30.0), 200), vienna());
        assert_eq!(old, "18.0% per day left | reading 3h 20m old");
        assert_eq!(
            claude_week_note(&sample_pace(Some(140.0), 5), vienna()),
            "reading 5m old"
        );
        let none = claude_week_note(&sample_pace(None, 0), vienna());
        assert!(none.starts_with("No usage reading for this week yet."));
        assert!(none.ends_with("Week end assumed Saturday 10:00."));
    }

    /// The card must wrap inside whatever width it gets, and draw for every
    /// verdict without panicking.
    #[test]
    fn claude_week_card_fits_narrow_and_wide() {
        let cases = [
            ("hot", sample_pace(Some(60.0), 0)),
            ("stale", sample_pace(Some(30.0), 200)),
            ("out", sample_pace(Some(140.0), 5)),
            ("none", sample_pace(None, 0)),
        ];
        for (name, pace) in cases {
            for width in [1100.0_f32, 320.0] {
                let seen = std::sync::Arc::new(std::sync::Mutex::new(0.0_f32));
                let sink = seen.clone();
                let shown = pace.clone();
                let mut harness = egui_kittest::Harness::builder()
                    .with_size(egui::vec2(width, 220.0))
                    .with_pixels_per_point(1.0)
                    .with_accessibility_check(false)
                    .build_ui(move |ui| {
                        craft_biz_ui::theme::install_fonts(ui.ctx());
                        ui.ctx().set_visuals(craft_biz_ui::theme::visuals(true));
                        let palette = skins::SkinState::load("devcraft").palette();
                        let allowed = ui.max_rect().right();
                        let note = (name == "none").then_some("No Claude Code sign-in found.");
                        let _ = claude_week_card(
                            ui,
                            &palette,
                            &shown,
                            vienna(),
                            name == "hot",
                            note,
                            true,
                        );
                        *sink.lock().unwrap() = ui.min_rect().right() - allowed;
                    });
                harness.run_steps(3);
                if std::env::var("DEVCRAFT_DUMP_PAGES").is_ok() {
                    let path = std::env::temp_dir()
                        .join(format!("devcraft-claude-week-{name}-{}.png", width as u32));
                    harness.render().unwrap().save(path).unwrap();
                }
                let over = *seen.lock().unwrap();
                assert!(over <= 1.0, "{name} at {width}: {over:.1} too wide");
            }
        }
    }

    /// Pixel test, rendered through wgpu. The PNGs come from Mesa's software
    /// renderer on Linux. Windows CI runners and the winops service session
    /// on Goliath cannot create a wgpu device at all, so it is ignored there.
    #[test]
    #[cfg_attr(
        not(target_os = "linux"),
        ignore = "needs a wgpu device; the goldens are Linux (Mesa) renders"
    )]
    fn today_golden_light_and_dark() {
        let mut light = snap_today(false, "today-light");
        let mut dark = snap_today(true, "today-dark");
        let mut results = light.take_snapshot_results();
        results.extend_harness(&mut dark);
    }
}
