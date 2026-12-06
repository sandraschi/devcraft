//! Agents area: read-only views over what OpenCode, Antigravity, Claude and
//! Cursor keep on disk. Plan: `docs/PLAN_AGENTS.md`.
//!
//! Rules that hold for every reader in this module:
//! - Agent stores are opened read-only and never written.
//! - Credentials are never read (see `store::DENIED_TABLES`).
//! - Paths come from the home folder or an env override, never a drive letter.

pub mod paths;
pub mod store;

pub use paths::{AgentPaths, Source, SourceKind};
