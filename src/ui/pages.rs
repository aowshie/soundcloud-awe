use gpui::{ClickEvent, Context, FontWeight, SharedString, div, prelude::*, px, svg};

use super::feed::{self, compact, link_text};
use super::peek::Peekable;
use super::player::button;
use super::{
    HERO, List, Page, People, Root, Scope, ago, artwork, duration, glass, heading, side, skeleton,
};
use crate::api::{CommentEntry, CommentSort, Item, Profile, Tab};
use crate::theme;

const ART: f32 = 168.;
const AVATAR: f32 = 36.;
const PERSON: f32 = 96.;
const TILE: f32 = 160.;
const WAVE: f32 = 64.;
const FIELD: f32 = 44.;
const SIDE: f32 = 320.;
const PLAY: f32 = 56.;
const CLAMP: usize = 5;
const LONG: usize = 360;

pub fn page(id: &'static str, root: &Root) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&root.detail_scroll.handle)
        .px(px(theme::EDGE))
        .pt(px(72.))
        .pb(px(112.))
        .flex()
        .flex_col()
        .gap(px(24.))
}

fn section(title: &'static str) -> impl IntoElement {
    div()
        .text_size(px(20.))
        .line_height(px(28.))
        .font_weight(FontWeight::BOLD)
        .child(title)
}

fn loading() -> impl IntoElement {
    div()
        .flex()
        .gap(px(24.))
        .child(
            div()
                .flex_none()
                .size(px(ART))
                .rounded(px(12.))
                .bg(theme::card()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .pt(px(8.))
                .child(skeleton(160., 14.))
                .child(skeleton(320., 28.))
                .child(skeleton(200., 14.)),
        )
}

/// Copies the track's title: the icon becomes a check and "Copied" shows for a moment.
fn title_copy(title: String, root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let key = "detail-title-copy";
    let copied = root.copied == Some(super::TITLE_COPY);
    let note = "detail-title-copied";
    root.fades.glide(
        note,
        if copied { 1. } else { 0. },
        std::time::Duration::from_millis(160),
        0.,
    );
    let shown = root.fades.value(note);
    let hover = root.fades.value(key);
    root.fades
        .pressable(div().id(key), key)
        .flex_none()
        // Segoe's small letters sit below the middle of the line, San Francisco's do not.
        .mt(px(if cfg!(target_os = "macos") { 6. } else { 8. }))
        .h(px(24.))
        .px(px(4.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded_full()
        .cursor_pointer()
        .opacity(root.fades.dim(key))
        .on_hover(root.fades.hover(key))
        .on_click(
            cx.listener(move |this, _: &ClickEvent, _, cx| this.copy_title(title.clone(), cx)),
        )
        .child(
            svg()
                .path(if copied {
                    "icons/check.svg"
                } else {
                    "icons/copy.svg"
                })
                .flex_none()
                .size(px(16.))
                .text_color(if copied {
                    theme::fg()
                } else {
                    theme::mix(theme::fg_3(), theme::fg(), hover)
                }),
        )
        .when(shown > 0.01, |el| {
            el.child(
                div()
                    .flex_none()
                    .opacity(shown)
                    .text_size(px(13.))
                    .line_height(px(16.))
                    .text_color(theme::fg_2())
                    .child(crate::i18n::tr("Copied")),
            )
        })
}

/// A big cover: a click shows it larger, a right click offers to copy or save it.
fn cover(
    id: &'static str,
    image: gpui::AnyElement,
    url: Option<String>,
    name: String,
    cx: &mut Context<Root>,
) -> impl IntoElement {
    let Some(url) = url else {
        return div().flex_none().child(image);
    };
    let menu_url = url.clone();
    div().flex_none().child(
        div()
            .id(id)
            .cursor_pointer()
            .on_click({
                let name = name.clone();
                cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.picture.viewer_name = name.clone();
                    this.open_viewer(url.clone(), cx)
                })
            })
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_image_menu(menu_url.clone(), name.clone(), event.position, cx)
                }),
            )
            .child(image),
    )
}

/// Text that can be selected, its blank lines left out.
fn paragraph(id: &str, text: &str, root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let text = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(40)
        .collect::<Vec<_>>()
        .join("\n");
    super::select::text(SharedString::from(id.to_owned()), text, false, root, cx)
        .text_size(px(14.))
        .line_height(px(22.))
        .text_color(theme::fg_2())
}

#[allow(clippy::too_many_arguments)]
fn stat_link(
    id: &'static str,
    value: Option<u64>,
    label: &'static str,
    page: Option<Page>,
    tab: Option<Tab>,
    root: &Root,
    cx: &mut Context<Root>,
) -> Option<impl IntoElement> {
    let hover = root.fades.value(id);
    value.map(|value| {
        root.fades
            .pressable(div().id(id), id)
            .flex()
            .items_baseline()
            .gap(px(4.))
            .cursor_pointer()
            .opacity(root.fades.dim(id))
            .on_hover(root.fades.hover(id))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(page) = page {
                    this.open(page, cx);
                } else if let Some(tab) = tab {
                    this.select_tab(tab, cx);
                }
            }))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::fg())
                    .child(compact(value)),
            )
            .child(
                div()
                    .text_color(theme::mix(theme::fg_3(), theme::fg_2(), hover))
                    .child(crate::i18n::noun(value, label)),
            )
    })
}

fn stat(value: Option<u64>, label: &'static str) -> Option<impl IntoElement> {
    value.map(|value| {
        div()
            .flex()
            .items_baseline()
            .gap(px(4.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::fg())
                    .child(compact(value)),
            )
            .child(
                div()
                    .text_color(theme::fg_3())
                    .child(crate::i18n::noun(value, label)),
            )
    })
}

