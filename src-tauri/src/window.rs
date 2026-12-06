use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use tauri::webview::{NewWindowResponse, WebviewBuilder};
use tauri::window::{Color, WindowBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Rect, WebviewUrl, Window, WindowEvent};
use url::Url;

use crate::page::{SC_LABEL, SiteTheme};
use crate::state::AppState;

pub const MAIN: &str = "main";
pub const TITLEBAR: &str = "titlebar";
pub const SETTINGS: &str = "settings";
pub const TITLEBAR_HEIGHT: f64 = 34.0;
const PANEL_WIDTH: f64 = 400.0;
const BG: Color = Color(18, 18, 18, 255);
const PANEL_BG: Color = Color(24, 24, 24, 255);
const LIGHT_PANEL_BG: Color = Color(242, 242, 247, 255);
const PANEL_OPEN_MS: f64 = 260.0;
const PANEL_CLOSE_MS: f64 = 180.0;
const LIGHT_BG: Color = Color(255, 255, 255, 255);
const PAGE_JS: &str = include_str!("../inject/page.js");
const HOME: &str = "https://soundcloud.com/";

const POPUP_HOSTS: &[&str] = &["soundcloud.com", "accounts.google.com", "appleid.apple.com", "facebook.com"];

static PANEL_OPEN: AtomicBool = AtomicBool::new(false);
static PANEL_READY: AtomicBool = AtomicBool::new(false);
static PANEL_CREATING: AtomicBool = AtomicBool::new(false);
static PANEL_GEN: AtomicU64 = AtomicU64::new(0);
static PANEL_SHOWN: AtomicBool = AtomicBool::new(false);
static PANEL_PROGRESS: Mutex<f64> = Mutex::new(0.0);
static SITE_LIGHT: AtomicBool = AtomicBool::new(false);
static SITE_MODE: Mutex<Option<SiteTheme>> = Mutex::new(None);

fn host_matches(host: &str, allowed: &str) -> bool {
    host == allowed || host.strip_suffix(allowed).is_some_and(|p| p.ends_with('.'))
}

fn on_new_window(url: Url) -> NewWindowResponse<tauri::Wry> {
    let host = url.host_str().unwrap_or_default();
    let popup_ok = url.as_str() == "about:blank"
        || (url.scheme() == "https" && POPUP_HOSTS.iter().any(|h| host_matches(host, h)));
    if popup_ok {
        log::debug!("popup host: {host}");
        return NewWindowResponse::Allow;
    }
    if matches!(url.scheme(), "http" | "https") {
        log::debug!("external link host: {host}");
        let _ = tauri_plugin_opener::open_url(url.as_str(), None::<&str>);
    }
    NewWindowResponse::Deny
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect { position: LogicalPosition::new(x, y).into(), size: LogicalSize::new(w.max(1.0), h.max(1.0)).into() }
}

fn panel_rect(width: f64, height: f64, progress: f64) -> Rect {
    let w = PANEL_WIDTH.min(width);
    rect(width - w * progress, TITLEBAR_HEIGHT, w, height - TITLEBAR_HEIGHT)
}

fn layout(win: &Window) {
    let (Ok(size), Ok(scale)) = (win.inner_size(), win.scale_factor()) else { return };
    let size = size.to_logical::<f64>(scale);
    if size.width < 1.0 || size.height < 1.0 {
        return;
    }
    let app = win.app_handle();
    if let Some(tb) = app.get_webview(TITLEBAR) {
        let _ = tb.set_bounds(rect(0.0, 0.0, size.width, TITLEBAR_HEIGHT));
    }
    if let Some(sc) = app.get_webview(SC_LABEL) {
        let _ = sc.set_bounds(rect(0.0, TITLEBAR_HEIGHT, size.width, size.height - TITLEBAR_HEIGHT));
    }
    if PANEL_SHOWN.load(Ordering::SeqCst) && let Some(p) = app.get_webview(SETTINGS) {
        let _ = p.set_bounds(panel_rect(size.width, size.height, *PANEL_PROGRESS.lock().unwrap()));
    }
}

