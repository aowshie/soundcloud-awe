use gpui::{ClickEvent, Context, SharedString, div, point, prelude::*, px, svg};

use super::feed::link_text;
use super::{List, Page, Root, artwork, heading, side, skeleton};
use crate::api::{Item, Shelf};
use crate::theme;
use crate::theme::EDGE;

const CARD: f32 = 168.;
const CARD_GAP: f32 = 20.;
const CARD_HEIGHT: f32 = CARD + 46.;
const SHELF: f32 = CARD_HEIGHT + 46.;
const NEW_TRACKS: usize = 5;
const FADE: f32 = 120.;
const ARROW: f32 = 40.;
const EDGE_FADE: std::time::Duration = std::time::Duration::from_millis(260);
const PLAY: f32 = 44.;
pub const SLIDE: std::time::Duration = std::time::Duration::from_millis(420);
const NEW_SIZE: f32 = 56.;
const NEW_GAP: f32 = 10.;

pub fn render(root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let shelves = &root.library.shelves;
    let signed = root.library.user_id.is_some();
    let open = super::feed::side_open(root);
    let main = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(32.))
        .when(shelves.is_empty(), |el| {
            el.child(
                div()
                    .pt(px(48.))
                    .px(px(EDGE))
                    .text_color(theme::fg_3())
                    .child(crate::i18n::tr("Nothing here yet.")),
            )
        })
        .when(!shelves.is_empty(), |el| {
            el.child(super::lazy::list(
                &root.lazy,
                "home",
                &root.home_scroll.handle,
                shelves
                    .iter()
                    .map(|shelf| SharedString::from(shelf.id.clone()))
                    .collect(),
                SHELF,
                32.,
                |index| section(index, &shelves[index], root, cx),
            ))
        });
    let width = side::WIDTH + super::feed::SIDE_SPACE;
    div().flex_1().min_h_0().flex().child(
        page()
            .min_w_0()
            .track_scroll(&root.home_scroll.handle)
            .child(
                div()
                    .flex()
                    .items_start()
                    .child(main)
                    .when(signed, |el| {
                        el.child(
                            div()
                                .flex_none()
                                .pr(px(EDGE * (1. - open)))
                                .child(side::sticky(
                                    "home-side-toggle",
                                    &root.home_scroll.handle,
                                    super::feed::side_toggle(open, root, cx),
                                    root,
                                    cx,
                                )),
                        )
                    })
                    .when(signed && open > 0.01, |el| {
                        el.child(
                            div().flex_none().w(px((width + EDGE) * open)).child(
                                div()
                                    .w(px(width + EDGE))
                                    .pl(px(super::feed::SIDE_SPACE * (1. - open)))
                                    .pr(px(EDGE))
                                    .opacity(open)
                                    .child(side::sticky(
                                        "home-side",
                                        &root.home_scroll.handle,
                                        sidebar(root, cx).ml(px(super::feed::SIDE_SPACE)),
                                        root,
                                        cx,
                                    )),
                            ),
                        )
                    }),
            ),
    )
}

