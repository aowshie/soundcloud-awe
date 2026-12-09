use gpui::{
    ClickEvent, Context, FontWeight, SharedString, Transformation, div, prelude::*, px, radians,
    svg,
};

use super::{Page, People, Root, ago, artwork, glass, heading, side};
use crate::api::{Notice, Notification};
use super::peek::Peekable;
use crate::theme;

const AVATAR: f32 = 48.;
const ART: f32 = 48.;
const POPUP: f32 = 400.;
const POPUP_ROWS: usize = 6;
const RECENT: usize = 6;
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn date(iso: &str) -> String {
    let relative = ago(iso);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64);
    if super::timestamp(iso).is_some_and(|then| now - then < 2_592_000) {
        return relative;
    }
    let part = |range: std::ops::Range<usize>| iso.get(range)?.parse::<usize>().ok();
    match (part(0..4), part(5..7), part(8..10)) {
        (Some(year), Some(month), Some(day)) if (1..=12).contains(&month) => {
            format!("{day} {} {year}", crate::i18n::tr(MONTHS[month - 1]))
        }
        _ => relative,
    }
}

fn action(notice: &Notification) -> String {
    let noun = |notice: &Notification| {
        if notice
            .item
            .as_ref()
            .is_some_and(|item| item.track_id.is_none())
        {
            if crate::i18n::ru() {
                "плейлист"
            } else {
                "playlist"
            }
        } else if crate::i18n::ru() {
            "трек"
        } else {
            "track"
        }
    };
    let title = notice
        .item
        .as_ref()
        .map(|item| item.title.clone())
        .unwrap_or_default();
    match notice.kind {
        Notice::Follow => crate::i18n::tr("started following you").to_owned(),
        _ if crate::i18n::ru() => match notice.kind {
            Notice::Follow => crate::i18n::tr("started following you").to_owned(),
            Notice::Like => format!("лайкнул(а) ваш {} \u{ab}{title}\u{bb}", noun(notice)),
            Notice::Repost => format!("репостнул(а) ваш {} \u{ab}{title}\u{bb}", noun(notice)),
            Notice::Comment => format!(
                "оставил(а) комментарий \u{ab}{}\u{bb} к вашему треку",
                notice.body
            ),
            Notice::Mention => format!("упомянул(а) вас: \u{ab}{}\u{bb}", notice.body),
        },
        Notice::Like => format!("liked your {} \u{201c}{title}\u{201d}", noun(notice)),
        Notice::Repost => format!("reposted your {} \u{201c}{title}\u{201d}", noun(notice)),
        Notice::Comment => format!("commented \u{201c}{}\u{201d} on your track", notice.body),
        Notice::Mention => format!("mentioned you: \u{201c}{}\u{201d}", notice.body),
    }
}

fn row(
    prefix: &str,
    index: usize,
    notice: &Notification,
    clamp: bool,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::AnyElement {
    let user = notice.user.id;
    let avatar_key = SharedString::from(format!("{prefix}-avatar-{index}"));
    let name_key = SharedString::from(format!("{prefix}-name-{index}"));
    let name_hover = root.fades.value(&name_key);
    let avatar = root
        .fades
        .pressable(div().id(avatar_key.clone()), &avatar_key)
        .flex_none()
        .size(px(AVATAR))
        .rounded_full()
        .overflow_hidden()
        .bg(theme::card())
        .cursor_pointer()
        .opacity(root.fades.dim(&avatar_key))
        .peek(user, avatar_key.clone(), root, cx)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open(Page::User(user), cx)))
        .child(artwork(
            root.image(notice.user.avatar.as_ref(), AVATAR),
            AVATAR,
            AVATAR / 2.,
        ));
    let name = root
        .fades
        .pressable(div().id(name_key.clone()), &name_key)
        .flex_none()
        .cursor_pointer()
        .font_weight(FontWeight::BOLD)
        .text_color(theme::mix(theme::fg(), theme::fg_2(), name_hover * 0.5))
        .peek(user, name_key, root, cx)
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open(Page::User(user), cx)))
        .child(notice.user.name.clone());
    let text = div()
        .flex()
        .flex_wrap()
        .gap_x(px(6.))
        .text_size(px(14.))
        .line_height(px(20.))
        .child(name)
        .child(
            div()
                .min_w_0()
                .text_color(theme::fg_2())
                .when(clamp, |el| el.line_clamp(2))
                .child(action(notice)),
        );
    let when = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(theme::fg_3())
        .child(
            svg()
                .path("icons/user.svg")
                .size(px(12.))
                .text_color(theme::fg_3()),
        )
        .child(date(&notice.created));
    let trailing: Option<gpui::AnyElement> = match (&notice.kind, &notice.item) {
        (Notice::Follow, _) => (root.library.user_id != Some(user)).then(|| {
            side::follow_button(
                SharedString::from(format!("{prefix}-follow-{index}")),
                user,
                "Follow back",
                root,
                cx,
            )
            .into_any_element()
        }),
        (_, Some(item)) => {
            let key = SharedString::from(format!("{prefix}-art-{index}"));
            let page = root.item_page(item);
            Some(
                root.fades
                    .pressable(div().id(key.clone()), &key)
                    .flex_none()
                    .opacity(root.fades.dim(&key))
                    .when_some(page, |el, page| {
                        el.cursor_pointer().on_click(
                            cx.listener(move |this, _: &ClickEvent, _, cx| this.open(page, cx)),
                        )
                    })
                    .child(artwork(root.image(item.artwork.as_ref(), ART), ART, 4.))
                    .into_any_element(),
            )
        }
        _ => None,
    };
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .child(avatar)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(text)
                .child(when),
        )
        .children(trailing)
        .into_any_element()
}