pub fn site_light() -> bool {
    SITE_LIGHT.load(Ordering::SeqCst)
}

fn bar_bg() -> Color {
    if site_light() { LIGHT_BG } else { BG }
}

fn panel_bg() -> Color {
    if site_light() { LIGHT_PANEL_BG } else { PANEL_BG }
}

fn theme_file(app: &AppHandle) -> Option<std::path::PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("theme"))
}

pub fn site_mode() -> Option<SiteTheme> {
    *SITE_MODE.lock().unwrap()
}

pub fn set_site_theme(app: &AppHandle, light: bool, mode: Option<SiteTheme>) {
    let mode_changed = std::mem::replace(&mut *SITE_MODE.lock().unwrap(), mode) != mode;
    if mode_changed {
        let _ = app.emit_to(SETTINGS, "site-theme-mode", mode);
    }
    if SITE_LIGHT.swap(light, Ordering::SeqCst) == light {
        return;
    }
    if let Some(path) = theme_file(app) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, if light { "light" } else { "dark" });
    }
    if let Some(w) = app.get_window(MAIN) {
        let _ = w.set_background_color(Some(bar_bg()));
    }
    for (label, color) in [(TITLEBAR, bar_bg()), (SC_LABEL, bar_bg()), (SETTINGS, panel_bg())] {
        if let Some(view) = app.get_webview(label) {
            let _ = view.set_background_color(Some(color));
        }
    }
    let _ = app.emit_to(TITLEBAR, "site-theme", light);
    let _ = app.emit_to(SETTINGS, "site-theme", light);
}

pub fn set_app_icon(win: &Window, icon: crate::settings::AppIcon) -> tauri::Result<()> {
    #[cfg(windows)]
    {
        let dpi = (win.scale_factor()? * 96.0).round() as u32;
        win.set_icon(icon.small_windows_image(dpi)?)?;
        let large = icon.taskbar_image(dpi)?;
        let window = win.clone();
        win.run_on_main_thread(move || {
            if let Ok(hwnd) = window.hwnd() {
                let hwnd = windows::Win32::Foundation::HWND(hwnd.0 as _);
                if let Err(e) = set_taskbar_image(hwnd, &large) {
                    log::warn!("could not update taskbar icon: {e}");
                }
            }
        })
    }
    #[cfg(not(windows))]
    win.set_icon(icon.image()?)
}

#[cfg(windows)]
fn set_taskbar_image(hwnd: windows::Win32::Foundation::HWND, image: &tauri::image::Image<'_>) -> windows::core::Result<()> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{CreateIcon, HICON, ICON_BIG, SendMessageW, WM_SETICON};
    use windows::core::Owned;

    // WM_SETICON borrows the handle. Keep the main window's icon alive on its UI thread.
    thread_local! {
        static TASKBAR_ICON: std::cell::Cell<Option<Owned<HICON>>> = const { std::cell::Cell::new(None) };
    }
    let (width, height) = (image.width(), image.height());
    let mut bgra = image.rgba().to_vec();
    for pixel in bgra.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let mask = vec![0u8; (width.div_ceil(16) * 2 * height) as usize];
    unsafe {
        let icon = Owned::new(CreateIcon(None, width as i32, height as i32, 1, 32, mask.as_ptr(), bgra.as_ptr())?);
        SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(icon.0 as isize)));
        TASKBAR_ICON.set(Some(icon));
    }
    Ok(())
}

