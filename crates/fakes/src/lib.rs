//! Faux connecteurs : aucun réseau, aucun compte. **Seul le leader modifie ce crate.**

mod api;
mod discovery;
pub mod scenario;
mod store;

pub use api::FakeApi;
pub use discovery::FakeDiscovery;
pub use store::{Call, FakeStore, Script};
