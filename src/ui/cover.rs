use std::sync::Arc;

use gpui::{
    AnimationExt, Div, RenderImage, Rgba, SharedString, Stateful, div, prelude::*, px, svg,
};

use super::{Root, artwork};
use crate::theme;

pub fn glyph(playing: bool, loading: bool, size: f32, color: Rgba, press: f32) -> gpui::AnyElement {
    div()
        .flex_none()
        .size(px(size * 1.1))
        .flex()
        .items_center()
        .justify_center()
        .child(glyph_icon(playing, loading, size, color, press))
        .into_any_element()
}

fn glyph_icon(
    playing: bool,
    loading: bool,
    size: f32,
    color: Rgba,
    press: f32,
) -> gpui::AnyElement {
    if loading {
        return svg()
            .path("icons/spinner.svg")
            .flex_none()
            .size(px(size * 1.1))
            .text_color(color)
            .with_animation(
                "glyph-spinner",
                gpui::Animation::new(std::time::Duration::from_millis(900)).repeat(),
                |svg, delta| {
                    svg.with_transformation(gpui::Transformation::rotate(gpui::radians(
                        delta * std::f32::consts::TAU,
                    )))
                },
            )
            .into_any_element();
    }
    let scale = 1. - 0.14 * press;
    svg()
        .path(if playing {
            "icons/pause.svg"
        } else {
            "icons/play.svg"
        })
        .flex_none()
        .size(px(size))
        .relative()
        .left(px(if playing { 0. } else { (size * 0.08).round() }))
        .text_color(color)
        .with_transformation(gpui::Transformation::scale(gpui::size(scale, scale)))
        .into_any_element()
}

pub struct Art {
    pub image: Option<Arc<RenderImage>>,
    pub size: f32,
    pub radius: f32,
    pub hover: f32,
    pub current: bool,
    pub playing: bool,
    pub loading: bool,
}

pub fn art(key: &str, spec: Art, root: &Root) -> Stateful<Div> {
    let press = root.fades.pressed(key);
    let icon = (spec.size * 0.42).clamp(12., 20.);
    root.fades
        .pressable(div().id(SharedString::from(key.to_owned())), key)
        .relative()
        .flex_none()
        .size(px(spec.size))
        .cursor_pointer()
        .child(artwork(spec.image, spec.size, spec.radius))
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(spec.radius))
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::shade(0.45))
                .opacity(spec.hover.max(if spec.current { 1. } else { 0. }))
                .child(glyph(spec.playing, spec.loading, icon, theme::fg(), press)),
        )
}

fn corner_button(
    key: SharedString,
    icon: &'static str,
    tint: Option<Rgba>,
    stamp: Option<usize>,
    root: &Root,
) -> Stateful<Div> {
    let hover = root.fades.value(&key);
    root.fades
        .pressable(div().id(key.clone()), &key)
        .size(px(30.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .bg(theme::mix(theme::shade(0.72), theme::shade(0.92), hover))
        .opacity(root.fades.dim(&key))
        .on_hover(root.fades.hover(key.clone()))
        .child(if stamp.is_some() {
            super::player::link_glyph(key, 15., theme::fg(), stamp)
        } else {
            svg()
                .path(icon)
                .flex_none()
                .size(px(15.))
                .text_color(tint.unwrap_or_else(|| theme::mix(theme::fg_2(), theme::fg(), hover)))
                .into_any_element()
        })
}

pub fn quick_actions(
    prefix: &str,
    item: &crate::api::Item,
    shown: f32,
    root: &Root,
    cx: &mut gpui::Context<Root>,
) -> Option<gpui::AnyElement> {
    let likeable = Root::item_likeable(item);
    let link = item.permalink.clone();
    if !likeable && link.is_none() {
        return None;
    }
    let liked = root.item_liked(item);
    let key = Root::link_key(item);
    let copied = root.copied == Some(key);
    let target = item.clone();
    Some(
        div()
            .absolute()
            .right(px(8.))
            .bottom(px(8.))
            .flex()
            .gap(px(6.))
            .opacity(shown)
            .when(likeable, |el| {
                el.child(
                    corner_button(
                        SharedString::from(format!("{prefix}-like")),
                        if liked {
                            "icons/heart_fill.svg"
                        } else {
                            "icons/heart.svg"
                        },
                        liked.then(theme::fg),
                        None,
                        root,
                    )
                    .on_click(cx.listener(
                        move |this, _: &gpui::ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.toggle_item_like(&target, window, cx)
                        },
                    )),
                )
            })
            .children(link.map(|link| {
                corner_button(
                    SharedString::from(format!("{prefix}-copy")),
                    "icons/link.svg",
                    copied.then(theme::fg),
                    copied.then_some(root.copy_stamp),
                    root,
                )
                .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.copy_link(key, link.clone(), cx)
                }))
            }))
            .child({
                let chosen = item.clone();
                corner_button(
                    SharedString::from(format!("{prefix}-more")),
                    "icons/more.svg",
                    None,
                    None,
                    root,
                )
                .on_click(cx.listener(
                    move |this, event: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_menu(chosen.clone(), event.position(), cx)
                    },
                ))
            })
            .into_any_element(),
    )
}
