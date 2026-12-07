use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, IntoElement, Pixels, Render, Task, TitlebarOptions, WeakEntity, Window,
    WindowBounds, WindowHandle, WindowOptions, div, prelude::*, px, size,
};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{Rect, WebContext, WebView, WebViewBuilder};

use super::Root;
use crate::{api, theme};

const SIGN_IN_URL: &str = "https://soundcloud.com/signin";
const FIT_FORM: &str = r#"(()=>{const css="html,body{overflow:hidden!important}.webAuthContainerWrapper{position:fixed!important;inset:0!important;transform:none!important;width:100vw!important;height:100vh!important;max-width:none!important;margin:0!important;padding:24px 0 0!important;box-sizing:border-box!important;z-index:2147483647!important;background:#121212!important}";const add=()=>{if(!document.documentElement||document.getElementById("sc-gpui-fit"))return;const s=document.createElement("style");s.id="sc-gpui-fit";s.textContent=css;(document.head||document.documentElement).appendChild(s)};add();document.addEventListener("DOMContentLoaded",add);setInterval(add,400)})()"#;
const POLL: Duration = Duration::from_millis(300);

pub struct SignIn {
    webview: Option<WebView>,
}

pub fn open(
    root: WeakEntity<Root>,
    parent: Bounds<Pixels>,
    cx: &mut App,
) -> Task<anyhow::Result<WindowHandle<SignIn>>> {
    let bounds = Bounds::centered_at(parent.center(), size(px(480.), px(720.)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Sign in to SoundCloud".into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        window_min_size: Some(size(px(400.), px(560.))),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        let webview = build(window);
        let view = cx.new(|_| SignIn { webview });
        view.update(cx, |_, cx| watch(root, window, cx));
        view
    })
}

fn build(window: &Window) -> Option<WebView> {
    let mut context = WebContext::new(Some(data_dir()));
    WebViewBuilder::new_with_web_context(&mut context)
        .with_url(SIGN_IN_URL)
        .with_incognito(true)
        .with_initialization_script(FIT_FORM)
        .with_bounds(bounds(window))
        .with_navigation_handler(|url| url.starts_with("https://"))
        .build_as_child(window)
        .ok()
}

fn watch(root: WeakEntity<Root>, window: &mut Window, cx: &mut Context<SignIn>) {
    cx.spawn_in(window, async move |this, cx| {
        loop {
            cx.background_executor().timer(POLL).await;
            let found = this.update_in(cx, |this, window, _| {
                let token = this.token()?;
                window.remove_window();
                Some(token)
            });
            match found {
                Ok(Some(token)) => {
                    root.update(cx, |root, cx| root.signed_in(token, cx)).ok();
                    return;
                }
                Ok(None) => {}
                Err(_) => return,
            }
        }
    })
    .detach();
}

impl SignIn {
    fn token(&self) -> Option<String> {
        let cookies = self
            .webview
            .as_ref()?
            .cookies_for_url("https://soundcloud.com")
            .ok()?;
        cookies
            .iter()
            .find(|cookie| cookie.name() == "oauth_token")
            .map(|cookie| cookie.value().to_owned())
            .filter(|token| api::valid_token(token))
    }
}

impl Render for SignIn {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if let Some(webview) = &self.webview {
            let _ = webview.set_bounds(bounds(window));
        }
        div()
            .size_full()
            .bg(theme::bg())
            .flex()
            .items_center()
            .justify_center()
            .text_color(theme::fg_2())
            .when(self.webview.is_none(), |el| {
                el.child(crate::i18n::tr("WebView2 is not available on this PC."))
            })
    }
}

pub(super) fn bounds(window: &Window) -> Rect {
    let viewport = window.viewport_size();
    Rect {
        position: LogicalPosition::new(0., 0.).into(),
        size: LogicalSize::new(
            f64::from(f32::from(viewport.width)),
            f64::from(f32::from(viewport.height)),
        )
        .into(),
    }
}

pub(super) fn data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("SoundCloud GPUI")
        .join("WebView2")
}
