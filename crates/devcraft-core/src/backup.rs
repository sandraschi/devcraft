//! Atomic backup and time machine snapshot engine.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotRecord {
    pub id: String,
    pub timestamp: String,
    pub tag: String,
    pub description: String,
    pub backed_up_files: Vec<String>,
    pub snapshot_dir: PathBuf,
}

pub struct BackupEngine;

impl BackupEngine {
    /// Create a snapshot of specified files under `.devcraft/snapshots/<timestamp>_<tag>`.
    pub fn create_snapshot(
        root_dir: &Path,
        files: &[PathBuf],
        tag: &str,
        description: &str,
    ) -> Result<SnapshotRecord, String> {
        let timestamp = Utc::now().format("%Y%m%d_%H%M%S").to_string();
        let clean_tag = if tag.trim().is_empty() {
            "checkpoint"
        } else {
            tag.trim()
        };
        // The tag becomes part of a folder name.
        if clean_tag.contains("..")
            || clean_tag
                .chars()
                .any(|c| c.is_control() || r#"/\:*?"<>|"#.contains(c))
        {
            return Err(format!(
                "a tag cannot be used as a folder name: {clean_tag}"
            ));
        }
        let ledger = root_dir.join(".devcraft").join("snapshots");
        let mut snapshot_id = format!("{}_{}", timestamp, clean_tag);
        // Another one with this tag in the same second.
        let mut again = 2;
        while ledger.join(&snapshot_id).exists() {
            snapshot_id = format!("{timestamp}_{clean_tag}_{again}");
            again += 1;
        }
        let snapshot_dir = ledger.join(&snapshot_id);

        if let Err(e) = fs::create_dir_all(&snapshot_dir) {
            return Err(format!(
                "Failed to create snapshot dir {:?}: {}",
                snapshot_dir, e
            ));
        }

        let mut backed_up = Vec::new();

        for file in files {
            if !file.exists() || !file.is_file() {
                continue;
            }

            let file_name = match file.file_name() {
                Some(name) => name.to_string_lossy().to_string(),
                None => continue,
            };

            // Files of the same name from different folders, and `metadata.json`, stay apart.
            let mut dest = snapshot_dir.join(&file_name);
            let mut copy = 2;
            while dest.exists() || file_name.eq_ignore_ascii_case("metadata.json") && copy == 2 {
                dest = snapshot_dir.join(format!("{copy}-{file_name}"));
                copy += 1;
            }
            if let Err(e) = fs::copy(file, &dest) {
                return Err(format!(
                    "Failed to copy file {:?} to {:?}: {}",
                    file, dest, e
                ));
            }

            backed_up.push(file.to_string_lossy().to_string());
        }

        let record = SnapshotRecord {
            id: snapshot_id,
            timestamp,
            tag: clean_tag.to_string(),
            description: description.to_string(),
            backed_up_files: backed_up,
            snapshot_dir: snapshot_dir.clone(),
        };

        // Write metadata json inside snapshot dir
        let meta_path = snapshot_dir.join("metadata.json");
        if let Ok(json_bytes) = serde_json::to_vec_pretty(&record) {
            let _ = fs::write(meta_path, json_bytes);
        }

        Ok(record)
    }

    /// List existing snapshots in the repository or fleet root.
    pub fn list_snapshots(root_dir: &Path) -> Vec<SnapshotRecord> {
        let snapshots_dir = root_dir.join(".devcraft").join("snapshots");
        let mut list = Vec::new();

        if let Ok(entries) = fs::read_dir(snapshots_dir) {
            for entry in entries.flatten() {
                let meta_file = entry.path().join("metadata.json");
                if meta_file.exists() {
                    if let Ok(bytes) = fs::read(&meta_file) {
                        if let Ok(record) = serde_json::from_slice::<SnapshotRecord>(&bytes) {
                            list.push(record);
                        }
                    }
                }
            }
        }

        list.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
        list
    }
}
