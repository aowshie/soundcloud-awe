use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

static RUSSIAN: AtomicBool = AtomicBool::new(false);

pub fn russian() -> bool {
    RUSSIAN.load(Ordering::Relaxed)
}

pub fn apply(settings: &Settings) {
    RUSSIAN.store(settings.general.language == Lang::Ru, Ordering::Relaxed);
    crate::theme::set_light(settings.theme == Theme::Light);
    crate::eq::set(settings.equalizer.active());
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

impl Titlebar {
    /// macOS always gets its own buttons: the Windows ones need Win32 hit-testing and glyphs.
    pub fn mac_buttons(&self) -> bool {
        cfg!(target_os = "macos") || self.window_buttons == Buttons::Macos
    }
}

/// Which of the dock's optional buttons are shown.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DockButtons {
    pub shuffle: bool,
    pub repeat: bool,
    pub volume: bool,
    pub more: bool,
    pub link: bool,
    pub equalizer: bool,
    pub lyrics: bool,
    pub queue: bool,
    pub like: bool,
}

impl Default for DockButtons {
    fn default() -> Self {
        Self {
            shuffle: true,
            repeat: true,
            volume: true,
            more: true,
            link: true,
            equalizer: true,
            lyrics: true,
            queue: true,
            like: true,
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
    /// Shows the line being sung in the member list while synced lyrics play.
    pub lyrics: bool,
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
            lyrics: false,
        }
    }
}

pub const TEMPLATE_MAX: usize = 128;

/// The equalizer: on or off, and the bands, named after a preset unless edited by hand.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Equalizer {
    pub on: bool,
    /// A preset's name, or empty for the user's own curve.
    pub preset: String,
    pub gains: [f32; crate::eq::BANDS],
    /// The preset whose character (band limits, crunch) plays: kept when the curve is then
    /// edited by hand, so "Radio" stays radio.
    pub effect: String,
}

impl Default for Equalizer {
    fn default() -> Self {
        Self {
            on: false,
            preset: "Flat".into(),
            gains: [0.; crate::eq::BANDS],
            effect: String::new(),
        }
    }
}

impl Equalizer {
    pub fn active(&self) -> Option<([f32; crate::eq::BANDS], crate::eq::Character)> {
        self.on.then(|| (self.gains, self.character()))
    }

    pub fn character(&self) -> crate::eq::Character {
        crate::eq::character(&self.effect)
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub app_icon: AppIcon,
    pub theme: Theme,
    pub general: General,
    pub titlebar: Titlebar,
    pub dock: Dock,
    pub dock_buttons: DockButtons,
    pub content: Content,
    pub content_width: Option<u32>,
    pub content_bar: bool,
    pub volume_vertical: bool,
    pub discord: Discord,
    pub volume: Option<f32>,
    pub zoom: Option<f32>,
    pub equalizer: Equalizer,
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

static WRITING: std::sync::Mutex<u64> = std::sync::Mutex::new(0);
pub fn save_latest(settings: Settings) -> impl std::future::Future<Output = ()> + Send {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let revision = NEXT.fetch_add(1, Ordering::Relaxed);
    async move {
        let Ok(mut saved) = WRITING.lock() else {
            return;
        };
        if *saved >= revision {
            return;
        }
        *saved = revision;
        let result = path()
            .ok_or_else(|| std::io::Error::other("Missing settings path"))
            .and_then(|path| save(&path, &settings));
        drop(saved);
        if result.is_err() {
            crate::native::warn(
                "Could not save settings.",
                "Не удалось сохранить настройки.",
            );
        }
    }
}

fn save(path: &std::path::Path, settings: &Settings) -> std::io::Result<()> {
    let data = match std::fs::read(path) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let mut value = data
        .as_deref()
        .map(serde_json::from_slice::<serde_json::Value>)
        .transpose()?
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    let serde_json::Value::Object(ours) = serde_json::to_value(settings)? else {
        return Err(std::io::Error::other("Invalid settings"));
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
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&value)?)?;
    std::fs::rename(tmp, path)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replace_preserves_unknown_fields() {
        let path = std::env::temp_dir().join(format!("scawe-settings-{}.json", std::process::id()));
        std::fs::write(&path, br#"{"general":{"future":1}}"#).unwrap();
        save(&path, &Settings::default()).unwrap();
        let value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["general"]["future"], 1);
        std::fs::remove_file(path).unwrap();
    }
}