pub fn popup(root: &Root, cx: &mut Context<Root>) -> Option<gpui::AnyElement> {
    let target = if root.notice_popup { 1. } else { 0. };
    root.fades.tween(
        "notice-popup",
        target,
        std::time::Duration::from_millis(180),
        0.,
    );
    let shown = root.fades.value_or("notice-popup", 0.);
    if !root.notice_popup && shown < 0.01 {
        return None;
    }
    let bell = root.bell_hovered.clone();
    let all_key = "notice-view-all";
    let all_hover = root.fades.value(all_key);
    let body: gpui::AnyElement = if root.notifications.is_empty() {
        div()
            .py(px(24.))
            .text_color(theme::fg_3())
            .child(if root.notices_loading {
                crate::i18n::tr("Loading\u{2026}")
            } else {
                crate::i18n::tr("No notifications yet.")
            })
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .children(
                root.notifications
                    .iter()
                    .take(POPUP_ROWS)
                    .enumerate()
                    .map(|(index, notice)| row("popup", index, notice, true, root, cx)),
            )
            .into_any_element()
    };
    Some(
        div()
            .id("notice-popup")
            .absolute()
            .top(px(56. - 8. * (1. - shown)))
            .right(px({
                let end = root.bar_room.get().2;
                if end > 0. {
                    (root.viewport - end).max(0.)
                } else {
                    140.
                }
            }))
            .w(px(POPUP))
            .opacity(shown)
            .occlude()
            .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                if !bell.get() {
                    this.close_notices(cx);
                }
            }))
            .child(
                div()
                    .relative()
                    .p(px(16.))
                    .rounded(px(16.))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(super::popover(16., shown))
                    .child(
                        div()
                            .text_size(px(20.))
                            .line_height(px(28.))
                            .font_weight(FontWeight::BOLD)
                            .child(crate::i18n::tr("Notifications")),
                    )
                    .child(body)
                    .child(
                        div().flex().justify_center().child(
                            root.fades
                                .pressable(div().id(all_key), all_key)
                                .opacity(root.fades.dim(all_key))
                                .cursor_pointer()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::mix(theme::fg_2(), theme::fg(), all_hover))
                                .on_hover(root.fades.hover(all_key))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.close_notices(cx);
                                    this.open(Page::Notifications, cx);
                                }))
                                .child(crate::i18n::tr("View all notifications")),
                        ),
                    ),
            )
            .into_any_element(),
    )
}

