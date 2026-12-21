use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

pub struct Assets;

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[
            $((concat!("icons/", $name, ".svg"), include_bytes!(concat!("../assets/icons/", $name, ".svg")))),*
        ];
    };
}

icons!(
    "grid",
    "list",
    "library",
    "edit",
    "image",
    "copy",
    "close",
    "home",
    "update",
    "feed",
    "search",
    "bell",
    "play",
    "pause",
    "backward",
    "forward",
    "shuffle",
    "repeat",
    "speaker",
    "queue",
    "heart",
    "heart_fill",
    "lock",
    "grip",
    "download",
    "equalizer",
    "set_dock",
    "link",
    "logo",
    "back",
    "comment",
    "speaker_body",
    "speaker_wave1",
    "speaker_wave2",
    "speaker_wave3",
    "chevron_right",
    "spinner",
    "set_drm",
    "set_blur",
    "user",
    "tracks",
    "sidebar",
    "set_app_icon",
    "set_language",
    "set_tray",
    "set_minimized",
    "set_streamer",
    "set_theme",
    "set_buttons",
    "set_side",
    "set_refresh",
    "set_discord",
    "set_text",
    "set_time",
    "set_pause",
    "set_people",
    "mac_close",
    "mac_min",
    "mac_max",
    "hint",
    "note",
    "more",
    "check",
    "next_up",
    "playlist_add",
    "station",
    "mail",
    "trash",
    "lyrics"
);

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name))
            .collect())
    }
}