pub fn sidebar(root: &Root, cx: &mut Context<Root>) -> gpui::Div {
    let mut aside = div()
        .flex_none()
        .w(px(side::WIDTH))
        .flex()
        .flex_col()
        .gap(px(32.));
    let mut seen = Vec::new();
    let fresh: Vec<(usize, &Item)> = root
        .library
        .feed
        .iter()
        .enumerate()
        .filter(|(_, item)| item.track_id.is_some())
        .filter(|(_, item)| match item.user_id {
            Some(user) if !seen.contains(&user) => {
                seen.push(user);
                true
            }
            _ => false,
        })
        .take(NEW_TRACKS)
        .collect();
    if !fresh.is_empty() {
        aside = aside.child(
            side::block(12.)
                .child(side::header(
                    "new-tracks",
                    crate::i18n::tr("NEW TRACKS").into(),
                    "",
                    None,
                    root,
                    cx,
                ))
                .child(
                    div().flex().gap(px(NEW_GAP)).children(
                        fresh
                            .into_iter()
                            .map(|(index, item)| new_track(index, item, root, cx)),
                    ),
                ),
        );
    }
    if !root.library.suggested.is_empty() {
        aside = aside.child(
            side::block(12.)
                .child(side::header(
                    "suggested-refresh",
                    crate::i18n::tr("ARTISTS YOU SHOULD FOLLOW").into(),
                    crate::i18n::tr("Refresh list"),
                    Some(|this, _, cx| this.refresh_suggested(cx)),
                    root,
                    cx,
                ))
                .children(
                    root.library
                        .suggested
                        .iter()
                        .enumerate()
                        .map(|(index, person)| {
                            side::person_row(
                                "suggested",
                                index,
                                person,
                                Some(crate::i18n::tr("Follow")),
                                root,
                                cx,
                            )
                        }),
                ),
        );
    }
    let likes = root.shelf_items("likes");
    if !likes.is_empty() {
        aside = aside.child(
            side::block(12.)
                .child(side::header(
                    "home-likes-all",
                    format!(
                        "{} {}",
                        root.library.liked.len(),
                        crate::i18n::noun(
                            root.library.liked.len() as u64,
                            crate::i18n::tr("likes")
                        )
                        .to_uppercase()
                    ),
                    crate::i18n::tr("View all"),
                    Some(|this, _, cx| this.open_likes(cx)),
                    root,
                    cx,
                ))
                .children(likes.iter().take(3).enumerate().map(|(index, item)| {
                    side::track_row("home-like", List::MyLikes, index, item, true, root, cx)
                })),
        );
    }
    let history = root.shelf_items("recent");
    if !history.is_empty() {
        aside = aside.child(
            side::block(12.)
                .child(side::header(
                    "history-all",
                    crate::i18n::tr("LISTENING HISTORY").into(),
                    crate::i18n::tr("View all"),
                    Some(|this, _, cx| this.open(Page::Library(super::Lib::History), cx)),
                    root,
                    cx,
                ))
                .children(history.iter().take(3).enumerate().map(|(index, item)| {
                    side::track_row("home-history", List::History, index, item, true, root, cx)
                })),
        );
    }
    aside
}

fn new_track(index: usize, item: &Item, root: &Root, cx: &mut Context<Root>) -> gpui::AnyElement {
    let key = SharedString::from(format!("new-track-{index}"));
    let current = item.track_id.is_some() && root.current_track() == item.track_id;
    let hover = root.fades.value(&key);
    super::menu::context(root.fades.pressable(div().id(key.clone()), &key), item, cx)
        .flex_none()
        .w(px(NEW_SIZE))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .opacity(root.fades.dim(&key))
        .on_hover(root.fades.hover(key))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if current {
                this.toggle(cx);
            } else {
                this.play_list(List::Feed, index, cx);
            }
        }))
        .child(
            div()
                .relative()
                .size(px(NEW_SIZE))
                .rounded_full()
                .overflow_hidden()
                .bg(theme::card())
                .child(artwork(
                    root.image(item.artwork.as_ref(), NEW_SIZE),
                    NEW_SIZE,
                    NEW_SIZE / 2.,
                ))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_full()
                        .bg(theme::shade(0.35))
                        .opacity(hover.max(if current { 1. } else { 0. })),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(2.))
                        .right(px(2.))
                        .size(px(10.))
                        .rounded_full()
                        .border_2()
                        .border_color(theme::bg())
                        .bg(theme::accent()),
                ),
        )
        .child(
            div()
                .w_full()
                .truncate()
                .text_center()
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(theme::mix(theme::fg_2(), theme::fg(), hover))
                .child(item.subtitle.clone()),
        )
        .into_any_element()
}

pub fn placeholder() -> impl IntoElement {
    page().children((0..3).map(|_| {
        div()
            .px(px(EDGE))
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(skeleton(240., 24.))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(20.))
                    .overflow_hidden()
                    .children((0..10).map(|_| {
                        div()
                            .flex_none()
                            .w(px(CARD))
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(div().size(px(CARD)).rounded(px(12.)).bg(theme::card()))
                            .child(skeleton(120., 12.))
                            .child(skeleton(80., 12.))
                    })),
            )
    }))
}

