//! Exports through the installed Storytold craft apps: a PDF manual of one
//! checkout (WordCraft, PdfCraft) and a fleet spreadsheet (GridCraft).
//!
//! Files land in `{root}/.devcraft/exports`. Nothing else is written: the
//! checkouts are only read.

use crate::board::Facts;
use crate::cockpit::CraftRow;
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(120);

/// The documents of a checkout that make up its manual, in reading order.
const MANUAL_DOCS: [&str; 3] = ["README.md", "INSTALL.md", "HELP.md"];

const FLEET_HEAD: [&str; 14] = [
    "Repo",
    "Branch",
    "Changed files",
    "Untracked",
    "Unpushed commits",
    "Hours since commit",
    "Commits in 14 days",
    "Claimed by",
    "Pinned",
    "Craft app",
    "Version",
    "CI",
    "AGENTS.md",
    "Path",
];

/// The command-line programs an export runs.
#[derive(Debug, Clone)]
pub struct Tools {
    pub wordcraft: PathBuf,
    pub pdfcraft: PathBuf,
    pub gridcraft: PathBuf,
    pub deckcraft: PathBuf,
    pub photocraft: PathBuf,
    pub craft_anything: PathBuf,
}

impl Tools {
    /// The installed programs, else the bare name so `PATH` can supply it.
    pub fn discover() -> Self {
        Self {
            wordcraft: find("WordCraft"),
            pdfcraft: find("PdfCraft"),
            gridcraft: find("GridCraft"),
            deckcraft: find("DeckCraft"),
            photocraft: find("PhotoCraft"),
            craft_anything: find("Craft Anything"),
        }
    }
}

/// The command-line program of an installed craft app, else its bare name so
/// `PATH` can supply it.
pub(crate) fn find(app: &str) -> PathBuf {
    let cli = format!("{}-cli", app.to_lowercase().replace(' ', "-"));
    crate::storytold::bases()
        .iter()
        .map(|base| base.join(app).join(format!("{cli}.exe")))
        .find(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from(cli))
}

pub fn dir(root: &Path) -> PathBuf {
    root.join(".devcraft").join("exports")
}

pub(crate) fn stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d_%H%M%S").to_string()
}

/// Run one craft command line. Fails on a missing program, a non-zero exit, a
/// timeout, or when `output` was not written. With `print` the program's own
/// output is the file.
pub(crate) fn run(
    program: &Path,
    args: &[OsString],
    output: &Path,
    print: bool,
) -> Result<(), String> {
    run_within(TIMEOUT, program, args, output, print)
}

pub(crate) fn run_within(
    timeout: Duration,
    program: &Path,
    args: &[OsString],
    output: &Path,
    print: bool,
) -> Result<(), String> {
    let name = program
        .file_stem()
        .unwrap_or(program.as_os_str())
        .to_string_lossy()
        .to_string();
    let stdout = if print {
        std::fs::File::create(output)
            .map_err(|e| e.to_string())?
            .into()
    } else {
        Stdio::null()
    };
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(stdout)
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|e| {
        format!("{name} did not start ({e}). Install the app from the ArtCraft Launcher.")
    })?;
    let stderr = child.stderr.take();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = stderr {
            let _ = pipe.read_to_end(&mut bytes);
        }
        bytes
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => break status,
            None if started.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{name} took over {} seconds and was stopped",
                    timeout.as_secs()
                ));
            }
            None => std::thread::sleep(Duration::from_millis(40)),
        }
    };
    let said = reader.join().unwrap_or_default();
    if !status.success() {
        let detail: String = String::from_utf8_lossy(&said)
            .trim()
            .chars()
            .take(300)
            .collect();
        return Err(format!("{name} failed ({status}): {detail}"));
    }
    if !output.metadata().is_ok_and(|m| m.len() > 0) {
        return Err(format!("{name} reported success but wrote no file"));
    }
    Ok(())
}

