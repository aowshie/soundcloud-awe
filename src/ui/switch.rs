use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, ClickEvent, Context, FontWeight, SharedString, Window, div, prelude::*, px, svg};

use super::Root;
use crate::theme;

const HEIGHT: f32 = 28.;
const SLIDE: Duration = Duration::from_millis(320);

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub type Spans = Rc<RefCell<HashMap<SharedString, Vec<(f32, f32)>>>>;

pub struct Choice {
    pub label: SharedString,
    pub badge: Option<SharedString>,
    pub icon: Option<&'static str>,
    pub active: bool,
    pub on_click: Click,
}

pub fn render(
    id: &str,
    text: f32,
    choices: Vec<Choice>,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::AnyElement {
    let fades = &root.fades;
    let id = SharedString::from(id.to_owned());
    let active = choices.iter().position(|choice| choice.active);
    let span = active.and_then(|index| {
        root.switch_spans
            .borrow()
            .get(&id)
            .and_then(|spans| spans.get(index).copied())
    });
    let pill = span.map(|(x, w)| {
        let x_key = format!("{id}-pill-x");
        let w_key = format!("{id}-pill-w");
        fades.glide(x_key.clone(), x, SLIDE, x);
        fades.glide(w_key.clone(), w, SLIDE, w);
        div()
            .absolute()
            .top_0()
            .left(px(fades.value_or(&x_key, x)))
            .w(px(fades.value_or(&w_key, w)))
            .h(px(HEIGHT))
            .rounded_full()
            .bg(theme::glass_active())
    });
    let store = root.switch_spans.clone();
    let entity = cx.entity_id();
    let key = id.clone();
    let row = div()
        .flex()
        .items_center()
        .gap(px(4.))
        .on_children_prepainted(move |children, _, cx| {
            let Some(first) = children.first() else {
                return;
            };
            let spans: Vec<(f32, f32)> = children
                .iter()
                .map(|bounds| {
                    (
                        f32::from(bounds.origin.x - first.origin.x),
                        f32::from(bounds.size.width),
                    )
                })
                .collect();
            let mut map = store.borrow_mut();
            let same = map.get(&key).is_some_and(|old| {
                old.len() == spans.len()
                    && old
                        .iter()
                        .zip(&spans)
                        .all(|(a, b)| (a.0 - b.0).abs() < 0.5 && (a.1 - b.1).abs() < 0.5)
            });
            if !same {
                map.insert(key.clone(), spans);
                cx.notify(entity);
            }
        })
        .children(choices.into_iter().enumerate().map(|(index, choice)| {
            let item = SharedString::from(format!("{id}-{index}"));
            let hover = fades.value(&item);
            let color = if choice.active {
                theme::fg()
            } else {
                theme::mix(theme::fg_2(), theme::fg(), hover)
            };
            fades
                .pressable(div().id(item.clone()), &item)
                .opacity(fades.dim(&item))
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(HEIGHT))
                .px(px(12.))
                .text_size(px(text))
                .text_color(color)
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .occlude()
                .on_hover(fades.hover(item))
                .on_click(choice.on_click)
                .children(
                    choice
                        .icon
                        .map(|path| svg().path(path).size(px(16.)).flex_none().text_color(color)),
                )
                .child(choice.label)
                .children(
                    choice
                        .badge
                        .map(|badge| div().text_color(theme::fg_3()).child(badge)),
                )
        }));
    div()
        .relative()
        .children(pill)
        .child(row)
        .into_any_element()
}
