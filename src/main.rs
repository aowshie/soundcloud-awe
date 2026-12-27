#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod assets;
mod audio;
mod discord;
mod eq;
mod http;
mod i18n;
mod lottie;
mod lyrics;
mod media;
mod native;
mod proxy;
mod settings;
mod storage;
mod taskbar;
mod theme;
mod thumb;
mod token;
mod tray;
mod ui;
mod update;
mod web;
mod widget;

use gpui::{
    App, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowOptions,
    prelude::*, px, size,
};

fn main() {
    native::application()
        .with_assets(assets::Assets)
        .run(|cx: &mut App| {
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("SoundCloud".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_min_size: Some(size(px(900.), px(560.))),
                window_background: WindowBackgroundAppearance::Opaque,
                app_id: Some("soundcloud".into()),
                app_owns_titlebar_drag: true,
                ..Default::default()
            };
            ui::bind_keys(cx);
            native::init(cx);
            cx.open_window(options, |window, cx| {
                // The top bar draws the window buttons.
                #[cfg(target_os = "macos")]
                window.set_native_titlebar_visibility(false);
                cx.new(|cx| ui::Root::new(window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