fn page() -> gpui::Stateful<gpui::Div> {
    div()
        .id("home")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .pt(px(72.))
        .pb(px(112.))
        .flex()
        .flex_col()
        .gap(px(32.))
}

/// The cards on screen when a shelf is scrolled by `offset`, and one more on each side.
fn visible(offset: f32, width: f32, count: usize) -> std::ops::Range<usize> {
    let step = CARD + CARD_GAP;
    let first = ((offset - EDGE) / step).floor() as usize;
    let last = ((offset + width - EDGE) / step).ceil() as usize;
    let end = (last + 1).min(count);
    first.saturating_sub(1).min(end)..end
}

fn section(
    shelf_index: usize,
    shelf: &Shelf,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::AnyElement {
    let handle = root.shelf_scroll(&shelf.id);
    let slide = format!("shelf-x-{}", shelf.id);
    if root.fades.moving(&slide) {
        handle.set_offset(point(px(root.fades.value(&slide)), px(0.)));
    }
    if f32::from(handle.bounds().size.width) <= 0. {
        let entity = cx.entity_id();
        cx.defer(move |cx| cx.notify(entity));
    }
    let offset = -f32::from(handle.offset().x);
    let max = f32::from(handle.max_offset().x).max(0.);
    let left = offset > 1.;
    let right = offset < max - 1.;
    let edge = |name: &str, on: bool| {
        let key = format!("shelf-{name}-{}", shelf.id);
        let target = if on { 1. } else { 0. };
        root.fades.tween(key.clone(), target, EDGE_FADE, target);
        root.fades.value_or(&key, target)
    };
    let left_alpha = edge("lf", left);
    let right_alpha = edge("rf", right);
    let fade = |angle: f32| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(FADE))
            .bg(gpui::linear_gradient(
                angle,
                gpui::linear_color_stop(theme::fade(theme::bg(), 0.), 0.),
                gpui::linear_color_stop(theme::bg(), 1.),
            ))
    };
    let arrow = |forward: bool, root: &Root, cx: &mut Context<Root>| {
        let key = SharedString::from(format!(
            "shelf-{}-{}",
            if forward { "next" } else { "prev" },
            shelf.id
        ));
        let id = shelf.id.clone();
        let enabled = if forward { right } else { left };
        let alpha = if forward { 1. } else { left_alpha };
        let hovered = if enabled { root.fades.value(&key) } else { 0. };
        root.fades
            .pressable(div().id(key.clone()), &key)
            .absolute()
            .top(px((CARD - ARROW) / 2.))
            .when(forward, |el| el.right(px(EDGE - 8.)))
            .when(!forward, |el| el.left(px(EDGE - 8.)))
            .size(px(ARROW))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .when(enabled, |el| el.cursor_pointer())
            .occlude()
            .bg(theme::mix(theme::player(), theme::player_hover(), hovered))
            .opacity(alpha * if enabled { root.fades.dim(&key) } else { 0.4 })
            .on_hover(root.fades.hover(key))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if enabled {
                    this.slide_shelf(&id, forward, cx)
                }
            }))
            .child(
                svg()
                    .path(if forward {
                        "icons/chevron_right.svg"
                    } else {
                        "icons/back.svg"
                    })
                    .size(px(18.))
                    .text_color(theme::fg()),
            )
    };
    let width = match f32::from(handle.bounds().size.width) {
        width if width > 0. => width,
        _ => root.viewport,
    };
    let count = shelf.items.len();
    let shown = visible(offset, width, count);
    // A click on the arrow slides by most of a page: its covers are asked for in advance.
    let page = shown.len();
    let near = shown.start.saturating_sub(page)..(shown.end + page).min(count);
    for item in &shelf.items[near] {
        root.image(item.artwork.as_ref(), CARD);
    }
    let blank = |cards: usize| {
        (cards > 0).then(|| {
            div()
                .flex_none()
                .w(px(cards as f32 * (CARD + CARD_GAP) - CARD_GAP))
        })
    };
    let row = div()
        .id(SharedString::from(shelf.id.clone()))
        .min_h(px(CARD_HEIGHT))
        .flex()
        .gap(px(20.))
        .px(px(EDGE))
        .overflow_x_scroll()
        .track_scroll(&handle)
        .children(blank(shown.start))
        .children(
            shown
                .clone()
                .map(|index| card(shelf_index, index, &shelf.items[index], root, cx)),
        )
        .children(blank(count - shown.end))
        .child(div().flex_none().w(px(EDGE - 20.)));
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(
            div()
                .px(px(EDGE))
                .child(heading(crate::i18n::shelf(&shelf.title))),
        )
        .child(
            div()
                .relative()
                .child(row)
                .children(cfg!(target_os = "macos").then(|| root.swipe.row(handle.clone())))
                .child(fade(270.).left_0().opacity(left_alpha))
                .child(fade(90.).right_0().opacity(right_alpha))
                .when(left_alpha > 0.01, |el| el.child(arrow(false, root, cx)))
                .when(left || right, |el| el.child(arrow(true, root, cx))),
        )
        .into_any_element()
}

