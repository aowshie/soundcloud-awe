mod adblock;
mod commands;
mod discord;
mod media;
mod page;
mod settings;
mod sitecss;
mod state;
mod thumbbar;
mod tray;
mod track;
mod updater;
mod waveform;
mod window;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_window_state::StateFlags;

use crate::settings::{Settings, SettingsStore};
use crate::state::AppState;
use crate::track::Track;

pub(crate) fn on_track(app: &AppHandle, track: Option<Track>) {
    let state = app.state::<AppState>();
    let tray_changed = {
        let mut cur = state.track.lock().unwrap();
        if *cur == track {
            return;
        }
        let changed = match (cur.as_ref(), track.as_ref()) {
            (Some(old), Some(new)) => old.state != new.state || old.title != new.title || old.artist != new.artist,
            _ => true,
        };
        *cur = track.clone();
        changed
    };
    waveform::on_track(app, track.as_ref().and_then(|t| t.waveform.as_deref()));
    state.discord.send(discord::Msg::Track(track.clone()));
    media::update(app, track.as_ref());
    thumbbar::update(app, track.as_ref());
    if tray_changed {
        tray::update(app, track.as_ref());
    }
    let _ = app.emit_to(window::TITLEBAR, "track", &track);
    let _ = app.emit_to(window::SETTINGS, "track", &track);
}

pub(crate) fn on_page_title(app: &AppHandle, raw: &str) {
    let Some(title) = page::short_title(raw) else { return };
    let state = app.state::<AppState>();
    {
        let mut cur = state.page_title.lock().unwrap();
        if *cur == title {
            return;
        }
        *cur = title.clone();
    }
    let _ = app.emit_to(window::TITLEBAR, "page-title", &title);
}

pub(crate) fn update_settings(app: &AppHandle, mut next: Settings) -> std::io::Result<Settings> {
    let state = app.state::<AppState>();
    let current = state.settings.get();
    let streamer = current.general.streamer_mode;
    let streamer_applied = next.general.streamer_mode != streamer && window::set_streamer_mode(app, next.general.streamer_mode);
    if !streamer_applied {
        next.general.streamer_mode = streamer;
    }
    match state.settings.replace(next) {
        Ok((old, new)) => {
            apply_settings(app, &old, &new);
            Ok(new)
        }
        Err(e) => {
            if streamer_applied {
                window::set_streamer_mode(app, streamer);
            }
            Err(e)
        }
    }
}

fn apply_settings(app: &AppHandle, old: &Settings, new: &Settings) {
    let state = app.state::<AppState>();
    let streamer_changed = old.general.streamer_mode != new.general.streamer_mode;
    let lang = new.general.language;
    let lang_changed = old.general.language != lang;
    if old.discord != new.discord {
        state.discord.send(discord::Msg::Settings(new.discord.clone()));
    }
    if lang_changed || streamer_changed {
        tray::refresh(app, new);
    }
    if lang_changed {
        thumbbar::refresh(app);
    }
    if old.app_icon != new.app_icon {
        let result = (|| -> tauri::Result<()> {
            if let Some(win) = app.get_window(window::MAIN) {
                window::set_app_icon(&win, new.app_icon)?;
            }
            if let Some(tray) = app.tray_by_id(tray::TRAY_ID) {
                tray.set_icon(Some(tray::tray_image(new.app_icon)?))?;
            }
            Ok(())
        })();
        if let Err(e) = result {
            log::warn!("could not apply app icon: {e}");
        }
    }
    if lang_changed || old.titlebar != new.titlebar || old.app_icon != new.app_icon {
        let _ = app.emit_to(window::TITLEBAR, "titlebar-config", &commands::titlebar_config(new));
    }
    if old.adblock != new.adblock {
        state.adblock.set_enabled(new.adblock.enabled);
        if new.adblock.enabled {
            state.adblock.start(app);
        }
        page::push_css(app);
    }
}

pub(crate) fn push_settings(app: &AppHandle, s: &Settings) {
    let _ = app.emit_to(window::SETTINGS, "settings", s);
}

pub(crate) fn quit(app: &AppHandle) {
    if app.state::<AppState>().quitting.swap(true, Ordering::SeqCst) {
        return;
    }
    app.exit(0);
}

fn init_logging() {
    struct Logger;
    impl log::Log for Logger {
        fn enabled(&self, m: &log::Metadata) -> bool {
            m.target().starts_with("sc_awe") && m.level() <= log::max_level()
        }
        fn log(&self, r: &log::Record) {
            if self.enabled(r.metadata()) {
                eprintln!("[{}] {}", r.level(), r.args());
            }
        }
        fn flush(&self) {}
    }
    static LOGGER: Logger = Logger;
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(if cfg!(debug_assertions) { log::LevelFilter::Debug } else { log::LevelFilter::Info });
}

pub fn run() {
    init_logging();
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let started = std::time::Instant::now();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| window::show_main(app)))
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(StateFlags::all() & !StateFlags::VISIBLE & !StateFlags::DECORATIONS)
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            page::page_report,
            commands::get_settings,
            commands::save_settings,
            commands::get_track,
            commands::titlebar_state,
            commands::settings_panel,
            commands::discord_preview,
            commands::app_info,
            commands::titlebar_action,
            commands::check_update,
            commands::install_update,
            commands::site_theme,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let settings = SettingsStore::load(&handle);
            let s = settings.get();

            app.manage(AppState {
                discord: discord::spawn(s.discord.clone()),
                adblock: adblock::AdblockState::new(&handle, s.adblock.enabled),
                settings,
                track: Mutex::new(None),
                quitting: AtomicBool::new(false),
                page_title: Mutex::new("SoundCloud".into()),
                waveform: Default::default(),
                update: Default::default(),
            });
            if s.adblock.enabled {
                app.state::<AppState>().adblock.start(&handle);
            }

            window::create_main(&handle, !s.general.start_minimized, s.general.streamer_mode)?;
            tray::init(&handle, &s)?;
            media::init(&handle);
            updater::check_on_startup(&handle);
            #[cfg(debug_assertions)]
            if std::env::var_os("SC_AWE_OPEN_SETTINGS").is_some() {
                window::open_settings(&handle);
            }
            log::info!("startup: ready in {:?}", started.elapsed());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, code, .. } = &event
                && code.is_none()
                && !app.state::<AppState>().quitting.load(Ordering::SeqCst)
            {
                api.prevent_exit();
            }
        });
}