pub fn track(root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let view = root.track_view.as_ref();
    let body = page("track-page", root);
    let Some(detail) = view.and_then(|view| view.detail.as_ref()) else {
        return body.child(if view.is_some_and(|view| view.loading) {
            loading().into_any_element()
        } else {
            div()
                .text_color(theme::fg_3())
                .child(crate::i18n::tr("This track is unavailable."))
                .into_any_element()
        });
    };
    let item = &detail.item;
    let track_id = item.track_id.unwrap_or(0);
    let current = root.current_track() == item.track_id;
    let playing =
        current && (root.status.playing || root.now.as_ref().is_some_and(|now| now.loading));
    let total = if current && root.status.duration_ms > 0 {
        root.status.duration_ms
    } else {
        item.duration_ms
    };
    let position = if current {
        root.status.position_ms.min(total)
    } else {
        0
    };
    let byline = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .child(link_text(
            "detail-artist".into(),
            item.subtitle.clone(),
            item.user_id.map(Page::User),
            15.,
            20.,
            theme::fg_2(),
            false,
            root,
            cx,
        ))
        .when(!detail.created.is_empty(), |el| {
            el.child(
                div()
                    .flex_none()
                    .text_size(px(15.))
                    .line_height(px(20.))
                    .text_color(theme::fg_3())
                    .child(format!("\u{b7} {}", ago(&detail.created))),
            )
        });
    let top = div()
        .flex()
        .items_start()
        .gap(px(16.))
        .child(big_play(
            "detail-play",
            List::Detail,
            current,
            playing,
            root,
            cx,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(6.))
                        .child(
                            super::select::text(
                                "detail-title",
                                item.title.clone(),
                                false,
                                root,
                                cx,
                            )
                            .min_w_0()
                            .text_size(px(28.))
                            .line_height(px(36.))
                            .font_weight(FontWeight::BOLD)
                            .line_clamp(2)
                            .text_color(theme::fg()),
                        )
                        .child(title_copy(item.title.clone(), root, cx)),
                )
                .child(byline),
        );
    let wave = div()
        .h(px(WAVE))
        .flex()
        .items_end()
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .relative()
                .child(feed::wave("detail", List::Detail, 0, root, item, cx))
                .children(view.and_then(|view| wave_marks(item, view, root))),
        )
        .when(total > 0, |el| {
            el.child(
                div()
                    .flex_none()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(theme::fg_3())
                    .child(format!("{} / {}", duration(position), duration(total))),
            )
        });
    let liked = root.library.liked.contains(&track_id);
    let like_key = "detail-like";
    let like = root
        .fades
        .pressable(div().id(like_key), like_key)
        .flex_none()
        .h(px(FIELD))
        .px(px(16.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded_full()
        .cursor_pointer()
        .bg(theme::mix(
            theme::glass(),
            theme::glass_hover(),
            root.fades.value(like_key),
        ))
        .opacity(root.fades.dim(like_key))
        .on_hover(root.fades.hover(like_key))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.toggle_like_for(track_id, window, cx)
        }))
        .child(
            svg()
                .path(if liked {
                    "icons/heart_fill.svg"
                } else {
                    "icons/heart.svg"
                })
                .size(px(16.))
                .text_color(if liked {
                    theme::icon_hover()
                } else {
                    theme::fg_2()
                }),
        )
        .child(
            div()
                .text_size(px(13.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(
                    item.likes
                        .map(compact)
                        .unwrap_or_else(|| crate::i18n::tr("Like").into()),
                ),
        );
    let copy = item.permalink.clone().map(|link| {
        let key = "detail-copy";
        root.fades
            .pressable(div().id(key), key)
            .flex_none()
            .size(px(FIELD))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .bg(theme::mix(
                theme::glass(),
                theme::glass_hover(),
                root.fades.value(key),
            ))
            .opacity(root.fades.dim(key))
            .on_hover(root.fades.hover(key))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.copy_link(track_id, link.clone(), cx)
            }))
            .child(super::player::link_glyph(
                key.into(),
                18.,
                if root.copied == Some(track_id) {
                    theme::fg()
                } else {
                    theme::fg_2()
                },
                root.copied_stamp(track_id),
            ))
    });
    let bar = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(like)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(feed::comment_field(track_id, FIELD, true, None, root, cx)),
        )
        .children(copy)
        .child({
            let key = "detail-more";
            let hover = root.fades.value(key);
            let chosen = item.clone();
            root.fades
                .pressable(div().id(key), key)
                .flex_none()
                .size(px(FIELD))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .bg(theme::mix(theme::glass(), theme::glass_hover(), hover))
                .opacity(root.fades.dim(key))
                .on_hover(root.fades.hover(key))
                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    this.open_menu(chosen.clone(), event.position(), cx)
                }))
                .child(
                    svg()
                        .path("icons/more.svg")
                        .size(px(18.))
                        .text_color(theme::mix(theme::fg_2(), theme::fg(), hover)),
                )
        })
        .when(
            item.user_id.is_some() && item.user_id == root.library.user_id,
            |el| {
                el.child(
                    pill(
                        "detail-edit",
                        "icons/edit.svg",
                        crate::i18n::tr("Edit").into(),
                        false,
                        None,
                        root,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            this.edit_track(track_id, window, cx)
                        },
                    )),
                )
            },
        );
    let meta = div()
        .flex()
        .items_center()
        .gap(px(16.))
        .text_size(px(13.))
        .line_height(px(16.))
        .children(stat(item.plays, crate::i18n::tr("plays")))
        .children(stat(item.comments, crate::i18n::tr("comments")))
        .children(stat(detail.reposts, crate::i18n::tr("reposts")));
    let tips = view.is_some_and(|view| !view.timed.is_empty())
        && item.duration_ms > 0
        && !(item.track_id.is_some() && root.comment.track == item.track_id);
    let tip_target = if tips { 1. } else { 0. };
    root.fades.glide(
        "wave-tip-room",
        tip_target,
        std::time::Duration::from_millis(280),
        tip_target,
    );
    let tip_room = root.fades.value_or("wave-tip-room", tip_target);
    let hero = div()
        .relative()
        .flex_none()
        .flex()
        .gap(px(24.))
        .p(px(24.))
        .rounded(px(HERO_RADIUS))
        .bg(theme::glass())
        .children(ambient(item.artwork.as_ref(), root, HERO_RADIUS))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(px(HERO))
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(top)
                .child(div().flex_1().flex().items_end().child(meta))
                .child(wave.mb(px(TIP_ROOM * tip_room)))
                .child(bar),
        )
        .child(cover(
            "detail-cover",
            root.hero_art(item.artwork.as_ref(), HERO, 12.),
            item.artwork.clone(),
            item.title.clone(),
            cx,
        ));
    let mut main = div().flex_1().min_w_0().flex().flex_col().gap(px(32.));
    if !detail.description.is_empty() {
        let expanded = view.is_some_and(|view| view.expanded);
        let (shown, long) = clamp_text(&detail.description, expanded);
        let key = "details-more";
        main = main.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(section(crate::i18n::tr("Details")))
                .child(paragraph("detail-about", &shown, root, cx))
                .when(long, |el| {
                    el.child(
                        div().flex().child(
                            root.fades
                                .pressable(div().id(key), key)
                                .opacity(root.fades.dim(key))
                                .cursor_pointer()
                                .text_size(px(13.))
                                .line_height(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::mix(
                                    theme::fg_2(),
                                    theme::fg(),
                                    root.fades.value(key),
                                ))
                                .on_hover(root.fades.hover(key))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    if let Some(view) = this.track_view.as_mut() {
                                        view.expanded = !view.expanded;
                                        cx.notify();
                                    }
                                }))
                                .child(if expanded {
                                    crate::i18n::tr("Show less")
                                } else {
                                    crate::i18n::tr("Show more")
                                }),
                        ),
                    )
                }),
        );
    }
    if let Some(view) = view
        && !view.comments.is_empty()
    {
        main = main.child(
            div()
                .flex()
                .flex_col()
                .gap(px(20.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(heading_text({
                            let total = item.comments.unwrap_or(view.comments.len() as u64);
                            format!(
                                "{} {}",
                                compact(total),
                                crate::i18n::noun(total, crate::i18n::tr("comments"))
                            )
                        }))
                        .child(segments(
                            "comment-sort",
                            &[
                                (CommentSort::Newest, crate::i18n::tr("Newest")),
                                (CommentSort::Oldest, crate::i18n::tr("Oldest")),
                                (CommentSort::Timestamp, crate::i18n::tr("Track time")),
                            ],
                            view.sort,
                            root,
                            cx,
                            |this, sort, cx| this.sort_comments(sort, cx),
                        )),
                )
                .children(view.comments.iter().enumerate().map(|(index, comment)| {
                    let likes = view
                        .comment_likes
                        .get(&comment.id)
                        .copied()
                        .unwrap_or((0, false));
                    comment_row(index, track_id, comment, likes, root, cx).into_any_element()
                })),
        );
    }
    let related = view.map(|view| view.related.as_slice()).unwrap_or_default();
    let likers = view
        .and_then(|view| {
            view.likers
                .iter()
                .find(|person| root.library.followings.contains(&person.id))
        })
        .map(|first| likers_line(first, item.likes.unwrap_or(1), track_id, root, cx));
    let side = (!related.is_empty() || likers.is_some()).then(|| {
        div()
            .flex_none()
            .w(px(SIDE))
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(likers)
            .when(!related.is_empty(), |el| {
                el.child(section(crate::i18n::tr("Related tracks")))
            })
            .children(related.iter().enumerate().map(|(index, item)| {
                side::track_row("related", List::Related, index, item, false, root, cx)
            }))
    });
    body.child(hero).child(
        div()
            .flex()
            .items_start()
            .gap(px(32.))
            .child(main)
            .children(side.map(|side| {
                side::sticky("track-side", &root.detail_scroll.handle, side, root, cx)
            })),
    )
}

fn heading_text(text: String) -> impl IntoElement {
    div()
        .text_size(px(20.))
        .line_height(px(28.))
        .font_weight(FontWeight::BOLD)
        .child(text)
}

const MARK: f32 = 16.;
const MARK_GROW: f32 = 0.6;
const MARK_BUBBLE: f32 = 300.;
const TIP_ROOM: f32 = 22.;
const MARK_SLOT: f32 = 0.012;
const MARK_MAX: usize = 90;
const LIVE_WINDOW: u64 = 4000;
const LIVE_HOLD: std::time::Duration = std::time::Duration::from_millis(2600);

fn wave_picks(timed: &[crate::api::CommentEntry], duration: u64) -> Vec<usize> {
    let mut last = -1.;
    let mut picked = Vec::new();
    for (index, comment) in timed.iter().enumerate() {
        let ratio = (comment.at_ms as f32 / duration as f32).clamp(0., 1.);
        if ratio - last < MARK_SLOT {
            continue;
        }
        last = ratio;
        picked.push(index);
        if picked.len() >= MARK_MAX {
            break;
        }
    }
    picked
}

