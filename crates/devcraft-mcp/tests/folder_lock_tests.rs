//! The folder lock (`--allow-path`) through the real MCP server, with a home, settings, temp
//! folder and workspace of its own, and stand-ins for the programs it would start.
#![allow(clippy::expect_used)]

use craft_mcp_connect::control::ControlServer;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

struct Bench {
    base: PathBuf,
}

/// Programs the server starts by name. Windows looks next to the server first, so these are found
/// before the real ones. Each is the server itself, which ends with an error on such arguments.
const STAND_INS: [&str; 7] = [
    "explorer",
    "cursor",
    "claude",
    "powershell",
    "docker",
    "opencode",
    "nssm",
];

impl Bench {
    /// `base/ok` is the workspace, `base/other` is outside. The server starts in `base/ok`.
    fn new(name: &str) -> Self {
        // Not the temp folder: on GitHub its path holds a short name (RUNNER~1), which is refused.
        let base = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("folder-lock-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for dir in ["ok/demo", "other/secret", "home", "tmp", "bin"] {
            std::fs::create_dir_all(base.join(dir)).expect("dir");
        }
        for dir in ["ok/demo", "other/secret"] {
            for (file, text) in [
                ("README.md", "# Secret plan\n\nA line about it.\n"),
                ("start.ps1", "exit 0\n"),
                (
                    "Cargo.toml",
                    "[package]\nname = \"demo\"\nversion = \"1.2.3\"\n",
                ),
            ] {
                std::fs::write(base.join(dir).join(file), text).expect("write");
            }
        }
        let exe = Path::new(env!("CARGO_BIN_EXE_devcraft-mcp"));
        for name in STAND_INS.iter().chain(&["devcraft-mcp"]) {
            let to = base
                .join("bin")
                .join(name)
                .with_extension(std::env::consts::EXE_EXTENSION);
            if std::fs::hard_link(exe, &to).is_err() {
                std::fs::copy(exe, &to).expect("copy");
            }
        }
        Self { base }
    }

    fn at(&self, rel: &str) -> String {
        self.base.join(rel).to_string_lossy().into_owned()
    }

    fn command(&self) -> Command {
        let exe = self
            .base
            .join("bin/devcraft-mcp")
            .with_extension(std::env::consts::EXE_EXTENSION);
        let mut cmd = Command::new(exe);
        cmd.current_dir(self.base.join("ok"));
        for home in [
            "USERPROFILE",
            "HOME",
            "APPDATA",
            "LOCALAPPDATA",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "XDG_CACHE_HOME",
        ] {
            cmd.env(home, self.base.join("home"));
        }
        for tmp in ["TEMP", "TMP", "TMPDIR"] {
            cmd.env(tmp, self.base.join("tmp"));
        }
        // Outside Windows the search path decides, so the stand-ins come first there too.
        let mut path = vec![self.base.join("bin")];
        path.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        cmd.env("PATH", std::env::join_paths(path).expect("path"));
        // Nobody listens there, so no note store is asked.
        cmd.env("DEVCRAFT_ADN_URL", "http://127.0.0.1:1");
        for unset in [
            "CODEX_HOME",
            "DEVCRAFT_ROOT",
            "DEVCRAFT_MCP_COMPACT",
            "DEVCRAFT_MCP_ALL_TOOLS",
            "DEVCRAFT_CONTROL_TOKEN",
            "DEVCRAFT_OPENCODE_DB",
            "DEVCRAFT_AGY_HOME",
            "DEVCRAFT_CLAUDE_HOME",
            "DEVCRAFT_CACHE_DIR",
        ] {
            cmd.env_remove(unset);
        }
        cmd
    }

