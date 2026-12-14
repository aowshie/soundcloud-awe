//! WKWebView backend. AppKit and WebKit work only on the main thread, whose run loop GPUI
//! owns, so every web window lives there and `Control` hops onto the main queue. That also
//! keeps work in order: a script sent right after `open` runs once the window exists.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSApplication,
    NSBackingStoreType, NSScreen, NSWindow, NSWindowStyleMask, NSWindowWillCloseNotification,
};
use objc2_foundation::{
    NSArray, NSHTTPCookie, NSNotification, NSNotificationCenter, NSObjectProtocol, NSPoint, NSRect,
    NSSize, NSString,
};
use raw_window_handle::{
    AppKitWindowHandle, HandleError, HasWindowHandle, RawWindowHandle, WindowHandle,
};
use wry::{WebView, WebViewBuilder, WebViewExtMacOS};

use super::{Content, Event, Spec};

const POLL: Duration = Duration::from_millis(300);
const MESSAGE_MAX: usize = 8192;

static NEXT: AtomicUsize = AtomicUsize::new(1);

use super::Watch;

struct Entry {
    window: Retained<NSWindow>,
    webview: WebView,
    observer: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    events: Sender<Event>,
    cookie: Option<Watch>,
    waited: Cell<u8>,
    busy: Cell<bool>,
}

thread_local! {
    static ENTRIES: RefCell<HashMap<usize, Entry>> = RefCell::new(HashMap::new());
}

#[derive(Clone)]
pub struct Control {
    id: usize,
}

impl Control {
    pub fn activate(&self) {
        let id = self.id;
        main(move || with(id, |entry| show(&entry.window)));
    }

    pub fn eval(&self, script: String) {
        let id = self.id;
        main(move || {
            with(id, |entry| {
                let _ = entry.webview.evaluate_script(&script);
            })
        });
    }

    pub fn close(&self) {
        let id = self.id;
        main(move || finish(id, true));
    }
}

pub fn available() -> bool {
    true
}

pub fn open(spec: Spec) -> (Control, Receiver<Event>) {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let (events, receiver) = channel();
    main(move || create(id, spec, events));
    (Control { id }, receiver)
}

fn main(work: impl FnOnce() + Send + 'static) {
    DispatchQueue::main().exec_async(work);
}

fn later(work: impl FnOnce() + Send + 'static) {
    if let Ok(when) = DispatchTime::try_from(POLL) {
        let _ = DispatchQueue::main().after(when, work);
    }
}

fn with(id: usize, work: impl FnOnce(&Entry)) {
    ENTRIES.with(|entries| {
        if let Ok(entries) = entries.try_borrow()
            && let Some(entry) = entries.get(&id)
        {
            work(entry);
        }
    });
}

/// Drops the web view and reports `Closed`, once, however the window went away.
fn finish(id: usize, close_window: bool) {
    let Some(entry) = ENTRIES.with(|entries| entries.try_borrow_mut().ok()?.remove(&id)) else {
        return;
    };
    let Entry {
        window,
        webview,
        observer,
        events,
        ..
    } = entry;
    unsafe { NSNotificationCenter::defaultCenter().removeObserver((*observer).as_ref()) };
    drop(webview);
    if close_window {
        window.close();
    }
    let _ = events.send(Event::Closed);
}

fn show(window: &NSWindow) {
    if window.isMiniaturized() {
        window.deminiaturize(None);
    }
    window.makeKeyAndOrderFront(None);
    #[allow(deprecated)]
    NSApplication::sharedApplication(window.mtm()).activateIgnoringOtherApps(true);
}

/// GPUI reports window bounds from the top left of the main screen, in points; AppKit counts
/// from its bottom left.
fn frame(mtm: MainThreadMarker, spec: &Spec) -> Option<NSRect> {
    if spec.center.0 <= 0. && spec.center.1 <= 0. {
        return None;
    }
    let screen = NSScreen::screens(mtm).firstObject()?;
    let (width, height) = (spec.size.0 as f64, spec.size.1 as f64);
    let left = spec.center.0 as f64 - width / 2.;
    let top = spec.center.1 as f64 - height / 2.;
    Some(NSRect::new(
        NSPoint::new(left, screen.frame().size.height - top - height),
        NSSize::new(width, height),
    ))
}

struct Parent(NonNull<c_void>);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let raw = RawWindowHandle::AppKit(AppKitWindowHandle::new(self.0));
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

