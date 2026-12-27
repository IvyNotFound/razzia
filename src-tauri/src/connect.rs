//! Relie l'enveloppe au moteur, à la recherche et aux boutiques.

use razzia_contracts::api::{AppApi, Shell};
use std::sync::Arc;
use tauri::AppHandle;

#[cfg(not(feature = "demo"))]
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

#[cfg(not(feature = "demo"))]
fn engine(
    app: &AppHandle,
    shell: Arc<dyn Shell>,
) -> Result<Arc<razzia_core::Engine>, razzia_contracts::api::ApiError> {
    use crate::paths;
    use razzia_contracts::api::ApiError;
    use razzia_core::{Config, Db, Engine};

    let data = paths::data_dir();
    std::fs::create_dir_all(&data).map_err(|_| ApiError::Storage)?;
    let db = Db::open(&data.join("razzia.db"))?;
    let discovery = razzia_discovery::HttpDiscovery::new().map_err(|_| ApiError::Internal)?;
    let stores = razzia_stores::all(app, data.join("sessions"));
    let engine = Engine::new(db, Arc::new(discovery), stores, shell, Config::default())?;
    Ok(Arc::new(engine))
}

/// `RAZZIA_SCENARIO=action_required` montre l'icône d'alerte.
#[cfg(feature = "demo")]
pub fn connect(_: &AppHandle, shell: Arc<dyn Shell>) -> Arc<dyn AppApi> {
    use razzia_fakes::{FakeApi, scenario::Scenario};
    let wanted = std::env::var("RAZZIA_SCENARIO").unwrap_or_default();
    let found = Scenario::ALL.into_iter().find(|(name, _)| *name == wanted);
    let scenario = found.map_or(Scenario::Active, |(_, s)| s);
    Arc::new(FakeApi::new(scenario, Some(shell)))
}

/// Base illisible : chaque commande rend la même erreur, et rien n'est tenté.
#[cfg(not(feature = "demo"))]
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
        async fn save_settings(&self, _: Settings) -> Result<(), ApiError> {
            Err(self.0)
        }
        async fn signal(&self, _: SystemSignal) {}
    }
}
