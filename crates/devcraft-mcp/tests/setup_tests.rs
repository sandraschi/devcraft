//! `mcp setup` on the client files of a throwaway home: what it must not break or hide.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::{Command, Output};

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("devcraft-setup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("lock")).expect("dir");
        // TEMP can be an 8.3 short path, which the lock refuses.
        Self(craft_biz::confine::plain(dir.canonicalize().expect("dir")))
    }

    fn setup(&self, client: &str, more: &[&str]) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_devcraft-mcp"));
        for var in [
            "USERPROFILE",
            "HOME",
            "APPDATA",
            "LOCALAPPDATA",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
        ] {
            cmd.env(var, &self.0);
        }
        cmd.env_remove("CODEX_HOME")
            .current_dir(&self.0)
            .args(["mcp", "setup", "--client", client])
            .args(more)
            .output()
            .expect("run")
    }

    fn write(&self, file: &str, text: &str) -> PathBuf {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(&path, text).expect("write");
        path
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_left_entry_is_an_error_that_says_what_force_overwrites() {
    let home = Home::new("left");
    let raw = r#"{"mcpServers":{"devcraft":{"command":"x","args":[],"env":{"KEY":"v"}}}}"#;
    let path = home.write(".cursor/mcp.json", raw);
    let out = home.setup("cursor", &[]);
    assert!(!out.status.success());
    let text = String::from_utf8_lossy(&out.stderr);
    for part in ["cursor", "--force", "folder lock", "own additions"] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(std::fs::read_to_string(path).expect("read"), raw);
}

#[test]
fn removing_what_is_not_there_succeeds_in_a_file_with_comments() {
    let home = Home::new("comments");
    let raw = "{\n  // mine\n  \"servers\": {}\n}\n";
    let path = home.write("Code/User/mcp.json", raw);
    let out = home.setup("vscode", &["--remove"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(std::fs::read_to_string(path).expect("read"), raw);
}

#[test]
fn a_quoted_codex_entry_gets_the_lock_and_no_second_definition() {
    let home = Home::new("codex");
    let path = home.write(
        ".codex/config.toml",
        "# mine\n[mcp_servers.\"devcraft\"]\ncommand = \"old\"\n",
    );
    let lock = home.0.join("lock").display().to_string();
    let out = home.setup(
        "codex",
        &["--allow-path", &lock, "--root", &lock, "--force"],
    );
    assert!(out.status.success(), "{out:?}");
    let text = std::fs::read_to_string(path).expect("read");
    assert_eq!(text.matches("[mcp_servers.").count(), 1, "{text}");
    assert!(
        text.contains("--allow-path") && text.contains("# mine"),
        "{text}"
    );
}
