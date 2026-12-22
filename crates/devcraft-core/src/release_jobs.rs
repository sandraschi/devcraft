//! Jobs that show one checkout to others: screenshots as video and GIF, a title
//! clip, a one-page release sheet, a mail draft, diagrams, and a PDF check.
//! Each runs an installed Storytold craft app and writes to `.devcraft/exports`.

use crate::convert_jobs::{each, too_many, tracked};
use crate::export::{dir, find, run, stamp};
use crate::export_jobs::{checkout, latest_release, png_size, Release};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Screenshots in one video or GIF, the first ones by name.
const SHOTS: usize = 12;

/// A4 in points, with the margin the release sheet uses.
const PAGE_W: f64 = 595.0;
const PAGE_H: f64 = 842.0;
const MARGIN: f64 = 54.0;

/// A folder for files between two steps, removed when the job ends.
struct Parts(PathBuf);

impl Parts {
    fn new(root: &Path, repo: &str) -> Result<Self, String> {
        // Two jobs can start in the same second.
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!(".parts-{repo}-{}-{}-{next}", stamp(), std::process::id());
        let path = dir(root).join(name);
        std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
        Ok(Self(path))
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn write(&self, name: &str, text: &str) -> Result<PathBuf, String> {
        let path = self.file(name);
        std::fs::write(&path, text).map_err(|e| e.to_string())?;
        Ok(path)
    }
}

impl Drop for Parts {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// `ending` is the extension with its dot, or empty for a folder.
fn target(root: &Path, repo: &str, what: &str, ending: &str) -> PathBuf {
    dir(root).join(format!("{repo}-{what}-{}{ending}", stamp()))
}

/// A PNG with its width and height.
type Shot = (PathBuf, (u32, u32));

/// The first PNGs in `docs/screenshots` with their size, by name.
fn shots(checkout: &Path) -> Vec<Shot> {
    let folder = checkout.join("docs").join("screenshots");
    let mut found: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Some((entry.path(), png_size(&entry.path())?)))
        .collect();
    found.sort();
    found.truncate(SHOTS);
    found
}

fn some_shots(checkout: &Path, repo: &str) -> Result<Vec<Shot>, String> {
    let found = shots(checkout);
    if found.is_empty() {
        return Err(format!("{repo} has no PNG in docs/screenshots"));
    }
    Ok(found)
}

fn release(checkout: &Path, repo: &str) -> Result<Release, String> {
    let changelog = std::fs::read_to_string(checkout.join("CHANGELOG.md"))
        .map_err(|_| format!("{repo} has no readable CHANGELOG.md"))?;
    latest_release(&changelog)
        .ok_or_else(|| format!("{repo}: CHANGELOG.md has no release with list entries"))
}

fn lines(steps: &[Value]) -> String {
    let steps: Vec<String> = steps.iter().map(Value::to_string).collect();
    steps.join("\n")
}

/// The item ids FilmCraft gave the imported files, from its output.
fn imported(text: &str) -> Vec<u64> {
    text.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|step| step["id"] == "file.import")
        .and_then(|step| {
            let items = step["result"]["items"].as_array()?;
            Some(items.iter().filter_map(Value::as_u64).collect())
        })
        .unwrap_or_default()
}

