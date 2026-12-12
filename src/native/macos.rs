//! AppKit counterparts of the Win32 window helpers, plus the menu bar and Dock behavior a
//! macOS app is expected to have. The handle is the window's content `NSView`, which lives as
//! long as the GPUI window. Every call except `warn` runs on the main thread, as GPUI's UI code
//! does.

use std::cell::OnceCell;

use dispatch2::DispatchQueue;
use gpui::{App, AsyncApp, KeyBinding, Menu, MenuItem, PromptLevel, actions};
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker, msg_send};
use objc2_app_kit::{
    NSApplication, NSImage, NSRequestUserAttentionType, NSView, NSWindow, NSWindowSharingType,
};
use objc2_foundation::NSData;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use super::rgba;
use crate::settings::AppIcon;

/// How messages to the user name the operating system.
pub const OS_NAME: &str = "macOS";

thread_local! {
    /// Lets `warn` reach GPUI from the main dispatch queue. Set by `init`.
    static GPUI: OnceCell<AsyncApp> = const { OnceCell::new() };
}

pub fn hwnd(window: &gpui::Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr() as isize),
        _ => None,
    }
}

fn window(view: isize) -> Option<Retained<NSWindow>> {
    MainThreadMarker::new()?;
    let view = unsafe { (view as *const NSView).as_ref()? };
    view.window()
}

fn app() -> Option<Retained<NSApplication>> {
    MainThreadMarker::new().map(NSApplication::sharedApplication)
}

/// Asks the delegate first, as the close button does, so that close-to-tray can veto it.
/// `performClose:` would do the same but beeps whenever the close is vetoed.
pub fn close(view: isize) {
    let Some(window) = window(view) else {
        return;
    };
    let allowed = match window.delegate() {
        Some(delegate) => unsafe { msg_send![&*delegate, windowShouldClose: &*window] },
        None => true,
    };
    if allowed {
        window.close();
    }
}

pub fn minimize(view: isize) {
    if let Some(window) = window(view) {
        window.miniaturize(None);
    }
}

pub fn toggle_maximize(view: isize) {
    if let Some(window) = window(view) {
        window.zoom(None);
    }
}

pub fn visible(view: isize) -> bool {
    window(view).is_some_and(|window| window.isVisible() && !window.isMiniaturized())
}

pub fn hide(view: isize) {
    if let Some(window) = window(view) {
        window.orderOut(None);
    }
}

pub fn show(view: isize) {
    let Some(window) = window(view) else {
        return;
    };
    if window.isMiniaturized() {
        window.deminiaturize(None);
    }
    window.makeKeyAndOrderFront(None);
    if let Some(app) = app() {
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

/// Reports whether AppKit applied the change. A missing window counts as a failure, so the
/// streamer mode toggle rolls back instead of showing protection the window doesn't have.
pub fn protect(view: isize, on: bool) -> bool {
    let Some(window) = window(view) else {
        return false;
    };
    let sharing = if on {
        NSWindowSharingType::None
    } else {
        NSWindowSharingType::ReadOnly
    };
    window.setSharingType(sharing);
    window.sharingType() == sharing
}

/// Shows the warning through GPUI's prompt, which macOS presents as a sheet on the app's window,
/// bringing the window back if it was minimized or closed to the tray. The sheet shows even while
/// the app is in the background, where the Dock icon bounces once to point at it. Some callers
/// run on background threads, so it opens afterwards on the main thread.
pub fn warn(en: &str, ru: &str) {
    let text = String::from(if crate::settings::russian() { ru } else { en });
    DispatchQueue::main().exec_async(move || {
        GPUI.with(|gpui| {
            let Some(cx) = gpui.get() else {
                return;
            };
            cx.update(|cx| {
                let window = cx.active_window().or_else(|| cx.windows().first().copied());
                if let Some(window) = window {
                    let _ = window.update(cx, |_, window, cx| {
                        window.prompt(PromptLevel::Warning, &text, None, &["OK"], cx)
                    });
                }
            });
        });
        if let Some(app) = app() {
            app.requestUserAttention(NSRequestUserAttentionType::InformationalRequest);
        }
    });
}

/// macOS has no per-window icon, so the choice shows in the Dock instead.
pub fn set_icon(_view: isize, icon: AppIcon) {
    let Some(app) = app() else {
        return;
    };
    let Some(png) = dock_icon(icon) else {
        return;
    };
    let data = NSData::with_bytes(&png);
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        unsafe { app.setApplicationIconImage(Some(&image)) };
    }
}

/// Dock icons follow Apple's grid: the shape fills 824 of 1024 points, centered, with the rest
/// left transparent. The app icons fill their whole square, so they get that margin here.
fn dock_icon(icon: AppIcon) -> Option<Vec<u8>> {
    const CANVAS: u32 = 512;
    const BODY: u32 = CANVAS * 824 / 1024;
    let (pixels, width, height) = rgba(icon, BODY)?;
    let body = image::RgbaImage::from_raw(width, height, pixels)?;
    let mut canvas = image::RgbaImage::new(CANVAS, CANVAS);
    let margin = i64::from((CANVAS - BODY) / 2);
    image::imageops::overlay(&mut canvas, &body, margin, margin);
    let mut png = std::io::Cursor::new(Vec::new());
    canvas.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

actions!(app, [Hide, Quit, Minimize, CloseWindow]);

/// Brings back a window closed to the tray when the Dock icon is clicked.
pub fn application() -> gpui::Application {
    let app = gpui_platform::application();
    app.on_reopen(|cx| {
        for window in cx.windows() {
            let _ = window.update(cx, |_, window, _| hwnd(window).map(show));
        }
    });
    app
}

/// The menu bar and its shortcuts, which macOS apps are expected to have.
pub fn init(cx: &mut App) {
    GPUI.with(|gpui| {
        let _ = gpui.set(cx.to_async());
    });
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Minimize, cx| with_active(cx, minimize));
    cx.on_action(|_: &CloseWindow, cx| with_active(cx, close));
    cx.bind_keys([
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
    ]);
    cx.set_menus([
        Menu::new("SoundCloud").items([
            MenuItem::action("Hide SoundCloud", Hide),
            MenuItem::separator(),
            MenuItem::action("Quit SoundCloud", Quit),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Close Window", CloseWindow),
        ]),
    ]);
}

fn with_active(cx: &mut App, work: fn(isize)) {
    let view = cx
        .active_window()
        .and_then(|window| window.update(cx, |_, window, _| hwnd(window)).ok())
        .flatten();
    if let Some(view) = view {
        work(view);
    }
}
