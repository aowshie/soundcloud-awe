use std::path::PathBuf;
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub general: General,
    pub titlebar: Titlebar,
    pub discord: Discord,
    pub adblock: Adblock,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct General {
    pub language: Lang,
    pub close_to_tray: bool,
    pub start_minimized: bool,
    pub streamer_mode: bool,
    pub check_updates_on_startup: bool,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: Lang::En,
            close_to_tray: true,
            start_minimized: false,
            streamer_mode: false,
            check_updates_on_startup: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    #[default]
    En,
    Ru,
}

impl Lang {
    pub fn pick(self, en: &'static str, ru: &'static str) -> &'static str {
        match self {
            Lang::En => en,
            Lang::Ru => ru,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Titlebar {
    #[serde(alias = "showTrack")]
    pub show_title: bool,
    pub equalizer: bool,
    pub on_pause: PausedView,
    pub window_buttons: WindowButtons,
}

impl Default for Titlebar {
    fn default() -> Self {
        Self { show_title: true, equalizer: true, on_pause: PausedView::Track, window_buttons: WindowButtons::Windows }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PausedView {
    Track,
    Page,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WindowButtons {
    Windows,
    Macos,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Adblock {
    pub enabled: bool,
}

impl Default for Adblock {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TimerMode {
    Elapsed,
    Remaining,
    Off,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PauseMode {
    Hide,
    Show,
    Keep,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StatusText {
    Name,
    State,
    Details,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Discord {
    pub enabled: bool,
    pub app_id: String,
    pub details: String,
    pub state: String,
    pub timer: TimerMode,
    pub on_pause: PauseMode,
    pub status_text: StatusText,
}

impl Default for Discord {
    fn default() -> Self {
        Self {
            enabled: true,
            app_id: String::new(),
            details: "{title}".into(),
            state: "{artist}".into(),
            timer: TimerMode::Remaining,
            on_pause: PauseMode::Hide,
            status_text: StatusText::Details,
        }
    }
}

const MAX_TEMPLATE: usize = 128;

fn clip(s: &mut String, max: usize) {
    if s.len() > max {
        let mut end = max;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
}

impl Settings {
    pub fn sanitize(&mut self) {
        let d = &mut self.discord;
        d.app_id.retain(|c| c.is_ascii_digit());
        clip(&mut d.app_id, 32);
        for s in [&mut d.details, &mut d.state] {
            clip(s, MAX_TEMPLATE);
        }
    }
}

pub struct SettingsStore {
    path: PathBuf,
    current: RwLock<Settings>,
}

impl SettingsStore {
    pub fn load(app: &AppHandle) -> Self {
        let dir = app.path().app_config_dir().unwrap_or_else(|_| PathBuf::from("."));
        let path = dir.join("settings.json");
        let mut settings = match std::fs::read(&path) {
            Ok(b) => match serde_json::from_slice::<Settings>(&b) {
                Ok(s) => Some(s),
                Err(e) => {
                    log::warn!("settings.json is invalid ({e}), using defaults");
                    None
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => {
                log::warn!("could not read settings.json ({e}), using defaults");
                None
            }
        }
        .unwrap_or_default();
        settings.sanitize();
        Self { path, current: RwLock::new(settings) }
    }

    pub fn get(&self) -> Settings {
        self.current.read().unwrap().clone()
    }

    pub fn replace(&self, mut new: Settings) -> std::io::Result<(Settings, Settings)> {
        new.sanitize();
        let mut current = self.current.write().unwrap();
        if *current == new {
            return Ok((current.clone(), new));
        }
        self.save(&new)?;
        let old = std::mem::replace(&mut *current, new.clone());
        Ok((old, new))
    }

    fn save(&self, s: &Settings) -> std::io::Result<()> {
        let tmp = self.path.with_extension("json.tmp");
        let data = serde_json::to_vec_pretty(s).map_err(std::io::Error::other)?;
        if let Some(dir) = self.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn failed_save_keeps_current_settings_and_can_be_retried() {
        let dir = std::env::temp_dir().join(format!("sc-awe-settings-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.json");
        let original = Settings::default();
        let store = SettingsStore { path: path.clone(), current: RwLock::new(original.clone()) };
        let mut updated = original.clone();
        updated.general.language = Lang::Ru;

        fs::create_dir(&path).unwrap();
        assert!(store.replace(updated.clone()).is_err());
        assert_eq!(store.get(), original);

        fs::remove_dir(&path).unwrap();
        assert_eq!(store.replace(updated.clone()).unwrap(), (original.clone(), updated.clone()));
        assert_eq!(store.get(), updated);
        assert_eq!(store.replace(original.clone()).unwrap(), (updated, original.clone()));
        assert_eq!(serde_json::from_slice::<Settings>(&fs::read(&path).unwrap()).unwrap(), original);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