/// Four seconds per screenshot with a cross dissolve, 1920 x 1080 H.264.
fn video(root: &Path, repo: &str) -> Result<PathBuf, String> {
    let shots = some_shots(&checkout(root, repo)?, repo)?;
    let app = find("FilmCraft");
    let parts = Parts::new(root, repo)?;
    let project = parts.file("shots.fcproj");
    let paths: Vec<&PathBuf> = shots.iter().map(|(path, _)| path).collect();
    let script = parts.write(
        "import.jsonl",
        &lines(&[
            json!({ "id": "file.newSequence", "params":
                { "name": "shots", "width": 1920, "height": 1080, "fps": 30 } }),
            json!({ "id": "file.import", "params": { "paths": paths } }),
        ]),
    )?;
    let said = parts.file("import.txt");
    let args: [OsString; 5] = [
        "--compact".into(),
        "--save-as".into(),
        (&project).into(),
        "run".into(),
        (&script).into(),
    ];
    run(&app, &args, &said, true)?;
    let items = imported(&std::fs::read_to_string(&said).unwrap_or_default());
    if items.len() != shots.len() {
        return Err("FilmCraft did not take every screenshot".into());
    }
    let out = target(root, repo, "screenshots", ".mp4");
    let script = parts.write(
        "export.jsonl",
        &lines(&[
            json!({ "id": "clip.automateToSequence", "params": { "items": items,
                "ordering": "selection", "method": "overwrite", "stillFrames": 120,
                "overlapFrames": 15, "audioTransition": false } }),
            json!({ "id": "clip.fitToFrame", "params": {} }),
            json!({ "id": "file.exportMedia", "params":
                { "path": out, "format": "h264", "audio": false, "wait": true } }),
        ]),
    )?;
    let args: [OsString; 4] = [
        "--project".into(),
        (&project).into(),
        "run".into(),
        (&script).into(),
    ];
    run(&app, &args, &out, false).map(|()| out)
}

/// Two seconds per screenshot, 960 pixels wide.
fn gif(root: &Path, repo: &str) -> Result<PathBuf, String> {
    let shots = some_shots(&checkout(root, repo)?, repo)?;
    let app = find("AniCraft");
    let parts = Parts::new(root, repo)?;
    let width = shots.iter().map(|(_, size)| size.0).max().unwrap_or(1);
    let height = shots.iter().map(|(_, size)| size.1).max().unwrap_or(1);
    let mut steps = vec![json!({ "cmd": "doc.set_stage", "params":
        { "width": width, "height": height, "fps": 1, "background": "#202020" } })];
    for (i, (path, _)) in shots.iter().enumerate() {
        let frame = i * 2;
        if i > 0 {
            steps.push(
                json!({ "cmd": "timeline.insert_blank_keyframe", "params": { "frame": frame } }),
            );
            steps.push(json!({ "cmd": "timeline.goto", "params": { "frame": frame } }));
        }
        let layer = if i == 0 { "new" } else { "active" };
        steps.push(json!({ "cmd": "file.import", "params": { "path": path, "layer": layer } }));
    }
    let last = shots.len() * 2 - 1;
    steps.push(json!({ "cmd": "timeline.insert_frame", "params": { "frame": last } }));
    let script = parts.write("shots.json", &Value::from(steps).to_string())?;
    let (empty, full) = (parts.file("empty.anicraft"), parts.file("shots.anicraft"));
    run(
        &app,
        &["new".into(), "--out".into(), (&empty).into()],
        &empty,
        false,
    )?;
    let args: [OsString; 5] = [
        "run".into(),
        (&empty).into(),
        (&script).into(),
        "--save".into(),
        (&full).into(),
    ];
    run(&app, &args, &full, false)?;
    let out = target(root, repo, "screenshots", ".gif");
    let scale = (960.0 / f64::from(width)).min(1.0);
    let args: [OsString; 6] = [
        "gif".into(),
        (&full).into(),
        "--out".into(),
        (&out).into(),
        "--scale".into(),
        format!("{scale:.4}").into(),
    ];
    run(&app, &args, &out, false).map(|()| out)
}