fn wave_live(
    timed: &[crate::api::CommentEntry],
    picks: &[usize],
    position: u64,
    root: &Root,
) -> Option<u64> {
    let candidate = picks
        .iter()
        .rev()
        .map(|&index| &timed[index])
        .find(|comment| comment.at_ms <= position && position - comment.at_ms < LIVE_WINDOW)
        .map(|comment| comment.id);
    let now = std::time::Instant::now();
    let held = root.wave_live.get();
    let next = match held {
        Some((id, _)) if Some(id) == candidate => held,
        Some((id, since)) => {
            let valid = timed
                .iter()
                .find(|comment| comment.id == id)
                .is_some_and(|comment| {
                    comment.at_ms <= position + 500
                        && position < comment.at_ms + LIVE_WINDOW + LIVE_HOLD.as_millis() as u64
                });
            if valid && now.duration_since(since) < LIVE_HOLD {
                held
            } else {
                candidate.map(|id| (id, now))
            }
        }
        None => candidate.map(|id| (id, now)),
    };
    root.wave_live.set(next);
    next.map(|(id, _)| id)
}

fn wave_marks(item: &Item, view: &super::TrackView, root: &Root) -> Option<gpui::AnyElement> {
    let timed = &view.timed;
    let duration = item.duration_ms;
    if duration == 0 || timed.is_empty() {
        return None;
    }
    let picks = wave_picks(timed, duration);
    let current = item.track_id.is_some() && root.current_track() == item.track_id;
    let writing = item.track_id.is_some() && root.comment.track == item.track_id;
    let target = if writing { 0. } else { 1. };
    root.fades.glide(
        "wave-marks",
        target,
        std::time::Duration::from_millis(240),
        target,
    );
    let visible = root.fades.value_or("wave-marks", target);
    if visible < 0.01 {
        return None;
    }
    let live = if current && root.status.playing && !writing {
        wave_live(timed, &picks, root.status.position_ms, root)
    } else {
        None
    };
    let mut marks = Vec::new();
    let mut bubbles = Vec::new();
    for index in picks {
        let comment = &timed[index];
        let ratio = (comment.at_ms as f32 / duration as f32).clamp(0., 1.);
        let key = SharedString::from(format!("wave-mark-{}", comment.id));
        let live_key = format!("wave-live-{}", comment.id);
        root.fades.glide(
            live_key.clone(),
            if live == Some(comment.id) { 1. } else { 0. },
            std::time::Duration::from_millis(320),
            0.,
        );
        let lit = root.fades.value_or(&live_key, 0.);
        let hover = root.fades.value(&key);
        let shown = if writing { lit } else { hover.max(lit) };
        let size = MARK * (1. + MARK_GROW * shown);
        let end = ratio > 0.7;
        marks.push(
            div()
                .id(key.clone())
                .absolute()
                .bottom(px(-size / 2.))
                .left(gpui::relative(ratio))
                .ml(px(-size / 2.))
                .size(px(size))
                .rounded_full()
                .bg(theme::card())
                .on_hover(root.fades.hover(key.clone()))
                .child(artwork(
                    root.image(comment.avatar.as_ref(), MARK * (1. + MARK_GROW)),
                    size,
                    size / 2.,
                ))
                .into_any_element(),
        );
        if shown > 0.01 {
            bubbles.push(wave_bubble(comment, ratio, end, shown));
        }
    }
    Some(
        div()
            .absolute()
            .inset_0()
            .opacity(visible)
            .children(marks)
            .children(bubbles)
            .into_any_element(),
    )
}

fn wave_bubble(
    comment: &crate::api::CommentEntry,
    ratio: f32,
    end: bool,
    shown: f32,
) -> gpui::AnyElement {
    let edge = MARK / 2.;
    gpui::deferred(
        div()
            .absolute()
            .top(gpui::relative(1.))
            .mt(px(MARK * (1. + MARK_GROW) / 2. + 4. - 4. * (1. - shown)))
            .left(gpui::relative(ratio))
            .when(!end, |el| el.ml(px(-edge)))
            .when(end, |el| el.ml(px(edge - MARK_BUBBLE)))
            .w(px(MARK_BUBBLE))
            .flex()
            .when(end, |el| el.justify_end())
            .opacity(shown)
            .child(
                div()
                    .min_w_0()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(theme::fg())
                    .truncate()
                    .child(comment.body.clone()),
            ),
    )
    .with_priority(3)
    .into_any_element()
}

fn likers_line(
    first: &Profile,
    total: u64,
    track: u64,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::AnyElement {
    let others = total.saturating_sub(1);
    let key = "likers-all";
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(4.))
        .pb(px(12.))
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(theme::fg_2())
        .child({
            let id = first.id;
            let hover = root.fades.value("likers-avatar");
            root.fades
                .pressable(div().id("likers-avatar"), "likers-avatar")
                .flex_none()
                .size(px(22.))
                .mr(px(4.))
                .rounded_full()
                .overflow_hidden()
                .cursor_pointer()
                .bg(theme::card())
                .border_1()
                .border_color(theme::mix(theme::stroke(), theme::fg_3(), hover))
                .opacity(root.fades.dim("likers-avatar"))
                .peek(id, "likers-avatar", root, cx)
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.open(Page::User(id), cx)),
                )
                .child(artwork(root.image(first.avatar.as_ref(), 22.), 22., 11.))
        })
        .child(link_text(
            "likers-first".into(),
            first.name.clone(),
            Some(Page::User(first.id)),
            13.,
            20.,
            theme::fg(),
            true,
            root,
            cx,
        ))
        .child(
            root.fades
                .pressable(div().id(key), key)
                .cursor_pointer()
                .opacity(root.fades.dim(key))
                .text_color(theme::mix(
                    theme::fg_2(),
                    theme::fg(),
                    root.fades.value(key),
                ))
                .on_hover(root.fades.hover(key))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.open(Page::People(People::Likers, track), cx)
                }))
                .child(match (crate::i18n::ru(), others) {
                    (false, 0) => "likes this track.".to_owned(),
                    (false, 1) => "and 1 other like this track.".to_owned(),
                    (false, n) => format!("and {} others like this track.", compact(n)),
                    (true, 0) => "\u{2014} нравится этот трек.".to_owned(),
                    (true, n) => format!(
                        "и ещё {} {} нравится этот трек.",
                        compact(n),
                        crate::i18n::noun(n, crate::i18n::tr("people"))
                    ),
                }),
        )
        .into_any_element()
}

fn clamp_text(text: &str, expanded: bool) -> (String, bool) {
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let chars = text.chars().count();
    let long = lines.len() > CLAMP || chars > LONG;
    if expanded || !long {
        return (lines.join("\n"), long);
    }
    let mut shown = String::new();
    let mut left = LONG;
    for line in lines.iter().take(CLAMP) {
        if left == 0 {
            break;
        }
        if !shown.is_empty() {
            shown.push('\n');
        }
        let count = line.chars().count();
        if count > left {
            shown.extend(line.chars().take(left));
            left = 0;
        } else {
            shown.push_str(line);
            left -= count;
        }
    }
    shown.push('\u{2026}');
    (shown, long)
}

fn big_play(
    key: &'static str,
    list: List,
    current: bool,
    playing: bool,
    root: &Root,
    cx: &mut Context<Root>,
) -> impl IntoElement {
    let press = root.fades.pressed(key);
    root.fades
        .pressable(div().id(key), key)
        .flex_none()
        .size(px(PLAY))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(theme::mix(
            theme::fg(),
            theme::fg_2(),
            root.fades.value(key) * 0.3,
        ))
        .on_hover(root.fades.hover(key))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if current {
                this.toggle(cx);
            } else {
                this.play_list(list, 0, cx);
            }
        }))
        .child(super::cover::glyph(
            playing,
            current && root.buffering(),
            24.,
            theme::bg(),
            press,
        ))
}

