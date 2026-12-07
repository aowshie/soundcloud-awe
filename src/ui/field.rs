use gpui::{App, Context, Div, Entity, Stateful, Window, div, prelude::*, px, svg};

use super::input::TextInput;
use super::{Root, glass};
use crate::theme;

pub fn field(
    id: &'static str,
    input: &Entity<TextInput>,
    icon: Option<&'static str>,
    root: &Root,
    cx: &mut Context<Root>,
) -> Stateful<Div> {
    let hovered = root.field_hovered.clone();
    let fade = root.fades.hover(id);
    let focus = input.read(cx).focus_handle().clone();
    let hover = root.fades.value(id);
    div()
        .id(id)
        .relative()
        .h(px(40.))
        .px(px(14.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(12.))
        .cursor_text()
        .text_size(px(14.))
        .on_hover(move |inside: &bool, window: &mut Window, cx: &mut App| {
            hovered.set(*inside);
            fade(inside, window, cx)
        })
        .on_click(move |_, window, cx| window.focus(&focus, cx))
        .child(glass(12., hover))
        .children(icon.map(|path| {
            svg()
                .path(path)
                .flex_none()
                .size(px(16.))
                .text_color(theme::mix(theme::fg_3(), theme::fg_2(), hover))
        }))
        .child(div().flex_1().min_w_0().child(input.clone()))
}
