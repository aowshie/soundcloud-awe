use tauri::AppHandle;

use crate::track::Track;

#[cfg(target_os = "linux")]
mod imp {
    use std::sync::Mutex;
    use std::time::Duration;

    use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};
    use tauri::{AppHandle, Manager};

    use crate::page::{Control, control};
    use crate::track::{PlayState, Track};

    pub struct Media(Mutex<Option<MediaControls>>);

    pub fn init(app: &AppHandle) -> Media {
        let cfg = PlatformConfig { display_name: "SoundCloud", dbus_name: "soundcloud_awe", hwnd: None };
        let controls = match MediaControls::new(cfg) {
            Ok(mut c) => {
                let app = app.clone();
                let res = c.attach(move |ev| {
                    let cmd = match ev {
                        MediaControlEvent::Play => Control::Play,
                        MediaControlEvent::Pause => Control::Pause,
                        MediaControlEvent::Toggle => Control::Toggle,
                        MediaControlEvent::Next => Control::Next,
                        MediaControlEvent::Previous => Control::Prev,
                        MediaControlEvent::Raise => {
                            crate::window::show_main(&app);
                            return;
                        }
                        _ => return,
                    };
                    control(&app, cmd);
                });
                if let Err(e) = res {
                    log::warn!("mpris: attach failed: {e:?}");
                    None
                } else {
                    Some(c)
                }
            }
            Err(e) => {
                log::warn!("mpris: unavailable: {e:?}");
                None
            }
        };
        Media(Mutex::new(controls))
    }

    pub fn update(app: &AppHandle, track: Option<&Track>) {
        let state = app.state::<Media>();
        let mut guard = state.0.lock().unwrap();
        let Some(c) = guard.as_mut() else { return };
        match track {
            None => {
                let _ = c.set_playback(MediaPlayback::Stopped);
            }
            Some(t) => {
                let _ = c.set_metadata(MediaMetadata {
                    title: Some(&t.title),
                    artist: Some(&t.artist),
                    album: (!t.album.is_empty()).then_some(t.album.as_str()),
                    cover_url: t.artwork.as_deref(),
                    duration: t.duration.map(Duration::from_secs_f64),
                });
                let progress = t.position.map(|p| MediaPosition(Duration::from_secs_f64(p)));
                let _ = c.set_playback(match t.state {
                    PlayState::Playing => MediaPlayback::Playing { progress },
                    PlayState::Paused => MediaPlayback::Paused { progress },
                });
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub fn init(app: &AppHandle) {
    use tauri::Manager;
    app.manage(imp::init(app));
}

#[cfg(not(target_os = "linux"))]
pub fn init(_app: &AppHandle) {}

#[cfg(target_os = "linux")]
pub fn update(app: &AppHandle, track: Option<&Track>) {
    imp::update(app, track);
}

#[cfg(not(target_os = "linux"))]
pub fn update(_app: &AppHandle, _track: Option<&Track>) {}
