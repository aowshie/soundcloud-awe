use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    App, Bounds, Context, IntoElement, Pixels, Render, Task, TitlebarOptions, WeakEntity, Window,
    WindowBounds, WindowHandle, WindowOptions, div, prelude::*, px, size,
};
use wry::{WebContext, WebView, WebViewBuilder};

use super::Root;
use super::sign_in::{bounds, data_dir};
use crate::{api, http, theme};

const POLL: Duration = Duration::from_millis(200);
const MESSAGE_MAX: usize = 8192;

pub struct Captcha {
    webview: Option<WebView>,
    solved: Arc<Mutex<Option<String>>>,
}

pub fn open(
    root: WeakEntity<Root>,
    url: String,
    parent: Bounds<Pixels>,
    cx: &mut App,
) -> Task<anyhow::Result<WindowHandle<Captcha>>> {
    let bounds = Bounds::centered_at(parent.center(), size(px(440.), px(600.)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(crate::i18n::tr("Confirm you're human").into()),
            appears_transparent: false,
            traffic_light_position: None,
        }),
        window_min_size: Some(size(px(360.), px(480.))),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        let solved = Arc::new(Mutex::new(None));
        let webview = build(window, &url, solved.clone());
        let view = cx.new(|_| Captcha { webview, solved });
        view.update(cx, |_, cx| watch(root, window, cx));
        view
    })
}

fn page(url: &str) -> String {
    let src = url.replace('&', "&amp;");
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><style>html,body{{margin:0;height:100%;background:#121212;overflow:hidden}}iframe{{border:0;width:100%;height:100%;display:block}}</style></head><body><iframe src="{src}"></iframe><script>addEventListener("message",e=>{{if(e.origin!=="https://geo.captcha-delivery.com")return;const d=typeof e.data==="string"?e.data:JSON.stringify(e.data);if(d&&d.includes("datadome="))window.ipc.postMessage(d)}})</script></body></html>"#
    )
}

fn build(window: &Window, url: &str, solved: Arc<Mutex<Option<String>>>) -> Option<WebView> {
    let mut context = WebContext::new(Some(data_dir()));
    WebViewBuilder::new_with_web_context(&mut context)
        .with_html(page(url))
        .with_user_agent(http::USER_AGENT)
        .with_incognito(true)
        .with_bounds(bounds(window))
        .with_navigation_handler(|url| !url.starts_with("http://"))
        .with_ipc_handler(move |request| {
            let body = request.body();
            if body.len() > MESSAGE_MAX {
                return;
            }
            if let Some(cookie) = api::datadome_cookie(body)
                && let Ok(mut slot) = solved.lock()
            {
                *slot = Some(cookie);
            }
        })
        .build_as_child(window)
        .ok()
}

fn watch(root: WeakEntity<Root>, window: &mut Window, cx: &mut Context<Captcha>) {
    cx.spawn_in(window, async move |this, cx| {
        loop {
            cx.background_executor().timer(POLL).await;
            let found = this.update_in(cx, |this, window, _| {
                let cookie = this.solved.lock().ok()?.take()?;
                window.remove_window();
                Some(cookie)
            });
            match found {
                Ok(Some(cookie)) => {
                    root.update(cx, |root, cx| root.captcha_solved(cookie, cx))
                        .ok();
                    return;
                }
                Ok(None) => {}
                Err(_) => return,
            }
        }
    })
    .detach();
}

impl Render for Captcha {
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
                el.child("WebView2 is not available on this PC.")
            })
    }
}
