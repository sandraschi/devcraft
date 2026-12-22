//! More exports through the Storytold craft apps, each from one checkout:
//! release slides (DeckCraft), smaller screenshots (PhotoCraft) and a first
//! look at a built program (Craft Anything). Same folder and rules as `export`.

use crate::export::{dir, run, stamp, Tools};
use serde_json::json;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Width of the smaller screenshots, in pixels.
const SHOT_WIDTH: u32 = 1200;

/// Characters of a changelog entry that go on the slide; the notes have it all.
const SLIDE_TEXT: usize = 320;

pub(crate) fn checkout(root: &Path, repo: &str) -> Result<PathBuf, String> {
    if !crate::cockpit::valid_repo_name(repo) {
        return Err("bad repository name".into());
    }
    let path = root.join(repo);
    if !path.is_dir() {
        return Err(format!("{repo} is not a checkout"));
    }
    Ok(path)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Release {
    pub(crate) heading: String,
    /// Title and text of each entry.
    pub(crate) entries: Vec<(String, String)>,
}

/// The newest released section of a changelog with entries, else the
/// unreleased one.
pub(crate) fn latest_release(changelog: &str) -> Option<Release> {
    let mut sections: Vec<Release> = Vec::new();
    let mut kind = String::new();
    let mut raw: Vec<(String, String)> = Vec::new();
    let mut in_entry = false;
    // The closing heading flushes the last section.
    for line in changelog.lines().chain(["## "]) {
        if let Some(heading) = line.strip_prefix("## ") {
            if let Some(last) = sections.last_mut() {
                last.entries = raw.drain(..).map(|(k, text)| entry(&k, &text)).collect();
            }
            sections.push(Release {
                heading: heading.replace(['[', ']'], "").trim().to_string(),
                entries: Vec::new(),
            });
            (kind, in_entry) = (String::new(), false);
        } else if let Some(sub) = line.strip_prefix("### ") {
            (kind, in_entry) = (sub.trim().to_string(), false);
        } else if let Some(text) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            raw.push((kind.clone(), text.trim().to_string()));
            in_entry = true;
        } else if line.trim().is_empty() {
            in_entry = false;
        } else if let Some(last) = raw.last_mut().filter(|_| in_entry) {
            last.1.push(' ');
            last.1.push_str(line.trim());
        }
    }
    sections.retain(|s| !s.entries.is_empty());
    let released = sections
        .iter()
        .position(|s| !s.heading.to_lowercase().starts_with("unreleased"));
    (!sections.is_empty()).then(|| sections.swap_remove(released.unwrap_or(0)))
}

/// `**Lead** (date): rest` gives the lead as title; else the section's kind.
fn entry(kind: &str, text: &str) -> (String, String) {
    let lead = text
        .strip_prefix("**")
        .and_then(|rest| rest.split_once("**"));
    let (title, body) = match lead {
        Some((title, rest)) => (title.trim_end_matches(':'), rest),
        None if kind.is_empty() => ("What's new", text),
        None => (kind, text),
    };
    let body = crate::cockpit::plain(body);
    let body = match body.strip_prefix('(').and_then(|b| b.split_once(')')) {
        Some((_, rest)) if lead.is_some() => rest,
        _ => &body,
    };
    let mut letters = body.trim_start_matches([':', '.', ' ']).chars();
    let body = letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    });
    (crate::cockpit::plain(title), body)
}

/// At most `max` characters, cut between words.
fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    let end = cut.rfind(' ').unwrap_or(cut.len());
    format!("{}...", &cut[..end])
}

/// The commands for DeckCraft, one per line. A new deck starts with an empty
/// title slide, which is dropped.
fn slide_commands(repo: &str, release: &Release) -> String {
    let mut lines = vec![
        format!(
            "slide.new={}",
            json!({ "layout": "title", "title": repo, "body": release.heading })
        ),
        r#"slide.delete={"index":0}"#.to_string(),
    ];
    for (title, body) in &release.entries {
        lines.push(format!(
            "slide.new={}",
            json!({ "layout": "titleAndContent", "title": title, "body": shorten(body, SLIDE_TEXT) })
        ));
        if !body.is_empty() {
            lines.push(format!("slide.notes={}", json!({ "text": body })));
        }
    }
    lines.join("\n")
}

