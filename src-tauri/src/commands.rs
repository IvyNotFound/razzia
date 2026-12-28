//! `AppApi` exposée à la fenêtre locale. L'accès est décidé par `capabilities/main.json`,
//! et vérifié dans `isolation.rs`.

use razzia_contracts::{
    api::{ApiError, AppApi, AppSnapshot, GameDetails, History, Settings},
    humble::{HumbleItemId, HumbleList, Redeemed},
    offer::OfferId,
    site::SiteId,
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
        get_details,
        save_settings,
        humble_list,
        humble_open,
        humble_copy_key,
        humble_forget_key,
        humble_confirm,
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
async fn login(api: Api<'_>, site: SiteId) -> Result<(), ApiError> {
    api.login(site).await
}

#[tauri::command]
async fn logout(api: Api<'_>, site: SiteId) -> Result<(), ApiError> {
    api.logout(site).await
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
async fn get_details(api: Api<'_>, offer: OfferId) -> Result<GameDetails, ApiError> {
    api.get_details(offer).await
}

#[tauri::command]
async fn save_settings(api: Api<'_>, settings: Settings) -> Result<(), ApiError> {
    api.save_settings(settings).await
}

#[tauri::command]
async fn humble_list(api: Api<'_>, refresh: bool) -> Result<HumbleList, ApiError> {
    api.humble_list(refresh).await
}

#[tauri::command]
async fn humble_open(api: Api<'_>, item: HumbleItemId) -> Result<Redeemed, ApiError> {
    api.humble_open(item).await
}

#[tauri::command]
async fn humble_copy_key(api: Api<'_>) -> Result<(), ApiError> {
    api.humble_copy_key().await
}

#[tauri::command]
async fn humble_forget_key(api: Api<'_>) -> Result<(), ApiError> {
    api.humble_forget_key().await
}

#[tauri::command]
async fn humble_confirm(api: Api<'_>, item: HumbleItemId, arrived: bool) -> Result<(), ApiError> {
    api.humble_confirm(item, arrived).await
}
