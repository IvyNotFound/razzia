//! Connects the shell to the engine, the discovery and the stores.

use crate::{paths, update, win32};
use razzia_contracts::{
    api::{ApiError, AppApi, Shell},
    update::Updater,
};
use razzia_core::{Config, Db, Engine, Rescue};
use std::sync::Arc;
use tauri::AppHandle;

pub fn connect(app: &AppHandle, shell: Arc<dyn Shell>) -> Arc<dyn AppApi> {
    let updater = update::updater(app).map(|u| Arc::new(u) as Arc<dyn Updater>);
    match engine(app, shell.clone(), updater.clone()) {
        Ok(engine) => {
            let running = engine.clone();
            tauri::async_runtime::spawn(async move { running.run().await });
            engine
        }
        Err(e) => {
            // The window still opens, and the interface explains the failure.
            tracing::error!("moteur indisponible : {e}");
            // An update may bring the fix: it is the only thing that still works.
            let rescue = Arc::new(Rescue::new(e, updater, shell));
            let running = rescue.clone();
            tauri::async_runtime::spawn(async move { running.run().await });
            rescue
        }
    }
}

fn engine(
    app: &AppHandle,
    shell: Arc<dyn Shell>,
    updater: Option<Arc<dyn Updater>>,
) -> Result<Arc<Engine>, ApiError> {
    let data = paths::data_dir();
    std::fs::create_dir_all(&data).map_err(|_| ApiError::Storage)?;
    let db = Db::open(&data.join("razzia.db"))?;
    let discovery = razzia_discovery::HttpDiscovery::new().map_err(|_| ApiError::Internal)?;
    let stores = razzia_stores::all(app, data.join("sessions"));
    let mut config = Config::new(env!("CARGO_PKG_VERSION"));
    // The user's setting comes first; without a known language, the engine uses English.
    config.language = win32::ui_languages().into_iter().next().unwrap_or_default();
    config.updater = updater;
    let engine = Engine::new(db, Arc::new(discovery), stores, shell, config)?;
    Ok(Arc::new(engine))
}
