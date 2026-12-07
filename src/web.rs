use std::cell::{Cell, RefCell};
use std::num::NonZeroIsize;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetMessageW, IDC_ARROW, IsIconic, KillTimer, LoadCursorW, LoadIconW, MB_OK, MSG, MessageBoxW,
    PostMessageW, PostQuitMessage, RegisterClassW, SW_RESTORE, SW_SHOW, SetForegroundWindow,
    SetTimer, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WM_CLOSE, WM_DESTROY, WM_SIZE,
    WM_TIMER, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};
use windows::core::{HSTRING, PCWSTR, w};
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{Rect, WebContext, WebView, WebViewBuilder};

const CLASS: PCWSTR = w!("SoundCloudWeb");
const POLL_TIMER: usize = 1;
const POLL_MS: u32 = 300;
const MESSAGE_MAX: usize = 8192;

pub enum Content {
    Page {
        url: &'static str,
        script: &'static str,
        cookie: &'static str,
        origin: &'static str,
        accept: fn(&str) -> bool,
    },
    Script {
        url: &'static str,
        script: String,
        accept: fn(&str) -> Option<String>,
    },
}

pub struct Spec {
    pub title: String,
    pub content: Content,
    pub center: (f32, f32),
    pub size: (f32, f32),
    pub scale: f32,
    pub dark: bool,
    pub hidden: bool,
    pub unavailable: &'static str,
}

pub enum Event {
    Found(String),
    Closed,
}

#[derive(Clone)]
pub struct Control {
    hwnd: Arc<AtomicIsize>,
}

impl Control {
    pub fn activate(&self) {
        let hwnd = self.hwnd.load(Ordering::SeqCst);
        if hwnd == 0 {
            return;
        }
        let hwnd = HWND(hwnd as *mut _);
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }

    #[cfg(test)]
    pub fn close(&self) {
        let hwnd = self.hwnd.load(Ordering::SeqCst);
        if hwnd != 0 {
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

type Watch = (&'static str, &'static str, fn(&str) -> bool);

struct State {
    webview: Option<WebView>,
    _context: WebContext,
    cookie: Option<Watch>,
    busy: Cell<bool>,
    events: Sender<Event>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

struct Parent(isize);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let hwnd = NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?;
        let raw = RawWindowHandle::Win32(Win32WindowHandle::new(hwnd));
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("SoundCloud GPUI")
        .join("WebView2")
}

pub fn open(spec: Spec) -> (Control, Receiver<Event>) {
    let hwnd = Arc::new(AtomicIsize::new(0));
    let (events, receiver) = channel();
    let control = Control { hwnd: hwnd.clone() };
    let spawned = std::thread::Builder::new()
        .name("web-window".into())
        .spawn({
            let events = events.clone();
            move || run(spec, hwnd, events)
        });
    if spawned.is_err() {
        let _ = events.send(Event::Closed);
    }
    (control, receiver)
}

fn run(spec: Spec, shared: Arc<AtomicIsize>, events: Sender<Event>) {
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    if let Some(hwnd) = create(&spec) {
        shared.store(hwnd.0 as isize, Ordering::SeqCst);
        attach(hwnd, spec, events.clone());
        let mut message = MSG::default();
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        shared.store(0, Ordering::SeqCst);
    }
    STATE.with(|state| drop(state.borrow_mut().take()));
    let _ = events.send(Event::Closed);
    if com {
        unsafe { CoUninitialize() };
    }
}

fn create(spec: &Spec) -> Option<HWND> {
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        let instance = HINSTANCE(module.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: CLASS,
            hIcon: LoadIconW(Some(instance), PCWSTR(1 as _)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: CreateSolidBrush(COLORREF(0x0012_1212)),
            ..Default::default()
        };
        RegisterClassW(&class);
        let width = (spec.size.0 * spec.scale).round() as i32;
        let height = (spec.size.1 * spec.scale).round() as i32;
        let (x, y) = if spec.center.0 > 0. || spec.center.1 > 0. {
            (
                (spec.center.0 * spec.scale).round() as i32 - width / 2,
                (spec.center.1 * spec.scale).round() as i32 - height / 2,
            )
        } else {
            (CW_USEDEFAULT, CW_USEDEFAULT)
        };
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            &HSTRING::from(spec.title.as_str()),
            WS_OVERLAPPEDWINDOW,
            x,
            y,
            width,
            height,
            None,
            None,
            Some(instance),
            None,
        )
        .ok()?;
        if spec.dark {
            let on: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &on as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
        }
        if !spec.hidden {
            show(hwnd);
        }
        Some(hwnd)
    }
}

fn show(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
}

fn client(hwnd: HWND) -> Rect {
    let mut rect = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rect);
    }
    Rect {
        position: PhysicalPosition::new(0, 0).into(),
        size: PhysicalSize::new(
            (rect.right - rect.left).max(1) as u32,
            (rect.bottom - rect.top).max(1) as u32,
        )
        .into(),
    }
}