pub fn create_main(app: &AppHandle, show: bool, streamer_mode: bool) -> tauri::Result<()> {
    if theme_file(app).and_then(|p| std::fs::read_to_string(p).ok()).is_some_and(|s| s.trim() == "light") {
        SITE_LIGHT.store(true, Ordering::SeqCst);
    }
    let win = WindowBuilder::new(app, MAIN)
        .title("SoundCloud")
        .inner_size(1280.0, 820.0)
        .min_inner_size(520.0, 400.0)
        .decorations(false)
        .background_color(bar_bg())
        .content_protected(streamer_mode)
        .visible(false)
        .build()?;
    set_app_icon(&win, app.state::<AppState>().settings.get().app_icon)?;
    crate::thumbbar::attach(&win);

    let size = win.inner_size()?.to_logical::<f64>(win.scale_factor()?);

    win.add_child(
        WebviewBuilder::new(TITLEBAR, WebviewUrl::App("titlebar.html".into()))
            .background_color(bar_bg())
            .focused(false),
        LogicalPosition::new(0.0, 0.0),
        LogicalSize::new(size.width, TITLEBAR_HEIGHT),
    )?;

    let sc = win.add_child(
        WebviewBuilder::new(SC_LABEL, WebviewUrl::External(HOME.parse().expect("static url")))
            .initialization_script(PAGE_JS)
            .on_new_window(|url, _features| on_new_window(url))
            .on_document_title_changed(|wv, title| crate::on_page_title(wv.app_handle(), &title))
            .zoom_hotkeys_enabled(true)
            .background_color(bar_bg()),
        LogicalPosition::new(0.0, TITLEBAR_HEIGHT),
        LogicalSize::new(size.width, (size.height - TITLEBAR_HEIGHT).max(1.0)),
    )?;
    crate::adblock::attach(&sc, app.state::<AppState>().adblock.clone());

    let w = win.clone();
    win.on_window_event(move |ev| match ev {
        WindowEvent::Resized(_) => layout(&w),
        WindowEvent::ScaleFactorChanged { .. } => {
            #[cfg(windows)]
            if let Err(e) = set_app_icon(&w, w.state::<AppState>().settings.get().app_icon) {
                log::warn!("could not update window icon for new DPI: {e}");
            }
            layout(&w);
        }
        WindowEvent::Focused(true) => focus_later(w.app_handle(), true),
        WindowEvent::CloseRequested { api, .. } => {
            let state = w.app_handle().state::<AppState>();
            let to_tray = state.settings.get().general.close_to_tray;
            if to_tray && !state.quitting.load(Ordering::SeqCst) {
                api.prevent_close();
                hide_main(w.app_handle());
            } else {
                crate::quit(w.app_handle());
            }
        }
        _ => {}
    });
    layout(&win);
    if !show {
        set_bar_visible(app, false);
    }
    if show {
        win.show()?;
        win.set_focus()?;
        focus_later(app, false);
    }
    Ok(())
}

pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_window(MAIN) {
        set_bar_visible(app, true);
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        focus_later(app, false);
    }
}

fn hide_main(app: &AppHandle) {
    if let Some(w) = app.get_window(MAIN) {
        let _ = w.hide();
    }
    set_bar_visible(app, false);
}

static BAR_HIDDEN: AtomicBool = AtomicBool::new(false);

fn set_bar_visible(app: &AppHandle, on: bool) {
    if BAR_HIDDEN.swap(!on, Ordering::SeqCst) == !on {
        return;
    }
    if let Some(bar) = app.get_webview(TITLEBAR) {
        let _ = if on { bar.show() } else { bar.hide() };
    }
}

pub fn set_streamer_mode(app: &AppHandle, on: bool) -> bool {
    let Some(w) = app.get_window(MAIN) else { return false };
    match w.set_content_protected(on) {
        Ok(()) => true,
        Err(e) => {
            log::warn!("streamer mode: {e}");
            false
        }
    }
}

pub fn toggle_main(app: &AppHandle) {
    if let Some(w) = app.get_window(MAIN) {
        let visible = w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false);
        if visible {
            hide_main(app);
        } else {
            show_main(app);
        }
    }
}

pub fn settings_open() -> bool {
    PANEL_OPEN.load(Ordering::SeqCst)
}

