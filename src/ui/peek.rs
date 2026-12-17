use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, FontWeight, Pixels, SharedString, Window, canvas,
    div, prelude::*, px, svg,
};

use super::{Page, Root, artwork};
use crate::api::Profile;
use crate::theme;

const OPEN_AFTER: Duration = Duration::from_millis(280);
const CLOSE_AFTER: Duration = Duration::from_millis(90);
const GAP: f32 = 8.;
/// Until the card has been measured once.
const HEIGHT: f32 = 240.;
/// The card fades in and drifts a few pixels away from the name, as iOS popovers do.
const SHOW: Duration = Duration::from_millis(190);
const HIDE: Duration = Duration::from_millis(130);
const DRIFT: f32 = 5.;
const OPEN: &str = "peek-open";
const WIDTH: f32 = 220.;
const AVATAR: f32 = 96.;
const EDGE: f32 = 8.;
const CACHE: usize = 64;

#[derive(Default)]
pub struct Peek {
    pub user: Option<u64>,
    at: Bounds<Pixels>,
    link: Rc<Cell<Option<u64>>>,
    card: Rc<Cell<bool>>,
    cards: std::collections::HashMap<u64, Profile>,
    loading: Option<u64>,
    /// The user whose card is drawn, kept while it fades out.
    shown: Cell<Option<u64>>,
    height: Rc<Cell<f32>>,
}