/// One slide per entry of the newest release in CHANGELOG.md, as .pptx.
pub fn slides(root: &Path, repo: &str, tools: &Tools) -> Result<PathBuf, String> {
    let changelog = std::fs::read_to_string(checkout(root, repo)?.join("CHANGELOG.md"))
        .map_err(|_| format!("{repo} has no readable CHANGELOG.md"))?;
    let release = latest_release(&changelog)
        .ok_or_else(|| format!("{repo}: CHANGELOG.md has no release with list entries"))?;
    let out_dir = dir(root);
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let stamp = stamp();
    let script = out_dir.join(format!("{repo}-slides-{stamp}-{}.txt", std::process::id()));
    let out = out_dir.join(format!("{repo}-slides-{stamp}.pptx"));
    std::fs::write(&script, slide_commands(repo, &release)).map_err(|e| e.to_string())?;
    let made = run(
        &tools.deckcraft,
        &[
            "run".into(),
            "--cmd-file".into(),
            (&script).into(),
            "--save".into(),
            (&out).into(),
        ],
        &out,
        false,
    );
    let _ = std::fs::remove_file(&script);
    made.map(|()| out)
}

/// Width and height from a PNG header.
pub(crate) fn png_size(path: &Path) -> Option<(u32, u32)> {
    use std::io::Read;
    let mut head = [0_u8; 24];
    std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    let width = u32::from_be_bytes([head[16], head[17], head[18], head[19]]);
    let height = u32::from_be_bytes([head[20], head[21], head[22], head[23]]);
    (head.starts_with(b"\x89PNG\r\n\x1a\n") && width > 0 && height > 0).then_some((width, height))
}

/// Copies of `docs/screenshots/*.png` wider than 1200 pixels at that width, in
/// a folder of their own. The originals stay as they are.
pub fn screenshots(root: &Path, repo: &str, tools: &Tools) -> Result<PathBuf, String> {
    let source = checkout(root, repo)?.join("docs").join("screenshots");
    let mut wide: Vec<PathBuf> = std::fs::read_dir(&source)
        .map_err(|_| format!("{repo} has no docs/screenshots folder"))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| png_size(path).is_some_and(|(width, _)| width > SHOT_WIDTH))
        .collect();
    if wide.is_empty() {
        return Err(format!(
            "{repo} has no PNG wider than {SHOT_WIDTH} pixels in docs/screenshots"
        ));
    }
    wide.sort();
    let out_dir = dir(root).join(format!("{repo}-screenshots-{}", stamp()));
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    for path in &wide {
        let out = out_dir.join(path.file_name().unwrap_or_default());
        let args: [OsString; 8] = [
            "run".into(),
            path.into(),
            "--cmd".into(),
            "image.imageSize".into(),
            "--params".into(),
            json!({ "width": SHOT_WIDTH }).to_string().into(),
            "--out".into(),
            (&out).into(),
        ];
        if let Err(error) = run(&tools.photocraft, &args, &out, false) {
            // Only succeeds while nothing was made yet.
            let _ = std::fs::remove_dir(&out_dir);
            return Err(error);
        }
    }
    Ok(out_dir)
}

