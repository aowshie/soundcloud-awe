use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::state::AppState;
use crate::window::{SETTINGS, TITLEBAR};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
    notes: String,
}

#[derive(Clone, Default, Serialize)]
pub struct UpdateStatus {
    available: Option<UpdateInfo>,
    installing: bool,
    error: Option<String>,
}

fn publish(app: &AppHandle, status: &UpdateStatus) {
    let _ = app.emit_to(TITLEBAR, "update-status", status);
    let _ = app.emit_to(SETTINGS, "update-status", status);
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
    check_inner(app, false).await
}

async fn check_inner(app: &AppHandle, automatic: bool) -> Result<Option<UpdateInfo>, String> {
    let state = app.state::<AppState>();
    if automatic && !state.settings.get().general.check_updates_on_startup {
        return Ok(None);
    }
    let update = fetch_update(app).await?;
    let available = update.map(|u| UpdateInfo {
        version: crate::track::clean_text(&u.version),
        notes: u.body.as_deref().map(|b| b.chars().take(4000).collect()).unwrap_or_default(),
    });
    if !automatic || state.settings.get().general.check_updates_on_startup {
        let mut status = state.update.lock().unwrap();
        if !status.installing {
            status.available = available.clone();
            status.error = None;
            publish(app, &status);
        }
    }
    Ok(available)
}

pub async fn install(app: &AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    {
        let mut status = state.update.lock().unwrap();
        if status.installing {
            return Ok(());
        }
        status.installing = true;
        status.error = None;
        publish(app, &status);
    }

    let result = async {
        let update = fetch_update(app).await?.ok_or_else(|| "No updates".to_string())?;
        update.download_and_install(|_, _| {}, || {}).await.map_err(|e| e.to_string())
    }
    .await;

    if let Err(error) = result {
        let mut status = state.update.lock().unwrap();
        status.installing = false;
        status.error = Some(error.clone());
        publish(app, &status);
        return Err(error);
    }
    app.restart();
}

pub fn check_on_startup(app: &AppHandle) {
    if !configured(app) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        match check_inner(&app, true).await {
            Ok(Some(u)) => log::info!("update available: {}", u.version),
            Ok(None) => {}
            Err(e) => log::warn!("update check failed: {e}"),
        }
    });
}
