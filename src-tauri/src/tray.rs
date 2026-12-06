use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::settings::{AppIcon, Settings};
use crate::state::AppState;
use crate::track::{PlayState, Track};

pub const TRAY_ID: &str = "main";

#[cfg(windows)]
pub fn tray_image(icon: AppIcon) -> tauri::Result<tauri::image::Image<'static>> {
    use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::w;

    let dpi = unsafe {
        FindWindowW(w!("Shell_TrayWnd"), None).ok()
            .map(|hwnd| GetDpiForWindow(hwnd))
            .filter(|dpi| *dpi > 0)
            .unwrap_or_else(|| GetDpiForSystem())
    };
    icon.small_windows_image(dpi)
}

#[cfg(not(windows))]
pub fn tray_image(icon: AppIcon) -> tauri::Result<tauri::image::Image<'static>> {
    icon.image()
}

#[cfg(all(test, windows))]
#[test]
fn tray_icons_are_resampled_with_smooth_edges() {
    for icon in [AppIcon::One, AppIcon::Two, AppIcon::Three, AppIcon::Four] {
        let image = tray_image(icon).unwrap();
        assert!((1..256).contains(&image.width()));
        assert!(image.rgba().as_chunks::<4>().0.iter().any(|p| (1..255).contains(&p[3])));
    }
}

fn build_menu(app: &AppHandle, s: &Settings) -> tauri::Result<Menu<Wry>> {
    let l = s.general.language;
    let item = |id: &str, en: &'static str, ru: &'static str| MenuItem::with_id(app, id, l.pick(en, ru), true, None::<&str>);
    Menu::with_items(
        app,
        &[
            &item("settings", "Settings", "Настройки")?,
            &CheckMenuItem::with_id(
                app,
                "streamer",
                l.pick("Streamer mode", "Режим стримера"),
                true,
                s.general.streamer_mode,
                None::<&str>,
            )?,
            &PredefinedMenuItem::separator(app)?,
            &item("quit", "Quit", "Выход")?,
        ],
    )
}

pub fn refresh(app: &AppHandle, s: &Settings) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id(TRAY_ID), build_menu(app, s)) {
        let _ = tray.set_menu(Some(menu));
    }
}

fn toggle_streamer_mode(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mut next = state.settings.get();
    next.general.streamer_mode = !next.general.streamer_mode;
    match crate::update_settings(app, next) {
        Ok(new) => crate::push_settings(app, &new),
        Err(e) => log::warn!("settings: {e}"),
    }
    refresh(app, &state.settings.get());
}

pub fn init(app: &AppHandle, s: &Settings) -> tauri::Result<()> {
    let menu = build_menu(app, s)?;
    let builder = TrayIconBuilder::with_id(TRAY_ID)
        .icon(tray_image(s.app_icon)?)
        .tooltip("SoundCloud")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id().as_ref() {
            "settings" => crate::window::open_settings(app),
            "streamer" => toggle_streamer_mode(app),
            "quit" => crate::quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, ev| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = ev {
                crate::window::toggle_main(tray.app_handle());
            }
        });
    builder.build(app)?;
    Ok(())
}

pub fn update(app: &AppHandle, track: Option<&Track>) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else { return };
    let tip = match track {
        Some(t) => {
            let icon = if t.state == PlayState::Playing { "▶" } else { "⏸" };
            let mut tip = format!("{icon} {} — {}", t.title, t.artist);
            let mut units = 0;
            let end = tip.char_indices().find_map(|(i, c)| {
                units += c.len_utf16();
                (units > 127).then_some(i)
            });
            if let Some(end) = end {
                tip.truncate(end);
            }
            tip
        }
        None => "SoundCloud".to_string(),
    };
    let _ = tray.set_tooltip(Some(tip));
}
