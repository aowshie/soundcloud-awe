use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Webview};

use crate::state::AppState;
use crate::track::{Track, clean_text};

pub const SC_LABEL: &str = "sc";
const MAX_REPORT_BYTES: usize = 16 * 1024;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportKind {
    Hello,
    Track,
    Log,
    Theme,
}

#[derive(Debug, Serialize)]
pub struct PageConfig {
    css: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SiteTheme {
    Light,
    Dark,
    Automatic,
}

impl SiteTheme {
    fn as_str(self) -> &'static str {
        match self {
            SiteTheme::Light => "light",
            SiteTheme::Dark => "dark",
            SiteTheme::Automatic => "automatic",
        }
    }
}

#[derive(Deserialize)]
struct ThemeMsg {
    light: bool,
    #[serde(default)]
    mode: Option<SiteTheme>,
}

#[derive(Deserialize)]
struct LogMsg {
    level: Option<String>,
    msg: Option<String>,
}

fn is_soundcloud(webview: &Webview) -> bool {
    webview.label() == SC_LABEL
        && webview
            .url()
            .is_ok_and(|u| u.scheme() == "https" && u.host_str() == Some("soundcloud.com"))
}

#[tauri::command]
pub fn page_report(
    app: AppHandle,
    webview: Webview,
    kind: ReportKind,
    data: String,
) -> Result<Option<PageConfig>, String> {
    if !is_soundcloud(&webview) {
        return Err("forbidden".into());
    }
    if data.len() > MAX_REPORT_BYTES {
        return Err("payload too large".into());
    }
    match kind {
        ReportKind::Hello => Ok(Some(PageConfig { css: page_css(&app) })),
        ReportKind::Track => {
            let track = Track::parse(&data)?;
            crate::on_track(&app, track);
            Ok(None)
        }
        ReportKind::Theme => {
            let msg: ThemeMsg = serde_json::from_str(&data).map_err(|_| "bad theme".to_string())?;
            crate::window::set_site_theme(&app, msg.light, msg.mode);
            Ok(None)
        }
        ReportKind::Log => {
            if let Ok(m) = serde_json::from_str::<LogMsg>(&data) {
                let msg = clean_text(m.msg.as_deref().unwrap_or_default());
                match m.level.as_deref() {
                    Some("warn") => log::warn!("page: {msg}"),
                    _ => log::info!("page: {msg}"),
                }
            }
            Ok(None)
        }
    }
}

pub fn page_css(app: &AppHandle) -> String {
    let state = app.state::<AppState>();
    let mut css = crate::sitecss::css();
    css.push_str(&state.adblock.cosmetic_css());
    css
}

fn sc_webview(app: &AppHandle) -> Option<Webview> {
    app.get_webview(SC_LABEL)
}

pub fn push_css(app: &AppHandle) {
    if let Some(w) = sc_webview(app) {
        let css = serde_json::to_string(&page_css(app)).unwrap_or_else(|_| "\"\"".into());
        let _ = w.eval(format!("window.__scDesktop && window.__scDesktop.setCss({css})"));
    }
}

#[derive(Clone, Copy)]
pub enum Control {
    #[cfg(any(target_os = "linux", windows))]
    Toggle,
    #[cfg(target_os = "linux")]
    Play,
    #[cfg(target_os = "linux")]
    Pause,
    #[cfg(any(target_os = "linux", windows))]
    Next,
    #[cfg(any(target_os = "linux", windows))]
    Prev,
    Back,
    Forward,
    OpenTrack,
}

impl Control {
    fn as_str(self) -> &'static str {
        match self {
            #[cfg(any(target_os = "linux", windows))]
            Control::Toggle => "toggle",
            #[cfg(target_os = "linux")]
            Control::Play => "play",
            #[cfg(target_os = "linux")]
            Control::Pause => "pause",
            #[cfg(any(target_os = "linux", windows))]
            Control::Next => "next",
            #[cfg(any(target_os = "linux", windows))]
            Control::Prev => "prev",
            Control::Back => "back",
            Control::Forward => "forward",
            Control::OpenTrack => "openTrack",
        }
    }
}

pub fn control(app: &AppHandle, cmd: Control) {
    if let Some(w) = sc_webview(app) {
        let _ = w.eval(format!("window.__scDesktop && window.__scDesktop.control('{}')", cmd.as_str()));
    }
}

pub fn set_theme(app: &AppHandle, mode: SiteTheme) {
    if let Some(w) = sc_webview(app) {
        let _ = w.eval(format!("window.__scDesktop && window.__scDesktop.setTheme('{}')", mode.as_str()));
    }
}

pub fn sync_theme(app: &AppHandle) {
    if let Some(w) = sc_webview(app) {
        let _ = w.eval("window.__scDesktop && window.__scDesktop.syncTheme()");
    }
}

pub fn open_track(app: &AppHandle) {
    control(app, Control::OpenTrack);
}

pub fn short_title(title: &str) -> Option<String> {
    let t = clean_text(title);
    if t.starts_with('▶') || !t.to_ascii_lowercase().contains("soundcloud") {
        return None;
    }
    let t = t.split(" | ").next().unwrap_or_default();
    let t = t.strip_prefix("Stream ").unwrap_or(t);
    let lower = t.to_ascii_lowercase();
    let t = match lower.rfind(" on soundcloud") {
        Some(i) if i + " on soundcloud".len() == lower.len() => &t[..i],
        _ => t,
    }
    .trim();
    let lower = t.to_ascii_lowercase();
    if t.is_empty()
        || lower == "soundcloud"
        || lower.starts_with("soundcloud - ")
        || lower.starts_with("soundcloud – ")
        || lower.starts_with("discover the top streamed")
        || lower == "and listen to music online for free with soundcloud"
    {
        return Some("SoundCloud".into());
    }
    Some(t.chars().take(80).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn titles() {
        let t = |s: &str| super::short_title(s);
        assert_eq!(t("Stream aowshie music | Listen to songs, albums, playlists for free on SoundCloud").as_deref(), Some("aowshie music"));
        assert_eq!(t("SoundCloud").as_deref(), Some("SoundCloud"));
        assert_eq!(t("SoundCloud - Hear the world’s sounds").as_deref(), Some("SoundCloud"));
        assert_eq!(t("Stream and listen to music online for free with SoundCloud").as_deref(), Some("SoundCloud"));
        assert_eq!(t("Feed on SoundCloud").as_deref(), Some("Feed"));
        assert_eq!(t("Discover the top streamed music and songs online on Soundcloud").as_deref(), Some("SoundCloud"));
        assert_eq!(t("Likes on Soundcloud").as_deref(), Some("Likes"));
        assert_eq!(t("▶ Midnight by Someone"), None);
        assert_eq!(t("▶ Midnight by SoundCloud"), None);
        assert_eq!(t("Midnight by Someone"), None);
    }
}
