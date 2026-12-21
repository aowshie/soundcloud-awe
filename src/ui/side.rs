use gpui::{ClickEvent, Context, FontWeight, SharedString, Window, div, prelude::*, px, svg};

use super::feed::{compact, link_text};
use super::peek::Peekable;
use super::player::button;
use super::{List, Page, Root, ago, artwork};
use crate::api::{Item, Profile, UserComment};
use crate::theme;

pub const WIDTH: f32 = 320.;
const STICK_TOP: f32 = 72.;
const STICK_BOTTOM: f32 = 112.;

pub type Sticky =
    std::rc::Rc<std::cell::RefCell<std::collections::HashMap<&'static str, (f32, f32)>>>;

pub fn sticky(
    id: &'static str,
    scroll: &gpui::ScrollHandle,
    element: impl IntoElement,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::AnyElement {
    let scrolled = -f32::from(scroll.offset().y);
    let view = root.viewport_h;
    let content = f32::from(scroll.max_offset().y).max(0.) + view;
    let measured = root.sticky.borrow().get(id).copied();
    let shift = measured.map_or(0., |(top, height)| {
        let limit = (content - STICK_BOTTOM - top - height).max(0.);
        (scrolled + STICK_TOP - top).clamp(0., limit)
    });
    let handle = scroll.clone();
    let store = root.sticky.clone();
    let entity = cx.entity_id();
    div()
        .flex_none()
        .on_children_prepainted(move |children, _, cx| {
            let Some(bounds) = children.first() else {
                return;
            };
            let top = f32::from(bounds.origin.y) - f32::from(handle.offset().y) - shift;
            let height = f32::from(bounds.size.height);
            let mut map = store.borrow_mut();
            let same = map
                .get(id)
                .is_some_and(|old| (old.0 - top).abs() < 0.5 && (old.1 - height).abs() < 0.5);
            if !same {
                map.insert(id, (top, height));
                cx.notify(entity);
            }
        })
        .child(div().relative().top(px(shift)).child(element))
        .into_any_element()
}
const ART: f32 = 48.;

pub type Action = fn(&mut Root, &mut Window, &mut Context<Root>);

pub fn header(
    id: &'static str,
    title: String,
    link: &'static str,
    action: Option<Action>,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::AnyElement {
    if link == crate::i18n::tr("View all")
        && let Some(action) = action
    {
        let hover = root.fades.value(id);
        return root
            .fades
            .pressable(div().id(id), id)
            .opacity(root.fades.dim(id))
            .flex()
            .items_center()
            .justify_between()
            .cursor_pointer()
            .on_hover(root.fades.hover(id))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| action(this, window, cx)))
            .child(title_line(title).text_color(theme::mix(theme::fg_2(), theme::fg(), hover)))
            .child(
                svg()
                    .path("icons/chevron_right.svg")
                    .size(px(16.))
                    .text_color(theme::mix(theme::fg_3(), theme::fg(), hover)),
            )
            .into_any_element();
    }
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(title_line(title).text_color(theme::fg_2()))
        .children(action.map(|action| {
            root.fades
                .pressable(div().id(id), id)
                .opacity(root.fades.dim(id))
                .cursor_pointer()
                .text_size(px(13.))
                .line_height(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::mix(theme::fg_3(), theme::fg(), root.fades.value(id)))
                .on_hover(root.fades.hover(id))
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, window, cx| action(this, window, cx)),
                )
                .child(link)
        }))
        .into_any_element()
}

fn title_line(title: String) -> gpui::Div {
    let line = div()
        .text_size(px(13.))
        .line_height(px(18.))
        .font_weight(FontWeight::BOLD);
    line.child(title)
}

pub fn block(gap: f32) -> gpui::Div {
    div().flex().flex_col().gap(px(gap))
}

pub fn count(value: Option<u64>) -> String {
    value.map(compact).unwrap_or_default()
}

