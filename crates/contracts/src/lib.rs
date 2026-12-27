//! Contrats partagés entre les lanes. **Seul le leader modifie ce crate.**
//!
//! `cargo test -p razzia-contracts` régénère les types TypeScript dans `ui/src/contract/`.

pub mod api;
pub mod money;
pub mod offer;
pub mod proof;
pub mod store;

/// Schéma SQLite initial (`PRAGMA user_version = 1`). Appliqué par `razzia-core`.
pub const SCHEMA_V1: &str = include_str!("../schema/001_init.sql");

/// Verrou de développement : tant qu'il vaut `true`, aucun clic final n'est autorisé,
/// quels que soient les réglages. Le leader le lève après les premiers ajouts réels.
pub const DRY_RUN: bool = true;