/// The name and newest release of a checkout as a four second title.
fn title_clip(root: &Path, repo: &str) -> Result<PathBuf, String> {
    let release = release(&checkout(root, repo)?, repo)?;
    let app = find("EffectCraft");
    let parts = Parts::new(root, repo)?;
    let project = parts.file("title.ecproj");
    let steps = parts.write(
        "title.jsonl",
        &lines(&[
            json!({ "command": "comp.new", "params": { "name": "Title", "width": 1920,
                "height": 1080, "frameRate": 30, "duration": 4, "background": "#101820" } }),
            json!({ "command": "layer.newText", "params": { "text": release.heading,
                "size": 56, "fill": "#a8c4e0", "position": [960, 660] } }),
            json!({ "command": "layer.newText", "params": { "text": repo,
                "size": 140, "fill": "#ffffff", "position": [960, 540] } }),
            json!({ "command": "layer.applyTextPreset", "params":
                { "preset": "fadeUpCharacters" } }),
        ]),
    )?;
    let args: [OsString; 6] = [
        "--empty".into(),
        "--save-as".into(),
        (&project).into(),
        "run".into(),
        "--commands".into(),
        (&steps).into(),
    ];
    run(&app, &args, &project, false)?;
    // EffectCraft can leave a folder of its own next to the file it writes.
    let clip = parts.file("title.mp4");
    let args: [OsString; 7] = [
        "--project".into(),
        (&project).into(),
        "render".into(),
        "--comp".into(),
        "Title".into(),
        "--out".into(),
        (&clip).into(),
    ];
    run(&app, &args, &clip, false)?;
    let out = target(root, repo, "title", ".mp4");
    std::fs::rename(&clip, &out).map_err(|e| e.to_string())?;
    Ok(out)
}

fn sheet_text(repo: &str, release: &Release) -> String {
    let mut text = format!("# {repo} {}\n", release.heading);
    for (title, body) in &release.entries {
        text.push_str(&format!("\n- **{title}**: {body}"));
    }
    text.push('\n');
    text
}

/// The newest release as an A4 PDF, with the first screenshot below the text.
fn sheet(root: &Path, repo: &str) -> Result<PathBuf, String> {
    let base = checkout(root, repo)?;
    let release = release(&base, repo)?;
    let parts = Parts::new(root, repo)?;
    let text = parts.write("release.md", &sheet_text(repo, &release))?;
    let shot = shots(&base).into_iter().next();
    let (wide, foot) = (PAGE_W - 2.0 * MARGIN, PAGE_H - MARGIN);
    let split = 460.0;
    let bottom = if shot.is_some() { split - 20.0 } else { foot };
    let mut args: Vec<OsString> = vec!["run".into()];
    let mut command = |id: &str, params: Value| {
        args.extend(["--cmd".into(), format!("{id}={params}").into()]);
    };
    command(
        "file.new",
        json!({ "preset": "A4", "facingPages": false, "pages": 1, "margins": MARGIN }),
    );
    command(
        "file.place",
        json!({ "path": text, "page": 0, "rect": [MARGIN, MARGIN, PAGE_W - MARGIN, bottom],
            "autoflow": true }),
    );
    if let Some((path, (w, h))) = shot {
        // A tall screenshot is limited by the space below the text.
        let width = wide.min((foot - split) * f64::from(w) / f64::from(h));
        command(
            "file.place",
            json!({ "path": path, "page": 0, "x": MARGIN, "y": split, "width": width }),
        );
    }
    let out = target(root, repo, "release", ".pdf");
    args.extend(["--export".into(), (&out).into()]);
    run(&find("DesignCraft"), &args, &out, false).map(|()| out)
}

/// The newest release as a mail draft without a recipient. Nothing is sent and
/// no account or mailbox of the user is opened.
fn mail(root: &Path, repo: &str) -> Result<PathBuf, String> {
    let release = release(&checkout(root, repo)?, repo)?;
    let subject = format!("{repo} {}", release.heading);
    let mut body = format!("{subject}\n");
    for (title, text) in &release.entries {
        body.push_str(&format!("\n- {title}: {text}\n"));
    }
    std::fs::create_dir_all(dir(root)).map_err(|e| e.to_string())?;
    let out = target(root, repo, "mail", ".eml");
    let mut args: Vec<OsString> = vec!["run".into()];
    for (id, params) in [
        ("mail.new", json!({ "subject": subject, "body": body })),
        ("compose.saveDraft", json!({})),
        ("folder.select", json!({ "folder": "drafts" })),
        ("mail.first", json!({})),
        ("file.exportMessage", json!({ "path": out })),
    ] {
        args.extend(["--cmd".into(), format!("{id}={params}").into()]);
    }
    run(&find("MailCraft"), &args, &out, false).map(|()| out)
}

