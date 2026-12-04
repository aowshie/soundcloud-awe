use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::{Update, UpdaterExt};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
    notes: String,
}

pub fn configured(app: &AppHandle) -> bool {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|u| u.get("endpoints"))
        .and_then(|e| e.as_array())
        .is_some_and(|a| !a.is_empty())
}

async fn fetch_update(app: &AppHandle) -> Result<Option<Update>, String> {
    if !configured(app) {
        return Err("Update source is not configured".into());
    }
    app.updater_builder()
        .timeout(Duration::from_secs(30))
        .configure_client(|client| {
            client.connect_timeout(Duration::from_secs(10)).read_timeout(Duration::from_secs(30))
        })
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())
}

pub async fn check(app: &AppHandle) -> Result<Option<UpdateInfo>, String> {
    let update = fetch_update(app).await?;
    Ok(update.map(|u| UpdateInfo {
        version: crate::track::clean_text(&u.version),
        notes: u.body.as_deref().map(|b| b.chars().take(4000).collect()).unwrap_or_default(),
    }))
}

pub async fn install(app: &AppHandle) -> Result<(), String> {
    let update = fetch_update(app).await?.ok_or("No updates")?;
    update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())?;
    app.restart();
}

pub fn check_on_startup(app: &AppHandle) {
    if !configured(app) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        match check(&app).await {
            Ok(Some(u)) => {
                log::info!("update available: {}", u.version);
                let _ = app.emit_to(crate::window::TITLEBAR, "update-available", &u.version);
            }
            Ok(None) => log::info!("no updates"),
            Err(e) => log::warn!("update check failed: {e}"),
        }
    });
}