fn comment_row(
    index: usize,
    track: u64,
    comment: &CommentEntry,
    likes: (u64, bool),
    root: &Root,
    cx: &mut Context<Root>,
) -> impl IntoElement {
    let at = comment.at_ms;
    let comment_id = comment.id;
    let like_key = SharedString::from(format!("comment-like-{index}"));
    let reply_key = SharedString::from(format!("comment-reply-{index}"));
    let permalink = comment.permalink.clone();
    let (count, liked) = likes;
    let like = root
        .fades
        .pressable(div().id(like_key.clone()), &like_key)
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(2.))
        .pt(px(2.))
        .cursor_pointer()
        .on_hover(root.fades.hover(like_key.clone()))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            this.toggle_comment_like(comment_id, window, cx)
        }))
        .child(
            svg()
                .path(if liked {
                    "icons/heart_fill.svg"
                } else {
                    "icons/heart.svg"
                })
                .size(px(16.))
                .text_color(if liked {
                    theme::accent()
                } else {
                    theme::mix(theme::fg_3(), theme::fg(), root.fades.value(&like_key))
                }),
        )
        .when(count > 0, |el| {
            el.child(
                div()
                    .text_size(px(13.))
                    .line_height(px(16.))
                    .text_color(theme::fg_3())
                    .child(compact(count)),
            )
        });
    let reply = root
        .fades
        .pressable(div().id(reply_key.clone()), &reply_key)
        .flex_none()
        .cursor_pointer()
        .opacity(root.fades.dim(&reply_key))
        .text_size(px(13.))
        .line_height(px(18.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::mix(
            theme::fg_3(),
            theme::fg(),
            root.fades.value(&reply_key),
        ))
        .on_hover(root.fades.hover(reply_key))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.reply_comment(track, comment_id, permalink.clone(), at, window, cx)
        }))
        .child(crate::i18n::tr("Reply"));
    let at_key = SharedString::from(format!("comment-at-{index}"));
    let small = |text: String| {
        div()
            .flex_none()
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(theme::fg_3())
            .child(text)
    };
    div()
        .flex()
        .items_start()
        .gap(px(12.))
        .when(comment.reply, |el| el.pl(px(AVATAR + 12.)))
        .child(
            div()
                .flex_none()
                .size(px(AVATAR))
                .rounded_full()
                .overflow_hidden()
                .bg(theme::card())
                .child(artwork(
                    root.image(comment.avatar.as_ref(), AVATAR),
                    AVATAR,
                    AVATAR / 2.,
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
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .h(px(20.))
                        .min_w_0()
                        .child(link_text(
                            format!("comment-user-{index}"),
                            comment.user.clone(),
                            comment.user_id.map(Page::User),
                            13.,
                            20.,
                            theme::fg(),
                            true,
                            root,
                            cx,
                        ))
                        .child(small("at".into()))
                        .child(
                            root.fades
                                .pressable(div().id(at_key.clone()), &at_key)
                                .flex_none()
                                .cursor_pointer()
                                .opacity(root.fades.dim(&at_key))
                                .text_size(px(13.))
                                .line_height(px(20.))
                                .text_color(theme::mix(
                                    theme::fg_2(),
                                    theme::fg(),
                                    root.fades.value(&at_key),
                                ))
                                .on_hover(root.fades.hover(at_key))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.seek_comment(track, at, cx)
                                }))
                                .child(duration(at)),
                        )
                        .when(!comment.created.is_empty(), |el| {
                            el.child(small(format!("\u{b7} {}", ago(&comment.created))))
                        }),
                )
                .child(
                    super::select::text(
                        format!("comment-body-{index}"),
                        comment.body.clone(),
                        false,
                        root,
                        cx,
                    )
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(theme::fg_2()),
                )
                .when(!comment.permalink.is_empty(), |el| {
                    el.child(div().flex().pt(px(2.)).child(reply))
                })
                .when(
                    root.comment.track == Some(track) && root.comment.reply == Some(comment_id),
                    |el| {
                        el.child(div().pt(px(8.)).child(feed::comment_field(
                            track,
                            36.,
                            true,
                            Some(comment_id),
                            root,
                            cx,
                        )))
                    },
                ),
        )
        .child(like)
}

