use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, SetWindowSubclass, THB_FLAGS, THB_ICON, THB_TOOLTIP,
    THBF_DISABLED, THBF_ENABLED, THBN_CLICKED, THUMBBUTTON, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIcon, DestroyIcon, GetSystemMetrics, HICON, RegisterWindowMessageW, SM_CXSMICON,
    WM_COMMAND,
};
use windows::core::w;

const SUBCLASS: usize = 0x5343;
const FIRST: u32 = 0x5300;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Previous,
    Toggle,
    Next,
}

static CLICKS: Mutex<Vec<Button>> = Mutex::new(Vec::new());
static CREATED: AtomicU32 = AtomicU32::new(0);
static RESET: AtomicBool = AtomicBool::new(false);

pub struct Taskbar {
    list: ITaskbarList3,
    hwnd: HWND,
    icons: [HICON; 4],
    added: bool,
    state: Option<(bool, bool)>,
}

fn icon(svg: &[u8], size: u32) -> Option<HICON> {
    let tree = resvg::usvg::Tree::from_data(svg, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let view = tree.size();
    let inner = size as f32 * 0.8;
    let scale = inner / view.width().max(view.height());
    let dx = (size as f32 - view.width() * scale) / 2.;
    let dy = (size as f32 - view.height() * scale) / 2.;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(dx, dy),
        &mut pixmap.as_mut(),
    );
    let bgra: Vec<u8> = pixmap
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| [255, 255, 255, pixel[3]])
        .collect();
    let mask = vec![0u8; (size.div_ceil(16) * 2 * size) as usize];
    unsafe {
        CreateIcon(
            None,
            size as i32,
            size as i32,
            1,
            32,
            mask.as_ptr(),
            bgra.as_ptr(),
        )
        .ok()
    }
}

extern "system" fn procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if message == WM_COMMAND && (wparam.0 >> 16) as u32 & 0xffff == THBN_CLICKED {
        let button = match (wparam.0 & 0xffff) as u32 {
            id if id == FIRST => Some(Button::Previous),
            id if id == FIRST + 1 => Some(Button::Toggle),
            id if id == FIRST + 2 => Some(Button::Next),
            _ => None,
        };
        if let Some(button) = button {
            if let Ok(mut clicks) = CLICKS.lock()
                && clicks.len() < 16
            {
                clicks.push(button);
            }
            return LRESULT(0);
        }
    }
    let created = CREATED.load(Ordering::Relaxed);
    if created != 0 && message == created {
        RESET.store(true, Ordering::Relaxed);
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

fn tip(text: &str) -> [u16; 260] {
    let mut tip = [0u16; 260];
    for (slot, unit) in tip.iter_mut().zip(text.encode_utf16().take(259)) {
        *slot = unit;
    }
    tip
}

impl Taskbar {
    pub fn new(hwnd: isize) -> Option<Self> {
        let hwnd = HWND(hwnd as *mut _);
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            CREATED.store(
                RegisterWindowMessageW(w!("TaskbarButtonCreated")),
                Ordering::Relaxed,
            );
            let list: ITaskbarList3 =
                CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok()?;
            list.HrInit().ok()?;
            if !SetWindowSubclass(hwnd, Some(procedure), SUBCLASS, 0).as_bool() {
                return None;
            }
            let size = GetSystemMetrics(SM_CXSMICON).clamp(16, 64) as u32;
            let icons = [
                icon(include_bytes!("../assets/icons/backward.svg"), size)?,
                icon(include_bytes!("../assets/icons/play.svg"), size)?,
                icon(include_bytes!("../assets/icons/pause.svg"), size)?,
                icon(include_bytes!("../assets/icons/forward.svg"), size)?,
            ];
            Some(Self {
                list,
                hwnd,
                icons,
                added: false,
                state: None,
            })
        }
    }

    fn buttons(&self, playing: bool, active: bool) -> [THUMBBUTTON; 3] {
        let flags = if active { THBF_ENABLED } else { THBF_DISABLED };
        let button = |id: u32, icon: HICON, text: &str| THUMBBUTTON {
            dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
            iId: id,
            iBitmap: 0,
            hIcon: icon,
            szTip: tip(text),
            dwFlags: flags,
        };
        [
            button(FIRST, self.icons[0], crate::i18n::tr("Previous")),
            if playing {
                button(FIRST + 1, self.icons[2], crate::i18n::tr("Pause"))
            } else {
                button(FIRST + 1, self.icons[1], crate::i18n::tr("Play"))
            },
            button(FIRST + 2, self.icons[3], crate::i18n::tr("Next")),
        ]
    }

    pub fn sync(&mut self, playing: bool, active: bool) {
        if RESET.swap(false, Ordering::Relaxed) {
            self.added = false;
        }
        let buttons = self.buttons(playing, active);
        unsafe {
            if !self.added {
                self.added = self.list.ThumbBarAddButtons(self.hwnd, &buttons).is_ok();
                self.state = self.added.then_some((playing, active));
                return;
            }
            if self.state != Some((playing, active))
                && self.list.ThumbBarUpdateButtons(self.hwnd, &buttons).is_ok()
            {
                self.state = Some((playing, active));
            }
        }
    }

    pub fn clicks(&self) -> Vec<Button> {
        CLICKS
            .lock()
            .map(|mut clicks| std::mem::take(&mut *clicks))
            .unwrap_or_default()
    }
}

impl Drop for Taskbar {
    fn drop(&mut self) {
        for icon in self.icons {
            unsafe {
                let _ = DestroyIcon(icon);
            }
        }
    }
}