fn panel_can_show() -> bool {
    PANEL_READY.load(Ordering::SeqCst) && !PANEL_CREATING.load(Ordering::SeqCst)
}

fn focus_main_content(app: &AppHandle) {
    let label = if settings_open() && panel_can_show() { SETTINGS } else { SC_LABEL };
    if let Some(view) = app.get_webview(label) {
        let _ = view.set_focus();
    }
}

pub fn focus_later(app: &AppHandle, only_if_lost: bool) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if !only_if_lost || focus_on_frame(&handle) {
                focus_main_content(&handle);
            }
        });
    });
}

#[cfg(windows)]
fn focus_on_frame(app: &AppHandle) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
    let Some(hwnd) = app.get_window(MAIN).and_then(|w| w.hwnd().ok()) else { return false };
    let focused = unsafe { GetFocus() };
    !focused.0.is_null() && focused.0 as isize == hwnd.0 as isize
}

#[cfg(not(windows))]
fn focus_on_frame(_app: &AppHandle) -> bool {
    true
}

pub fn open_settings(app: &AppHandle) {
    let Some(win) = app.get_window(MAIN) else { return };
    show_main(app);
    PANEL_OPEN.store(true, Ordering::SeqCst);
    let _ = app.emit_to(TITLEBAR, "settings-panel", true);
    if app.get_webview(SETTINGS).is_some() {
        if panel_can_show() {
            reveal_panel(app);
        }
        return;
    }
    create_panel(app, win);
}

pub fn prewarm_settings(app: &AppHandle) {
    if app.get_webview(SETTINGS).is_none() && let Some(win) = app.get_window(MAIN) {
        create_panel(app, win);
    }
}

fn create_panel(app: &AppHandle, win: Window) {
    if PANEL_CREATING.swap(true, Ordering::SeqCst) {
        return;
    }
    let handle = app.clone();
    std::thread::spawn(move || {
        let builder = WebviewBuilder::new(SETTINGS, WebviewUrl::App("index.html".into()))
            .background_color(panel_bg())
            .focused(false);
        let result = win.add_child(builder, LogicalPosition::new(-PANEL_WIDTH, 0.0), LogicalSize::new(1.0, 1.0));
        let app = handle.clone();
        if let Err(e) = handle.run_on_main_thread(move || {
            PANEL_CREATING.store(false, Ordering::SeqCst);
            match result {
                Ok(_) if settings_open() && panel_can_show() => reveal_panel(&app),
                Ok(p) => {
                    let _ = p.hide();
                }
                Err(e) => {
                    log::error!("settings panel: {e}");
                    PANEL_OPEN.store(false, Ordering::SeqCst);
                    let _ = app.emit_to(TITLEBAR, "settings-panel", false);
                }
            }
        }) {
            log::debug!("settings panel dispatch: {e}");
        }
    });
}

fn reveal_panel(app: &AppHandle) {
    let Some(p) = app.get_webview(SETTINGS) else { return };
    if !PANEL_SHOWN.swap(true, Ordering::SeqCst) {
        set_panel_progress(app, 0.0);
        let _ = p.show();
    }
    let _ = app.emit_to(SETTINGS, "panel-open", ());
    slide_panel(app, true);
    focus_later(app, false);
}

fn set_panel_progress(app: &AppHandle, progress: f64) {
    *PANEL_PROGRESS.lock().unwrap() = progress;
    let Some(p) = app.get_webview(SETTINGS) else { return };
    let win = p.window();
    let (Ok(size), Ok(scale)) = (win.inner_size(), win.scale_factor()) else { return };
    let size = size.to_logical::<f64>(scale);
    let _ = p.set_bounds(panel_rect(size.width, size.height, progress));
}

fn finish_close(app: &AppHandle) {
    if !settings_open() && let Some(p) = app.get_webview(SETTINGS) {
        let _ = p.hide();
        PANEL_SHOWN.store(false, Ordering::SeqCst);
    }
}