fn card(
    shelf: usize,
    index: usize,
    item: &Item,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::AnyElement {
    let playable = item.track_id.is_some();
    let set = item.track_id.is_none() && item.id.contains("playlist");
    let target = root.item_page(item);
    let current =
        (playable && root.current_track() == item.track_id) || (set && root.playing_set(item));
    let playing =
        current && (root.status.playing || root.now.as_ref().is_some_and(|now| now.loading));
    let button = SharedString::from(format!("card-play-{shelf}-{index}"));
    let chosen = item.clone();
    let key = SharedString::from(format!("card-{shelf}-{index}"));
    let hover = root.fades.value(&key);
    let shown = hover.max(if current { 1. } else { 0. });
    let art = super::menu::context(root.fades.pressable(div().id(key.clone()), &key), item, cx)
        .relative()
        .size(px(CARD))
        .rounded(px(12.))
        .overflow_hidden()
        .opacity(root.fades.dim(&key))
        .when(playable || target.is_some(), |el| el.cursor_pointer())
        .on_hover(root.fades.hover(key.clone()))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if current && playable {
                this.toggle(cx);
            } else if playable {
                this.play_shelf(shelf, index, cx);
            } else if let Some(page) = target {
                this.open(page, cx);
            }
        }))
        .child(artwork(root.image(item.artwork.as_ref(), CARD), CARD, 12.))
        .when(playable || set, |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme::shade(0.3))
                    .opacity(shown)
                    .child(
                        root.fades
                            .pressable(div().id(button.clone()), &button)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                if set {
                                    cx.stop_propagation();
                                    this.play_set(chosen.clone(), cx);
                                }
                            }))
                            .size(px(PLAY))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(theme::fg())
                            .child(super::cover::glyph(
                                playing,
                                current && root.buffering(),
                                18.,
                                theme::bg(),
                                root.fades.pressed(&key),
                            )),
                    ),
            )
        })
        .children(super::cover::quick_actions(
            &format!("card-{shelf}-{index}"),
            item,
            hover,
            root,
            cx,
        ));
    div()
        .flex_none()
        .w(px(CARD))
        .flex()
        .flex_col()
        .child(art)
        .child(div().mt(px(8.)).child(link_text(
            format!("card-title-{shelf}-{index}"),
            item.title.clone(),
            target,
            14.,
            20.,
            theme::fg(),
            true,
            root,
            cx,
        )))
        .child(link_text(
            format!("card-artist-{shelf}-{index}"),
            item.subtitle.clone(),
            item.user_id.map(Page::User),
            13.,
            18.,
            theme::fg_2(),
            false,
            root,
            cx,
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cards_near_the_screen_are_built() {
        assert_eq!(visible(0., 1000., 0), 0..0);
        assert_eq!(visible(0., 1000., 3), 0..3);
        let step = CARD + CARD_GAP;
        for offset in 0..6000 {
            let offset = offset as f32;
            let shown = visible(offset, 1000., 40);
            assert!(shown.len() < 10);
            for index in 0..40 {
                let left = EDGE + index as f32 * step - offset;
                if left + CARD > 0. && left < 1000. {
                    assert!(shown.contains(&index), "{index} at {offset}");
                }
            }
        }
    }
}