pub(super) fn segments<T: Copy + PartialEq + 'static>(
    id: &'static str,
    options: &[(T, &'static str)],
    active: T,
    root: &Root,
    cx: &mut Context<Root>,
    select: impl Fn(&mut Root, T, &mut Context<Root>) + Clone + 'static,
) -> gpui::AnyElement {
    counted_segments(id, options, active, |_| None, root, cx, select)
}

fn counted_segments<T: Copy + PartialEq + 'static>(
    id: &'static str,
    options: &[(T, &'static str)],
    active: T,
    badge: impl Fn(T) -> Option<SharedString>,
    root: &Root,
    cx: &mut Context<Root>,
    select: impl Fn(&mut Root, T, &mut Context<Root>) + Clone + 'static,
) -> gpui::AnyElement {
    let choices = options
        .iter()
        .map(|&(value, label)| {
            let select = select.clone();
            super::switch::Choice {
                label: label.into(),
                badge: badge(value),
                icon: None,
                active: value == active,
                on_click: Box::new(
                    cx.listener(move |this, _: &ClickEvent, _, cx| select(this, value, cx)),
                ),
            }
        })
        .collect();
    div()
        .flex()
        .child(
            div()
                .relative()
                .p(px(4.))
                .rounded_full()
                .child(glass(18., 0.))
                .child(super::switch::render(id, 13., choices, root, cx)),
        )
        .into_any_element()
}

pub fn user(root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let view = root.user_view.as_ref();
    let body = page("user-page", root);
    let (Some(view), Some(profile)) = (view, view.and_then(|view| view.profile.as_ref())) else {
        return body.child(if view.is_some_and(|view| view.loading) {
            loading().into_any_element()
        } else {
            div()
                .text_color(theme::fg_3())
                .child(crate::i18n::tr("This profile is unavailable."))
                .into_any_element()
        });
    };
    let links: Vec<gpui::AnyElement> = view
        .links
        .iter()
        .enumerate()
        .map(|(index, link)| web_link(index, link, root, cx).into_any_element())
        .collect();
    let info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            super::select::text("profile-name", profile.name.clone(), false, root, cx)
                .text_size(px(32.))
                .line_height(px(40.))
                .font_weight(FontWeight::BOLD)
                .truncate(),
        )
        .when(!profile.city.is_empty(), |el| {
            el.child(div().text_color(theme::fg_2()).child(profile.city.clone()))
        })
        .child(
            div()
                .flex()
                .gap(px(16.))
                .text_size(px(13.))
                .line_height(px(16.))
                .children(stat_link(
                    "stat-followers",
                    profile.followers,
                    crate::i18n::tr("followers"),
                    Some(Page::People(People::Followers, profile.id)),
                    None,
                    root,
                    cx,
                ))
                .children(stat_link(
                    "stat-following",
                    profile.followings,
                    crate::i18n::tr("following"),
                    Some(Page::People(People::Following, profile.id)),
                    None,
                    root,
                    cx,
                ))
                .children(stat_link(
                    "stat-tracks",
                    profile.tracks,
                    crate::i18n::tr("tracks"),
                    None,
                    Some(Tab::Tracks),
                    root,
                    cx,
                ))
                .children(stat_link(
                    "stat-likes",
                    profile.likes,
                    crate::i18n::tr("likes"),
                    Some(Page::People(People::Likes, profile.id)),
                    None,
                    root,
                    cx,
                )),
        )
        .when(!links.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .pt(px(4.))
                    .children(links),
            )
        });
    let header = super::profile::header(profile, info.into_any_element(), root, cx);
    let tabs: Vec<(Tab, &'static str)> = Tab::SHOWN.iter().map(|&tab| (tab, tab.label())).collect();
    let bar = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(segments(
            "user-tab",
            &tabs,
            view.tab,
            root,
            cx,
            |this, tab, cx| this.select_tab(tab, cx),
        ))
        .child(super::profile::actions(profile, root, cx));
    let items = view.items();
    let own_playlists = view.tab == Tab::Playlists
        && root.library.user_id == Some(profile.id)
        && view.tabs.contains_key(&view.tab);
    let list = if !view.tabs.contains_key(&view.tab) {
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .children((0..3).map(|_| skeleton(480., 20.)))
            .into_any_element()
    } else if items.is_empty() && own_playlists {
        first_playlist(root, cx)
    } else if items.is_empty() {
        div()
            .text_color(theme::fg_3())
            .child(crate::i18n::tr("Nothing here yet."))
            .into_any_element()
    } else {
        super::lazy::list(
            &root.lazy,
            "profile",
            &root.detail_scroll.handle,
            items
                .iter()
                .map(|item| SharedString::from(item.id.clone()))
                .collect(),
            220.,
            8.,
            |index| feed::card(List::Profile, index, &items[index], root, cx),
        )
    };
    let mut main = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(bar)
        .when(own_playlists && !items.is_empty(), |el| {
            el.child(new_playlist(true, root, cx))
        })
        .child(list)
        .when(view.more, |el| {
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .children((0..2).map(|_| skeleton(480., 20.))),
            )
        });
    if !profile.description.is_empty() && view.tab == Tab::All {
        main = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(24.))
            .child(paragraph("profile-about", &profile.description, root, cx))
            .child(main);
    }
    let id = profile.id;
    let mut aside = div().flex_none().w(px(SIDE)).flex().flex_col().gap(px(32.));
    if !view.likes.is_empty() {
        aside = aside.child(
            side::block(12.)
                .child(side::header(
                    "side-likes-all",
                    format!(
                        "{} {}",
                        side::count(profile.likes),
                        crate::i18n::noun(profile.likes.unwrap_or(0), crate::i18n::tr("likes"))
                            .to_uppercase()
                    )
                    .trim()
                    .to_owned(),
                    crate::i18n::tr("View all"),
                    Some(|this, _, cx| this.select_tab(Tab::Likes, cx)),
                    root,
                    cx,
                ))
                .children(view.likes.iter().enumerate().map(|(index, item)| {
                    side::track_row("side-like", List::Likes, index, item, true, root, cx)
                })),
        );
    }
    if !view.fans.is_empty() {
        let shown = view.fans.len().min(3);
        aside = aside.child(
            side::block(12.)
                .child(side::header(
                    "side-fans-refresh",
                    crate::i18n::tr("FANS ALSO LIKE").to_owned(),
                    crate::i18n::tr("Refresh"),
                    (view.fans.len() > shown)
                        .then_some((|this, _, cx| this.next_fans(cx)) as side::Action),
                    root,
                    cx,
                ))
                .children(
                    view.fans
                        .iter()
                        .cycle()
                        .skip(view.fans_at)
                        .take(shown)
                        .enumerate()
                        .map(|(index, person)| {
                            side::person_row(
                                "side-fan",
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
    if !view.followers.is_empty() {
        aside = aside.child(
            side::block(12.)
                .child(side::header(
                    "side-followers-all",
                    format!(
                        "{} {}",
                        side::count(profile.followers),
                        crate::i18n::noun(
                            profile.followers.unwrap_or(0),
                            crate::i18n::tr("followers")
                        )
                        .to_uppercase()
                    )
                    .trim()
                    .to_owned(),
                    crate::i18n::tr("View all"),
                    Some(|this, _, cx| {
                        if let Some(id) = this.user_view.as_ref().map(|view| view.id) {
                            this.open(Page::People(People::Followers, id), cx)
                        }
                    }),
                    root,
                    cx,
                ))
                .child(side::faces("side-face", &view.followers, root, cx)),
        );
    }
    if !view.followings.is_empty() {
        aside = aside.child(
            side::block(12.)
                .child(side::header(
                    "side-following-all",
                    format!(
                        "{} {}",
                        side::count(profile.followings),
                        crate::i18n::noun(
                            profile.followings.unwrap_or(0),
                            crate::i18n::tr("following")
                        )
                        .to_uppercase()
                    )
                    .trim()
                    .to_owned(),
                    crate::i18n::tr("View all"),
                    Some(|this, _, cx| {
                        if let Some(id) = this.user_view.as_ref().map(|view| view.id) {
                            this.open(Page::People(People::Following, id), cx)
                        }
                    }),
                    root,
                    cx,
                ))
                .children(view.followings.iter().enumerate().map(|(index, person)| {
                    side::person_row(
                        "side-person",
                        index,
                        person,
                        Some(crate::i18n::tr("Follow")),
                        root,
                        cx,
                    )
                })),
        );
    }
    if !view.comments.is_empty() {
        aside = aside.child(
            side::block(16.)
                .child(side::header(
                    "side-comments-all",
                    crate::i18n::tr("LATEST COMMENTS").to_owned(),
                    "",
                    None,
                    root,
                    cx,
                ))
                .children(
                    view.comments
                        .iter()
                        .enumerate()
                        .map(|(index, comment)| side::comment_row(index, comment, root, cx)),
                ),
        );
    }
    let _ = id;
    body.child(header)
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(32.))
                .child(main)
                .child(side::sticky(
                    "user-side",
                    &root.detail_scroll.handle,
                    aside,
                    root,
                    cx,
                )),
        )
}

/// The own Playlists tab before there are any.
fn first_playlist(root: &Root, cx: &mut Context<Root>) -> gpui::AnyElement {
    div()
        .w_full()
        .py(px(56.))
        .px(px(24.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .rounded(px(HERO_RADIUS))
        .bg(theme::glass())
        .child(
            div()
                .size(px(64.))
                .mb(px(12.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(18.))
                .bg(theme::glass_hover())
                .child(
                    svg()
                        .path("icons/playlist_add.svg")
                        .size(px(30.))
                        .text_color(theme::fg_2()),
                ),
        )
        .child(
            div()
                .text_size(px(18.))
                .line_height(px(24.))
                .font_weight(FontWeight::BOLD)
                .child(crate::i18n::tr("No playlists yet")),
        )
        .child(
            div()
                .text_center()
                .text_color(theme::fg_2())
                .child(crate::i18n::tr(
                    "Create one and add tracks to it from their menu.",
                )),
        )
        .child(
            div()
                .mt(px(14.))
                .w_full()
                .flex()
                .justify_center()
                .child(new_playlist(false, root, cx)),
        )
        .into_any_element()
}

/// A button that turns into a field for the new playlist's name.
fn new_playlist(quiet: bool, root: &Root, cx: &mut Context<Root>) -> gpui::AnyElement {
    const OPEN: &str = "new-playlist";
    const SAVE: &str = "new-playlist-save";
    let button = |id: &'static str, label: &'static str, ready: bool| {
        let hover = if ready { root.fades.value(id) } else { 0. };
        root.fades
            .pressable(div().id(id), id)
            .flex_none()
            .h(px(40.))
            .px(px(16.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded_full()
            .text_size(px(13.))
            .line_height(px(16.))
            .font_weight(FontWeight::SEMIBOLD)
            .map(|el| {
                if quiet && id == OPEN {
                    el.bg(theme::mix(theme::glass(), theme::glass_hover(), hover))
                        .child(
                            svg()
                                .path("icons/playlist_add.svg")
                                .size(px(16.))
                                .text_color(theme::mix(theme::fg_2(), theme::fg(), hover)),
                        )
                } else {
                    el.bg(theme::accent()).text_color(theme::on_accent())
                }
            })
            .opacity(if ready {
                (0.9 + 0.1 * hover) * root.fades.dim(id)
            } else {
                0.4
            })
            .when(ready, |el| el.cursor_pointer())
            .on_hover(root.fades.hover(id))
            .child(crate::i18n::tr(label))
    };
    if !root.drafting_playlist() {
        return div()
            .flex()
            .child(button(OPEN, "New playlist", true).on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.draft_playlist(window, cx)),
            ))
            .into_any_element();
    }
    let busy = root.creating_playlist();
    let ready = !busy && !root.playlist_name.read(cx).text().trim().is_empty();
    div()
        .id("new-playlist-form")
        .w_full()
        .max_w(px(460.))
        .flex()
        .items_center()
        .gap(px(8.))
        .on_action(cx.listener(|this, _: &super::input::Submit, window, cx| {
            this.create_playlist(window, cx)
        }))
        .on_action(cx.listener(|this, _: &super::input::Cancel, window, cx| {
            this.playlist_draft = false;
            window.focus(&this.focus, cx);
            cx.notify();
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .opacity(if busy { 0.5 } else { 1. })
                .child(super::field::field(
                    "new-playlist-name",
                    &root.playlist_name,
                    Some("icons/edit.svg"),
                    root,
                    cx,
                )),
        )
        .child(
            button(SAVE, if busy { "Creating..." } else { "Create" }, ready).on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.create_playlist(window, cx)),
            ),
        )
        .into_any_element()
}

fn total(value: Option<u64>, noun: &'static str) -> Option<String> {
    value.filter(|&value| value > 0).map(|value| {
        if value >= 500 {
            format!("500+ {}", crate::i18n::noun(500, noun))
        } else {
            format!("{value} {}", crate::i18n::noun(value, noun))
        }
    })
}

pub fn search(root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let mut body = page("search-page", root);
    let Some(view) = root.search_view.as_ref() else {
        return body.child(heading(crate::i18n::tr("Search")));
    };
    let options: Vec<(Scope, &'static str)> = Scope::SHOWN
        .iter()
        .map(|&scope| (scope, scope.label()))
        .collect();
    body = body.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(24.))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(heading(if crate::i18n::ru() {
                        format!("Результаты: «{}»", view.query)
                    } else {
                        format!("Results for \u{201c}{}\u{201d}", view.query)
                    })),
            )
            .child(segments(
                "search-scope",
                &options,
                view.scope,
                root,
                cx,
                |this, scope, cx| this.select_scope(scope, cx),
            )),
    );
    if view.loading {
        return body.child(loading());
    }
    if view.failed_sections > 0 {
        body = body.child(
            div()
                .id("retry-search")
                .cursor_pointer()
                .text_color(theme::fg_2())
                .child(format!(
                    "{} · {}",
                    crate::i18n::tr("Could not reach SoundCloud"),
                    crate::i18n::tr("Try again")
                ))
                .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| this.refresh_page(cx))),
        );
    }
    let found = &view.found;
    let [people_total, tracks_total, albums_total, playlists_total] = found.totals;
    let parts: Vec<String> = [
        total(
            playlists_total
                .or(albums_total)
                .map(|_| playlists_total.unwrap_or(0) + albums_total.unwrap_or(0)),
            crate::i18n::tr("playlists"),
        ),
        total(tracks_total, crate::i18n::tr("tracks")),
        total(people_total, crate::i18n::tr("people")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if parts.is_empty() {
        if view.pending > 0 {
            return body.child(loading());
        }
        if view.failed_sections > 0 {
            return body;
        }
        return body.child(
            div()
                .text_color(theme::fg_3())
                .child(crate::i18n::tr("Nothing found.")),
        );
    }
    body = body.child(
        div()
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(theme::fg_2())
            .child(format!("{} {}", crate::i18n::tr("Found"), parts.join(", "))),
    );
    let people = matches!(view.scope, Scope::All | Scope::People) && !found.people.is_empty();
    if people {
        let row = div().flex().flex_wrap().gap(px(24.)).children(
            found
                .people
                .iter()
                .take(if view.scope == Scope::All {
                    6
                } else {
                    usize::MAX
                })
                .map(|person| person_card(person, PERSON, root, cx).into_any_element()),
        );
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .when(view.scope == Scope::All, |el| {
                    el.child(section(crate::i18n::tr("People")))
                })
                .child(row),
        );
    }
    if view.scope != Scope::People {
        let items = view.items();
        let title = match view.scope {
            Scope::Albums => crate::i18n::tr("Albums"),
            Scope::Playlists => crate::i18n::tr("Playlists"),
            _ => crate::i18n::tr("Tracks"),
        };
        if items.is_empty() && view.pending > 0 {
            return body.child(loading());
        }
        if items.is_empty() {
            body = body.child(
                div()
                    .text_color(theme::fg_3())
                    .child(crate::i18n::tr("Nothing found.")),
            );
        } else {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .when(view.scope == Scope::All, |el| el.child(section(title)))
                    .child(super::lazy::list(
                        &root.lazy,
                        "search",
                        &root.detail_scroll.handle,
                        items
                            .iter()
                            .map(|item| SharedString::from(item.id.clone()))
                            .collect(),
                        220.,
                        8.,
                        |index| feed::card(List::Search, index, &items[index], root, cx),
                    )),
            );
        }
    }
    body
}

pub(super) fn person_card(
    person: &Profile,
    size: f32,
    root: &Root,
    cx: &mut Context<Root>,
) -> impl IntoElement {
    let key = SharedString::from(format!("person-{}", person.id));
    let hover = root.fades.value(&key);
    let id = person.id;
    root.fades
        .pressable(div().id(key.clone()), &key)
        .flex_none()
        .w(px(size))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .cursor_pointer()
        .opacity((1. - 0.15 * hover) * root.fades.dim(&key))
        .peek(id, key, root, cx)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open(Page::User(id), cx)))
        .child(
            div()
                .size(px(size))
                .rounded_full()
                .overflow_hidden()
                .bg(theme::card())
                .child(artwork(
                    root.image(person.avatar.as_ref(), size),
                    size,
                    size / 2.,
                )),
        )
        .child(
            div()
                .w_full()
                .truncate()
                .text_center()
                .text_size(px(13.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(person.name.clone()),
        )
        .children(person.followers.map(|count| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(theme::fg_3())
                .child(
                    svg()
                        .path("icons/user.svg")
                        .size(px(12.))
                        .text_color(theme::fg_3()),
                )
                .child(format!(
                    "{} {}",
                    compact(count),
                    crate::i18n::noun(count, crate::i18n::tr("followers"))
                ))
        }))
}

const HERO_RADIUS: f32 = 20.;

fn hero_card(
    left: gpui::Div,
    art: gpui::AnyElement,
    backdrop: Option<gpui::AnyElement>,
) -> impl IntoElement {
    div()
        .relative()
        .flex_none()
        .flex()
        .gap(px(24.))
        .p(px(24.))
        .rounded(px(HERO_RADIUS))
        .bg(theme::glass())
        .children(backdrop)
        .child(left.flex_1().min_w_0().h(px(HERO)).flex().flex_col())
        .child(art)
}

pub fn ambient(url: Option<&String>, root: &Root, radius: f32) -> Option<gpui::AnyElement> {
    let url = url?;
    let (front, back) = root.ambients.get(url)?;
    let key = format!("ambient-{url}");
    root.fades
        .glide(key.clone(), 1., std::time::Duration::from_millis(900), 0.);
    let shown = root.fades.value_or(&key, 1.);
    root.ambient_live.set(true);
    let t = root.epoch.elapsed().as_secs_f32();
    let layer = |image: &std::sync::Arc<gpui::RenderImage>, x: f32, y: f32, w: f32, h: f32| {
        let image = image.clone();
        gpui::canvas(
            |_, _, _| {},
            move |bounds: gpui::Bounds<gpui::Pixels>, _, window, _| {
                let size = bounds.size;
                let place = gpui::Bounds::new(
                    gpui::point(
                        bounds.origin.x + size.width * x,
                        bounds.origin.y + size.height * y,
                    ),
                    gpui::size(size.width * w, size.height * h),
                );
                let _ = window.paint_image(
                    bounds,
                    place,
                    gpui::Corners::all(px(radius)),
                    image.clone(),
                    0,
                    false,
                );
            },
        )
        .absolute()
        .inset_0()
    };
    let scrim = if theme::is_light() { 0.42 } else { 0.5 };
    Some(
        div()
            .absolute()
            .inset_0()
            .opacity(shown)
            .child(layer(
                front,
                -0.35 + 0.2 * (t * 0.071).sin(),
                -1.2 + 0.5 * (t * 0.053).cos(),
                1.7 + 0.15 * (t * 0.041).sin(),
                3.4,
            ))
            .child(div().absolute().inset_0().opacity(0.6).child(layer(
                back,
                -0.25 + 0.25 * (t * 0.062 + 1.3).cos(),
                -1.1 + 0.55 * (t * 0.047 + 0.7).sin(),
                1.5,
                3.2 + 0.3 * (t * 0.037 + 2.1).cos(),
            )))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(radius))
                    .bg(gpui::linear_gradient(
                        90.,
                        gpui::linear_color_stop(theme::shade(scrim + 0.15), 0.),
                        gpui::linear_color_stop(theme::shade(scrim - 0.15), 1.),
                    )),
            )
            .into_any_element(),
    )
}