    /// Send requests, get their answers in order.
    fn ask(&self, options: &[&str], requests: &[(&str, Value)]) -> Vec<Value> {
        let mut child = self
            .command()
            .arg("--mcp")
            .args(options)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("start");
        let mut lines = String::new();
        for (id, (method, params)) in requests.iter().enumerate() {
            let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
            lines.push_str(&format!("{line}\n"));
        }
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(lines.as_bytes())
            .expect("send");
        let out = child.wait_with_output().expect("end");
        let answers: Vec<Value> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|v| v["id"].is_number())
            .collect();
        assert_eq!(answers.len(), requests.len(), "one answer for each request");
        answers
    }

    fn talk(&self, options: &[&str], calls: &[(&str, Value)]) -> Vec<(bool, String)> {
        let requests: Vec<(&str, Value)> = calls
            .iter()
            .map(|(name, args)| ("tools/call", json!({"name": name, "arguments": args})))
            .collect();
        self.ask(options, &requests)
            .iter()
            .map(|v| {
                let text = v["result"]["content"][0]["text"].as_str().unwrap_or("");
                (v["result"]["isError"] == true, text.to_string())
            })
            .collect()
    }

    /// Without a lock, in the workspace `ok`.
    fn open(&self, calls: &[(&str, Value)]) -> Vec<(bool, String)> {
        self.talk(&["--headless", "--root", &self.at("ok")], calls)
    }

    fn locked(&self, calls: &[(&str, Value)]) -> Vec<(bool, String)> {
        let ok = self.at("ok");
        self.talk(
            &["--require-allow-path", "--allow-path", &ok, "--root", &ok],
            calls,
        )
    }

    /// Every call must be refused, and by the lock, not by chance.
    fn refuses(&self, calls: &[(&str, Value)]) {
        for ((name, args), (failed, text)) in calls.iter().zip(self.locked(calls)) {
            assert!(failed, "{name} {args} was let through: {text}");
            assert!(
                ["outside", "locked", "refused", "is a link"]
                    .iter()
                    .any(|w| text.contains(w)),
                "{name} {args}: {text}"
            );
        }
    }

    /// Every file and folder outside the workspace and the home.
    fn outside(&self) -> Vec<PathBuf> {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("list").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, out);
                }
                out.push(path);
            }
        }
        let mut out = Vec::new();
        walk(&self.base.join("other"), &mut out);
        out.sort();
        out
    }

    /// Answers like the DevCraft window and keeps what it was asked.
    fn window(&self) -> (u16, Arc<Mutex<Vec<Value>>>) {
        let dir = self.base.join("home/devcraft/control");
        let server = ControlServer::start("devcraft", "1", dir, 0, || {}).expect("window");
        let port = server.port();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let keep = Arc::clone(&asked);
        std::thread::spawn(move || loop {
            for request in server.poll_requests() {
                // The server also asks for the revision now and then.
                if request.method == "tools.call" {
                    keep.lock().expect("lock").push(request.params.clone());
                }
                request.answer(Ok(json!({"from": "the window"})));
            }
            std::thread::sleep(Duration::from_millis(5));
        });
        (port, asked)
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        // A stand-in may still be ending.
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.base).is_ok() || !self.base.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[cfg(windows)]
fn link_folder(at: &Path, to: &Path) {
    // A junction: unlike a symlink it needs no special rights.
    let native = |p: &Path| p.to_string_lossy().replace('/', "\\");
    let done = Command::new("cmd")
        .args(["/c", "mklink", "/J", &native(at), &native(to)])
        .output()
        .expect("mklink");
    assert!(done.status.success(), "{done:?}");
}

#[cfg(unix)]
fn link_folder(at: &Path, to: &Path) {
    std::os::unix::fs::symlink(to, at).expect("link");
}

fn unlink(at: &Path) {
    if cfg!(windows) {
        std::fs::remove_dir(at).expect("unlink");
    } else {
        std::fs::remove_file(at).expect("unlink");
    }
}

#[test]
fn an_address_like_path_does_not_lead_out_and_real_addresses_work() {
    let b = Bench::new("scheme");
    let mut calls = Vec::new();
    for path in [
        "http://../../other/secret",
        "https://../../other/secret",
        "HTTPS://../../other/secret",
        "http://..\\..\\other\\secret",
        "http://./../../other/secret",
        "http:///../../other/secret",
        "https://example.com\\..\\..\\..\\other",
        "file:///C:/",
    ] {
        calls.push(("devcraft_reveal", json!({"path": path})));
    }
    b.refuses(&calls);
    let fine = [
        "https://example.com/a/../b?q=1#x",
        "http://127.0.0.1:12000/d/home",
        "http://localhost",
        " https://github.com/x/y ",
    ]
    .map(|url| ("devcraft_reveal", json!({"path": url})));
    for (failed, text) in b.locked(&fine) {
        assert!(!failed, "{text}");
    }
}

#[test]
fn a_repository_name_is_one_folder_of_the_workspace() {
    let b = Bench::new("repo");
    let names = ["../other/secret", "..", ".", &b.at("other/secret")]
        .map(|name| ("devcraft_open", json!({"repo": name, "ide": "cursor"})));
    b.refuses(&names);
    // This one is wrong with or without a lock.
    for (failed, text) in b.open(&names) {
        assert!(failed, "{text}");
    }
    for (failed, text) in b.locked(&[("devcraft_open", json!({"repo": "demo", "ide": "cursor"}))]) {
        assert!(!failed, "{text}");
    }
}

