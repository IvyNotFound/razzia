//! Contracts shared between the lanes. **Only the leader changes this crate.**
//!
//! `cargo test -p razzia-contracts` regenerates the TypeScript types in `ui/src/contract/`.

pub mod api;
pub mod money;
pub mod offer;
pub mod policy;
pub mod product;
pub mod proof;
pub mod store;
pub mod update;

/// Initial SQLite schema (`PRAGMA user_version = 1`). Applied by `razzia-core`.
pub const SCHEMA_V1: &str = include_str!("../schema/001_init.sql");

/// True as long as not every offer is allowed. Kept for `razzia-stores`; the decision belongs to
/// [`policy::CLICK_POLICY`], which only the leader changes.
pub const DRY_RUN: bool = policy::CLICK_POLICY.dry_run();
