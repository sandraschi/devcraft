//! Jobs that turn files of one checkout into another format, each through an
//! installed Storytold craft app. One folder per run, in `.devcraft/exports`.
//! Only files git tracks are read, so build output and packages stay out.

use crate::export::{dir, find, run, run_within, stamp};
use crate::export_jobs::checkout;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Most files one click converts. More is refused, not cut short.
const LIMIT: usize = 100;

/// Files that did not convert, with the reason, inside the output folder.
pub const FAILED: &str = "not-converted.txt";

struct Convert {
    kind: &'static str,
    /// Path the files must be in, `""` for the whole checkout.
    within: &'static str,
    from: &'static [&'static str],
    to: &'static str,
    make: fn(&Path, &Path) -> Result<(), String>,
}

const CONVERTS: [Convert; 6] = [
    Convert {
        kind: "svg-png",
        within: "",
        from: &["svg"],
        to: "png",
        make: |input, out| {
            let args = [
                "convert".into(),
                input.into(),
                out.into(),
                "--width".into(),
                "1024".into(),
            ];
            run(&find("VectorCraft"), &args, out, false)
        },
    },
    Convert {
        kind: "avif",
        within: "docs/screenshots/",
        from: &["png", "jpg", "jpeg"],
        to: "avif",
        make: |input, out| {
            let args = [
                "render".into(),
                input.into(),
                "-o".into(),
                out.into(),
                "--quality".into(),
                "80".into(),
            ];
            run(&find("LightCraft"), &args, out, false)
        },
    },
    Convert {
        kind: "audio",
        within: "",
        from: &["wav", "mp3", "ogg", "aif", "aiff"],
        to: "flac",
        make: |input, out| {
            let args = [
                "convert".into(),
                input.into(),
                out.into(),
                "--normalize".into(),
                "--bit-depth".into(),
                "16".into(),
            ];
            run(&find("SoundCraft"), &args, out, false)
        },
    },
    Convert {
        kind: "cad-pdf",
        within: "",
        from: &["dxf", "dwg"],
        to: "pdf",
        make: |input, out| {
            let args = ["convert".into(), input.into(), out.into()];
            run(&find("CADCraft"), &args, out, false)
        },
    },
    Convert {
        kind: "stl",
        within: "",
        from: &["step", "stp"],
        to: "stl",
        make: |input, out| {
            let args = [
                "run".into(),
                "--in".into(),
                input.into(),
                "--out".into(),
                out.into(),
                "--quiet".into(),
            ];
            run(&find("SolidCraft"), &args, out, false)
        },
    },
    Convert {
        kind: "model-preview",
        within: "",
        from: &["glb", "obj", "fbx", "stl"],
        to: "png",
        make: model_preview,
    },
];

/// Seconds each try of one TextureCraft render may take. The renderer of
/// 2026-12 sometimes waits for itself forever (1 run in 14 on Goliath); a
/// normal run takes under two seconds.
const RENDER_TRIES: [u64; 3] = [10, 30, 60];

/// TextureCraft renders projects, so the mesh becomes one first.
fn model_preview(input: &Path, out: &Path) -> Result<(), String> {
    let app = find("TextureCraft");
    let project = out.with_extension("tcraft");
    let new: [OsString; 6] = [
        "--no-prefs".into(),
        "new".into(),
        "--resolution".into(),
        "512".into(),
        input.into(),
        (&project).into(),
    ];
    let render: [OsString; 6] = [
        "--no-prefs".into(),
        "render".into(),
        (&project).into(),
        out.into(),
        "--size".into(),
        "1280x960".into(),
    ];
    let made = run(&app, &new, &project, false).and_then(|()| {
        let mut last = Ok(());
        for seconds in RENDER_TRIES {
            last = run_within(Duration::from_secs(seconds), &app, &render, out, false);
            if last.is_ok() {
                break;
            }
        }
        last
    });
    let _ = std::fs::remove_file(&project);
    made
}

/// The files git tracks with one of these extensions, relative and sorted.
///
/// # Errors
/// When git cannot be started or the folder is no checkout.
pub fn tracked(checkout: &Path, extensions: &[&str]) -> Result<Vec<String>, String> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(checkout)
        .args(["ls-files", "-z", "--"])
        .args(extensions.iter().map(|e| format!(":(icase)*.{e}")))
        .stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let done = command.output().map_err(|e| format!("git: {e}"))?;
    if !done.status.success() {
        let said = String::from_utf8_lossy(&done.stderr);
        return Err(format!("git: {}", said.trim()));
    }
    let mut files: Vec<String> = String::from_utf8_lossy(&done.stdout)
        .split('\0')
        // A tracked file can be deleted in the working tree.
        .filter(|name| !name.is_empty() && checkout.join(name).is_file())
        .map(str::to_string)
        .collect();
    files.sort();
    Ok(files)
}

/// Make one output per input in a new folder. One bad input does not stop the
/// others: it is listed in `not-converted.txt`. Fails when nothing was made.
pub(crate) fn each<T>(
    out_dir: &Path,
    inputs: &[(String, T)],
    make: impl Fn(&T, &str) -> Result<(), String>,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let failed: Vec<String> = inputs
        .iter()
        .filter_map(|(name, input)| {
            let error = make(input, name).err()?;
            Some(format!("{name}: {error}"))
        })
        .collect();
    if failed.len() == inputs.len() {
        // Only this run's folder, and only leftovers of failed attempts.
        let _ = std::fs::remove_dir_all(out_dir);
        return Err(failed
            .into_iter()
            .next()
            .unwrap_or_else(|| "nothing to convert".into()));
    }
    if !failed.is_empty() {
        std::fs::write(out_dir.join(FAILED), failed.join("\n")).map_err(|e| e.to_string())?;
    }
    Ok(out_dir.to_path_buf())
}