/// Craft Anything's first look at the release build of a checkout, as
/// Markdown. Follows the Deep mode setting of the app: with it off, the app
/// refuses and says so.
pub fn exe_report(root: &Path, repo: &str, tools: &Tools) -> Result<PathBuf, String> {
    let release = checkout(root, repo)?.join("target").join("release");
    let exe = ["", "-app", "-mcp", "-cli"]
        .iter()
        .map(|suffix| release.join(format!("{repo}{suffix}.exe")))
        .find(|path| path.is_file())
        .ok_or_else(|| format!("{repo} has no release build"))?;
    let out_dir = dir(root);
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let out = out_dir.join(format!("{repo}-exe-report-{}.md", stamp()));
    let made = run(
        &tools.craft_anything,
        &[
            "triage".into(),
            "--format".into(),
            "md".into(),
            (&exe).into(),
        ],
        &out,
        true,
    );
    if let Err(error) = made {
        let said = std::fs::read_to_string(&out).unwrap_or_default();
        let _ = std::fs::remove_file(&out);
        return Err(format!("{error} {}", shorten(said.trim(), 300)));
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const LOG: &str = "# Changelog\n\n## Unreleased\n\n- soon\n\n## [1.2.0] - 2026-01-02\n\nIntro.\n\n\
        ### Fixed\n\n- **Saving** (2026-01-01): works\n  on `D:`.\n- plain fix\n\n## 1.1.0\n\n- old\n";

    fn root(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("devcraft-jobs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("demo")).unwrap();
        root
    }

    #[test]
    fn newest_release_becomes_titles_and_texts() {
        let release = latest_release(LOG).unwrap();
        assert_eq!(release.heading, "1.2.0 - 2026-01-02");
        assert_eq!(
            release.entries,
            vec![
                ("Saving".to_string(), "Works on D:.".to_string()),
                ("Fixed".to_string(), "Plain fix".to_string()),
            ]
        );
        let only = latest_release("## Unreleased\n- soon\n").unwrap();
        assert_eq!(
            only.entries,
            vec![("What's new".to_string(), "Soon".to_string())]
        );
        assert_eq!(latest_release("# Changelog\n\nNothing.\n"), None);
    }

    #[test]
    fn long_text_is_cut_on_the_slide_and_whole_in_the_notes() {
        let body = "gr\u{fc}\u{df}e ".repeat(100);
        let release = Release {
            heading: "1".into(),
            entries: vec![("T".into(), body.trim().into())],
        };
        let commands = slide_commands("demo", &release);
        let lines: Vec<&str> = commands.lines().collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[2].ends_with("...\",\"layout\":\"titleAndContent\",\"title\":\"T\"}"));
        assert!(lines[3].contains(body.trim()));
    }

    #[test]
    fn jobs_say_what_is_missing_and_write_nothing() {
        let root = root("refuse");
        let tools = Tools::discover();
        for (error, says) in [
            (slides(&root, "demo", &tools), "no readable CHANGELOG.md"),
            (
                screenshots(&root, "demo", &tools),
                "no docs/screenshots folder",
            ),
            (exe_report(&root, "demo", &tools), "no release build"),
            (slides(&root, "../demo", &tools), "bad repository name"),
            (slides(&root, "gone", &tools), "not a checkout"),
        ] {
            let error = error.unwrap_err();
            assert!(error.contains(says), "{error}");
        }
        assert!(!dir(&root).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Needs the real craft apps: `cargo test -p devcraft-core -- --ignored`.
    #[test]
    #[ignore = "needs DeckCraft and PhotoCraft installed"]
    fn real_apps_write_slides_and_screenshots() {
        let root = root("real");
        let demo = root.join("demo");
        std::fs::write(demo.join("CHANGELOG.md"), LOG).unwrap();
        let shots = demo.join("docs").join("screenshots");
        std::fs::create_dir_all(&shots).unwrap();
        let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/screenshots/board.png");
        std::fs::copy(own, shots.join("board.png")).unwrap();
        let tools = Tools::discover();
        let deck = slides(&root, "demo", &tools).unwrap();
        assert!(std::fs::read(&deck).unwrap().starts_with(b"PK"));
        let folder = screenshots(&root, "demo", &tools).unwrap();
        let size = png_size(&folder.join("board.png"));
        assert_eq!(size.map(|(width, _)| width), Some(SHOT_WIDTH));
        assert_eq!(std::fs::read_dir(dir(&root)).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }
}