/// The text of every Mermaid block.
fn mermaid_blocks(markdown: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut open: Option<Vec<&str>> = None;
    for line in markdown.lines() {
        match &mut open {
            None if line.trim() == "```mermaid" => open = Some(Vec::new()),
            None => {}
            Some(block) if line.trim() == "```" => {
                blocks.push(block.join("\n"));
                open = None;
            }
            Some(block) => block.push(line),
        }
    }
    blocks
}

/// Every Mermaid flowchart in the Markdown files as SVG. Other diagram kinds
/// are listed in `not-converted.txt` with FigCraft's reason.
fn diagrams(root: &Path, repo: &str) -> Result<PathBuf, String> {
    let base = checkout(root, repo)?;
    let mut found = Vec::new();
    for name in tracked(&base, &["md"])? {
        let Ok(text) = std::fs::read_to_string(base.join(&name)) else {
            continue;
        };
        for (i, block) in mermaid_blocks(&text).into_iter().enumerate() {
            let flat = name.trim_end_matches(".md").replace('/', "__");
            found.push((format!("{flat}-{}", i + 1), block));
        }
    }
    if found.is_empty() {
        return Err(format!(
            "{repo} has no Mermaid diagram in its Markdown files"
        ));
    }
    too_many(repo, found.len(), "Mermaid diagrams")?;
    let parts = Parts::new(root, repo)?;
    let out_dir = target(root, repo, "diagrams", "");
    let app = find("FigCraft");
    each(&out_dir, &found, |source, name| {
        let script = parts.write(
            "board.json",
            &json!([
                { "command": "file.newBoard", "params": {} },
                { "command": "board.mermaid", "params": { "source": source } },
            ])
            .to_string(),
        )?;
        let out = out_dir.join(format!("{name}.svg"));
        let args: [OsString; 4] = [
            "run".into(),
            (&script).into(),
            "--out".into(),
            (&out).into(),
        ];
        run(&app, &args, &out, false)
    })
}

/// Opens every page of every tracked PDF and reports what fails, as JSON.
fn pdf_check(root: &Path, repo: &str) -> Result<PathBuf, String> {
    let base = checkout(root, repo)?;
    let files = tracked(&base, &["pdf"])?;
    if files.is_empty() {
        return Err(format!("{repo} has no pdf files"));
    }
    too_many(repo, files.len(), "pdf files")?;
    std::fs::create_dir_all(dir(root)).map_err(|e| e.to_string())?;
    let out = target(root, repo, "pdf-check", ".json");
    let mut args: Vec<OsString> = vec!["check".into()];
    args.extend(files.iter().map(|name| base.join(name).into()));
    args.extend(["--json".into(), (&out).into()]);
    match run(&find("PdfCraft"), &args, &out, false) {
        // A damaged PDF is a finding, not a failed job.
        Err(error) if !out.metadata().is_ok_and(|m| m.len() > 0) => Err(error),
        _ => Ok(out),
    }
}

