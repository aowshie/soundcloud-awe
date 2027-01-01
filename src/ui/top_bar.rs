use std::time::Duration;

use std::sync::Arc;

use gpui::{
    AnyElement, App, ClickEvent, Context, FontWeight, SharedString, Window, WindowControlArea, div,
    img, prelude::*, px, svg,
};

use super::fade::Fades;
use super::{Page, People, Root, glass, switch};
use crate::theme;

const HEIGHT: f32 = 56.;
const CONTROL: f32 = 32.;

pub fn render(
    root: &Root,
    account_state: Account,
    window: &Window,
    cx: &mut Context<Root>,
) -> impl IntoElement {
    let fades = &root.fades;
    let left = root.settings.titlebar.buttons_side == crate::settings::Side::Left;
    let room = if left { 12. } else { 96. };
    let split = root.bar_split();
    let account = account(account_state, room, root, split, cx);
    let controls = window_controls(window, fades, root.settings.titlebar.mac_buttons(), left);
    let (before, after) = if left {
        (Some(controls), None)
    } else {
        (None, Some(controls))
    };
    div()
        .id("top-bar")
        .relative()
        .flex_none()
        .h(px(HEIGHT))
        .w_full()
        .flex()
        .items_center()
        .window_control_area(WindowControlArea::Drag)
        .when(cfg!(target_os = "macos"), move_window)
        .children(before)
        .child(div().flex_none().w(px(root.bar_pads().0)))
        .child(
            div()
                .relative()
                .child(navigation(root, !left, cx))
                .child(edge_probe(root.bar_room.clone(), true)),
        )
        .child(div().flex_1())
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .children(update(root, cx))
                .child(account)
                .child(edge_probe(root.bar_room.clone(), false)),
        )
        .child(div().flex_none().w(px(root.bar_pads().1)))
        .when(split, |el| {
            el.child(
                div()
                    .flex_none()
                    .pr(px(12.))
                    .child(settings_button(fades, cx)),
            )
        })
        .children(after)
        .child(search(root, window, cx))
}

fn icon(path: &'static str, size: f32) -> gpui::Svg {
    svg().path(path).size(px(size)).flex_none()
}

fn navigation(root: &Root, edge: bool, cx: &mut Context<Root>) -> impl IntoElement {
    let page = root.page;
    let fades = &root.fades;
    let mut choices = vec![switch::Choice {
        badge: None,
        label: crate::i18n::tr("Home").into(),
        icon: Some("icons/home.svg"),
        active: page == Page::Home,
        on_click: Box::new(cx.listener(|this, _: &ClickEvent, _, cx| this.open(Page::Home, cx))),
    }];
    if root.settings.titlebar.show_feed {
        choices.push(switch::Choice {
            badge: None,
            label: crate::i18n::tr("Feed").into(),
            icon: Some("icons/feed.svg"),
            active: page == Page::Feed,
            on_click: Box::new(
                cx.listener(|this, _: &ClickEvent, _, cx| this.open(Page::Feed, cx)),
            ),
        });
    }
    if root.signed_in_now() && root.settings.titlebar.show_likes {
        choices.push(switch::Choice {
            badge: None,
            label: crate::i18n::tr("Likes").into(),
            icon: Some("icons/heart.svg"),
            active: root
                .library
                .user_id
                .is_some_and(|id| page == Page::People(People::Likes, id)),
            on_click: Box::new(cx.listener(|this, _: &ClickEvent, _, cx| this.open_likes(cx))),
        });
    }
    if root.signed_in_now() && root.settings.titlebar.show_library {
        choices.push(switch::Choice {
            badge: None,
            label: crate::i18n::tr("Library").into(),
            icon: Some("icons/library.svg"),
            active: matches!(page, Page::Library(_)),
            on_click: Box::new(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.open(Page::Library(super::Lib::Overview), cx)
            })),
        });
    }
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .pl(px(if edge { theme::EDGE } else { 12. }))
        .child({
            let target = if root.settings.titlebar.show_logo {
                1.
            } else {
                0.
            };
            fades.glide("top-logo", target, Duration::from_millis(300), target);
            let shown = fades.value_or("top-logo", target);
            div()
                .flex_none()
                .w(px(32. * shown))
                .mr(px(-12. * (1. - shown)))
                .overflow_hidden()
                .opacity(shown)
                .child(icon("icons/logo.svg", 32.).text_color(theme::icon_hover()))
        })
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(4.))
                .p(px(4.))
                .rounded_full()
                .child(glass(18., 0.))
                .child(history_button(true, root, cx))
                .child(history_button(false, root, cx))
                .child(refresh_button(root, cx))
                .child(switch::render("nav", 14., choices, root, cx)),
        )
}

