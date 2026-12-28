//! `AppApi` exposée à la fenêtre locale. L'accès est décidé par `capabilities/main.json`,
//! et vérifié dans `isolation.rs`.

use razzia_contracts::{
    api::{ApiError, AppApi, AppSnapshot, GameDetails, History, Settings},
    offer::{OfferId, StoreId},
};
use std::sync::Arc;
use tauri::{Builder, Runtime, State};

type Api<'a> = State<'a, Arc<dyn AppApi>>;

pub fn register<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    builder.invoke_handler(tauri::generate_handler![
        get_snapshot,
        get_history,
        check_now,
        set_paused,
        login,
        logout,
        open_offer,
        mark_owned,
        unmark_owned,
        dismiss_offer,
        restore_offer,
        get_details,
        save_settings,
        crate::about::get_version,
        crate::about::open_link,
        search_update,
        install_update,
        crate::about::open_trailer,
    ])
}

#[tauri::command]
async fn get_snapshot(api: Api<'_>) -> Result<AppSnapshot, ApiError> {
    api.get_snapshot().await
}

#[tauri::command]
async fn get_history(api: Api<'_>) -> Result<History, ApiError> {
    api.get_history().await
}

#[tauri::command]
async fn check_now(api: Api<'_>) -> Result<(), ApiError> {
    api.check_now().await
}

#[tauri::command]
async fn set_paused(api: Api<'_>, paused: bool) -> Result<(), ApiError> {
    api.set_paused(paused).await
}

#[tauri::command]
async fn login(api: Api<'_>, store: StoreId) -> Result<(), ApiError> {
    api.login(store).await
}

#[tauri::command]
async fn logout(api: Api<'_>, store: StoreId) -> Result<(), ApiError> {
    api.logout(store).await
}

#[tauri::command]
async fn open_offer(api: Api<'_>, offer: OfferId) -> Result<(), ApiError> {
    api.open_offer(offer).await
}

#[tauri::command]
async fn mark_owned(api: Api<'_>, offer: OfferId) -> Result<(), ApiError> {
    api.mark_owned(offer).await
}

#[tauri::command]
async fn unmark_owned(api: Api<'_>, offer: OfferId) -> Result<(), ApiError> {
    api.unmark_owned(offer).await
}

#[tauri::command]
async fn get_details(api: Api<'_>, offer: OfferId) -> Result<GameDetails, ApiError> {
    api.get_details(offer).await
}

#[tauri::command]
async fn dismiss_offer(api: Api<'_>, offer: OfferId) -> Result<(), ApiError> {
    api.dismiss_offer(offer).await
}

#[tauri::command]
async fn restore_offer(api: Api<'_>, offer: OfferId) -> Result<(), ApiError> {
    api.restore_offer(offer).await
}

#[tauri::command]
async fn save_settings(api: Api<'_>, settings: Settings) -> Result<(), ApiError> {
    api.save_settings(settings).await
}

#[tauri::command]
async fn search_update(api: Api<'_>) -> Result<Option<String>, ApiError> {
    api.search_update().await
}

#[tauri::command]
async fn install_update(api: Api<'_>) -> Result<(), ApiError> {
    // Un refus ne laisserait sinon aucune trace : l'interface le montre, le journal l'ignore.
    tracing::info!("mise à jour demandée");
    let result = api.install_update().await;
    if let Err(reason) = &result {
        tracing::warn!(%reason, "mise à jour non faite");
    }
    result
}
