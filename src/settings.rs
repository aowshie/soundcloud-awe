use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

static RUSSIAN: AtomicBool = AtomicBool::new(false);

pub fn russian() -> bool {
    RUSSIAN.load(Ordering::Relaxed)
}

pub fn apply(settings: &Settings) {
    RUSSIAN.store(settings.general.language == Lang::Ru, Ordering::Relaxed);
    crate::theme::set_light(settings.theme == Theme::Light);
}

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    En,
    Ru,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Buttons {
    #[default]
    Windows,
    Macos,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AppIcon {
    #[serde(rename = "1")]
    One,
    #[serde(rename = "2")]
    Two,
    #[default]
    #[serde(rename = "3")]
    Three,
    #[serde(rename = "4")]
    Four,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct General {
    pub language: Lang,
    pub close_to_tray: bool,
    pub start_minimized: bool,
    pub streamer_mode: bool,
    pub check_updates_on_startup: bool,
    pub support_drm: bool,
    pub blur: bool,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: Lang::En,
            close_to_tray: true,
            start_minimized: false,
            streamer_mode: false,
            check_updates_on_startup: true,
            support_drm: true,
            blur: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    #[cfg_attr(target_os = "macos", default)]
    Left,
    #[cfg_attr(not(target_os = "macos"), default)]
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SearchPlace {
    #[default]
    Center,
    Right,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Titlebar {
    pub window_buttons: Buttons,
    pub buttons_side: Side,
    pub show_logo: bool,
    pub show_feed: bool,
    pub show_likes: bool,
    pub show_library: bool,
    pub search: SearchPlace,
}

impl Default for Titlebar {
    fn default() -> Self {
        Self {
            window_buttons: Buttons::default(),
            buttons_side: Side::default(),
            show_logo: true,
            show_feed: true,
            show_likes: true,
            show_library: true,
            search: SearchPlace::default(),
        }
    }
}

pub const CONTENT_WIDTH: u32 = 1240;
pub const CONTENT_MIN: u32 = 1240;
pub const CONTENT_MAX: u32 = 3840;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Content {
    Limited,
    #[default]
    #[serde(other)]
    Full,
}

impl Settings {
    pub fn content_limit(&self) -> Option<f32> {
        (self.content == Content::Limited).then(|| {
            self.content_width
                .unwrap_or(CONTENT_WIDTH)
                .clamp(CONTENT_MIN, CONTENT_MAX) as f32
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Dock {
    Normal,
    #[default]
    #[serde(other)]
    Wide,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Timer {
    #[default]
    Remaining,
    Elapsed,
    Off,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum OnPause {
    #[default]
    Hide,
    Show,
    Keep,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum StatusText {
    Name,
    State,
    #[default]
    Details,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Discord {
    pub enabled: bool,
    pub app_id: String,
    pub details: String,
    pub state: String,
    pub timer: Timer,
    pub on_pause: OnPause,
    pub status_text: StatusText,
}

impl Default for Discord {
    fn default() -> Self {
        Self {
            enabled: true,
            app_id: String::new(),
            details: "{title}".into(),
            state: "{artist}".into(),
            timer: Timer::Remaining,
            on_pause: OnPause::Hide,
            status_text: StatusText::Details,
        }
    }
}

pub const TEMPLATE_MAX: usize = 128;

#[derive(Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub app_icon: AppIcon,
    pub theme: Theme,
    pub general: General,
    pub titlebar: Titlebar,
    pub dock: Dock,
    pub content: Content,
    pub content_width: Option<u32>,
    pub content_bar: bool,
    pub volume_vertical: bool,
    pub discord: Discord,
    pub volume: Option<f32>,
    pub zoom: Option<f32>,
}

const LIMIT: u64 = 256 * 1024;

fn path() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support");
    #[cfg(not(target_os = "macos"))]
    let base = PathBuf::from(std::env::var_os("APPDATA")?);
    Some(base.join("dev.scawe.desktop").join("settings.json"))
}

pub fn load() -> Settings {
    path()
        .filter(|path| std::fs::metadata(path).is_ok_and(|meta| meta.len() <= LIMIT))
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default()
}

static PENDING: std::sync::Mutex<Option<Settings>> = std::sync::Mutex::new(None);
static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn save_latest(settings: Settings) {
    if let Ok(mut pending) = PENDING.lock() {
        *pending = Some(settings);
    }
    let Ok(_writing) = WRITING.lock() else {
        return;
    };
    let latest = PENDING.lock().ok().and_then(|mut pending| pending.take());
    if let Some(latest) = latest {
        save(&latest);
    }
}

pub fn save(settings: &Settings) {
    let Some(path) = path() else {
        return;
    };
    let mut value = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    let Ok(serde_json::Value::Object(ours)) = serde_json::to_value(settings) else {
        return;
    };
    for (key, field) in ours {
        match (value.get_mut(&key), field) {
            (Some(serde_json::Value::Object(old)), serde_json::Value::Object(new)) => {
                old.extend(new);
            }
            (_, field) => {
                value[&key] = field;
            }
        }
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(&value) {
        let _ = std::fs::write(path, text);
    }
}