fn refresh_button(root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let fades = &root.fades;
    let hover = fades.value("refresh");
    let turn = fades.value("refresh-turn");
    fades
        .pressable(
            div()
                .id("refresh")
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .occlude()
                .opacity(fades.dim("refresh"))
                .on_hover(fades.hover("refresh"))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.fades.jump("refresh-turn", 0.);
                    this.fades
                        .tween("refresh-turn", 1., Duration::from_millis(650), 0.);
                    this.refresh_page(cx);
                })),
            "refresh",
        )
        .child(
            icon("icons/set_refresh.svg", 18.)
                .text_color(theme::mix(theme::fg_2(), theme::fg(), hover))
                .with_transformation(gpui::Transformation::rotate(gpui::radians(
                    turn * std::f32::consts::TAU,
                ))),
        )
}

fn history_button(back: bool, root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let fades = &root.fades;
    let (id, path, enabled) = if back {
        ("back", "icons/back.svg", !root.history.is_empty())
    } else {
        (
            "forward",
            "icons/chevron_right.svg",
            !root.forward.is_empty(),
        )
    };
    let hover = if enabled { fades.value(id) } else { 0. };
    let button = div()
        .id(id)
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .occlude()
        .opacity(if enabled { fades.dim(id) } else { 0.35 })
        .when(enabled, |el| {
            el.cursor_pointer()
                .on_hover(fades.hover(id))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if back {
                        this.back(cx)
                    } else {
                        this.go_forward(cx)
                    }
                }))
        });
    let glyph = icon(path, 16.).text_color(theme::mix(theme::fg_2(), theme::fg(), hover));
    if enabled {
        fades.pressable(button, id).child(glyph).into_any_element()
    } else {
        button.child(glyph).into_any_element()
    }
}

const SEARCH_NARROW: f32 = 200.;
const SEARCH_WIDE: f32 = 384.;
const SEARCH_GAP: f32 = 12.;