/// Run the job `kind`, or `None` when it is not one of these.
pub(crate) fn make(kind: &str, root: &Path, repo: &str) -> Option<Result<PathBuf, String>> {
    let job = match kind {
        "video" => video,
        "gif" => gif,
        "title-clip" => title_clip,
        "release-sheet" => sheet,
        "mail" => mail,
        "diagrams" => diagrams,
        "pdf-check" => pdf_check,
        _ => return None,
    };
    Some(job(root, repo))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn mermaid_blocks_are_found_and_open_ones_dropped() {
        let text =
            "a\n```mermaid\ngraph TD\nA-->B\n```\n```rust\nx\n```\n  ```mermaid\n  pie\n  ```\n\
            ```mermaid\nnever closed";
        assert_eq!(mermaid_blocks(text), ["graph TD\nA-->B", "  pie"]);
    }

    #[test]
    fn film_item_ids_come_from_the_import_line() {
        let text = "{\"id\":\"file.newSequence\",\"result\":{\"sequence\":7}}\nnoise\n\
            {\"id\":\"file.import\",\"result\":{\"errors\":[],\"items\":[8,9]}}\n";
        assert_eq!(imported(text), [8, 9]);
        assert!(imported("").is_empty());
    }

    #[test]
    fn jobs_say_what_is_missing_and_write_nothing() {
        let root = std::env::temp_dir().join(format!("devcraft-release-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("demo")).unwrap();
        for (kind, says) in [
            ("video", "no PNG in docs/screenshots"),
            ("gif", "no PNG in docs/screenshots"),
            ("title-clip", "no readable CHANGELOG.md"),
            ("release-sheet", "no readable CHANGELOG.md"),
            ("mail", "no readable CHANGELOG.md"),
        ] {
            let error = make(kind, &root, "demo").unwrap().unwrap_err();
            assert!(error.contains(says), "{kind}: {error}");
            assert!(make(kind, &root, "../demo").unwrap().is_err());
        }
        assert!(!dir(&root).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Needs the real craft apps: `cargo test -p devcraft-core -- --ignored`.
    #[test]
    #[ignore = "needs FilmCraft, AniCraft, EffectCraft, DesignCraft, MailCraft, FigCraft, PdfCraft"]
    fn real_apps_make_every_release_job() {
        let root =
            std::env::temp_dir().join(format!("devcraft-release-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let demo = root.join("demo");
        let shots = demo.join("docs").join("screenshots");
        std::fs::create_dir_all(&shots).unwrap();
        let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for name in ["board.png", "today.png"] {
            std::fs::copy(own.join("docs/screenshots").join(name), shots.join(name)).unwrap();
        }
        std::fs::copy(
            own.join("docs/booklet/devcraft-manual-v0.7.0.pdf"),
            demo.join("a.pdf"),
        )
        .unwrap();
        std::fs::write(
            demo.join("CHANGELOG.md"),
            "## 1.2.0 - 2026-01-02\n\n- **Gr\u{fc}\u{df}e**: it's \"new\" & <safe>\n",
        )
        .unwrap();
        std::fs::write(
            demo.join("A.md"),
            "```mermaid\nflowchart TD\nA[Go] --> B\n```\n\n```mermaid\npie\n\"a\" : 1\n```\n",
        )
        .unwrap();
        for args in [&["init", "-q"][..], &["add", "."][..]] {
            let done = std::process::Command::new("git")
                .arg("-C")
                .arg(&demo)
                .args(args)
                .output();
            assert!(done.unwrap().status.success());
        }
        let results: Vec<(&str, Result<PathBuf, String>)> = std::thread::scope(|scope| {
            [
                "video",
                "gif",
                "title-clip",
                "release-sheet",
                "mail",
                "diagrams",
                "pdf-check",
            ]
            .map(|kind| {
                let root = &root;
                (kind, scope.spawn(move || make(kind, root, "demo").unwrap()))
            })
            .into_iter()
            .map(|(kind, job)| (kind, job.join().unwrap()))
            .collect()
        });
        for (kind, made) in &results {
            let made = made.as_ref().unwrap_or_else(|e| panic!("{kind}: {e}"));
            assert!(made.exists(), "{kind}");
            if *kind == "diagrams" {
                assert!(made.join("A-1.svg").is_file());
                assert!(made.join("not-converted.txt").is_file());
            }
        }
        // Every parts folder is gone again.
        assert_eq!(
            std::fs::read_dir(dir(&root)).unwrap().count(),
            results.len()
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
