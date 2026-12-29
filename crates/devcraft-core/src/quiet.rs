//! Starting helper programs without a console window (BUG-141).
//!
//! The release window has no console of its own, so on Windows every console
//! program it starts would open one: `git` alone runs hundreds of times per
//! fleet scan.

use std::process::Command;

/// How a started program appears on the desktop. No effect outside Windows.
pub trait NoWindow {
    /// For programs whose output DevCraft reads: no console window.
    fn no_window(&mut self) -> &mut Self;
    /// For programs the user works in, such as `claude`: a console of its own.
    fn own_console(&mut self) -> &mut Self;
}

impl NoWindow for Command {
    fn no_window(&mut self) -> &mut Self {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            self.creation_flags(CREATE_NO_WINDOW);
        }
        self
    }

    fn own_console(&mut self) -> &mut Self {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
            self.creation_flags(CREATE_NEW_CONSOLE);
        }
        self
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::path::{Path, PathBuf};

    fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// Every start says how it appears: hidden, a console of its own, or a
    /// `// visible:` comment with the reason. Test modules are left out.
    #[test]
    fn every_program_start_decides_about_its_window() {
        const DECIDED: [&str; 5] = [
            "no_window()",
            "own_console()",
            "creation_flags(",
            "quiet(",
            "hidden(",
        ];
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut files = Vec::new();
        for name in ["devcraft-core", "devcraft-app", "devcraft-mcp"] {
            sources(&crates.join(name).join("src"), &mut files);
        }
        let mut starts = 0;
        let mut open = Vec::new();
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let lines: Vec<&str> = text.lines().take_while(|l| *l != "#[cfg(test)]").collect();
            for (i, line) in lines.iter().enumerate() {
                if !line.contains("Command::new(") {
                    continue;
                }
                starts += 1;
                let after = &lines[i..lines.len().min(i + 22)];
                let before = &lines[i.saturating_sub(3)..i];
                if !after.iter().any(|l| DECIDED.iter().any(|d| l.contains(d)))
                    && !before.iter().any(|l| l.contains("// visible:"))
                {
                    open.push(format!("{}:{}", file.display(), i + 1));
                }
            }
        }
        assert!(starts > 30, "found only {starts} starts: scan is broken");
        assert!(open.is_empty(), "no window decision:\n{}", open.join("\n"));
    }

    #[test]
    #[cfg(windows)]
    fn hidden_programs_still_answer() {
        use super::*;
        let out = Command::new("cmd")
            .no_window()
            .args(["/C", "echo hello"])
            .output()
            .unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "hello");
    }
}