fn edge_probe(
    room: std::rc::Rc<std::cell::Cell<(f32, f32, f32)>>,
    start: bool,
) -> impl IntoElement {
    gpui::canvas(
        move |bounds, window, _| {
            let (nav, account, end) = room.get();
            let next = if start {
                (f32::from(bounds.origin.x + bounds.size.width), account, end)
            } else {
                (
                    nav,
                    f32::from(bounds.origin.x),
                    f32::from(bounds.origin.x + bounds.size.width),
                )
            };
            if (next.0 - nav).abs() > 0.5
                || (next.1 - account).abs() > 0.5
                || (next.2 - end).abs() > 0.5
            {
                room.set(next);
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

fn search(root: &Root, window: &Window, cx: &mut Context<Root>) -> impl IntoElement {
    let fades = &root.fades;
    let input = root.search_input.read(cx);
    let focused = input.focus_handle().is_focused(window);
    let filled = !input.text().is_empty();
    let open = focused || filled;
    let target = if open { 1. } else { 0. };
    fades.glide("search-open", target, Duration::from_millis(340), target);
    let (nav, account, _) = root.bar_room.get();
    let viewport = f32::from(window.viewport_size().width);
    let center = viewport / 2.;
    let measured = account > nav && nav > 0.;
    let room = if measured {
        2. * (center - nav).min(account - center) - 2. * SEARCH_GAP
    } else {
        SEARCH_WIDE
    };
    let right = measured
        && (root.settings.titlebar.search == crate::settings::SearchPlace::Right
            || room < SEARCH_NARROW);
    let wide = if right {
        SEARCH_WIDE
            .min(account - nav - 2. * SEARCH_GAP)
            .max(SEARCH_NARROW)
    } else {
        SEARCH_WIDE.min(room).max(SEARCH_NARROW)
    };
    let width = SEARCH_NARROW + (wide - SEARCH_NARROW) * fades.value_or("search-open", target);
    let x = if right {
        account - SEARCH_GAP - width
    } else {
        center - width / 2.
    };
    let hovered = root.field_hovered.clone();
    let fade = fades.hover("search");
    let focus = root.search_input.read(cx).focus_handle().clone();
    let field =
        div()
            .id("search")
            .on_hover(move |inside: &bool, window: &mut Window, cx: &mut App| {
                hovered.set(*inside);
                fade(inside, window, cx)
            })
            .relative()
            .flex()
            .items_center()
            .gap(px(8.))
            .w(px(width))
            .h(px(36.))
            .px(px(12.))
            .rounded_full()
            .cursor_text()
            .occlude()
            .on_click(move |_, window, cx| window.focus(&focus, cx))
            .on_action(cx.listener(|this, _: &super::input::Submit, window, cx| {
                this.submit_search(window, cx)
            }))
            .on_action(cx.listener(|this, _: &super::input::Cancel, window, cx| {
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .child(glass(18., fades.value("search")))
            .child(icon("icons/search.svg", 16.).text_color(theme::fg_3()))
            .on_key_down(
                cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| this.suggest_key(event, cx)),
            )
            .child(div().flex_1().min_w_0().child(root.search_input.clone()))
            .when(filled, |el| {
                let key = "search-clear";
                el.child(
                    div()
                        .id(key)
                        .flex_none()
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_hover(fades.hover(key))
                        // The press goes on to the field, which takes the focus.
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.search_input.update(cx, |input, cx| input.clear(cx));
                            cx.notify();
                        }))
                        .child(icon("icons/close.svg", 12.).text_color(theme::mix(
                            theme::fg_3(),
                            theme::fg(),
                            fades.value(key),
                        ))),
                )
            })
            .children(super::suggest::render(root, focused, cx));
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .left(px(x))
        .flex()
        .items_center()
        .child(field)
}

pub struct Account {
    pub user_id: Option<u64>,
    pub signed_in: bool,
    pub avatar: Option<Arc<gpui::RenderImage>>,
    pub menu: bool,
}

fn settings_button(fades: &Fades, cx: &mut Context<Root>) -> gpui::Stateful<gpui::Div> {
    round_button("settings", "icons/sidebar.svg", fades)
        .on_hover(fades.hover("settings"))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_settings(cx)))
}

fn account(
    account: Account,
    room: f32,
    root: &Root,
    split: bool,
    cx: &mut Context<Root>,
) -> AnyElement {
    let fades = &root.fades;
    let bell = root.bell_hovered.clone();
    let mail = root.chat.hovered.clone();
    let unread = root.chat.unread();
    let row = div().flex().items_center().gap(px(8.)).pr(px(12.));
    if !account.signed_in {
        return row
            .child(
                fades
                    .pressable(div().id("sign-in"), "sign-in")
                    .flex()
                    .items_center()
                    .h(px(CONTROL))
                    .px(px(16.))
                    .rounded_full()
                    .bg(theme::accent())
                    .text_color(theme::on_accent())
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .occlude()
                    .opacity((1. - 0.12 * fades.value("sign-in")) * fades.dim("sign-in"))
                    .on_hover(fades.hover("sign-in"))
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.sign_in(window, cx)),
                    )
                    .child(crate::i18n::tr("Sign in")),
            )
            .into_any_element();
    }
    row.child(
        div()
            .relative()
            .child(
                round_button("messages", "icons/mail.svg", fades)
                    .on_hover({
                        let fade = fades.hover("messages");
                        move |inside: &bool, window: &mut Window, cx: &mut App| {
                            mail.set(*inside);
                            fade(inside, window, cx)
                        }
                    })
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_chat(cx))),
            )
            .when(unread, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(6.))
                        .right(px(6.))
                        .size(px(8.))
                        .rounded_full()
                        .bg(theme::accent()),
                )
            }),
    )
    .child(
        round_button("notifications", "icons/bell.svg", fades)
            .on_hover({
                let bell = bell.clone();
                let fade = fades.hover("notifications");
                move |inside: &bool, window: &mut Window, cx: &mut App| {
                    bell.set(*inside);
                    fade(inside, window, cx)
                }
            })
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_notices(cx))),
    )
    .when(!split, |el| el.child(settings_button(fades, cx)))
    .child(
        div()
            .relative()
            .child(
                fades
                    .pressable(div().id("profile"), "profile")
                    .opacity(fades.dim("profile"))
                    .size(px(CONTROL))
                    .rounded_full()
                    .bg(theme::card())
                    .border_1()
                    .border_color(theme::stroke())
                    .cursor_pointer()
                    .occlude()
                    .border_color(theme::mix(
                        theme::stroke(),
                        theme::fg_3(),
                        fades.value("profile"),
                    ))
                    .on_hover(fades.hover("profile"))
                    .overflow_hidden()
                    .when_some(account.user_id, |el, id| {
                        el.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open(Page::User(id), cx)
                        }))
                    })
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
                            this.profile_menu = !this.profile_menu;
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .when_some(account.avatar, |el, avatar| {
                        el.child(img(avatar).size_full().rounded_full())
                    }),
            )
            .when(account.menu, |el| el.child(profile_menu(room, fades, cx))),
    )
    .into_any_element()
}