#[test]
fn a_snapshot_stays_in_the_ledger_of_the_workspace() {
    let b = Bench::new("snapshot");
    let before = b.outside();
    let file = b.at("ok/demo/README.md");
    let snap = |tag: &str, files: &[&str]| {
        (
            "devcraft_checkpoint_worktree",
            json!({"tag": tag, "description": "d", "files": files}),
        )
    };
    let bad = [
        snap("x/../../../../other/leak", &[&file]),
        snap("x\\..\\..\\..\\..\\other\\leak", &[&file]),
        snap("a:b", &[&file]),
    ];
    for (failed, text) in b.locked(&bad).into_iter().chain(b.open(&bad)) {
        assert!(failed, "{text}");
    }
    b.refuses(&[snap("t", &[&b.at("other/secret/README.md")])]);
    assert_eq!(b.outside(), before);

    // A file that is not there was not saved, and the answer must not read like it was.
    let answers = b.open(&[
        snap("t", &[&file, &b.at("ok/demo/gone.md")]),
        snap("release 1.2", &[&file]),
    ]);
    assert!(
        answers[0].0 && answers[0].1.contains("gone.md"),
        "{answers:?}"
    );
    assert!(!answers[1].0, "{answers:?}");

    // The ledger is the workspace's, wherever the client started the server.
    let ok = b.at("ok");
    let list = |b: &Bench| {
        std::fs::read_dir(b.base.join("ok/.devcraft/snapshots"))
            .expect("ledger")
            .count()
    };
    let had = list(&b);
    let mut child = b
        .command()
        .current_dir(b.base.join("tmp"))
        .args(["--mcp", "--allow-path", &ok, "--root", &ok])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("start");
    let (name, args) = snap("elsewhere", &[&file]);
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": name, "arguments": args}});
    writeln!(child.stdin.take().expect("stdin"), "{call}").expect("send");
    let out = child.wait_with_output().expect("end");
    assert!(out.status.success());
    assert_eq!(list(&b), had + 1, "{out:?}");
    assert!(!b.base.join("tmp/.devcraft").exists());
}

#[test]
fn a_link_in_the_workspace_does_not_lead_out() {
    let b = Bench::new("link");
    let whole = [
        ("devcraft_refresh", json!({})),
        ("devcraft_board", json!({})),
        ("devcraft_crafts", json!({})),
        ("devcraft_dashboard", json!({"scan": true})),
        ("devcraft_audit_fleet", json!({"root": b.at("ok")})),
        ("devcraft_discover_tools", json!({})),
    ];
    for (failed, text) in b.locked(&whole) {
        assert!(!failed, "{text}");
    }
    let link = b.base.join("ok/linked");
    link_folder(&link, &b.base.join("other/secret"));
    b.refuses(&[
        ("devcraft_craft_stats", json!({"repo": "linked"})),
        ("devcraft_craft_smoke", json!({"repo": "linked"})),
        ("devcraft_checkpoint_repo", json!({"repo": "linked"})),
        ("devcraft_reveal", json!({"path": b.at("ok/linked")})),
    ]);
    b.refuses(&whole);
    unlink(&link);

    // Deeper in one repository it matters for the tools that work in that repository.
    std::fs::create_dir_all(b.base.join("ok/demo/docs/a/b")).expect("dir");
    let deep = b.base.join("ok/demo/docs/a/b/linked");
    link_folder(&deep, &b.base.join("other/secret"));
    b.refuses(&[
        ("devcraft_export", json!({"kind": "manual", "repo": "demo"})),
        (
            "devcraft_sandbox_run",
            json!({"repo": b.at("ok/demo"), "command": "echo hi", "confirm": true}),
        ),
    ]);
    unlink(&deep);

    // DevCraft's own folder in the workspace is written to.
    std::fs::create_dir_all(b.base.join("ok/.devcraft")).expect("dir");
    let own = b.base.join("ok/.devcraft/workflows");
    link_folder(&own, &b.base.join("other/secret"));
    let before = b.outside();
    b.refuses(&[
        (
            "devcraft_workflow",
            json!({"kind": "assfix", "repo": "demo", "confirm": true}),
        ),
        ("devcraft_todo_add", json!({"title": "t"})),
    ]);
    assert_eq!(b.outside(), before);
    unlink(&own);
}