/// README, INSTALL and HELP of one checkout as a single PDF.
pub fn manual(root: &Path, repo: &str, tools: &Tools) -> Result<PathBuf, String> {
    if !crate::cockpit::valid_repo_name(repo) {
        return Err("bad repository name".into());
    }
    let docs: Vec<PathBuf> = MANUAL_DOCS
        .iter()
        .map(|name| root.join(repo).join(name))
        .filter(|path| path.is_file())
        .collect();
    if docs.is_empty() {
        return Err(format!("{repo} has no {}", MANUAL_DOCS.join(", ")));
    }
    let out_dir = dir(root);
    let stamp = stamp();
    let parts_dir = out_dir.join(format!(".parts-{repo}-{stamp}-{}", std::process::id()));
    std::fs::create_dir_all(&parts_dir).map_err(|e| e.to_string())?;
    let made = manual_into(
        &docs,
        &parts_dir,
        &out_dir.join(format!("{repo}-manual-{stamp}.pdf")),
        tools,
    );
    let _ = std::fs::remove_dir_all(&parts_dir);
    made
}

fn manual_into(
    docs: &[PathBuf],
    parts_dir: &Path,
    out: &Path,
    tools: &Tools,
) -> Result<PathBuf, String> {
    let mut parts = Vec::new();
    for (i, doc) in docs.iter().enumerate() {
        let part = parts_dir.join(format!("{i}.pdf"));
        run(
            &tools.wordcraft,
            &["convert".into(), doc.into(), (&part).into()],
            &part,
            false,
        )?;
        parts.push(part);
    }
    if let [only] = parts.as_slice() {
        std::fs::rename(only, out).map_err(|e| e.to_string())?;
    } else {
        let mut args: Vec<OsString> = vec!["combine".into()];
        args.extend(parts.iter().map(OsString::from));
        args.extend(["--out".into(), out.into()]);
        run(&tools.pdfcraft, &args, out, false)?;
    }
    Ok(out.to_path_buf())
}

