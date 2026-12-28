//! Relie l'enveloppe au moteur, à la recherche et aux boutiques.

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
            // La fenêtre s'ouvre quand même, et l'interface explique la panne.
            tracing::error!("moteur indisponible : {e}");
            // Une mise à jour peut apporter la correction : elle seule marche encore.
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
    // Le réglage de l'utilisateur passe avant ; sans langue connue, le moteur prend l'anglais.
    config.language = win32::ui_languages().into_iter().next().unwrap_or_default();
    config.updater = updater;
    let engine = Engine::new(db, Arc::new(discovery), stores, shell, config)?;
    Ok(Arc::new(engine))
}