fn attach(hwnd: HWND, spec: Spec, events: Sender<Event>) {
    let mut context = WebContext::new(Some(data_dir()));
    let parent = Parent(hwnd.0 as isize);
    let raw = hwnd.0 as isize;
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_incognito(true)
        .with_bounds(client(hwnd));
    let (webview, cookie) = match spec.content {
        Content::Page {
            url,
            script,
            cookie,
            origin,
            accept,
        } => (
            builder
                .with_url(url)
                .with_initialization_script(script)
                .with_navigation_handler(|url| url.starts_with("https://"))
                .with_new_window_req_handler(|url, _| {
                    if url.starts_with("https://") {
                        wry::NewWindowResponse::Allow
                    } else {
                        wry::NewWindowResponse::Deny
                    }
                })
                .build_as_child(&parent)
                .ok(),
            Some((origin, cookie, accept)),
        ),
        Content::Script {
            url,
            script,
            accept,
        } => {
            let sender = events.clone();
            (
                builder
                    .with_url(url)
                    .with_initialization_script(script)
                    .with_navigation_handler(|url| url.starts_with("https://"))
                    .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
                    .with_ipc_handler(move |request| {
                        let body = request.body();
                        if body.len() > MESSAGE_MAX {
                            return;
                        }
                        if body == "show" {
                            show(HWND(raw as *mut _));
                            return;
                        }
                        if let Some(found) = accept(body) {
                            let _ = sender.send(Event::Found(found));
                            unsafe {
                                let _ = PostMessageW(
                                    Some(HWND(raw as *mut _)),
                                    WM_CLOSE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    })
                    .build_as_child(&parent)
                    .ok(),
                None,
            )
        }
    };
    let Some(webview) = webview else {
        unsafe {
            MessageBoxW(
                Some(hwnd),
                &HSTRING::from(spec.unavailable),
                &HSTRING::from(spec.title.as_str()),
                MB_OK,
            );
            let _ = DestroyWindow(hwnd);
        }
        return;
    };
    let _ = webview.set_bounds(client(hwnd));
    let polling = cookie.is_some();
    STATE.with(|state| {
        *state.borrow_mut() = Some(State {
            webview: Some(webview),
            _context: context,
            cookie,
            busy: Cell::new(false),
            events,
        })
    });
    if polling {
        unsafe {
            SetTimer(Some(hwnd), POLL_TIMER, POLL_MS, None);
        }
    }
}

fn poll(hwnd: HWND) {
    let found = STATE.with(|state| {
        let state = state.try_borrow().ok()?;
        let state = state.as_ref()?;
        let (origin, name, accept) = state.cookie?;
        let webview = state.webview.as_ref()?;
        if state.busy.replace(true) {
            return None;
        }
        let cookies = webview.cookies_for_url(origin);
        state.busy.set(false);
        let value = cookies
            .ok()?
            .iter()
            .find(|cookie| cookie.name() == name)
            .map(|cookie| cookie.value().to_owned())
            .filter(|value| accept(value))?;
        let _ = state.events.send(Event::Found(value));
        Some(())
    });
    if found.is_some() {
        unsafe {
            let _ = KillTimer(Some(hwnd), POLL_TIMER);
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

fn close(hwnd: HWND) {
    let taken = STATE.with(|state| {
        let mut state = state.try_borrow_mut().ok()?;
        Some(state.as_mut().and_then(|state| state.webview.take()))
    });
    match taken {
        Some(webview) => {
            drop(webview);
            unsafe {
                let _ = KillTimer(Some(hwnd), POLL_TIMER);
                let _ = DestroyWindow(hwnd);
            }
        }
        None => unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        },
    }
}

extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_SIZE => {
            STATE.with(|state| {
                if let Ok(state) = state.try_borrow()
                    && let Some(webview) = state.as_ref().and_then(|state| state.webview.as_ref())
                {
                    let _ = webview.set_bounds(client(hwnd));
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == POLL_TIMER => {
            poll(hwnd);
            LRESULT(0)
        }
        WM_CLOSE => {
            close(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::{Content, Event, Spec, open};
    use std::time::Duration;

    fn spec(content: Content) -> Spec {
        Spec {
            title: "probe".into(),
            content,
            center: (0., 0.),
            size: (360., 240.),
            scale: 1.,
            dark: true,
            hidden: false,
            unavailable: "unavailable",
        }
    }

    fn wait(receiver: std::sync::mpsc::Receiver<Event>) -> (Option<String>, bool) {
        let mut found = None;
        loop {
            match receiver.recv_timeout(Duration::from_secs(30)) {
                Ok(Event::Found(value)) => found = Some(value),
                Ok(Event::Closed) => return (found, true),
                Err(_) => return (found, false),
            }
        }
    }

    #[test]
    #[ignore]
    fn ipc_window_reports_and_closes() {
        let (_, events) = open(spec(Content::Script {
            url: "https://example.com/",
            script: "setTimeout(()=>window.ipc.postMessage('hello'),300)".into(),
            accept: |body| (body == "hello").then(|| body.to_owned()),
        }));
        assert_eq!(wait(events), (Some("hello".to_owned()), true));
    }

    #[test]
    #[ignore]
    fn cookie_window_reports_and_closes() {
        let (_, events) = open(spec(Content::Page {
            url: "https://example.com/",
            script: "document.cookie='probe=yes; path=/; secure'",
            cookie: "probe",
            origin: "https://example.com",
            accept: |value| value == "yes",
        }));
        assert_eq!(wait(events), (Some("yes".to_owned()), true));
    }
}