/// A text cell. A leading apostrophe keeps a spreadsheet from reading versions
/// as numbers and text such as `=x` as a formula.
fn text(value: &str) -> String {
    let guarded = match value.chars().next() {
        Some(first) if !first.is_alphabetic() => format!("'{value}"),
        _ => value.to_string(),
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

/// One line per checkout, as CSV with a header.
pub fn fleet_csv(repos: &[Facts], crafts: &[CraftRow], failing: &[String]) -> String {
    let failing: BTreeSet<&str> = failing.iter().map(String::as_str).collect();
    let yes = |on: bool| if on { "yes" } else { "" }.to_string();
    let mut out = FLEET_HEAD.join(",");
    out.push('\n');
    for f in repos {
        let version = crafts
            .iter()
            .find(|c| c.name == f.name)
            .map_or("", |c| c.version.as_str());
        let row = [
            text(&f.name),
            text(&f.branch),
            f.dirty.to_string(),
            f.untracked.to_string(),
            f.ahead.to_string(),
            f.last_commit_age_hours
                .map_or(String::new(), |h| h.to_string()),
            f.commits_14
                .iter()
                .map(|n| u32::from(*n))
                .sum::<u32>()
                .to_string(),
            text(f.claimed_by.as_deref().unwrap_or("")),
            yes(f.pinned),
            yes(f.craft),
            text(version),
            if failing.contains(f.id.as_str()) {
                "red"
            } else {
                ""
            }
            .to_string(),
            yes(f.has_agents),
            text(&crate::clean_display_path(Path::new(&f.path))),
        ];
        out.push_str(&row.join(","));
        out.push('\n');
    }
    out
}

/// Turn the CSV into an .xlsx with a frozen header and fitted columns.
pub fn fleet_sheet(root: &Path, csv: &str, tools: &Tools) -> Result<PathBuf, String> {
    let out_dir = dir(root);
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let stamp = stamp();
    let source = out_dir.join(format!("fleet-{stamp}-{}.csv", std::process::id()));
    let out = out_dir.join(format!("fleet-{stamp}.xlsx"));
    std::fs::write(&source, csv).map_err(|e| e.to_string())?;
    let made = run(
        &tools.gridcraft,
        &[
            "run".into(),
            "--in".into(),
            (&source).into(),
            "--cmd".into(),
            "view.freezeTopRow={}".into(),
            "--cmd".into(),
            r#"home.autofitColumnWidth={"cols":"A:N"}"#.into(),
            "--out".into(),
            (&out).into(),
            "--quiet".into(),
        ],
        &out,
        false,
    );
    let _ = std::fs::remove_file(&source);
    made.map(|()| out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn root(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("devcraft-export-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("demo")).unwrap();
        root
    }

    fn missing() -> Tools {
        let none = PathBuf::from("devcraft-no-such-cli");
        Tools {
            wordcraft: none.clone(),
            pdfcraft: none.clone(),
            gridcraft: none.clone(),
            deckcraft: none.clone(),
            photocraft: none.clone(),
            craft_anything: none,
        }
    }

    fn facts(name: &str) -> Facts {
        Facts {
            id: name.into(),
            name: name.into(),
            path: format!(r"\\?\D:\x, y\{name}"),
            has_git: true,
            branch: "=1+1".into(),
            dirty: 3,
            untracked: 1,
            ahead: 2,
            unmerged: false,
            index_lock: false,
            has_agents: true,
            has_claude: false,
            handover_next: String::new(),
            handover_age_hours: None,
            last_commit_age_hours: Some(5),
            commits_14: [1; 14],
            worktrees: Vec::new(),
            task_key: None,
            claimed_by: Some("claude".into()),
            pinned: false,
            craft: true,
        }
    }

    #[test]
    fn fleet_csv_quotes_text_and_marks_red_ci() {
        let craft = CraftRow {
            name: "demo".into(),
            path: String::new(),
            tagline: String::new(),
            version: "0.10".into(),
            has_binary: true,
            has_handover: false,
            can_start: true,
        };
        let csv = fleet_csv(&[facts("demo"), facts("other")], &[craft], &["demo".into()]);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(lines[0].split(',').count(), FLEET_HEAD.len());
        assert_eq!(
            lines[1],
            "demo,'=1+1,3,1,2,5,14,claude,,yes,'0.10,red,yes,\"D:\\x, y\\demo\""
        );
        assert!(lines[2].contains(",yes,,,yes,"), "{}", lines[2]);
    }

    #[test]
    fn a_missing_program_is_named_and_leaves_no_files() {
        let root = root("missing");
        std::fs::write(root.join("demo").join("README.md"), "# Demo").unwrap();
        for error in [
            manual(&root, "demo", &missing()).unwrap_err(),
            fleet_sheet(&root, "Repo\n", &missing()).unwrap_err(),
        ] {
            assert!(
                error.contains("devcraft-no-such-cli did not start"),
                "{error}"
            );
        }
        assert_eq!(std::fs::read_dir(dir(&root)).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn manual_refuses_bad_names_and_repos_without_docs() {
        let root = root("refuse");
        assert!(manual(&root, "../demo", &missing()).is_err());
        let error = manual(&root, "demo", &missing()).unwrap_err();
        assert!(error.contains("has no README.md"), "{error}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Needs the real craft apps: `cargo test -p devcraft-core -- --ignored`.
    #[test]
    #[ignore = "needs WordCraft, PdfCraft and GridCraft installed"]
    fn real_apps_write_a_manual_and_a_sheet() {
        let root = root("real");
        let demo = root.join("demo");
        std::fs::write(demo.join("README.md"), "# Demo\n\nGrüße").unwrap();
        std::fs::write(demo.join("HELP.md"), "# Help\n\nText").unwrap();
        let tools = Tools::discover();
        let pdf = manual(&root, "demo", &tools).unwrap();
        assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
        let csv = fleet_csv(&[facts("demo")], &[], &[]);
        let sheet = fleet_sheet(&root, &csv, &tools).unwrap();
        assert!(std::fs::read(&sheet).unwrap().starts_with(b"PK"));
        assert_eq!(std::fs::read_dir(dir(&root)).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }
}
