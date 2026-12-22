//! The queue panel: what plays now and what comes after it.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, FontWeight, MouseDownEvent, Pixels, ScrollStrategy,
    SharedString, UniformListScrollHandle, Window, div, point, prelude::*, px, uniform_list,
};

use super::{Root, artwork, duration};
use crate::theme;

const WIDTH: f32 = 372.;
const PAD: f32 = 10.;
const ROW: f32 = 52.;
const ART: f32 = 36.;
const HEIGHT: f32 = 8. * ROW;
const SHOW: Duration = Duration::from_millis(220);
const HIDE: Duration = Duration::from_millis(150);
const DRIFT: f32 = 6.;
const OPEN: &str = "queue-open";

#[derive(Default)]
pub struct View {
    pub open: bool,
    pub button: Rc<Cell<Bounds<Pixels>>>,
    scroll: UniformListScrollHandle,
}

struct Dragged(usize);

/// What follows the cursor while a track is moved.
struct Ghost(SharedString);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(240.))
            .px(px(12.))
            .py(px(7.))
            .rounded(px(10.))
            .bg(theme::card())
            .border_1()
            .border_color(theme::stroke())
            .font_family(theme::FONT)
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme::fg())
            .truncate()
            .child(self.0.clone())
    }
}

impl Root {
    pub(super) fn toggle_up_next(&mut self, cx: &mut Context<Self>) {
        let Some(now) = &self.now else {
            return;
        };
        self.queue_view.open = !self.queue_view.open;
        if self.queue_view.open {
            self.queue_view
                .scroll
                .scroll_to_item(now.index, ScrollStrategy::Top);
        }
        cx.notify();
    }

    fn queue_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let rows = range.filter_map(|index| row(index, self, cx)).collect();
        let wanted = std::mem::take(&mut *self.wanted.borrow_mut());
        if !wanted.is_empty() {
            self.request_images(wanted, cx);
        }
        rows
    }
}

pub fn render(root: &Root, cx: &mut Context<Root>) -> Option<AnyElement> {
    let now = root.now.as_ref()?;
    let open = root.queue_view.open;
    root.fades.glide(
        OPEN,
        if open { 1. } else { 0. },
        if open { SHOW } else { HIDE },
        0.,
    );
    let shown = root.fades.value_or(OPEN, 0.);
    if !open && shown <= 0.01 {
        return None;
    }
    let eased = 1. - (1. - shown).powi(3);
    let button = root.queue_view.button.get();
    let corner = point(
        button.right(),
        button.top() - px(12. - DRIFT * (1. - eased)),
    );
    let left = now.queue.len().saturating_sub(now.index + 1);
    let subtitle = if left == 0 {
        crate::i18n::tr("Similar tracks will play next").to_owned()
    } else {
        format!(
            "{left} {}",
            crate::i18n::noun(left as u64, crate::i18n::tr("tracks"))
        )
    };
    let clear = "queue-clear";
    let hover = root.fades.value(clear);
    let header = div()
        .px(px(10.))
        .pt(px(6.))
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(17.))
                        .line_height(px(22.))
                        .font_weight(FontWeight::BOLD)
                        .child(crate::i18n::tr("Next up")),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(theme::fg_2())
                        .truncate()
                        .child(subtitle),
                ),
        )
        .when(left > 0, |el| {
            el.child(
                root.fades
                    .pressable(div().id(clear), clear)
                    .flex_none()
                    .cursor_pointer()
                    .opacity(root.fades.dim(clear))
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::mix(theme::fg_2(), theme::fg(), hover))
                    .on_hover(root.fades.hover(clear))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.clear_queued(cx)))
                    .child(crate::i18n::tr("Clear")),
            )
        });
    let count = now.queue.len();
    let height = (count as f32 * ROW)
        .min(HEIGHT)
        .min((root.viewport_h - 240.).max(2. * ROW));
    let list = uniform_list(
        "queue-list",
        count,
        cx.processor(|this, range: Range<usize>, _, cx| this.queue_rows(range, cx)),
    )
    .track_scroll(&root.queue_view.scroll)
    .w_full()
    .h(px(height));

    Some(
        gpui::deferred(
            gpui::anchored()
                .position(corner)
                .anchor(gpui::Anchor::BottomRight)
                .snap_to_window_with_margin(px(12.))
                .child(
                    div()
                        .id("up-next")
                        .occlude()
                        .relative()
                        .w(px(WIDTH))
                        .p(px(PAD))
                        .rounded(px(22.))
                        .overflow_hidden()
                        .opacity(eased)
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            // The button toggles it itself.
                            if this.queue_view.open
                                && !this.queue_view.button.get().contains(&event.position)
                            {
                                this.queue_view.open = false;
                                cx.notify();
                            }
                        }))
                        .child(super::popover(22., eased))
                        .child(header)
                        .child(list),
                ),
        )
        .with_priority(2)
        .into_any_element(),
    )
}

fn row(index: usize, root: &Root, cx: &mut Context<Root>) -> Option<AnyElement> {
    let now = root.now.as_ref()?;
    let item = now.queue.get(index)?;
    let current = index == now.index;
    let key = SharedString::from(format!("queue-row-{index}"));
    let hover = root.fades.value(&key);
    let title = SharedString::from(item.title.clone());
    let ghost = title.clone();
    let body =
        root.fades
            .pressable(div().id(key.clone()), &key)
            .size_full()
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(12.))
            .cursor_pointer()
            .bg(theme::mix(
                theme::clear(),
                theme::glass_hover(),
                hover.max(if current { 0.6 } else { 0. }),
            ))
            .on_hover(root.fades.hover(key))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.play_queued(index, cx)))
            .on_drag(Dragged(index), move |_, _, _, cx| {
                cx.new(|_| Ghost(ghost.clone()))
            })
            .drag_over::<Dragged>(|style, _, _, _| style.bg(theme::glass_active()))
            .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| {
                this.move_queued(dragged.0, index, cx)
            }))
            .child(
                div()
                    .flex_none()
                    .opacity(if index < now.index { 0.5 } else { 1. })
                    .child(artwork(root.image(item.artwork.as_ref(), ART), ART, 6.)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .opacity(if index < now.index { 0.5 } else { 1. })
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if current {
                                theme::accent()
                            } else {
                                theme::fg()
                            })
                            .truncate()
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(theme::fg_2())
                            .truncate()
                            .child(item.subtitle.clone()),
                    ),
            )
            .child(if hover > 0.5 && !current {
                super::player::button(
                    format!("queue-remove-{index}"),
                    "icons/close.svg",
                    28.,
                    14.,
                    None,
                    &root.fades,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.remove_queued(index, cx)
                }))
                .into_any_element()
            } else {
                div()
                    .flex_none()
                    .text_size(px(13.))
                    .text_color(theme::fg_3())
                    .child(duration(item.duration_ms))
                    .into_any_element()
            });
    Some(
        div()
            .w_full()
            .h(px(ROW))
            .py(px(1.))
            .child(body)
            .into_any_element(),
    )
}
