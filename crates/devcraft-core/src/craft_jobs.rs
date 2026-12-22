//! Every job on one checkout by name, for the Storytold Apps page and the
//! `devcraft_export` tool. The fleet spreadsheet is not here: it needs a scan.

use crate::export::{self, Tools};
use crate::{convert_jobs, export_jobs, release_jobs};
use std::path::{Path, PathBuf};

pub const KINDS: [&str; 17] = [
    "manual",
    "slides",
    "screenshots",
    "exe-report",
    "pdf-check",
    "release-sheet",
    "diagrams",
    "svg-png",
    "avif",
    "video",
    "gif",
    "title-clip",
    "audio",
    "cad-pdf",
    "stl",
    "model-preview",
    "mail",
];

/// Run one job on one checkout and return the file or folder it made.
pub fn run(kind: &str, root: &Path, repo: &str) -> Result<PathBuf, String> {
    // The apps get plain paths, without the `\\?\` prefix.
    let root = PathBuf::from(crate::clean_display_path(root));
    let tools = Tools::discover();
    match kind {
        "manual" => export::manual(&root, repo, &tools),
        "slides" => export_jobs::slides(&root, repo, &tools),
        "screenshots" => export_jobs::screenshots(&root, repo, &tools),
        "exe-report" => export_jobs::exe_report(&root, repo, &tools),
        _ => release_jobs::make(kind, &root, repo)
            .or_else(|| convert_jobs::convert(kind, &root, repo))
            .unwrap_or_else(|| Err(format!("kind is fleet, {}, not {kind}", KINDS.join(", ")))),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_is_wired_and_others_are_named() {
        let root = std::env::temp_dir().join("devcraft-no-such-root");
        for kind in KINDS {
            let error = run(kind, &root, "demo").unwrap_err();
            assert!(!error.starts_with("kind is"), "{kind}: {error}");
        }
        let error = run("poster", &root, "demo").unwrap_err();
        assert!(error.contains("not poster"), "{error}");
    }
}