fn slide_panel(app: &AppHandle, open: bool) {
    let generation = PANEL_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let from = *PANEL_PROGRESS.lock().unwrap();
    let to = if open { 1.0 } else { 0.0 };
    let total = if open { PANEL_OPEN_MS } else { PANEL_CLOSE_MS };
    let duration = if animations_enabled() { total * (to - from).abs() } else { 0.0 };
    if duration < 1.0 {
        set_panel_progress(app, to);
        if !open {
            finish_close(app);
        }
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        loop {
            let t = (start.elapsed().as_secs_f64() * 1000.0 / duration).min(1.0);
            let eased = if open { 1.0 - (1.0 - t).powi(4) } else { t * t };
            let progress = from + (to - from) * eased;
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                if PANEL_GEN.load(Ordering::SeqCst) != generation {
                    return;
                }
                set_panel_progress(&handle, progress);
                if t >= 1.0 && !open {
                    finish_close(&handle);
                }
            });
            if t >= 1.0 || PANEL_GEN.load(Ordering::SeqCst) != generation {
                break;
            }
            wait_frame();
        }
    });
}

#[cfg(windows)]
fn wait_frame() {
    if unsafe { windows::Win32::Graphics::Dwm::DwmFlush() }.is_err() {
        std::thread::sleep(Duration::from_millis(7));
    }
}

#[cfg(not(windows))]
fn wait_frame() {
    std::thread::sleep(Duration::from_millis(7));
}

#[cfg(windows)]
fn animations_enabled() -> bool {
    use windows::core::BOOL;
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
    let mut on = BOOL(1);
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut BOOL as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    ok.is_err() || on.as_bool()
}

#[cfg(not(windows))]
fn animations_enabled() -> bool {
    true
}

pub fn settings_ready(app: &AppHandle) {
    log::debug!("settings panel: ready");
    PANEL_READY.store(true, Ordering::SeqCst);
    if settings_open() && panel_can_show() {
        reveal_panel(app);
    }
}

pub fn close_settings(app: &AppHandle) {
    if !PANEL_OPEN.swap(false, Ordering::SeqCst) {
        return;
    }
    let _ = app.emit_to(TITLEBAR, "settings-panel", false);
    if app.get_webview(SETTINGS).is_some() {
        let _ = app.emit_to(SETTINGS, "panel-close", ());
        slide_panel(app, false);
    }
    focus_later(app, false);
}

pub fn toggle_settings(app: &AppHandle) {
    if settings_open() {
        close_settings(app);
    } else {
        open_settings(app);
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn taskbar_icon_has_its_own_native_handle() {
        use crate::settings::AppIcon;
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::*;
        use windows::core::w;

        unsafe {
            let hwnd = CreateWindowExW(Default::default(), w!("STATIC"), w!(""), WS_OVERLAPPEDWINDOW,
                0, 0, 100, 100, None, None, None, None).unwrap();
            let small = LoadIconW(None, IDI_APPLICATION).unwrap();
            SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(small.0 as isize)));
            let get = |kind: u32| SendMessageW(hwnd, WM_GETICON, Some(WPARAM(kind as usize)), None).0;
            let mut previous = 0;
            for (variant, dpi) in [(AppIcon::Three, 96), (AppIcon::One, 144)] {
                let image = variant.taskbar_image(dpi).unwrap();
                assert!(image.width() > variant.small_windows_image(dpi).unwrap().width());
                super::set_taskbar_image(hwnd, &image).unwrap();
                let big = get(ICON_BIG);
                assert_ne!(big, 0);
                assert_ne!(big, previous);
                assert_ne!(big, small.0 as isize);
                assert_eq!(get(ICON_SMALL), small.0 as isize);
                previous = big;
            }
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    fn popup_hosts() {
        assert!(super::host_matches("accounts.google.com", "accounts.google.com"));
        assert!(super::host_matches("m.facebook.com", "facebook.com"));
        assert!(!super::host_matches("evilfacebook.com", "facebook.com"));
    }
}
