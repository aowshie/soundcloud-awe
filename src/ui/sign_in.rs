use std::sync::mpsc::Receiver;
use std::time::Duration;

use gpui::{Bounds, Pixels};

use crate::web::{self, Content, Control, Event, Spec};
use crate::{api, theme};

const SIGN_IN_URL: &str = "https://soundcloud.com/signin";
const FIT_FORM: &str = r#"(()=>{const css="html,body{overflow:hidden!important}.webAuthContainerWrapper{position:fixed!important;inset:0!important;transform:none!important;width:100vw!important;height:100vh!important;max-width:none!important;margin:0!important;padding:24px 0 0!important;box-sizing:border-box!important;z-index:2147483647!important;background:#121212!important}";const add=()=>{if(!document.documentElement||document.getElementById("sc-gpui-fit"))return;const s=document.createElement("style");s.id="sc-gpui-fit";s.textContent=css;(document.head||document.documentElement).appendChild(s)};add();document.addEventListener("DOMContentLoaded",add);setInterval(add,400)})()"#;
pub const POLL: Duration = Duration::from_millis(200);

pub fn spec(
    title: String,
    content: Content,
    parent: Bounds<Pixels>,
    scale: f32,
    size: (f32, f32),
) -> Spec {
    let center = parent.center();
    Spec {
        title,
        content,
        center: (f32::from(center.x), f32::from(center.y)),
        size,
        scale,
        dark: !theme::is_light(),
        hidden: false,
        lean: false,
        unavailable: crate::i18n::tr("WebView2 is not available on this PC."),
    }
}

pub fn open(parent: Bounds<Pixels>, scale: f32) -> (Control, Receiver<Event>) {
    web::open(spec(
        crate::i18n::tr("Sign in to SoundCloud").into(),
        Content::Page {
            url: SIGN_IN_URL,
            script: FIT_FORM,
            cookie: "oauth_token",
            extra: Some("oauth_refresh_token"),
            origin: "https://soundcloud.com",
            accept: api::valid_token,
        },
        parent,
        scale,
        (480., 720.),
    ))
}
