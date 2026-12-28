//! Relie l'enveloppe au moteur, à la recherche et aux boutiques.

use crate::{paths, update, win32};
use razzia_contracts::{
    api::{ApiError, AppApi, Shell},
    update::Updater,
};
use razzia_core::{Config, Db, Engine};
use std::sync::Arc;
use tauri::AppHandle;

pub fn connect(app: &AppHandle, shell: Arc<dyn Shell>) -> Arc<dyn AppApi> {
    match engine(app, shell) {
        Ok(engine) => {
            let running = engine.clone();
            tauri::async_runtime::spawn(async move { running.run().await });
            engine
        }
        Err(e) => {
            // La fenêtre s'ouvre quand même, et l'interface explique la panne.
            tracing::error!("moteur indisponible : {e}");
            Arc::new(broken::Broken(e))
        }
    }
}

fn engine(app: &AppHandle, shell: Arc<dyn Shell>) -> Result<Arc<Engine>, ApiError> {
    let data = paths::data_dir();
    std::fs::create_dir_all(&data).map_err(|_| ApiError::Storage)?;
    let db = Db::open(&data.join("razzia.db"))?;
    let discovery = razzia_discovery::HttpDiscovery::new().map_err(|_| ApiError::Internal)?;
    let stores = razzia_stores::all(app, data.join("sessions"));
    let mut config = Config::new(env!("CARGO_PKG_VERSION"));
    // Le réglage de l'utilisateur passe avant ; sans langue connue, le moteur prend l'anglais.
    config.language = win32::ui_languages().into_iter().next().unwrap_or_default();
    config.updater = update::updater(app).map(|u| Arc::new(u) as Arc<dyn Updater>);
    let engine = Engine::new(db, Arc::new(discovery), stores, shell, config)?;
    Ok(Arc::new(engine))
}

/// Base illisible : chaque commande rend la même erreur, et rien n'est tenté.
mod broken {
    use async_trait::async_trait;
    use razzia_contracts::{
        api::*,
        offer::{OfferId, StoreId},
    };

    pub struct Broken(pub ApiError);

    #[async_trait]
    impl AppApi for Broken {
        async fn get_snapshot(&self) -> Result<AppSnapshot, ApiError> {
            Err(self.0)
        }
        async fn get_history(&self) -> Result<History, ApiError> {
            Err(self.0)
        }
        async fn check_now(&self) -> Result<(), ApiError> {
            Err(self.0)
        }
        async fn set_paused(&self, _: bool) -> Result<(), ApiError> {
            Err(self.0)
        }
        async fn login(&self, _: StoreId) -> Result<(), ApiError> {
            Err(self.0)
        }
        async fn logout(&self, _: StoreId) -> Result<(), ApiError> {
            Err(self.0)
        }
        async fn open_offer(&self, _: OfferId) -> Result<(), ApiError> {
            Err(self.0)
        }
        async fn mark_owned(&self, _: OfferId) -> Result<(), ApiError> {
            Err(self.0)
        }
        async fn unmark_owned(&self, _: OfferId) -> Result<(), ApiError> {
            Err(self.0)
        }
        async fn get_details(&self, _: OfferId) -> Result<GameDetails, ApiError> {
            Err(self.0)
        }
        async fn save_settings(&self, _: Settings) -> Result<(), ApiError> {
            Err(self.0)
        }
        async fn signal(&self, _: SystemSignal) {}
    }
}
