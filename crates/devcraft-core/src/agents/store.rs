//! Read-only access to the agents' SQLite stores.
//!
//! - `open_ro` opens with `SQLITE_OPEN_READ_ONLY` (the same guarantee as a
//!   `?mode=ro` URI): no statement can write the file. Never `immutable`:
//!   OpenCode and Antigravity keep live WAL files.
//! - `prepare` refuses any statement that names a credential table or uses a
//!   bare `*` column list, so a reader cannot pull tokens by accident.

use rusqlite::{Connection, OpenFlags, Statement};
use std::path::Path;
use std::time::Duration;

/// Tables in agent stores that hold credentials. Never queried.
pub const DENIED_TABLES: &[&str] = &["account", "account_state", "control_account", "credential"];

/// Open an agent database read-only with a 2 s busy timeout.
pub fn open_ro(path: &Path) -> Result<Connection, String> {
    if !path.is_file() {
        return Err(format!("not found: {}", crate::clean_display_path(path)));
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("cannot open {}: {e}", crate::clean_display_path(path)))?;
    conn.busy_timeout(Duration::from_secs(2))
        .map_err(|e| format!("busy_timeout: {e}"))?;
    Ok(conn)
}

/// Reject SQL that names a credential table or selects `*`.
pub fn check_query(sql: &str) -> Result<(), String> {
    // String literals ('...') are data, not table names: drop them first.
    let mut lower = String::with_capacity(sql.len());
    let mut in_literal = false;
    for c in sql.chars() {
        if c == '\'' {
            in_literal = !in_literal;
            lower.push(' ');
        } else if !in_literal {
            lower.push(c.to_ascii_lowercase());
        }
    }
    for token in lower.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        if DENIED_TABLES.contains(&token) {
            return Err(format!("query names the credential table `{token}`"));
        }
    }
    if lower.replace("count(*)", "").contains('*') {
        return Err("query selects `*`; name the columns".into());
    }
    Ok(())
}

/// `conn.prepare` behind `check_query`.
pub fn prepare<'c>(conn: &'c Connection, sql: &str) -> Result<Statement<'c>, String> {
    check_query(sql)?;
    conn.prepare(sql).map_err(|e| format!("prepare: {e}"))
}

/// True when the table exists in this database.
pub fn has_table(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [name],
        |_| Ok(()),
    )
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(dir: &Path) -> std::path::PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join("agent.db");
        let _ = std::fs::remove_file(&path);
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE session_v2 (id text PRIMARY KEY, title text);
             INSERT INTO session_v2 VALUES ('ses_a', 'Splat pipeline');
             CREATE TABLE account (id text, access_token text);
             INSERT INTO account VALUES ('acc', 'SECRET-TOKEN-MARKER');",
        )
        .unwrap();
        path
    }

    #[test]
    fn fts5_is_compiled_in() {
        let conn = Connection::open_in_memory().unwrap();
        let used: i64 = conn
            .query_row("SELECT sqlite_compileoption_used('ENABLE_FTS5')", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(used, 1);
    }

    #[test]
    fn read_only_rejects_writes() {
        let dir =
            std::env::temp_dir().join(format!("devcraft-agents-store-ro-{}", std::process::id()));
        let path = fixture(&dir);
        let conn = open_ro(&path).unwrap();
        assert!(conn
            .execute("UPDATE session_v2 SET title = 'x'", [])
            .is_err());
        let title: String = conn
            .query_row("SELECT title FROM session_v2", [], |r| r.get(0))
            .unwrap();
        assert_eq!(title, "Splat pipeline");
        assert!(has_table(&conn, "session_v2"));
        assert!(!has_table(&conn, "session_message"));
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn credential_tables_and_star_are_refused() {
        let dir =
            std::env::temp_dir().join(format!("devcraft-agents-store-deny-{}", std::process::id()));
        let path = fixture(&dir);
        let conn = open_ro(&path).unwrap();
        for sql in [
            "SELECT access_token FROM account",
            "select id from Credential",
            "SELECT a.id FROM session_v2 s JOIN control_account a ON 1",
            "SELECT * FROM session_v2",
            "SELECT s.* FROM session_v2 s",
        ] {
            assert!(prepare(&conn, sql).is_err(), "{sql}");
        }
        assert!(prepare(&conn, "SELECT COUNT(*) FROM session_v2").is_ok());
        assert!(prepare(
            &conn,
            "SELECT id, title FROM session_v2 WHERE title LIKE '%account%'"
        )
        .is_ok());
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_is_a_note_not_a_panic() {
        let err = open_ro(Path::new("definitely/not/here.db")).unwrap_err();
        assert!(err.starts_with("not found"));
    }
}
