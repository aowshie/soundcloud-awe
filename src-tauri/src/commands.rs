use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State, Webview};

use crate::discord::{Preview, build_preview};
use crate::page::{self, Control};
use crate::settings::{Discord, Lang, Settings};
use crate::state::AppState;
use crate::track::Track;
use crate::updater::UpdateStatus;
use crate::waveform::Waveform;
use crate::window::{SETTINGS, TITLEBAR};

fn require(webview: &Webview, labels: &[&str]) -> Result<(), String> {
    if labels.contains(&webview.label()) { Ok(()) } else { Err("forbidden".into()) }
}

#[tauri::command]
pub fn get_settings(webview: Webview, state: State<AppState>) -> Result<Settings, String> {
    require(&webview, &[SETTINGS])?;
    Ok(state.settings.get())
}

#[tauri::command]
pub fn save_settings(app: AppHandle, webview: Webview, settings: Settings) -> Result<Settings, String> {
    require(&webview, &[SETTINGS])?;
    crate::update_settings(&app, settings).map_err(|e| format!("failed to save: {e}"))
}

#[tauri::command]
pub fn get_track(webview: Webview, state: State<AppState>) -> Result<Option<Track>, String> {
    require(&webview, &[SETTINGS])?;
    Ok(state.track.lock().unwrap().clone())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitlebarState {
    track: Option<Track>,
    page: String,
    config: TitlebarConfig,
    waveform: Option<Waveform>,
    settings_open: bool,
    light: bool,
    update: UpdateStatus,
    #[cfg(debug_assertions)]
    preview_update: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitlebarConfig {
    app_icon: crate::settings::AppIcon,
    language: Lang,
    #[serde(flatten)]
    titlebar: crate::settings::Titlebar,
}

pub fn titlebar_config(s: &Settings) -> TitlebarConfig {
    TitlebarConfig { app_icon: s.app_icon, language: s.general.language, titlebar: s.titlebar.clone() }
}

#[tauri::command]
pub fn titlebar_state(webview: Webview, state: State<AppState>) -> Result<TitlebarState, String> {
    require(&webview, &[TITLEBAR])?;
    Ok(TitlebarState {
        track: state.track.lock().unwrap().clone(),
        page: state.page_title.lock().unwrap().clone(),
        config: titlebar_config(&state.settings.get()),
        waveform: state.waveform.current.lock().unwrap().clone(),
        settings_open: crate::window::settings_open(),
        light: crate::window::site_light(),
        update: state.update.lock().unwrap().clone(),
        #[cfg(debug_assertions)]
        preview_update: std::env::var_os("SC_DESKTOP_PREVIEW_UPDATE").is_some(),
    })
}

#[tauri::command]
pub fn discord_preview(webview: Webview, state: State<AppState>, cfg: Discord) -> Result<Preview, String> {
    require(&webview, &[SETTINGS])?;
    let mut s = Settings { discord: cfg, ..Settings::default() };
    s.sanitize();
    let track = state.track.lock().unwrap().clone();
    Ok(build_preview(&s.discord, track.as_ref()))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    version: String,
    blocked: u64,
    update_configured: bool,
    light: bool,
    theme_mode: Option<page::SiteTheme>,
    update: UpdateStatus,
}

#[tauri::command]
pub fn app_info(app: AppHandle, webview: Webview, state: State<AppState>) -> Result<AppInfo, String> {
    require(&webview, &[SETTINGS])?;
    page::sync_theme(&app);
    Ok(AppInfo {
        version: app.package_info().version.to_string(),
        blocked: state.adblock.blocked(),
        update_configured: crate::updater::configured(&app),
        light: crate::window::site_light(),
        theme_mode: crate::window::site_mode(),
        update: state.update.lock().unwrap().clone(),
    })
}

#[tauri::command]
pub fn site_theme(app: AppHandle, webview: Webview, mode: page::SiteTheme) -> Result<(), String> {
    require(&webview, &[SETTINGS])?;
    page::set_theme(&app, mode);
    Ok(())
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum TitlebarAction {
    Back,
    Forward,
    Settings,
    OpenTrack,
    Focus,
    Prewarm,
}

#[tauri::command]
pub fn titlebar_action(app: AppHandle, webview: Webview, action: TitlebarAction) -> Result<(), String> {
    require(&webview, &[TITLEBAR])?;
    match action {
        TitlebarAction::Back => page::control(&app, Control::Back),
        TitlebarAction::Forward => page::control(&app, Control::Forward),
        TitlebarAction::Settings => crate::window::toggle_settings(&app),
        TitlebarAction::OpenTrack => page::open_track(&app),
        TitlebarAction::Focus => {}
        TitlebarAction::Prewarm => {
            crate::window::prewarm_settings(&app);
            return Ok(());
        }
    }
    crate::window::focus_later(&app, false);
    Ok(())
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum PanelAction {
    Ready,
    Close,
}

#[tauri::command]
pub fn settings_panel(app: AppHandle, webview: Webview, action: PanelAction) -> Result<(), String> {
    require(&webview, &[SETTINGS])?;
    match action {
        PanelAction::Ready => crate::window::settings_ready(&app),
        PanelAction::Close => crate::window::close_settings(&app),
    }
    Ok(())
}

#[tauri::command]
pub async fn check_update(app: AppHandle, webview: Webview) -> Result<Option<crate::updater::UpdateInfo>, String> {
    require(&webview, &[SETTINGS])?;
    crate::updater::check(&app).await
}

#[tauri::command]
pub async fn install_update(app: AppHandle, webview: Webview) -> Result<(), String> {
    require(&webview, &[SETTINGS, TITLEBAR])?;
    let result = crate::updater::install(&app).await;
    if result.is_err() && webview.label() == TITLEBAR {
        crate::window::open_settings(&app);
    }
    result
}