pub(crate) fn too_many(repo: &str, count: usize, what: &str) -> Result<(), String> {
    if count > LIMIT {
        return Err(format!(
            "{repo} has {count} {what}, more than the {LIMIT} one job converts"
        ));
    }
    Ok(())
}

/// Run the converter `kind`, or `None` when there is no such converter.
pub(crate) fn convert(kind: &str, root: &Path, repo: &str) -> Option<Result<PathBuf, String>> {
    let job = CONVERTS.iter().find(|job| job.kind == kind)?;
    Some(convert_with(job, root, repo))
}

fn convert_with(job: &Convert, root: &Path, repo: &str) -> Result<PathBuf, String> {
    let base = checkout(root, repo)?;
    let mut files = tracked(&base, job.from)?;
    files.retain(|name| name.starts_with(job.within));
    let what = format!("{} files", job.from.join(", "));
    if files.is_empty() {
        let place = if job.within.is_empty() {
            String::new()
        } else {
            format!(" in {}", job.within)
        };
        return Err(format!("{repo} has no {what}{place}"));
    }
    too_many(repo, files.len(), &what)?;
    let out_dir = dir(root).join(format!("{repo}-{}-{}", job.kind, stamp()));
    // The whole relative path, extension included, keeps the names apart.
    let inputs: Vec<(String, PathBuf)> = files
        .iter()
        .map(|name| (name.replace('/', "__"), base.join(name)))
        .collect();
    each(&out_dir, &inputs, |input, name| {
        (job.make)(input, &out_dir.join(format!("{name}.{}", job.to)))
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn root(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("devcraft-convert-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("demo").join("art")).unwrap();
        git(&root, &["init", "-q"]);
        root
    }

    fn git(root: &Path, args: &[&str]) {
        let demo = root.join("demo");
        let done = Command::new("git").arg("-C").arg(demo).args(args).output();
        assert!(done.unwrap().status.success());
    }

    fn fake(make: fn(&Path, &Path) -> Result<(), String>) -> Convert {
        Convert {
            kind: "fake",
            within: "",
            from: &["svg"],
            to: "png",
            make,
        }
    }

    #[test]
    fn tracked_files_convert_and_bad_ones_are_listed() {
        let root = root("each");
        let demo = root.join("demo");
        for name in ["art/a.svg", "art-a.svg", "bad.SVG", "loose.svg"] {
            std::fs::write(demo.join(name), "x").unwrap();
        }
        git(&root, &["add", "art/a.svg", "art-a.svg", "bad.SVG"]);
        let job = fake(|input, out| {
            if input.ends_with("bad.SVG") {
                return Err("broken".into());
            }
            std::fs::write(out, "png").map_err(|e| e.to_string())
        });
        let made = convert_with(&job, &root, "demo").unwrap();
        let mut names: Vec<String> = std::fs::read_dir(&made)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        names.sort();
        // `art/a.svg` and `art-a.svg` must not overwrite each other.
        assert!(names.contains(&FAILED.to_string()), "{names:?}");
        let failed = std::fs::read_to_string(made.join(FAILED)).unwrap();
        assert_eq!(failed, "bad.SVG: broken");
        assert!(!names.iter().any(|n| n.contains("loose")));
        assert_eq!(names.len(), 3, "{names:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn nothing_made_leaves_no_folder() {
        let root = root("none");
        let job = fake(|_, _| Err("broken".into()));
        let error = convert_with(&job, &root, "demo").unwrap_err();
        assert_eq!(error, "demo has no svg files");
        for i in 0..=LIMIT {
            std::fs::write(root.join("demo").join(format!("{i}.svg")), "x").unwrap();
        }
        git(&root, &["add", "."]);
        let error = convert_with(&job, &root, "demo").unwrap_err();
        assert!(error.contains("has 101 svg files, more than"), "{error}");
        git(&root, &["rm", "-q", "--cached", "100.svg"]);
        let error = convert_with(&job, &root, "demo").unwrap_err();
        assert!(error.ends_with("broken"), "{error}");
        assert_eq!(std::fs::read_dir(dir(&root)).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Needs the real craft apps: `cargo test -p devcraft-core -- --ignored`.
    #[test]
    #[ignore = "needs VectorCraft, CADCraft and TextureCraft installed"]
    fn real_apps_convert_files() {
        let root = root("real");
        let demo = root.join("demo");
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"><rect width="9" height="9" fill="#f00"/></svg>"##;
        std::fs::write(demo.join("a.svg"), svg).unwrap();
        std::fs::write(
            demo.join("a.dxf"),
            "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n9\n21\n9\n0\nENDSEC\n0\nEOF\n",
        )
        .unwrap();
        std::fs::write(
            demo.join("a.obj"),
            "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n",
        )
        .unwrap();
        git(&root, &["add", "."]);
        for (kind, file) in [
            ("svg-png", "a.svg.png"),
            ("cad-pdf", "a.dxf.pdf"),
            ("model-preview", "a.obj.png"),
        ] {
            let made = convert(kind, &root, "demo").unwrap().unwrap();
            assert!(made.join(file).is_file(), "{kind}");
            assert_eq!(std::fs::read_dir(&made).unwrap().count(), 1, "{kind}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