#[test]
fn a_link_deep_in_a_folder_that_a_tool_uses_by_itself_does_not_lead_out() {
    let b = Bench::new("deep");
    let away = b.base.join("other/secret");
    // Releasing every claim writes into each repository.
    let claim = json!({"repo": "demo", "holder": "cursor"});
    let claimed = b.locked(&[("devcraft_claim", claim)]);
    assert!(!claimed[0].0, "{claimed:?}");
    let before = b.outside();
    let traces = b.base.join("ok/demo/.stig/traces");
    if traces.exists() {
        std::fs::rename(&traces, b.base.join("tmp/traces")).expect("move");
    }
    link_folder(&traces, &away);
    b.refuses(&[
        ("devcraft_release_all", json!({})),
        ("devcraft_release_stale_claims", json!({})),
    ]);
    assert_eq!(b.outside(), before);
    unlink(&traces);

    // A link that stays inside, and one behind it that does not.
    std::fs::create_dir_all(b.base.join("ok/demo/docs/more")).expect("dir");
    let second = b.base.join("ok/demo/docs/more/out");
    link_folder(&b.base.join("ok/hop"), &b.base.join("ok/demo/docs"));
    link_folder(&second, &away);
    b.refuses(&[("devcraft_export", json!({"kind": "manual", "repo": "demo"}))]);
    unlink(&second);
    unlink(&b.base.join("ok/hop"));

    // Build output is not searched, except for the programs in it.
    std::fs::create_dir_all(b.base.join("ok/demo/target")).expect("dir");
    let release = b.base.join("ok/demo/target/release");
    link_folder(&release, &away);
    b.refuses(&[("devcraft_craft_stats", json!({"repo": "demo"}))]);
    unlink(&release);

    // Files git knows are used wherever they are.
    let page = b.base.join("ok/demo/docs/Target/a/b/x");
    std::fs::create_dir_all(&page).expect("dir");
    std::fs::write(page.join("README.md"), "# Page\n").expect("write");
    for args in [vec!["init", "-q"], vec!["add", "-f", "docs"]] {
        let done = Command::new("git")
            .arg("-C")
            .arg(b.base.join("ok/demo"))
            .args(args)
            .env("HOME", b.base.join("home"))
            .env("USERPROFILE", b.base.join("home"))
            .output()
            .expect("git");
        assert!(done.status.success(), "{done:?}");
    }
    let export = [(
        "devcraft_export",
        json!({"kind": "diagrams", "repo": "demo"}),
    )];
    let inside = b.locked(&export).remove(0).1;
    assert!(!inside.contains("outside"), "{inside}");
    std::fs::remove_dir_all(&page).expect("remove");
    // On Windows the folder can be spelled otherwise than in the list of git.
    #[cfg(windows)]
    {
        std::fs::remove_dir_all(b.base.join("ok/demo/docs/Target")).expect("remove");
        std::fs::create_dir_all(b.base.join("ok/demo/docs/target/a/b")).expect("dir");
    }
    link_folder(&page, &away);
    b.refuses(&export);
    unlink(&page);
}

#[test]
fn a_git_pointer_does_not_lead_out() {
    let b = Bench::new("pointer");
    std::fs::create_dir_all(b.base.join("ok/ptr")).expect("dir");
    std::fs::create_dir_all(b.base.join("other/secret/.git")).expect("dir");
    let stats = [("devcraft_craft_stats", json!({"repo": "ptr"}))];
    let pointer = b.base.join("ok/ptr/.git");
    std::fs::write(&pointer, "gitdir: ../../other/secret/.git\n").expect("write");
    b.refuses(&stats);
    b.refuses(&[("devcraft_refresh", json!({}))]);
    // The same with a stop in between.
    std::fs::create_dir_all(b.base.join("ok/store")).expect("dir");
    std::fs::write(b.base.join("ok/store/commondir"), "../../other/secret/.git").expect("write");
    std::fs::write(&pointer, "gitdir: ../store\n").expect("write");
    b.refuses(&stats);
    // A worktree of a repository inside is fine, and so is one whose repository is gone.
    std::fs::write(b.base.join("ok/store/commondir"), "../demo").expect("write");
    assert!(!b.locked(&[("devcraft_audit_fleet", json!({}))])[0].0);
    std::fs::write(&pointer, "gitdir: ../gone\n").expect("write");
    assert!(!b.locked(&[("devcraft_audit_fleet", json!({}))])[0].0);
}