fn create(id: usize, spec: Spec, events: Sender<Event>) {
    let Some(mtm) = MainThreadMarker::new() else {
        let _ = events.send(Event::Closed);
        return;
    };
    let placed = frame(mtm, &spec);
    let rect = placed.unwrap_or(NSRect::new(
        NSPoint::new(0., 0.),
        NSSize::new(spec.size.0 as f64, spec.size.1 as f64),
    ));
    let style = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable;
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            rect,
            style,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str(&spec.title));
    if placed.is_none() {
        window.center();
    }
    if spec.dark {
        let dark = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua });
        window.setAppearance(dark.as_deref());
    }
    let Some(view) = window.contentView() else {
        let _ = events.send(Event::Closed);
        return;
    };
    let parent = Parent(NonNull::from(&*view).cast());
    let builder = WebViewBuilder::new()
        .with_incognito(true)
        .with_focused(!spec.hidden);
    let (webview, cookie) = match spec.content {
        Content::Page {
            url,
            script,
            cookie,
            extra,
            origin,
            accept,
        } => (
            builder
                .with_url(url)
                .with_initialization_script(script)
                .with_navigation_handler(|url| url.starts_with("https://"))
                .with_new_window_req_handler(|url, _| {
                    if url.starts_with("https://") || url == "about:blank" {
                        wry::NewWindowResponse::Allow
                    } else {
                        wry::NewWindowResponse::Deny
                    }
                })
                .build(&parent),
            Some(Watch {
                origin,
                name: cookie,
                extra,
                accept,
            }),
        ),
        Content::Script {
            url,
            script,
            accept,
            keep,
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
                            main(move || with(id, |entry| show(&entry.window)));
                            return;
                        }
                        if let Some(found) = accept(body) {
                            let _ = sender.send(Event::Found(found));
                            if !keep {
                                main(move || finish(id, true));
                            }
                        }
                    })
                    .build(&parent),
                None,
            )
        }
    };
    let webview = match webview {
        Ok(webview) => webview,
        Err(err) => {
            eprintln!("{}: {err}", spec.unavailable);
            window.close();
            let _ = events.send(Event::Closed);
            return;
        }
    };
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSWindowWillCloseNotification),
            Some(&window),
            None,
            &RcBlock::new(move |_: NonNull<NSNotification>| finish(id, false)),
        )
    };
    let polling = cookie.is_some();
    let shown = !spec.hidden;
    ENTRIES.with(|entries| {
        entries.borrow_mut().insert(
            id,
            Entry {
                window: window.clone(),
                webview,
                observer,
                events,
                cookie,
                waited: Cell::new(0),
                busy: Cell::new(false),
            },
        )
    });
    if shown {
        show(&window);
    }
    if polling {
        later(move || poll(id));
    }
}

/// Reads the cookie store without blocking: wry's `cookies_for_url` spins the main run loop
/// until WebKit answers, which would re-enter GPUI.
fn poll(id: usize) {
    let mut request = None;
    let mut alive = false;
    with(id, |entry| {
        alive = true;
        let Some(watch) = entry.cookie else {
            return;
        };
        if entry.busy.replace(true) {
            return;
        }
        let store = unsafe {
            entry
                .webview
                .webview()
                .configuration()
                .websiteDataStore()
                .httpCookieStore()
        };
        request = Some((store, watch));
    });
    if !alive {
        return;
    }
    if let Some((store, watch)) = request {
        let host = watch
            .origin
            .trim_start_matches("https://")
            .trim_end_matches('/')
            .to_owned();
        let done = RcBlock::new(move |cookies: NonNull<NSArray<NSHTTPCookie>>| {
            let cookies = unsafe { cookies.as_ref() };
            let jar: Vec<(String, String)> = cookies
                .iter()
                .filter(|cookie| cookie.domain().to_string().trim_start_matches('.') == host)
                .map(|cookie| (cookie.name().to_string(), cookie.value().to_string()))
                .collect();
            let mut found = None;
            with(id, |entry| {
                entry.busy.set(false);
                found = watch.pick(jar.iter().cloned(), &entry.waited);
                if let Some(value) = &found {
                    let _ = entry.events.send(Event::Found(value.clone()));
                }
            });
            if found.is_some() {
                main(move || finish(id, true));
            }
        });
        unsafe { store.getAllCookies(&done) };
    }
    later(move || poll(id));
}