fn web_link(
    index: usize,
    link: &crate::api::Link,
    root: &Root,
    cx: &mut Context<Root>,
) -> impl IntoElement {
    let key = SharedString::from(format!("web-link-{index}"));
    let hover = root.fades.value(&key);
    let url = link.url.clone();
    root.fades
        .pressable(div().id(key.clone()), &key)
        .flex_none()
        .max_w(px(220.))
        .h(px(28.))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded_full()
        .cursor_pointer()
        .text_size(px(13.))
        .text_color(theme::mix(theme::fg_2(), theme::fg(), hover))
        .bg(theme::mix(theme::glass(), theme::glass_hover(), hover))
        .opacity(root.fades.dim(&key))
        .on_hover(root.fades.hover(key))
        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(&url)))
        .child(
            svg()
                .path("icons/link.svg")
                .flex_none()
                .size(px(13.))
                .text_color(theme::mix(theme::fg_3(), theme::fg_2(), hover)),
        )
        .child(div().min_w_0().truncate().child(link.title.clone()))
}

fn pill(
    id: &'static str,
    icon: &'static str,
    label: String,
    active: bool,
    stamp: Option<usize>,
    root: &Root,
) -> gpui::Stateful<gpui::Div> {
    root.fades
        .pressable(div().id(id), id)
        .flex_none()
        .h(px(36.))
        .pl(px(10.))
        .pr(px(14.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded_full()
        .cursor_pointer()
        .text_size(px(13.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .bg(theme::mix(
            theme::glass(),
            theme::glass_hover(),
            root.fades.value(id),
        ))
        .opacity(root.fades.dim(id))
        .on_hover(root.fades.hover(id))
        .child(if stamp.is_some() {
            super::player::link_glyph(id.into(), 16., theme::fg(), stamp)
        } else {
            svg()
                .path(icon)
                .size(px(16.))
                .text_color(if active { theme::fg() } else { theme::fg_2() })
                .into_any_element()
        })
        .child(label)
}

pub fn set_row(
    prefix: &str,
    list: List,
    index: usize,
    item: &Item,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::AnyElement {
    let key = SharedString::from(format!("{prefix}-row-{index}"));
    let hover = root.fades.value(&key);
    let current = item.track_id.is_some() && root.current_track() == item.track_id;
    let playing = current && root.status.playing;
    let liked = item
        .track_id
        .is_some_and(|id| root.library.liked.contains(&id));
    let track_id = item.track_id;
    super::menu::context(root.fades.pressable(div().id(key.clone()), &key), item, cx)
        .h(px(48.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(12.))
        .rounded(px(10.))
        .cursor_pointer()
        .bg(theme::mix(
            theme::clear(),
            theme::glass(),
            hover.max(if current { 0.6 } else { 0. }),
        ))
        .on_hover(root.fades.hover(key.clone()))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if current {
                this.toggle(cx);
            } else {
                this.play_list(list, index, cx);
            }
        }))
        .child(super::cover::art(
            &format!("{prefix}-art-{index}"),
            super::cover::Art {
                image: root.image(item.artwork.as_ref(), 32.),
                size: 32.,
                radius: 6.,
                hover,
                current,
                playing,
                loading: current && root.buffering(),
            },
            root,
        ))
        .child(
            div()
                .flex_none()
                .w(px(28.))
                .text_size(px(13.))
                .text_color(theme::fg_3())
                .child(format!("{}", index + 1)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_none()
                        .max_w(px(220.))
                        .min_w_0()
                        .child(super::feed::link_text(
                            format!("{prefix}-artist-{index}"),
                            item.subtitle.clone(),
                            item.user_id.map(Page::User),
                            13.,
                            18.,
                            theme::fg_2(),
                            false,
                            root,
                            cx,
                        )),
                )
                .child(div().flex_none().text_color(theme::fg_3()).child("\u{b7}"))
                .child(div().flex_1().min_w_0().child(super::feed::link_text(
                    format!("{prefix}-title-{index}"),
                    item.title.clone(),
                    root.item_page(item),
                    14.,
                    20.,
                    if current {
                        theme::accent()
                    } else {
                        theme::fg()
                    },
                    true,
                    root,
                    cx,
                ))),
        )
        .when(track_id.is_some(), |el| {
            el.child(
                div()
                    .flex_none()
                    .opacity(hover)
                    .child(super::menu::more_button(
                        format!("{prefix}-more-{index}"),
                        28.,
                        14.,
                        item,
                        root,
                        cx,
                    )),
            )
        })
        .children(item.permalink.clone().zip(track_id).map(|(link, id)| {
            let copied = root.copied == Some(id);
            div()
                .flex_none()
                .opacity(hover.max(if copied { 1. } else { 0. }))
                .child(
                    super::player::link_button(
                        format!("{prefix}-copy-{index}"),
                        28.,
                        14.,
                        root.copied_stamp(id),
                        &root.fades,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.copy_link(id, link.clone(), cx)
                        },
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
                        28.,
                        14.,
                        liked.then(theme::icon_hover),
                        &root.fades,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, window, cx| {
                            cx.stop_propagation();
                            this.toggle_like_for(id, window, cx)
                        },
                    )),
                )
        }))
        .children(item.plays.map(|plays| {
            div()
                .flex_none()
                .w(px(64.))
                .flex()
                .justify_end()
                .items_center()
                .gap(px(4.))
                .text_size(px(13.))
                .text_color(theme::fg_3())
                .child(
                    svg()
                        .path("icons/play.svg")
                        .size(px(10.))
                        .text_color(theme::fg_3()),
                )
                .child(compact(plays))
        }))
        .child(
            div()
                .flex_none()
                .w(px(44.))
                .flex()
                .justify_end()
                .text_size(px(13.))
                .text_color(theme::fg_3())
                .child(duration(item.duration_ms)),
        )
        .into_any_element()
}

pub fn playlist(root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let view = root.playlist_view.as_ref();
    let body = page("playlist-page", root);
    let Some(detail) = view.and_then(|view| view.detail.as_ref()) else {
        return body.child(if view.is_some_and(|view| view.loading) {
            loading().into_any_element()
        } else {
            div()
                .text_color(theme::fg_3())
                .child(crate::i18n::tr("This playlist is unavailable."))
                .into_any_element()
        });
    };
    let item = &detail.item;
    let current = root.current_track().is_some_and(|current| {
        detail
            .tracks
            .iter()
            .any(|track| track.track_id == Some(current))
    });
    let playing =
        current && (root.status.playing || root.now.as_ref().is_some_and(|now| now.loading));
    let live = root
        .now
        .as_ref()
        .and_then(|now| now.queue.get(now.index))
        .and_then(|now| {
            detail
                .tracks
                .iter()
                .position(|track| track.track_id.is_some() && track.track_id == now.track_id)
                .map(|index| (index, now.clone()))
        });
    let counter = div()
        .flex_none()
        .size(px(104.))
        .rounded_full()
        .bg(theme::shade(0.6))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_size(px(28.))
                .line_height(px(32.))
                .font_weight(FontWeight::BOLD)
                .child(detail.count.to_string()),
        )
        .child(
            div()
                .text_size(px(13.))
                .line_height(px(16.))
                .font_weight(FontWeight::BOLD)
                .child(if detail.count == 1 {
                    crate::i18n::tr("TRACK")
                } else {
                    crate::i18n::tr("TRACKS")
                }),
        )
        .when(detail.duration_ms > 0, |el| {
            el.child(
                div()
                    .text_size(px(13.))
                    .line_height(px(16.))
                    .text_color(theme::fg_2())
                    .child(duration(detail.duration_ms)),
            )
        });
    let left = div()
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(16.))
                .child(big_play(
                    "playlist-play",
                    List::Playlist,
                    current,
                    playing,
                    root,
                    cx,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            super::select::text(
                                "playlist-title",
                                item.title.clone(),
                                false,
                                root,
                                cx,
                            )
                            .text_size(px(28.))
                            .line_height(px(36.))
                            .font_weight(FontWeight::BOLD)
                            .line_clamp(2),
                        )
                        .child(link_text(
                            "playlist-owner".into(),
                            item.subtitle.clone(),
                            item.user_id.map(Page::User),
                            15.,
                            20.,
                            theme::fg_2(),
                            false,
                            root,
                            cx,
                        )),
                ),
        )
        .child(div().flex_1())
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(16.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .when_some(live.as_ref(), |el, (index, track)| {
                            el.child(
                                div()
                                    .truncate()
                                    .text_size(px(13.))
                                    .line_height(px(16.))
                                    .text_color(theme::fg_2())
                                    .child(format!("{} — {}", track.subtitle, track.title)),
                            )
                            .child(
                                div().h(px(WAVE)).flex().flex_col().child(feed::wave(
                                    "playlist-hero",
                                    List::Playlist,
                                    *index,
                                    root,
                                    track,
                                    cx,
                                )),
                            )
                        }),
                )
                .child(counter),
        );
    let shown_art = live
        .as_ref()
        .and_then(|(_, track)| track.artwork.clone())
        .or_else(|| item.artwork.clone());
    let hero = hero_card(
        left,
        cover(
            "playlist-cover",
            root.hero_art(shown_art.as_ref(), HERO, 12.),
            shown_art,
            item.title.clone(),
            cx,
        )
        .into_any_element(),
        ambient(item.artwork.as_ref(), root, HERO_RADIUS),
    );
    let own = item.user_id.is_some() && item.user_id == root.library.user_id;
    let set_id = crate::api::playlist_number(&item.id);
    let actions = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .children(item.permalink.clone().map(|link| {
            let copied = root.copied == Some(0);
            pill(
                "playlist-copy",
                "icons/link.svg",
                crate::i18n::tr("Copy link").into(),
                copied,
                root.copied_stamp(0),
                root,
            )
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.copy_link(0, link.clone(), cx)),
            )
        }))
        .child({
            let chosen = item.clone();
            pill(
                "playlist-more",
                "icons/more.svg",
                crate::i18n::tr("More").into(),
                false,
                None,
                root,
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.open_menu(chosen.clone(), event.position(), cx)
            }))
        })
        .when_some(set_id.filter(|_| own), |el, id| {
            el.child(
                pill(
                    "playlist-edit",
                    "icons/edit.svg",
                    crate::i18n::tr("Edit").into(),
                    false,
                    None,
                    root,
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.edit_playlist(id, window, cx)
                })),
            )
        });
    let owner = view.and_then(|view| view.owner.as_ref()).map(|owner| {
        let user = owner.id;
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .p(px(12.))
            .rounded(px(14.))
            .bg(theme::glass())
            .child(
                div()
                    .flex_none()
                    .size(px(56.))
                    .rounded_full()
                    .overflow_hidden()
                    .child(artwork(root.image(owner.avatar.as_ref(), 56.), 56., 28.)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(link_text(
                        "playlist-owner-name".into(),
                        owner.name.clone(),
                        Some(Page::User(user)),
                        15.,
                        20.,
                        theme::fg(),
                        true,
                        root,
                        cx,
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(14.))
                            .text_size(px(13.))
                            .text_color(theme::fg_3())
                            .children(owner.followers.map(|count| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .child(
                                        svg()
                                            .path("icons/user.svg")
                                            .size(px(12.))
                                            .text_color(theme::fg_3()),
                                    )
                                    .child(feed::compact(count))
                            }))
                            .children(owner.tracks.map(|count| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .child(
                                        svg()
                                            .path("icons/tracks.svg")
                                            .size(px(12.))
                                            .text_color(theme::fg_3()),
                                    )
                                    .child(feed::compact(count))
                            })),
                    ),
            )
            .when(!own && root.library.user_id.is_some(), |el| {
                el.child(side::follow_button(
                    "playlist-owner-follow".into(),
                    user,
                    "Follow",
                    root,
                    cx,
                ))
            })
    });
    let list = super::lazy::list(
        &root.lazy,
        "playlist",
        &root.detail_scroll.handle,
        detail
            .tracks
            .iter()
            .map(|item| SharedString::from(item.id.clone()))
            .collect(),
        48.,
        2.,
        |index| {
            set_row(
                "playlist",
                List::Playlist,
                index,
                &detail.tracks[index],
                root,
                cx,
            )
        },
    );
    let main = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(actions)
        .children(owner)
        .child(list);
    let mut aside = div().flex_none().w(px(SIDE)).flex().flex_col().gap(px(24.));
    if !detail.description.is_empty() {
        aside = aside.child(paragraph("playlist-about", &detail.description, root, cx));
    }
    if !detail.featured.is_empty() {
        aside = aside.child(
            side::block(12.)
                .child(side::header(
                    "featured",
                    crate::i18n::tr("ARTISTS FEATURED").to_owned(),
                    "",
                    None,
                    root,
                    cx,
                ))
                .children(detail.featured.iter().enumerate().map(|(index, person)| {
                    side::person_row(
                        "featured",
                        index,
                        person,
                        Some(crate::i18n::tr("Follow")),
                        root,
                        cx,
                    )
                })),
        );
    }
    body.child(hero).child(
        div()
            .flex()
            .items_start()
            .gap(px(32.))
            .child(main)
            .child(side::sticky(
                "playlist-side",
                &root.detail_scroll.handle,
                aside,
                root,
                cx,
            )),
    )
}

