use tauri::{AppHandle, Window};

use crate::track::Track;

#[cfg(windows)]
mod imp {
    use std::cell::RefCell;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering};

    use tauri::{AppHandle, Manager, Window};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::Shell::{
        DefSubclassProc, ITaskbarList3, SetWindowSubclass, THB_FLAGS, THB_ICON, THB_TOOLTIP, THBF_DISABLED, THBF_ENABLED,
        THBN_CLICKED, THUMBBUTTON, TaskbarList,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, DestroyIcon, HICON, ICONINFO, RegisterWindowMessageW, WM_COMMAND, WM_SETTINGCHANGE,
    };
    use windows::core::w;

    use crate::page::{Control, control};
    use crate::settings::Lang;
    use crate::state::AppState;
    use crate::track::{PlayState, Track};

    const PREV: u32 = 0;
    const TOGGLE: u32 = 1;
    const NEXT: u32 = 2;

    static APP: OnceLock<AppHandle> = OnceLock::new();
    static BUTTON_CREATED: AtomicU32 = AtomicU32::new(0);

    #[derive(Clone, Copy, PartialEq)]
    enum Glyph {
        Prev,
        Play,
        Pause,
        Next,
    }

    struct Bar {
        hwnd: HWND,
        list: Option<ITaskbarList3>,
        added: bool,
        icons: Vec<(Glyph, HICON)>,
        icons_light: bool,
        has_track: bool,
        playing: bool,
    }

    thread_local! {
        static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
    }

    type Shape = &'static [(f32, f32)];

    fn shapes(glyph: Glyph) -> &'static [Shape] {
        const PLAY: Shape = &[(5.0, 2.5), (13.5, 8.0), (5.0, 13.5)];
        const BAR_L: Shape = &[(4.0, 2.5), (6.6, 2.5), (6.6, 13.5), (4.0, 13.5)];
        const BAR_R: Shape = &[(9.4, 2.5), (12.0, 2.5), (12.0, 13.5), (9.4, 13.5)];
        const NEXT_T: Shape = &[(2.5, 3.0), (10.0, 8.0), (2.5, 13.0)];
        const NEXT_B: Shape = &[(11.0, 3.0), (13.3, 3.0), (13.3, 13.0), (11.0, 13.0)];
        const PREV_T: Shape = &[(13.5, 3.0), (6.0, 8.0), (13.5, 13.0)];
        const PREV_B: Shape = &[(2.7, 3.0), (5.0, 3.0), (5.0, 13.0), (2.7, 13.0)];
        match glyph {
            Glyph::Play => &[PLAY],
            Glyph::Pause => &[BAR_L, BAR_R],
            Glyph::Next => &[NEXT_T, NEXT_B],
            Glyph::Prev => &[PREV_B, PREV_T],
        }
    }

    fn inside(poly: Shape, x: f32, y: f32) -> bool {
        let mut sign = 0.0f32;
        for i in 0..poly.len() {
            let (ax, ay) = poly[i];
            let (bx, by) = poly[(i + 1) % poly.len()];
            let cross = (bx - ax) * (y - ay) - (by - ay) * (x - ax);
            if cross != 0.0 {
                if sign != 0.0 && cross.signum() != sign {
                    return false;
                }
                sign = cross.signum();
            }
        }
        true
    }

    fn render(glyph: Glyph, size: i32, light_icon: bool) -> Vec<u8> {
        const SAMPLES: i32 = 4;
        let scale = 16.0 / size as f32;
        let rgb: u8 = if light_icon { 255 } else { 28 };
        let mut out = vec![0u8; (size * size * 4) as usize];
        for py in 0..size {
            for px in 0..size {
                let mut hits = 0;
                for sy in 0..SAMPLES {
                    for sx in 0..SAMPLES {
                        let x = (px as f32 + (sx as f32 + 0.5) / SAMPLES as f32) * scale;
                        let y = (py as f32 + (sy as f32 + 0.5) / SAMPLES as f32) * scale;
                        if shapes(glyph).iter().any(|s| inside(s, x, y)) {
                            hits += 1;
                        }
                    }
                }
                let a = (hits * 255 / (SAMPLES * SAMPLES)) as u8;
                let i = ((py * size + px) * 4) as usize;
                out[i..i + 4].copy_from_slice(&[rgb, rgb, rgb, a]);
            }
        }
        out
    }

    fn make_icon(glyph: Glyph, size: i32, light_icon: bool) -> Option<HICON> {
        let pixels = render(glyph, size, light_icon);
        let mask = vec![0u8; ((size + 15) / 16 * 2 * size) as usize];
        unsafe {
            let color = CreateBitmap(size, size, 1, 32, Some(pixels.as_ptr().cast()));
            let mono = CreateBitmap(size, size, 1, 1, Some(mask.as_ptr().cast()));
            let info = ICONINFO { fIcon: true.into(), xHotspot: 0, yHotspot: 0, hbmMask: mono, hbmColor: color };
            let icon = CreateIconIndirect(&info).ok();
            let _ = DeleteObject(color.into());
            let _ = DeleteObject(mono.into());
            icon
        }
    }

    fn taskbar_is_dark() -> bool {
        let mut value = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        let res = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                w!("SystemUsesLightTheme"),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut value as *mut u32).cast()),
                Some(&mut size),
            )
        };
        res.is_err() || value == 0
    }

    fn tip(glyph: Glyph, lang: Lang) -> &'static str {
        match (glyph, lang) {
            (Glyph::Prev, Lang::Ru) => "Предыдущий",
            (Glyph::Play, Lang::Ru) => "Воспроизвести",
            (Glyph::Pause, Lang::Ru) => "Пауза",
            (Glyph::Next, Lang::Ru) => "Следующий",
            (Glyph::Prev, _) => "Previous",
            (Glyph::Play, _) => "Play",
            (Glyph::Pause, _) => "Pause",
            (Glyph::Next, _) => "Next",
        }
    }

    impl Bar {
        fn ensure_icons(&mut self) {
            let light = taskbar_is_dark();
            if !self.icons.is_empty() && self.icons_light == light {
                return;
            }
            self.free_icons();
            let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96);
            let size = (16 * dpi as i32 + 48) / 96;
            for glyph in [Glyph::Prev, Glyph::Play, Glyph::Pause, Glyph::Next] {
                if let Some(icon) = make_icon(glyph, size, light) {
                    self.icons.push((glyph, icon));
                }
            }
            self.icons_light = light;
        }

        fn free_icons(&mut self) {
            for (_, icon) in self.icons.drain(..) {
                unsafe {
                    let _ = DestroyIcon(icon);
                }
            }
        }

        fn icon(&self, glyph: Glyph) -> HICON {
            self.icons.iter().find(|(g, _)| *g == glyph).map(|(_, i)| *i).unwrap_or_default()
        }

        fn buttons(&self, lang: Lang) -> [THUMBBUTTON; 3] {
            let flags = if self.has_track { THBF_ENABLED } else { THBF_DISABLED };
            let middle = if self.playing { Glyph::Pause } else { Glyph::Play };
            [(PREV, Glyph::Prev), (TOGGLE, middle), (NEXT, Glyph::Next)].map(|(id, glyph)| {
                let mut b = THUMBBUTTON {
                    dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                    iId: id,
                    hIcon: self.icon(glyph),
                    dwFlags: flags,
                    ..Default::default()
                };
                for (slot, unit) in b.szTip.iter_mut().zip(tip(glyph, lang).encode_utf16().take(259)) {
                    *slot = unit;
                }
                b
            })
        }

        fn sync(&mut self, fresh: bool) {
            if fresh {
                self.added = false;
            }
            if self.list.is_none() {
                self.list = unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok()
                };
                if let Some(list) = &self.list
                    && unsafe { list.HrInit() }.is_err()
                {
                    self.list = None;
                }
            }
            let Some(list) = self.list.clone() else { return };
            self.ensure_icons();
            let lang = APP.get().map(|a| a.state::<AppState>().settings.get().general.language).unwrap_or_default();
            let buttons = self.buttons(lang);
            let res = unsafe {
                if self.added {
                    list.ThumbBarUpdateButtons(self.hwnd, &buttons)
                } else {
                    list.ThumbBarAddButtons(self.hwnd, &buttons)
                }
            };
            match res {
                Ok(()) => self.added = true,
                Err(e) => log::debug!("thumbbar: {e}"),
            }
        }
    }

    unsafe extern "system" fn subclass(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
        let created = BUTTON_CREATED.load(Ordering::Relaxed);
        if created != 0 && msg == created {
            with_bar(|bar| bar.sync(true));
        } else if msg == WM_COMMAND && ((wparam.0 >> 16) & 0xffff) as u32 == THBN_CLICKED {
            let cmd = match (wparam.0 & 0xffff) as u32 {
                PREV => Some(Control::Prev),
                TOGGLE => Some(Control::Toggle),
                NEXT => Some(Control::Next),
                _ => None,
            };
            if let (Some(cmd), Some(app)) = (cmd, APP.get()) {
                control(app, cmd);
                return LRESULT(0);
            }
        } else if msg == WM_SETTINGCHANGE {
            with_bar(|bar| {
                if bar.added && bar.icons_light != taskbar_is_dark() {
                    bar.sync(false);
                }
            });
        }
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    fn with_bar(f: impl FnOnce(&mut Bar)) {
        BAR.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut()
                && let Some(bar) = guard.as_mut()
            {
                f(bar);
            }
        });
    }

    pub fn attach(window: &Window) {
        let Ok(raw) = window.hwnd() else { return };
        let hwnd = HWND(raw.0 as _);
        let _ = APP.set(window.app_handle().clone());
        BUTTON_CREATED.store(unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) }, Ordering::Relaxed);
        BAR.with(|cell| {
            *cell.borrow_mut() = Some(Bar {
                hwnd,
                list: None,
                added: false,
                icons: Vec::new(),
                icons_light: true,
                has_track: false,
                playing: false,
            });
        });
        if !unsafe { SetWindowSubclass(hwnd, Some(subclass), 1, 0) }.as_bool() {
            log::warn!("thumbbar: subclass failed");
        }
    }

    pub fn update(app: &AppHandle, track: Option<&Track>) {
        let has_track = track.is_some();
        let playing = track.is_some_and(|t| t.state == PlayState::Playing);
        let _ = app.run_on_main_thread(move || {
            with_bar(|bar| {
                if bar.has_track == has_track && bar.playing == playing {
                    return;
                }
                bar.has_track = has_track;
                bar.playing = playing;
                if bar.added {
                    bar.sync(false);
                }
            });
        });
    }

    pub fn refresh(app: &AppHandle) {
        let _ = app.run_on_main_thread(|| {
            with_bar(|bar| {
                if bar.added {
                    bar.sync(false);
                }
            });
        });
    }
}

#[cfg(windows)]
pub fn attach(window: &Window) {
    imp::attach(window);
}

#[cfg(windows)]
pub fn update(app: &AppHandle, track: Option<&Track>) {
    imp::update(app, track);
}

#[cfg(windows)]
pub fn refresh(app: &AppHandle) {
    imp::refresh(app);
}

#[cfg(not(windows))]
pub fn attach(_window: &Window) {}

#[cfg(not(windows))]
pub fn update(_app: &AppHandle, _track: Option<&Track>) {}

#[cfg(not(windows))]
pub fn refresh(_app: &AppHandle) {}
