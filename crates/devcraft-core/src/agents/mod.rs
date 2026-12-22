//! Agents area: read-only views over what OpenCode, Antigravity, Claude and
//! Cursor keep on disk. Plan: `docs/PLAN_AGENTS.md`.
//!
//! Rules that hold for every reader in this module:
//! - Agent stores are opened read-only and never written.
//! - Credentials are never read (see `store::DENIED_TABLES`).
//! - Paths come from the home folder or an env override, never a drive letter.

pub mod antigravity;
pub mod claude;
pub mod cursor;
pub mod mcp_config;
pub mod mcp_matrix;
pub mod oc_index;
pub mod opencode;
pub mod opencode_plugins;
pub mod overview;
pub mod paths;
pub mod runway;
pub mod store;
pub mod tools;

pub use paths::{AgentPaths, Source, SourceKind};
