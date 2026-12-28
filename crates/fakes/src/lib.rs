//! Faux connecteurs : aucun réseau, aucun compte. **Seul le leader modifie ce crate.**

mod api;
pub mod details;
mod discovery;
pub mod humble;
pub mod scenario;
mod store;

pub use api::FakeApi;
pub use discovery::FakeDiscovery;
pub use store::{Call, FakeStore, Script};

use std::sync::{Mutex, MutexGuard};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