const UPDATE_DOT: u32 = 0xffcc33;

fn update(root: &Root, cx: &mut Context<Root>) -> Option<AnyElement> {
    let installing = matches!(root.updating, super::Updating::Installing);
    let shown = installing || matches!(root.updating, super::Updating::Available(_));
    let target = if shown { 1. } else { 0. };
    root.fades
        .glide("update-shown", target, Duration::from_millis(260), 0.);
    let appear = root.fades.value_or("update-shown", target);
    if !shown && appear < 0.01 {
        return None;
    }
    Some(
        div()
            .relative()
            .mr(px(8. * appear))
            .opacity(appear * if installing { 0.55 } else { 1. })
            .child(
                round_button("update", "icons/update.svg", &root.fades).when(!installing, |el| {
                    el.on_hover(root.fades.hover("update"))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.update_action(cx)))
                }),
            )
            .child(
                div()
                    .absolute()
                    .top(px(5.))
                    .right(px(5.))
                    .size(px(8.))
                    .rounded_full()
                    .border_1()
                    .border_color(theme::bg())
                    .bg(gpui::rgb(UPDATE_DOT)),
            )
            .into_any_element(),
    )
}

const PROFILE_MENU: f32 = 120.;

fn profile_menu(room: f32, fades: &Fades, cx: &mut Context<Root>) -> impl IntoElement {
    let item = "log-out";
    let hover = fades.value(item);
    let overhang = ((PROFILE_MENU - CONTROL) / 2.).min((room - 8.).max(0.));
    gpui::deferred(
        div()
            .id("profile-menu")
            .absolute()
            .top(px(CONTROL + 8.))
            .left(px(CONTROL - PROFILE_MENU + overhang))
            .w(px(PROFILE_MENU))
            .p(px(6.))
            .rounded(px(14.))
            .overflow_hidden()
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.profile_menu = false;
                cx.notify();
            }))
            .child(super::popover(14., 1.))
            .child(
                fades
                    .pressable(div().id(item), item)
                    .relative()
                    .h(px(32.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::mix(theme::fg_2(), theme::fg(), hover))
                    .bg(theme::mix(theme::clear(), theme::glass_hover(), hover))
                    .on_hover(fades.hover(item))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.sign_out(cx)))
                    .child(crate::i18n::tr("Log out")),
            ),
    )
    .with_priority(1)
}