#[test]
fn git_does_not_look_above_or_through_its_own_folder() {
    let b = Bench::new("git");
    let git = |dir: &str, args: &[&str]| {
        let done = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .arg("-C")
            .arg(b.base.join(dir))
            .args(args)
            .env("HOME", b.base.join("home"))
            .env("USERPROFILE", b.base.join("home"))
            .output()
            .expect("git");
        assert!(done.status.success(), "{done:?}");
    };
    // The workspace lies in a folder that is a repository itself.
    git("", &["init", "-q"]);
    let hidden = ["commit", "-q", "--allow-empty", "-m", "hidden subject"];
    git("", &hidden);
    let stats = |repo: &str| [("devcraft_craft_stats", json!({"repo": repo}))];
    let open = b.open(&stats("demo")).remove(0).1;
    assert!(open.contains("hidden subject"), "{open}");
    let answer = b.locked(&stats("demo")).remove(0).1;
    assert!(!answer.contains("hidden subject"), "{answer}");

    // The same in a second allowed folder.
    std::fs::create_dir_all(b.base.join("extra/plain")).expect("dir");
    link_folder(&b.base.join("ok/linked"), &b.base.join("extra/plain"));
    let (ok, extra) = (b.at("ok"), b.at("extra"));
    let both = ["--allow-path", &ok, "--allow-path", &extra, "--root", &ok];
    let answer = b.talk(&both, &stats("linked")).remove(0).1;
    assert!(answer.contains("last_subject"), "{answer}");
    assert!(!answer.contains("hidden subject"), "{answer}");
    unlink(&b.base.join("ok/linked"));

    git("other/secret", &["init", "-q"]);
    git("other/secret", &hidden);
    git("ok/demo", &["init", "-q"]);
    assert!(!b.locked(&stats("demo"))[0].0);
    let common = b.base.join("ok/demo/.git/commondir");
    std::fs::write(&common, "../../../other/secret/.git").expect("write");
    b.refuses(&stats("demo"));
    std::fs::remove_file(&common).expect("remove");
    for part in ["refs", "objects"] {
        let at = b.base.join("ok/demo/.git").join(part);
        std::fs::remove_dir_all(&at).expect("remove");
        link_folder(&at, &b.base.join("other/secret/.git").join(part));
        b.refuses(&stats("demo"));
        unlink(&at);
        std::fs::create_dir(&at).expect("dir");
    }
    let pack = b.base.join("ok/demo/.git/objects/pack");
    link_folder(&pack, &b.base.join("other/secret/.git/objects/pack"));
    b.refuses(&stats("demo"));
    unlink(&pack);
    // Git reads a name up to a zero byte, whatever comes after it.
    std::fs::create_dir_all(b.base.join("ok/ptr")).expect("dir");
    for end in [&b"\0\xff"[..], b"\0", b"\0 more"] {
        let text = [b"gitdir: ../../other/secret/.git", end].concat();
        std::fs::write(b.base.join("ok/ptr/.git"), text).expect("write");
        b.refuses(&stats("ptr"));
    }
}

#[test]
fn a_link_in_the_folder_of_an_agent_does_not_lead_out() {
    let b = Bench::new("agents");
    let ok = b.at("ok");
    let home = b.at("home");
    for dir in ["home/.agents", "home/.claude", "home/.local/share/opencode"] {
        std::fs::create_dir_all(b.base.join(dir)).expect("dir");
    }
    let skills = b.base.join("home/.agents/skills");
    let projects = b.base.join("home/.claude/projects");
    link_folder(&skills, &b.base.join("other"));
    link_folder(&projects, &b.base.join("other"));
    let answers = b.talk(
        &["--allow-path", &ok, "--allow-path", &home, "--root", &ok],
        &[
            ("devcraft_agy_skills", json!({"name": "secret"})),
            ("devcraft_claude_sessions", json!({})),
        ],
    );
    assert!(
        answers.iter().all(|a| a.0 && a.1.contains("is a link")),
        "{answers:?}"
    );
    unlink(&skills);
    unlink(&projects);

    // The search keeps an index of its own, elsewhere.
    let data = b.at("home/.local");
    let answers = b.talk(
        &["--allow-path", &ok, "--allow-path", &data, "--root", &ok],
        &[("devcraft_opencode_search", json!({"query": "x"}))],
    );
    assert!(
        answers[0].0 && answers[0].1.contains("outside"),
        "{answers:?}"
    );
}

