//! Cycle des offres, base, planificateur. Lane `core`.
//!
//! ```no_run
//! # use std::{path::Path, sync::Arc};
//! # use razzia_contracts::{api::{ApiError, Shell}, store::{Discovery, Store}};
//! # use razzia_core::{Config, Db, Engine};
//! # fn f(discovery: Arc<dyn Discovery>, stores: Vec<Arc<dyn Store>>, shell: Arc<dyn Shell>) -> Result<(), ApiError> {
//! let db = Db::open(Path::new("razzia.db"))?;
//! let engine = Arc::new(Engine::new(db, discovery, stores, shell, Config::new("1.0.0"))?);
//! // Une tâche exécute `engine.run()` ; les commandes utilisent `engine` comme `AppApi`.
//! # Ok(()) }
//! ```

mod api;
mod check;
mod clock;
mod db;
mod details;
mod engine;
mod guard;
mod rescue;
mod schedule;
mod update;

pub use clock::{Clock, SystemClock};
pub use db::{Db, DbError};
pub use engine::{Config, Engine};
pub use rescue::Rescue;

#[cfg(test)]
mod tests;