/// AppKit's own titlebar is only 28pt tall, so on macOS the bar moves the window itself, from
/// presses that land on the bar rather than on a control in it.
fn move_window(bar: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    thread_local! {
        static PRESSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    bar.on_mouse_down(gpui::MouseButton::Left, |event, window, _| {
        if event.click_count == 2 {
            window.titlebar_double_click();
        } else {
            PRESSED.set(true);
        }
    })
    .on_mouse_up(gpui::MouseButton::Left, |_, _, _| PRESSED.set(false))
    .on_mouse_up_out(gpui::MouseButton::Left, |_, _, _| PRESSED.set(false))
    .on_mouse_move(|event, window, _| {
        if event.dragging() && PRESSED.replace(false) {
            window.start_window_move();
        }
    })
}

fn round_button(id: &'static str, path: &'static str, fades: &Fades) -> gpui::Stateful<gpui::Div> {
    let hover = fades.value(id);
    fades
        .pressable(div().id(id), id)
        .opacity(fades.dim(id))
        .size(px(CONTROL))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .occlude()
        .bg(theme::mix(theme::clear(), theme::glass_hover(), hover))
        .child(icon(path, 20.).text_color(theme::mix(theme::fg_2(), theme::fg(), hover)))
}

fn traffic(
    id: &'static str,
    colors: (u32, u32, u32),
    glyph: &'static str,
    area: WindowControlArea,
    active: bool,
    fades: &Fades,
) -> AnyElement {
    let group = fades.value("traffic");
    let lit = if active { 1. } else { group };
    let (fill, edge, mark) = colors;
    let idle = theme::pick(gpui::rgb(0x3a3a3a), gpui::rgb(0xd6d6d6));
    let pressed = fades.pressed(id);
    let base = theme::mix(
        theme::mix(idle, gpui::rgb(fill), lit),
        gpui::black().into(),
        pressed * 0.18,
    );
    let border = theme::mix(idle, gpui::rgb(edge), lit);
    fades
        .pressable(div().id(id), id)
        .size(px(14.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(base)
        .border(px(0.5))
        .border_color(border)
        .cursor_default()
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            let Some(hwnd) = crate::native::hwnd(window) else {
                return;
            };
            match area {
                WindowControlArea::Close => crate::native::close(hwnd),
                WindowControlArea::Min => crate::native::minimize(hwnd),
                _ => crate::native::toggle_maximize(hwnd),
            }
        })
        .child(
            svg()
                .path(glyph)
                .size(px(10.))
                .text_color(theme::fade(gpui::rgb(mark), group)),
        )
        .into_any_element()
}

fn window_controls(window: &Window, fades: &Fades, mac: bool, left: bool) -> AnyElement {
    if mac {
        let active = window.is_window_active();
        return div()
            .id("traffic")
            .occlude()
            .flex()
            .items_center()
            .gap(px(9.))
            .when(left, |el| el.pl(px(theme::EDGE)).pr(px(10.)))
            .when(!left, |el| el.pl(px(10.)).pr(px(theme::EDGE)))
            .h(px(32.))
            .on_hover(fades.hover("traffic"))
            .child(traffic(
                "mac-close",
                (0xff5f57, 0xe0443e, 0x4d0000),
                "icons/mac_close.svg",
                WindowControlArea::Close,
                active,
                fades,
            ))
            .child(traffic(
                "mac-min",
                (0xfebc2e, 0xdea123, 0x995700),
                "icons/mac_min.svg",
                WindowControlArea::Min,
                active,
                fades,
            ))
            .child(traffic(
                "mac-max",
                (0x28c840, 0x1aab29, 0x006500),
                "icons/mac_max.svg",
                WindowControlArea::Max,
                active,
                fades,
            ))
            .into_any_element();
    }
    let maximize = if window.is_maximized() {
        "\u{E923}"
    } else {
        "\u{E922}"
    };
    let mut buttons = vec![
        window_control("minimize", "\u{E921}", WindowControlArea::Min, fades),
        window_control("maximize", maximize, WindowControlArea::Max, fades),
        window_control("close", "\u{E8BB}", WindowControlArea::Close, fades),
    ];
    if left {
        buttons.reverse();
    }
    div()
        .flex()
        .gap(px(4.))
        .when(left, |el| el.pl(px(12.)).pr(px(8.)))
        .when(!left, |el| el.pr(px(12.)))
        .h(px(32.))
        .children(buttons)
        .into_any_element()
}

fn window_control(
    id: &'static str,
    glyph: &'static str,
    area: WindowControlArea,
    fades: &Fades,
) -> AnyElement {
    let hover = fades.value(id);
    let color = if area == WindowControlArea::Close {
        theme::mix(theme::fg_2(), theme::close_hover(), hover)
    } else {
        theme::mix(theme::fg_2(), theme::fg(), hover)
    };
    div()
        .id(id)
        .w(px(40.))
        .h_full()
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .font_family(theme::ICON_FONT)
        .text_size(px(10.))
        .text_color(color)
        .window_control_area(area)
        .occlude()
        .on_hover(fades.hover(id))
        .child(SharedString::new_static(glyph))
        .into_any_element()
}