#[test]
fn a_snapshot_keeps_every_file() {
    let b = Bench::new("keeps");
    std::fs::create_dir_all(b.base.join("ok/two")).expect("dir");
    std::fs::write(b.base.join("ok/two/README.md"), "the second").expect("write");
    std::fs::write(b.base.join("ok/two/metadata.json"), "mine").expect("write");
    let files = [
        "ok/demo/README.md",
        "ok/two/README.md",
        "ok/two/metadata.json",
    ];
    let files: Vec<String> = files.iter().map(|f| b.at(f)).collect();
    let snap = |files: Value| {
        (
            "devcraft_checkpoint_worktree",
            json!({"tag": "t", "description": "d", "files": files}),
        )
    };
    let answers = b.open(&[snap(json!(files))]);
    assert!(!answers[0].0, "{answers:?}");
    let folder = std::fs::read_dir(b.base.join("ok/.devcraft/snapshots"))
        .expect("ledger")
        .flatten()
        .next()
        .expect("one")
        .path();
    let mut saved: Vec<String> = std::fs::read_dir(folder)
        .expect("list")
        .flatten()
        .map(|f| std::fs::read_to_string(f.path()).expect("read"))
        .collect();
    saved.retain(|text| text == "the second" || text == "mine" || text.starts_with("# Secret"));
    assert_eq!(saved.len(), 3, "{saved:?}");
    // Nothing named is nothing saved.
    let none = [json!(files[0]), json!([5]), json!([]), json!(null)];
    for (failed, text) in b.open(&none.map(snap)) {
        assert!(failed, "{text}");
    }
    // Two in the same second.
    let one = || snap(json!([files[0]]));
    let answers = b.open(&[one(), one(), one(), ("devcraft_snapshots", json!({}))]);
    let listed = std::fs::read_dir(b.base.join("ok/.devcraft/snapshots"))
        .expect("ledger")
        .count();
    assert_eq!(listed, 4, "{answers:?}");
}

#[test]
fn a_workspace_outside_the_lock_is_not_read_in_any_way() {
    let b = Bench::new("workspace");
    std::fs::create_dir_all(b.base.join("inner")).expect("dir");
    let (ok, inner) = (b.at("ok"), b.at("inner"));
    let options = ["--allow-path", inner.as_str(), "--root", ok.as_str()];
    for (failed, text) in b.talk(
        &options,
        &[
            ("devcraft_status", json!({})),
            ("devcraft_dashboard", json!({})),
            ("devcraft_audit_ports", json!({})),
        ],
    ) {
        assert!(failed, "{text}");
    }
    let answers = b.ask(
        &options,
        &[
            ("resources/read", json!({"uri": "devcraft://status"})),
            ("resources/read", json!({"uri": "devcraft://repo/demo"})),
            (
                "completion/complete",
                json!({"ref": {"type": "ref/resource", "uri": "devcraft://repo/{name}"},
                    "argument": {"name": "name", "value": ""}}),
            ),
            (
                "resources/read",
                json!({"uri": "devcraft://skill/devcraft-workflow"}),
            ),
        ],
    );
    assert!(answers[0]["error"].is_object(), "{}", answers[0]);
    assert!(answers[1]["error"].is_object(), "{}", answers[1]);
    assert!(!answers[2].to_string().contains("demo"), "{}", answers[2]);
    assert!(answers[3]["result"].is_object(), "{}", answers[3]);
}