impl Root {
    fn peek_link(&mut self, user: u64, inside: bool, at: Bounds<Pixels>, cx: &mut Context<Self>) {
        if inside {
            self.peek.link.set(Some(user));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(OPEN_AFTER).await;
                this.update(cx, |this, cx| {
                    if this.peek.link.get() == Some(user) {
                        this.show_peek(user, at, cx);
                    }
                })
                .ok();
            })
            .detach();
        } else {
            if self.peek.link.get() == Some(user) {
                self.peek.link.set(None);
            }
            self.schedule_peek_close(cx);
        }
    }

    fn schedule_peek_close(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLOSE_AFTER).await;
            this.update(cx, |this, cx| {
                let user = this.peek.user;
                if user.is_some() && this.peek.link.get() != user && !this.peek.card.get() {
                    this.peek.user = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn dismiss_peek(&mut self) {
        self.peek.user = None;
        self.peek.shown.set(None);
        self.peek.link.set(None);
        self.peek.card.set(false);
    }

    fn show_peek(&mut self, user: u64, at: Bounds<Pixels>, cx: &mut Context<Self>) {
        self.peek.user = Some(user);
        self.peek.at = at;
        cx.notify();
        if self.peek.cards.contains_key(&user) || self.peek.loading == Some(user) {
            return;
        }
        self.peek.loading = Some(user);
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { session.profile(user) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                if this.peek.loading == Some(user) {
                    this.peek.loading = None;
                }
                if let Ok(profile) = found {
                    if this.peek.cards.len() >= CACHE {
                        this.peek.cards.clear();
                    }
                    let avatar = profile.avatar.clone();
                    this.peek.cards.insert(user, profile);
                    if let Some(avatar) = avatar {
                        this.request_images(vec![avatar], cx);
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

pub fn anchor() -> (Rc<Cell<Bounds<Pixels>>>, AnyElement) {
    let store = Rc::new(Cell::new(Bounds::default()));
    let measured = store.clone();
    let probe = canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {})
        .absolute()
        .inset_0()
        .into_any_element();
    (store, probe)
}

pub fn hover(
    user: u64,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    fade: impl Fn(&bool, &mut Window, &mut App) + 'static,
    cx: &mut Context<Root>,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    let entity = cx.weak_entity();
    move |inside: &bool, window: &mut Window, cx: &mut App| {
        fade(inside, window, cx);
        let at = bounds.get();
        let inside = *inside;
        entity
            .update(cx, |this, cx| this.peek_link(user, inside, at, cx))
            .ok();
    }
}

pub fn render(root: &Root, cx: &mut Context<Root>) -> Option<AnyElement> {
    let peek = &root.peek;
    // Shown once the profile is in, so the card never pops in empty.
    let wanted = peek.user.filter(|user| peek.cards.contains_key(user));
    if let Some(user) = wanted
        && peek.shown.get() != Some(user)
    {
        root.fades.jump(OPEN, 0.);
        peek.shown.set(Some(user));
    }
    let user = peek.shown.get()?;
    let target = if wanted.is_some() { 1. } else { 0. };
    let time = if wanted.is_some() { SHOW } else { HIDE };
    root.fades.glide(OPEN, target, time, 0.);
    let open = root.fades.value_or(OPEN, 0.);
    if wanted.is_none() && open <= 0.01 {
        peek.shown.set(None);
        return None;
    }
    let profile = peek.cards.get(&user)?;
    let eased = 1. - (1. - open).powi(3);
    let at = peek.at;
    // Centred on the name, kept inside the window, and on whichever side has room.
    let x = (f32::from(at.center().x) - WIDTH / 2.)
        .min(root.viewport - WIDTH - EDGE)
        .max(EDGE);
    let height = match peek.height.get() {
        0. => HEIGHT,
        measured => measured,
    };
    let room_below = root.viewport_h - EDGE - (f32::from(at.bottom()) + GAP);
    let room_above = f32::from(at.top()) - GAP - EDGE;
    let below = room_below >= height || room_below >= room_above;
    let drift = DRIFT * (1. - eased);
    let (y, corner) = if below {
        (f32::from(at.bottom()) + GAP - drift, gpui::Anchor::TopLeft)
    } else {
        (f32::from(at.top()) - GAP + drift, gpui::Anchor::BottomLeft)
    };
    let measured = peek.height.clone();
    let card = root.peek.card.clone();
    let entity = cx.weak_entity();
    let place = [profile.city.as_str(), profile.country.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let own = root.library.user_id == Some(user);
    let key = SharedString::from("peek-name");
    let hover = root.fades.value(&key);
    Some(
        gpui::deferred(
            gpui::anchored()
                .position(gpui::point(px(x), px(y)))
                .anchor(corner)
                .snap_to_window_with_margin(px(EDGE))
                .child(
                    div()
                        .id("user-peek")
                        .w(px(WIDTH))
                        .opacity(eased)
                        .p(px(18.))
                        .rounded(px(16.))
                        .overflow_hidden()
                        .occlude()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(10.))
                        .on_hover(move |inside: &bool, _: &mut Window, cx: &mut App| {
                            card.set(*inside);
                            entity
                                .update(cx, |this, cx| {
                                    if !*inside {
                                        this.schedule_peek_close(cx);
                                    } else if this.peek.user.is_none() {
                                        // Caught while fading out: stay.
                                        this.peek.user = Some(user);
                                        cx.notify();
                                    }
                                })
                                .ok();
                        })
                        .child(
                            canvas(
                                move |bounds, _, _| measured.set(f32::from(bounds.size.height)),
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .inset_0(),
                        )
                        .child(super::popover(16., eased))
                        .child(
                            div()
                                .id("peek-avatar")
                                .size(px(AVATAR))
                                .rounded_full()
                                .overflow_hidden()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.dismiss_peek();
                                    this.open(Page::User(user), cx)
                                }))
                                .child(artwork(
                                    root.image(profile.avatar.as_ref(), AVATAR),
                                    AVATAR,
                                    AVATAR / 2.,
                                )),
                        )
                        .child(
                            root.fades
                                .pressable(div().id(key.clone()), &key)
                                .max_w_full()
                                .truncate()
                                .cursor_pointer()
                                .text_size(px(15.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme::mix(theme::fg(), theme::fg_2(), hover * 0.4))
                                .on_hover(root.fades.hover(key))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.dismiss_peek();
                                    this.open(Page::User(user), cx)
                                }))
                                .child(profile.name.clone()),
                        )
                        .children(profile.followers.map(|followers| {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .text_size(px(13.))
                                .text_color(theme::fg_2())
                                .child(
                                    svg()
                                        .path("icons/user.svg")
                                        .size(px(13.))
                                        .text_color(theme::fg_3()),
                                )
                                .child(super::feed::compact(followers))
                        }))
                        .when(!place.is_empty(), |el| {
                            el.child(
                                div()
                                    .max_w_full()
                                    .truncate()
                                    .text_size(px(13.))
                                    .text_color(theme::fg_3())
                                    .child(place),
                            )
                        })
                        .when(!own && root.library.user_id.is_some(), |el| {
                            el.child(div().pt(px(4.)).child(super::side::follow_button(
                                "peek-follow".into(),
                                user,
                                "Follow",
                                root,
                                cx,
                            )))
                        }),
                ),
        )
        .with_priority(2)
        .into_any_element(),
    )
}

pub trait Peekable {
    fn peek(
        self,
        user: u64,
        key: impl Into<SharedString>,
        root: &Root,
        cx: &mut Context<Root>,
    ) -> Self;
}

impl Peekable for gpui::Stateful<gpui::Div> {
    fn peek(
        self,
        user: u64,
        key: impl Into<SharedString>,
        root: &Root,
        cx: &mut Context<Root>,
    ) -> Self {
        let (bounds, probe) = anchor();
        self.relative()
            .child(probe)
            .on_hover(hover(user, bounds, root.fades.hover(key.into()), cx))
    }
}