pub fn people(root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let body = page("people-page", root);
    let Some(view) = root.people_view.as_ref() else {
        return body;
    };
    let owner = view.owner.clone().unwrap_or_default();
    let title = match (crate::i18n::ru(), view.kind) {
        (true, People::Likes) => format!("Лайки {owner}"),
        (true, People::Following) => format!("Подписки {owner}"),
        (true, People::Followers) => format!("Подписчики {owner}"),
        (true, People::Likers) => format!("Кому нравится {owner}"),
        (false, People::Likes) => format!("Likes by {owner}"),
        (false, People::Following) => format!("Followed by {owner}"),
        (false, People::Followers) => format!("Followers of {owner}"),
        (false, People::Likers) => format!("Likes on {owner}"),
    };
    let square = view.kind == People::Likers;
    let avatar = div()
        .flex_none()
        .size(px(PERSON))
        .rounded(px(if square { 12. } else { PERSON / 2. }))
        .overflow_hidden()
        .bg(theme::card())
        .child(artwork(
            root.image(view.avatar.as_ref(), PERSON),
            PERSON,
            if square { 12. } else { PERSON / 2. },
        ));
    let id = view.id;
    let back = match view.kind {
        People::Likers => Page::Track(id),
        _ => Page::User(id),
    };
    let header = div()
        .flex()
        .items_center()
        .gap(px(24.))
        .child(
            root.fades
                .pressable(div().id("people-owner"), "people-owner")
                .cursor_pointer()
                .opacity(root.fades.dim("people-owner"))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open(back, cx)))
                .child(avatar),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(32.))
                .line_height(px(40.))
                .font_weight(FontWeight::BOLD)
                .child(title),
        );
    let mut body = body.child(header);
    if view.kind != People::Likers {
        let options = [
            (People::Likes, crate::i18n::tr("Likes")),
            (People::Following, crate::i18n::tr("Following")),
            (People::Followers, crate::i18n::tr("Followers")),
        ];
        let counts = root
            .people_counts
            .filter(|(owner, _)| *owner == id)
            .map(|(_, counts)| counts)
            .or_else(|| {
                root.user_view
                    .as_ref()
                    .and_then(|user| user.profile.as_ref())
                    .filter(|profile| profile.id == id)
                    .map(|profile| [profile.likes, profile.followings, profile.followers])
            })
            .unwrap_or_default();
        body = body.child(counted_segments(
            "people-tab",
            &options,
            view.kind,
            move |kind| {
                let index = match kind {
                    People::Likes => 0,
                    People::Following => 1,
                    _ => 2,
                };
                counts[index].map(|count| SharedString::from(compact(count)))
            },
            root,
            cx,
            move |this, kind, cx| this.open(Page::People(kind, id), cx),
        ));
    }
    if view.loading {
        return body.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(24.))
                .children((0..6).map(|_| {
                    div()
                        .size(px(TILE))
                        .rounded_full()
                        .bg(theme::card())
                        .into_any_element()
                })),
        );
    }
    if view.kind == People::Likes {
        if view.items.is_empty() {
            return body.child(
                div()
                    .text_color(theme::fg_3())
                    .child(crate::i18n::tr("Nothing here yet.")),
            );
        }
        return body.child(super::lazy::list(
            &root.lazy,
            "people-likes",
            &root.detail_scroll.handle,
            view.items
                .iter()
                .map(|item| SharedString::from(item.id.clone()))
                .collect(),
            220.,
            8.,
            |index| feed::card(List::People, index, &view.items[index], root, cx),
        ));
    }
    if view.people.is_empty() {
        return body.child(
            div()
                .text_color(theme::fg_3())
                .child(crate::i18n::tr("Nothing here yet.")),
        );
    }
    let width = root.grid_width.get();
    let columns = (((width + GRID_GAP) / (TILE + GRID_GAP)).floor() as usize).max(1);
    let rows: Vec<SharedString> = view
        .people
        .chunks(columns)
        .map(|row| SharedString::from(format!("{columns}-{}", row[0].id)))
        .collect();
    let probe = root.grid_width.clone();
    body.child(
        div()
            .w_full()
            .relative()
            .child(super::lazy::list(
                &root.lazy,
                "people-grid",
                &root.detail_scroll.handle,
                rows,
                TILE + 40.,
                GRID_GAP,
                |row| {
                    div()
                        .flex()
                        .gap(px(GRID_GAP))
                        .children(
                            view.people
                                .chunks(columns)
                                .nth(row)
                                .unwrap_or_default()
                                .iter()
                                .map(|person| {
                                    person_card(person, TILE, root, cx).into_any_element()
                                }),
                        )
                        .into_any_element()
                },
            ))
            .child(
                gpui::canvas(
                    move |bounds, window, _| {
                        let measured = f32::from(bounds.size.width);
                        if (probe.replace(measured) - measured).abs() > 0.5 {
                            window.refresh();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            ),
    )
}

const GRID_GAP: f32 = 24.;
