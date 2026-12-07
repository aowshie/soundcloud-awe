use std::sync::Arc;

use gpui::{Div, RenderImage, Rgba, SharedString, Stateful, Svg, div, prelude::*, px, svg};

use super::{Root, artwork};
use crate::theme;

pub fn glyph(playing: bool, size: f32, color: Rgba, press: f32) -> Svg {
    let scale = 1. - 0.14 * press;
    svg()
        .path(if playing {
            "icons/pause.svg"
        } else {
            "icons/play.svg"
        })
        .flex_none()
        .size(px(size))
        .ml(px(if playing { 0. } else { size * 0.11 }))
        .text_color(color)
        .with_transformation(gpui::Transformation::scale(gpui::size(scale, scale)))
}

pub struct Art {
    pub image: Option<Arc<RenderImage>>,
    pub size: f32,
    pub radius: f32,
    pub hover: f32,
    pub current: bool,
    pub playing: bool,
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
                .child(glyph(spec.playing, icon, theme::fg(), press)),
        )
}