fn icon_stat(path: &'static str, value: Option<u64>) -> Option<impl IntoElement> {
    value.map(|value| {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(svg().path(path).size(px(12.)).text_color(theme::fg_3()))
            .child(compact(value))
    })
}

fn stats_line() -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(theme::fg_3())
}

pub fn track_row(
    prefix: &str,
    list: List,
    index: usize,
    item: &Item,
    stats: bool,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::AnyElement {
    let key = SharedString::from(format!("{prefix}-{index}"));
    let hover = root.fades.value(&key);
    let track_id = item.track_id;
    let current = track_id.is_some() && root.current_track() == track_id;
    let playing = current && root.status.playing;
    let liked = track_id.is_some_and(|id| root.library.liked.contains(&id));
    let play_key = format!("{prefix}-play-{index}");
    let art = super::cover::art(
        &play_key,
        super::cover::Art {
            image: root.image(item.artwork.as_ref(), ART),
            size: ART,
            radius: 8.,
            hover,
            current,
            playing,
            loading: current && root.buffering(),
        },
        root,
    )
    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
        if current {
            this.toggle(cx);
        } else {
            this.play_list(list, index, cx);
        }
    }));
    let mut text = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(link_text(
            format!("{prefix}-artist-{index}"),
            item.subtitle.clone(),
            item.user_id.map(Page::User),
            13.,
            18.,
            theme::fg_2(),
            false,
            root,
            cx,
        ))
        .child(link_text(
            format!("{prefix}-title-{index}"),
            item.title.clone(),
            root.item_page(item),
            14.,
            20.,
            theme::fg(),
            true,
            root,
            cx,
        ));
    if stats {
        text = text.child(
            stats_line()
                .pt(px(2.))
                .children(icon_stat("icons/play.svg", item.plays))
                .children(icon_stat("icons/heart.svg", item.likes))
                .children(icon_stat("icons/repeat.svg", item.reposts))
                .children(icon_stat("icons/comment.svg", item.comments)),
        );
    }
    super::menu::context(div().id(key.clone()), item, cx)
        .flex()
        .items_center()
        .gap(px(12.))
        .on_hover(root.fades.hover(key))
        .child(art)
        .child(text)
        .when(track_id.is_some(), |el| {
            el.child(
                div()
                    .flex_none()
                    .opacity(hover)
                    .child(super::menu::more_button(
                        format!("{prefix}-more-{index}"),
                        32.,
                        16.,
                        item,
                        root,
                        cx,
                    )),
            )
        })
        .children(track_id.zip(item.permalink.clone()).map(|(id, link)| {
            let copied = root.copied == Some(id);
            div()
                .flex_none()
                .opacity(hover.max(if copied { 1. } else { 0. }))
                .child(
                    super::player::link_button(
                        format!("{prefix}-copy-{index}"),
                        32.,
                        16.,
                        root.copied_stamp(id),
                        &root.fades,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| this.copy_link(id, link.clone(), cx),
                    )),
                )
        }))
        .children(track_id.map(|id| {
            div()
                .flex_none()
                .opacity(hover.max(if liked { 1. } else { 0. }))
                .child(
                    button(
                        format!("{prefix}-like-{index}"),
                        if liked {
                            "icons/heart_fill.svg"
                        } else {
                            "icons/heart.svg"
                        },
                        32.,
                        16.,
                        liked.then(theme::icon_hover),
                        &root.fades,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            this.toggle_like_for(id, window, cx)
                        },
                    )),
                )
        }))
        .into_any_element()
}

