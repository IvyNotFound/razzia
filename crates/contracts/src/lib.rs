//! Contrats partagés entre les lanes. **Seul le leader modifie ce crate.**
//!
//! `cargo test -p razzia-contracts` régénère les types TypeScript dans `ui/src/contract/`.

pub mod api;
pub mod money;
pub mod offer;
pub mod policy;
pub mod product;
pub mod proof;
pub mod store;
pub mod update;

/// Schéma SQLite initial (`PRAGMA user_version = 1`). Appliqué par `razzia-core`.
pub const SCHEMA_V1: &str = include_str!("../schema/001_init.sql");

/// Vrai tant que toutes les offres ne sont pas permises. Gardé pour `razzia-stores` ; la décision
/// appartient à [`policy::CLICK_POLICY`], que seul le leader change.
pub const DRY_RUN: bool = policy::CLICK_POLICY.dry_run();
