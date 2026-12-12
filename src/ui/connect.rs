use gpui::{ClickEvent, Context, FontWeight, div, prelude::*, px};

use super::Root;
use super::fade::Fades;
use crate::theme;

fn card() -> gpui::Div {
    div()
        .w(px(400.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(16.))
        .p(px(32.))
        .rounded(px(20.))
        .bg(theme::glass())
        .border_1()
        .border_color(theme::stroke())
}

fn centered(card: gpui::Div) -> impl IntoElement {
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .items_center()
        .justify_center()
        .pb(px(56.))
        .child(card)
}

pub fn sign_in_prompt(fades: &Fades, cx: &mut Context<Root>) -> impl IntoElement {
    centered(
        card()
            .child(
                gpui::svg()
                    .path("icons/logo.svg")
                    .size(px(64.))
                    .text_color(theme::icon_hover()),
            )
            .child(title(crate::i18n::tr("Sign in to see your feed")))
            .child(text(crate::i18n::tr(
                "New tracks and reposts from people you follow.",
            )))
            .child(div().pt(px(8.)).child(button(
                "sign-in-feed",
                "Sign in with SoundCloud",
                true,
                fades,
                cx.listener(|this, _: &ClickEvent, window, cx| this.sign_in(window, cx)),
            ))),
    )
}

pub fn failed(fades: &Fades, session_unverified: bool, cx: &mut Context<Root>) -> impl IntoElement {
    use crate::i18n::tr;

    let (heading, description) = if session_unverified {
        (
            tr("Could not verify your SoundCloud session"),
            tr("Try again, or sign in again if the problem persists."),
        )
    } else {
        (
            tr("Could not reach SoundCloud"),
            tr("Check the connection and try again."),
        )
    };
    centered(
        card().child(title(heading)).child(text(description)).child(
            div()
                .flex()
                .gap(px(8.))
                .pt(px(8.))
                .child(button(
                    "retry",
                    tr("Try again"),
                    true,
                    fades,
                    cx.listener(|this, _: &ClickEvent, _, cx| this.load(cx)),
                ))
                .when(session_unverified, |row| {
                    row.child(button(
                        "sign-in-again",
                        tr("Sign in again"),
                        false,
                        fades,
                        cx.listener(|this, _: &ClickEvent, window, cx| this.sign_in(window, cx)),
                    ))
                }),
        ),
    )
}

fn title(text: &'static str) -> impl IntoElement {
    div()
        .text_size(px(20.))
        .line_height(px(28.))
        .font_weight(FontWeight::BOLD)
        .child(text)
}

fn text(text: &'static str) -> impl IntoElement {
    div().text_color(theme::fg_2()).child(text)
}

fn button(
    id: &'static str,
    label: &'static str,
    primary: bool,
    fades: &Fades,
    on_click: impl Fn(&ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let hover = fades.value(id);
    fades
        .pressable(div().id(id), id)
        .opacity(fades.dim(id))
        .h(px(36.))
        .px(px(16.))
        .flex()
        .items_center()
        .rounded_full()
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .on_hover(fades.hover(id))
        .when(primary, |el| {
            el.bg(theme::accent())
                .text_color(theme::on_accent())
                .opacity((1. - 0.12 * hover) * fades.dim(id))
        })
        .when(!primary, |el| {
            el.bg(theme::mix(theme::glass(), theme::glass_hover(), hover))
        })
        .on_click(on_click)
        .child(label)
}