fn filter(root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let key = "notice-filter";
    let hover = root.fades.value(key);
    let label = root
        .notice_filter
        .map_or(crate::i18n::tr("All notifications"), |notice| {
            notice.label()
        });
    let options: Vec<Option<Notice>> = std::iter::once(None)
        .chain(Notice::ALL.into_iter().map(Some))
        .collect();
    div()
        .relative()
        .flex_none()
        .child(
            root.fades
                .pressable(div().id(key), key)
                .relative()
                .opacity(root.fades.dim(key))
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(36.))
                .px(px(14.))
                .rounded_full()
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(glass(18., hover))
                .on_hover(root.fades.hover(key))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.filter_menu = !this.filter_menu;
                    cx.notify();
                }))
                .child(label)
                .child(
                    svg()
                        .path("icons/chevron_right.svg")
                        .size(px(14.))
                        .text_color(theme::fg_2())
                        .with_transformation(Transformation::rotate(radians(
                            std::f32::consts::FRAC_PI_2,
                        ))),
                ),
        )
        .when(root.filter_menu, |el| {
            el.child(
                gpui::deferred(
                    div()
                        .id("notice-filter-menu")
                        .absolute()
                        .top(px(44.))
                        .right_0()
                        .w(px(200.))
                        .p(px(6.))
                        .rounded(px(14.))
                        .overflow_hidden()
                        .occlude()
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.filter_menu = false;
                            cx.notify();
                        }))
                        .child(super::popover(14., 1.))
                        .children(options.into_iter().enumerate().map(|(index, option)| {
                            let item = SharedString::from(format!("notice-filter-{index}"));
                            let hover = root.fades.value(&item);
                            let active = root.notice_filter == option;
                            root.fades
                                .pressable(div().id(item.clone()), &item)
                                .relative()
                                .h(px(32.))
                                .px(px(10.))
                                .flex()
                                .items_center()
                                .rounded(px(8.))
                                .cursor_pointer()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if active {
                                    theme::fg()
                                } else {
                                    theme::mix(theme::fg_2(), theme::fg(), hover)
                                })
                                .bg(theme::mix(theme::clear(), theme::glass_hover(), hover))
                                .on_hover(root.fades.hover(item))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.notice_filter = option;
                                    this.filter_menu = false;
                                    cx.notify();
                                }))
                                .child(
                                    option.map_or(crate::i18n::tr("All notifications"), |notice| {
                                        notice.label()
                                    }),
                                )
                        })),
                )
                .with_priority(1),
            )
        })
}

pub fn page(root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let shown: Vec<(usize, &Notification)> = root
        .notifications
        .iter()
        .enumerate()
        .filter(|(_, notice)| root.notice_filter.is_none_or(|kind| notice.kind == kind))
        .collect();
    let main = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(24.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(heading(crate::i18n::tr("Notifications")))
                .child(filter(root, cx)),
        )
        .child(if shown.is_empty() {
            div()
                .text_color(theme::fg_3())
                .child(if root.notices_loading {
                    crate::i18n::tr("Loading\u{2026}")
                } else {
                    crate::i18n::tr("Nothing here yet.")
                })
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(24.))
                .children(
                    shown
                        .into_iter()
                        .map(|(index, notice)| row("notice", index, notice, false, root, cx)),
                )
                .into_any_element()
        });
    let mut seen = Vec::new();
    let recent: Vec<_> = root
        .notifications
        .iter()
        .filter(|notice| notice.kind == Notice::Follow)
        .filter(|notice| {
            if seen.contains(&notice.user.id) {
                return false;
            }
            seen.push(notice.user.id);
            true
        })
        .take(RECENT)
        .collect();
    let aside = (!recent.is_empty()).then(|| {
        div()
            .flex_none()
            .w(px(side::WIDTH))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(side::header(
                "recent-followers-all",
                crate::i18n::tr("RECENT FOLLOWERS").into(),
                crate::i18n::tr("View all"),
                Some(|this, _, cx| {
                    if let Some(id) = this.library.user_id {
                        this.open(Page::People(People::Followers, id), cx)
                    }
                }),
                root,
                cx,
            ))
            .children(recent.into_iter().enumerate().map(|(index, notice)| {
                side::person_row(
                    "recent-follower",
                    index,
                    &notice.user,
                    Some(crate::i18n::tr("Follow back")),
                    root,
                    cx,
                )
            }))
    });
    super::pages::page("notices-page", root).child(
        div()
            .flex()
            .items_start()
            .gap(px(48.))
            .child(main)
            .children(aside.map(|aside| {
                side::sticky("notices-side", &root.detail_scroll.handle, aside, root, cx)
            })),
    )
}