pub fn follow_button(
    id: SharedString,
    user: u64,
    label: &'static str,
    root: &Root,
    cx: &mut Context<Root>,
) -> impl IntoElement {
    let following = root.library.followings.contains(&user);
    let hover = root.fades.value(&id);
    root.fades
        .pressable(div().id(id.clone()), &id)
        .flex_none()
        .h(px(32.))
        .px(px(14.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .cursor_pointer()
        .text_size(px(13.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .opacity(root.fades.dim(&id))
        .map(|el| {
            if following {
                el.bg(theme::mix(theme::glass(), theme::glass_hover(), hover))
                    .text_color(theme::fg())
                    .child(crate::i18n::tr("Following"))
            } else {
                el.bg(theme::mix(theme::fg(), theme::fg_2(), hover * 0.3))
                    .text_color(theme::bg())
                    .child(label)
            }
        })
        .on_hover(root.fades.hover(id))
        .on_click(
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.toggle_follow(user, window, cx)
            }),
        )
}

pub fn person_row(
    prefix: &str,
    index: usize,
    person: &Profile,
    follow: Option<&'static str>,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::AnyElement {
    let key = SharedString::from(format!("{prefix}-{index}"));
    let hover = root.fades.value(&key);
    let id = person.id;
    let me = root.library.user_id == Some(id);
    let main = root
        .fades
        .pressable(div().id(key.clone()), &key)
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(12.))
        .cursor_pointer()
        .opacity(root.fades.dim(&key))
        .peek(id, key.clone(), root, cx)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open(Page::User(id), cx)))
        .child(
            div()
                .flex_none()
                .size(px(ART))
                .rounded_full()
                .overflow_hidden()
                .bg(theme::card())
                .child(artwork(
                    root.image(person.avatar.as_ref(), ART),
                    ART,
                    ART / 2.,
                )),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .truncate()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::mix(theme::fg(), theme::fg_2(), hover * 0.5))
                        .child(person.name.clone()),
                )
                .child(
                    stats_line()
                        .children(icon_stat("icons/user.svg", person.followers))
                        .children(icon_stat("icons/tracks.svg", person.tracks)),
                ),
        );
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(main)
        .when_some(follow.filter(|_| !me), |el, label| {
            el.child(follow_button(
                SharedString::from(format!("{prefix}-follow-{index}")),
                id,
                label,
                root,
                cx,
            ))
        })
        .into_any_element()
}

const FACE: f32 = 40.;
const FACE_OVERLAP: f32 = 6.;

pub fn faces(
    prefix: &str,
    people: &[Profile],
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::AnyElement {
    div()
        .flex()
        .items_center()
        .children(people.iter().enumerate().map(|(index, person)| {
            let key = SharedString::from(format!("{prefix}-{index}"));
            let hover = root.fades.value(&key);
            let id = person.id;
            root.fades
                .pressable(div().id(key.clone()), &key)
                .flex_none()
                .size(px(FACE))
                .when(index > 0, |el| el.ml(px(-FACE_OVERLAP)))
                .mt(px(-3. * hover))
                .rounded_full()
                .overflow_hidden()
                .border_2()
                .border_color(theme::bg())
                .bg(theme::card())
                .cursor_pointer()
                .opacity(root.fades.dim(&key))
                .peek(id, key.clone(), root, cx)
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.open(Page::User(id), cx)),
                )
                .child(artwork(
                    root.image(person.avatar.as_ref(), FACE),
                    FACE - 4.,
                    (FACE - 4.) / 2.,
                ))
        }))
        .into_any_element()
}

pub fn comment_row(
    index: usize,
    comment: &UserComment,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .min_w_0()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(theme::fg_3())
                        .child(div().flex_none().child("on"))
                        .child(link_text(
                            format!("side-comment-{index}"),
                            comment.track.clone(),
                            comment.track_id.map(Page::Track),
                            13.,
                            18.,
                            theme::fg_2(),
                            true,
                            root,
                            cx,
                        )),
                )
                .when(!comment.created.is_empty(), |el| {
                    el.child(
                        div()
                            .flex_none()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(theme::fg_3())
                            .child(ago(&comment.created)),
                    )
                }),
        )
        .child(
            super::select::text(
                format!("side-comment-body-{index}"),
                format!("\u{201c}{}\u{201d}", comment.body),
                false,
                root,
                cx,
            )
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(theme::fg())
            .line_clamp(3),
        )
        .into_any_element()
}
