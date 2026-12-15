use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};

use windows::Win32::UI::WindowsAndMessaging::{
    CreateIcon, DestroyIcon, GetSystemMetrics, HICON, ICON_BIG, ICON_SMALL, IsIconic,
    IsWindowVisible, IsZoomed, PostMessageW, SM_CXICON, SM_CXSMICON, SW_HIDE, SW_MAXIMIZE,
    SW_MINIMIZE, SW_RESTORE, SW_SHOW, SendMessageW, SetForegroundWindow, SetWindowDisplayAffinity,
    ShowWindow, ShowWindowAsync, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_CLOSE, WM_SETICON,
};

static OWNED: [AtomicIsize; 2] = [AtomicIsize::new(0), AtomicIsize::new(0)];

use super::rgba;
use crate::settings::AppIcon;

pub fn application() -> gpui::Application {
    gpui_platform::application()
}

pub fn init(_cx: &mut gpui::App) {}

/// How messages to the user name the operating system.
pub const OS_NAME: &str = "Windows";

pub fn hwnd(window: &gpui::Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

fn handle(hwnd: isize) -> HWND {
    HWND(hwnd as *mut _)
}

pub fn close(hwnd: isize) {
    unsafe {
        let _ = PostMessageW(Some(handle(hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

pub fn minimize(hwnd: isize) {
    unsafe {
        let _ = ShowWindowAsync(handle(hwnd), SW_MINIMIZE);
    }
}

pub fn toggle_maximize(hwnd: isize) {
    unsafe {
        let zoomed = IsZoomed(handle(hwnd)).as_bool();
        let _ = ShowWindowAsync(handle(hwnd), if zoomed { SW_RESTORE } else { SW_MAXIMIZE });
    }
}

pub fn visible(hwnd: isize) -> bool {
    unsafe { IsWindowVisible(handle(hwnd)).as_bool() && !IsIconic(handle(hwnd)).as_bool() }
}

pub fn hide(hwnd: isize) {
    unsafe {
        let _ = ShowWindow(handle(hwnd), SW_HIDE);
    }
}

pub fn show(hwnd: isize) {
    unsafe {
        let _ = ShowWindow(handle(hwnd), SW_SHOW);
        let _ = ShowWindow(handle(hwnd), SW_RESTORE);
        let _ = SetForegroundWindow(handle(hwnd));
    }
}

pub fn protect(hwnd: isize, on: bool) -> bool {
    unsafe {
        SetWindowDisplayAffinity(
            handle(hwnd),
            if on { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE },
        )
        .is_ok()
    }
}

pub fn warn(en: &str, ru: &str) {
    let text = windows::core::HSTRING::from(if crate::settings::russian() { ru } else { en });
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MessageBoxW};
        let _ = MessageBoxW(None, &text, windows::core::w!("SoundCloud"), MB_ICONWARNING);
    }
}

/// Sets the window's icon and points pinned and other shortcuts at the same picture.
pub fn set_icon(hwnd: isize, icon: AppIcon) {
    super::shortcuts::sync(icon);
    let metric = |index| unsafe { GetSystemMetrics(index) }.clamp(16, 256) as u32;
    let sizes = [
        (0, ICON_SMALL, metric(SM_CXSMICON)),
        (1, ICON_BIG, metric(SM_CXICON)),
    ];
    for (slot, kind, size) in sizes {
        let Some((pixels, width, height)) = rgba(icon, size) else {
            continue;
        };
        let bgra: Vec<u8> = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        let mask = vec![0u8; (width.div_ceil(16) * 2 * height) as usize];
        unsafe {
            if let Ok(icon) = CreateIcon(
                None,
                width as i32,
                height as i32,
                1,
                32,
                mask.as_ptr(),
                bgra.as_ptr(),
            ) {
                SendMessageW(
                    handle(hwnd),
                    WM_SETICON,
                    Some(WPARAM(kind as usize)),
                    Some(LPARAM(icon.0 as isize)),
                );
                let old = OWNED[slot].swap(icon.0 as isize, Ordering::SeqCst);
                if old != 0 {
                    let _ = DestroyIcon(HICON(old as *mut _));
                }
            }
        }
    }
}