#[test]
fn places_and_programs_outside_are_refused() {
    let b = Bench::new("places");
    let home = b.base.join("home");
    std::fs::create_dir_all(home.join(".claude/projects/p")).expect("dir");
    let confirm = json!({"confirm": true});
    let with = |more: Value| {
        let mut args = confirm.clone();
        for (key, value) in more.as_object().expect("object") {
            args[key] = value.clone();
        }
        args
    };
    b.refuses(&[
        // A service runs any program with rights of its own.
        (
            "devcraft_nssm_install",
            with(json!({"name": "x", "application": b.at("other/x.exe")})),
        ),
        (
            "devcraft_nssm_edit",
            with(json!({"name": "x", "stdout": b.at("other/x.log")})),
        ),
        (
            "devcraft_setup_set",
            json!({"repo_roots": format!("{}, {}", b.at("ok"), b.at("other"))}),
        ),
        // Logs, media and settings from all over the PC.
        ("devcraft_logs", json!({})),
        ("devcraft_media", json!({"query": "x"})),
        ("devcraft_nssm_health", json!({"name": "x"})),
        ("devcraft_claude_usage", json!({"pull": true})),
        // Data of other programs in the home folder.
        ("devcraft_claude_sessions", json!({})),
        ("devcraft_opencode_sessions", json!({})),
        ("devcraft_agy_conversations", json!({})),
        ("devcraft_agy_skills", json!({})),
        ("devcraft_agents_overview", json!({})),
        ("devcraft_mcp_matrix", json!({})),
        (
            "devcraft_mcp_copy_server",
            json!({"server": "s", "from": "claude", "to": "cursor"}),
        ),
        (
            "devcraft_agy_skill_install",
            with(json!({"repo": format!("file:///{}", b.at("other/secret"))})),
        ),
        // Without Docker the command would run on this PC with the user's rights.
        (
            "devcraft_sandbox_run",
            with(json!({"repo": b.at("ok/demo"), "command": "type ..\\..\\other\\secret\\README.md"})),
        ),
        (
            "devcraft_sandbox_run",
            with(json!({"repo": b.at("ok/demo"), "command": "ls", "image": "--volume=/:/all"})),
        ),
        // Not in the tool's list of arguments.
        ("devcraft_status", json!({"root": b.at("other")})),
        ("devcraft_craft_stats", json!({"repo": "demo", "dir": b.at("other")})),
    ]);
    // The doctor works, without what it knows from another program.
    let answers = b.locked(&[
        ("devcraft_doctor", json!({"health": false})),
        ("devcraft_claude_usage", json!({"pull": false})),
    ]);
    assert!(
        !answers[0].0 && !answers[0].1.contains("plugins_dir"),
        "{answers:?}"
    );
    assert!(!answers[1].1.contains("outside"), "{answers:?}");
    // Refused for what it is, not because Docker or the skill folder is missing.
    let answers = b.locked(&[(
        "devcraft_sandbox_run",
        with(json!({"repo": b.at("ok/demo"), "command": "ls", "image": "--volume=/:/all"})),
    )]);
    assert!(answers[0].1.contains("not an image"), "{answers:?}");
    let answers = b.locked(&[(
        "devcraft_agy_skill_install",
        with(json!({"repo": format!("file:///{}", b.at("other/secret"))})),
    )]);
    assert!(answers[0].1.contains("web address"), "{answers:?}");
    // Extra folders inside are fine, and the ones a call may name still work.
    for (failed, text) in b.locked(&[
        ("devcraft_setup_set", json!({"repo_roots": b.at("ok/demo")})),
        ("devcraft_craft_stats", json!({"repo": "demo"})),
        ("devcraft_checkpoint_repo", json!({"repo": "demo"})),
        ("devcraft_reveal", json!({"path": b.at("ok/demo")})),
        ("devcraft_todo_add", json!({"title": "t"})),
        ("devcraft_status", json!({})),
    ]) {
        assert!(!failed, "{text}");
    }
}

#[test]
fn a_locked_server_does_not_use_the_window() {
    let b = Bench::new("window");
    let (port, asked) = b.window();
    let ok = b.at("ok");
    let status = [("devcraft_status", json!({}))];
    // Without a lock the window answers.
    let answers = b.talk(&["--root", &ok], &status);
    assert!(answers[0].1.contains("the window"), "{answers:?}");
    assert_eq!(asked.lock().expect("lock").len(), 1);

    // The window has a workspace of its own and does not know the lock.
    let answers = b.locked(&status);
    assert!(
        !answers[0].0 && !answers[0].1.contains("the window"),
        "{answers:?}"
    );
    assert_eq!(asked.lock().expect("lock").len(), 1);
    let address = format!("127.0.0.1:{port}");
    let out = b
        .command()
        .args(["--mcp", "--allow-path", &ok, "--connect", &address])
        .stdin(Stdio::null())
        .output()
        .expect("run");
    assert!(!out.status.success(), "{out:?}");
}

#[test]
fn a_failure_with_details_is_an_error_and_stops_a_batch() {
    let b = Bench::new("failure");
    let run = |command: &str| json!({"repo": b.at("ok/demo"), "command": command, "confirm": true});
    let answers = b.open(&[
        ("devcraft_sandbox_run", run("exit 3")),
        ("devcraft_sandbox_run", run("echo hi")),
        ("devcraft_craft_smoke", json!({"repo": "demo"})),
        ("devcraft_audit_fleet", json!({"root": b.at("ok/missing")})),
        ("devcraft_adn_search", json!({"query": "x"})),
        (
            "batch",
            json!({"commands": [
                {"command": "devcraft_sandbox_run", "params": run("exit 3")},
                {"command": "devcraft_todo_add", "params": {"title": "after a failure"}},
            ]}),
        ),
        ("devcraft_todo_list", json!({})),
    ]);
    let failed: Vec<bool> = answers.iter().map(|a| a.0).collect();
    assert_eq!(
        failed,
        [true, false, true, true, true, true, false],
        "{answers:?}"
    );
    // The details stay in the answer.
    assert!(answers[0].1.contains("exit_code"), "{}", answers[0].1);
    assert!(
        !answers[6].1.contains("after a failure"),
        "{}",
        answers[6].1
    );
}

#[test]
fn tools_that_reach_other_programs_say_so() {
    let b = Bench::new("labels");
    let answer = b
        .ask(&["--headless"], &[("tools/list", json!({}))])
        .remove(0);
    let tools = answer["result"]["tools"].as_array().expect("tools");
    for name in [
        "devcraft_focus",
        "devcraft_mcp_copy_server",
        "devcraft_agy_skill_install",
        "devcraft_agy_skill_delete",
        "devcraft_opencode_session_update",
    ] {
        let tool = tools.iter().find(|t| t["name"] == name).expect(name);
        assert_eq!(tool["annotations"]["readOnlyHint"], false, "{name}");
        assert_eq!(tool["annotations"]["openWorldHint"], true, "{name}");
    }
}

#[test]
fn setup_hands_the_lock_on_to_the_client() {
    let b = Bench::new("setup");
    let ok = b.at("ok");
    let run = |args: &[&str]| -> Output {
        b.command()
            .args(["mcp", "setup", "--client", "cursor"])
            .args(args)
            .output()
            .expect("run")
    };
    let done = |args: &[&str]| run(args).status.success();
    let file = b.base.join("home/.cursor/mcp.json");
    std::fs::create_dir_all(b.base.join("home/.cursor")).expect("dir");
    // By this folder the server knows its workspace without being told.
    std::fs::create_dir_all(b.base.join("ok/mcp-central-docs")).expect("dir");
    // A lock on a folder that is not there is an error, not a client without a lock.
    assert!(!done(&["--allow-path", &b.at("missing")]));
    assert!(!done(&["--require-allow-path"]));
    assert!(!done(&["--root", &b.at("missing")]));
    // The window does not know the lock.
    assert!(!done(&["--allow-path", &ok, "--live", "11259"]));
    assert!(!file.exists());

    assert!(done(&[
        "--require-allow-path",
        "--allow-path",
        &ok,
        "--root",
        &ok,
        "--compact",
        "--headless",
        "--param-check",
        "strict",
    ]));
    // Changing the lock of a registered client is not silently skipped.
    assert!(!done(&["--allow-path", &ok]));
    // A workspace outside the lock would make a server that refuses everything.
    assert!(!done(&["--allow-path", &b.at("other"), "--force"]));
    let config: Value =
        serde_json::from_str(&std::fs::read_to_string(&file).expect("read")).expect("json");
    let args: Vec<String> =
        serde_json::from_value(config["mcpServers"]["devcraft"]["args"].clone()).expect("args");
    let place = |flag: &str| {
        let at = args.iter().position(|a| a == flag).expect(flag);
        let folder = Path::new(&args[at + 1]);
        assert!(folder.is_absolute() && folder.ends_with("ok"), "{args:?}");
    };
    place("--allow-path");
    place("--root");
    for flag in [
        "--mcp",
        "--compact",
        "--headless",
        "--require-allow-path",
        "--param-check",
        "strict",
    ] {
        assert!(args.iter().any(|a| a == flag), "{flag}: {args:?}");
    }
    // The registered client really starts, and with the lock.
    let options: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    let answers = b.talk(
        &options,
        &[("devcraft_audit_fleet", json!({"root": b.at("other")}))],
    );
    assert!(
        answers[0].0 && answers[0].1.contains("outside"),
        "{answers:?}"
    );

    // A window to connect to cannot be registered this way.
    assert!(!done(&["--connect", "127.0.0.1:9", "--dry-run"]));
    // It can be removed without naming the old folder, but says so when it was not.
    assert!(!done(&["--remove"]));
    assert!(done(&["--remove", "--force"]));
    let gone = || {
        !std::fs::read_to_string(&file)
            .expect("read")
            .contains("devcraft")
    };
    assert!(gone());
    // An entry is removed with the options it was made with.
    for options in [&[][..], &["--compact"], &["--allow-path", &ok]] {
        assert!(done(options), "{options:?}");
        // The client starts the server elsewhere, so a locked one is told its workspace.
        let text = std::fs::read_to_string(&file).expect("read");
        assert_eq!(text.contains("--root"), options.len() == 2, "{text}");
        assert!(done(&[options, &["--remove"]].concat()), "{options:?}");
        assert!(gone(), "{options:?}");
    }
}
