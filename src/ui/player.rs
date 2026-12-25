use gpui::{
    AnimationExt, AnyElement, ClickEvent, Context, FontWeight, MouseButton, MouseDownEvent, Pixels,
    SharedString, Window, canvas, div, prelude::*, px, svg,
};

use super::fade::{FOLLOW, Fades, GLIDE, GROW, SETTLE};
use super::slider::{self, Track};
use super::{Page, Repeat, Root, artwork, duration, glass};
use crate::theme;

const HEIGHT: f32 = 68.;
const SPINNER: &str = "icons/spinner.svg";
const RADIUS: f32 = 22.;
const PRESS_SHRINK: f32 = 0.14;
const LARGE: f32 = 24.;
const SMALL: f32 = 16.;
const HEART: f32 = 18.;
/// The widest the title and artist get, in a small window and in a roomy one.
const INFO: (f32, f32) = (160., 240.);
const ART_RADIUS: f32 = 8.;
const INSET: f32 = 12.;
const ART: f32 = HEIGHT - 2. * INSET;
const PROGRESS_HOVER: &str = "progress-hover";
const PROGRESS_PRESS: &str = "progress-press";
const PROGRESS_SHOWN: &str = "progress-shown";
pub const CONTROL: f32 = 36.;

/// How wide `text` is on one line, set the way the title and artist are.
fn text_width(text: &str, size: f32, weight: FontWeight, window: &Window) -> f32 {
    let mut font = gpui::font(theme::FONT);
    font.weight = weight;
    let text = text.replace(['\n', '\r'], " ");
    let run = gpui::TextRun {
        len: text.len(),
        font,
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text.into(), px(size), &[run], None);
    // Rounded up with a pixel to spare, or the text would be cut with an ellipsis.
    f32::from(line.width()).ceil() + 1.
}

pub fn render(root: &Root, window: &Window, cx: &mut Context<Root>) -> Option<AnyElement> {
    let now = root.now.as_ref()?;
    let item = now.queue.get(now.index)?;
    root.fades
        .glide("player-in", 1., std::time::Duration::from_millis(520), 0.);
    let arrive = root.fades.value_or("player-in", 1.);
    let status = root.status;
    let total = if status.duration_ms > 0 {
        status.duration_ms
    } else {
        item.duration_ms
    };
    let position = status.position_ms.min(total);
    let progress = if total > 0 {
        position as f32 / total as f32
    } else {
        0.
    };
    let playing = status.playing || now.loading;
    let state = if playing { 1. } else { 0. };
    root.fades.glide(
        "play-state",
        state,
        std::time::Duration::from_millis(260),
        state,
    );
    let flip = root.fades.value_or("play-state", state);
    let pop = 1. - 0.6 * flip * (1. - flip);
    let subtitle = if now.failed && now.protected && !root.settings.general.support_drm {
        crate::i18n::tr("DRM track: turn on DRM support in settings").to_owned()
    } else if now.failed && now.protected {
        crate::i18n::tr("Protected by the rights holder").to_owned()
    } else if now.failed {
        crate::i18n::tr("Can't play this track").to_owned()
    } else {
        item.subtitle.clone()
    };

    // The link is in the track's menu too, so a small window gives its place to the timeline.
    let roomy = root.viewport >= super::SIDE_MIN;
    let info_width = text_width(&subtitle, 13., FontWeight::MEDIUM, window)
        .max(text_width(&item.title, 14., FontWeight::SEMIBOLD, window))
        .min(if roomy { INFO.1 } else { INFO.0 });
    root.fades.glide(
        "player-info",
        info_width,
        std::time::Duration::from_millis(280),
        info_width,
    );
    let info = div()
        .flex_none()
        .w(px(info_width))
        .flex()
        .flex_col()
        .child(super::feed::link_text(
            "player-artist".into(),
            subtitle,
            item.user_id.map(Page::User),
            13.,
            18.,
            if now.failed {
                theme::accent()
            } else {
                theme::fg_2()
            },
            false,
            root,
            cx,
        ))
        .child(super::feed::link_text(
            "player-title".into(),
            item.title.clone(),
            item.track_id.map(Page::Track),
            14.,
            20.,
            theme::fg(),
            true,
            root,
            cx,
        ));

    let hover = root.fades.value(PROGRESS_HOVER);
    let press = root.fades.value(PROGRESS_PRESS);
    let shown = if root.scrub.is_some() || root.fades.moving(PROGRESS_SHOWN) {
        root.fades.value_or(PROGRESS_SHOWN, progress)
    } else {
        progress
    };
    let shown_position = match root.scrub {
        Some(ratio) => (total as f32 * ratio) as u64,
        None => position,
    };
    let scrubbing = root.scrub.is_some();
    let entity = cx.weak_entity();
    let follow = canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            if scrubbing {
                slider::follow(
                    window,
                    entity.clone(),
                    |this, position, cx| this.scrub_to(position.x, cx),
                    |this, cx| this.finish_scrub(cx),
                );
            }
        },
    )
    .absolute()
    .inset_0();
    let timeline = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(theme::fg_3())
        .font_features(gpui::FontFeatures(std::sync::Arc::new(vec![(
            "tnum".into(),
            1,
        )])))
        .child(div().flex_none().child(duration(shown_position)))
        .child(
            div()
                .id("progress")
                .relative()
                .flex_1()
                .h(px(16.))
                .cursor_pointer()
                .on_hover(root.fades.hover_with(PROGRESS_HOVER, GROW))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, _, cx| {
                        this.start_scrub(event.position.x, cx)
                    }),
                )
                .child(slider::track(
                    Track {
                        progress: shown,
                        thickness: 6.,
                        offset: 1.,
                        base: theme::track(),
                        fill: theme::mix(
                            theme::track_fill(),
                            theme::icon_hover(),
                            hover.max(press),
                        ),
                        vertical: false,
                    },
                    root.progress_bounds.clone(),
                ))
                .child(follow),
        )
        .child(div().flex_none().child(duration(total)));

    let buttons = &root.settings.dock_buttons;
    let small = |id, path, on| control(id, path, SMALL, on, &root.fades);
    let controls = div()
        .flex_none()
        .flex()
        .items_center()
        .child(
            control("previous", "icons/backward.svg", LARGE, None, &root.fades)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.previous(cx))),
        )
        .child(
            button_scaled(
                "play-pause",
                if root.starting() {
                    SPINNER
                } else if playing {
                    "icons/pause.svg"
                } else {
                    "icons/play.svg"
                },
                CONTROL,
                LARGE,
                None,
                pop,
                &root.fades,
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle(cx))),
        )
        .child(
            control("next", "icons/forward.svg", LARGE, None, &root.fades)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.next(cx))),
        )
        .when(buttons.shuffle, |el| {
            el.child(
                div()
                    .relative()
                    .child(
                        small(
                            "shuffle",
                            "icons/shuffle.svg",
                            root.shuffle.then(theme::accent),
                        )
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_shuffle(cx)),
                        ),
                    )
                    .child(dot("shuffle-dot", root.shuffle, &root.fades)),
            )
        })
        .when(buttons.repeat, |el| {
            el.child(
                div()
                    .relative()
                    .child(
                        small(
                            "repeat",
                            "icons/repeat.svg",
                            (root.repeat != Repeat::Off).then(theme::accent),
                        )
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cycle_repeat(cx))),
                    )
                    .child(dot("repeat-dot", root.repeat != Repeat::Off, &root.fades))
                    .when(root.repeat == Repeat::One, |el| el.child(badge())),
            )
        });

    let liked = root.liked();
    let track = div()
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            root.fades
                .pressable(div().id("player-art"), "player-art")
                .flex_none()
                .opacity(root.fades.dim("player-art"))
                .when_some(item.track_id, |el, id| {
                    el.cursor_pointer()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open(Page::Track(id), cx)
                        }))
                })
                .child(artwork(
                    root.image(item.artwork.as_ref(), ART),
                    ART,
                    ART_RADIUS,
                )),
        )
        .child(
            // Slides to its new width while the text itself is laid out at the final one.
            div()
                .flex_none()
                .w(px(root.fades.value_or("player-info", info_width)))
                .overflow_hidden()
                .child(info),
        )
        .when(buttons.more, |el| {
            el.child(super::menu::more_button(
                "player-more",
                CONTROL,
                HEART,
                item,
                root,
                cx,
            ))
        })
        .children(
            item.track_id
                .zip(item.permalink.clone())
                .filter(|_| roomy && buttons.link)
                .map(|(id, link)| {
                    link_button(
                        "player-copy",
                        CONTROL,
                        HEART,
                        root.copied_stamp(id),
                        &root.fades,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| this.copy_link(id, link.clone(), cx),
                    ))
                }),
        )
        .when(buttons.equalizer, |el| {
            el.child({
                let store = root.eq_view.button.clone();
                let probe = gpui::canvas(move |bounds, _, _| store.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .inset_0();
                control(
                    "equalizer",
                    "icons/equalizer.svg",
                    HEART,
                    super::equalizer::button_icon(root),
                    &root.fades,
                )
                .relative()
                .child(probe)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_equalizer(cx)))
            })
        })
        .when(buttons.lyrics, |el| {
            el.child(
                control(
                    "lyrics",
                    "icons/lyrics.svg",
                    HEART,
                    root.lyrics_open.then(theme::accent),
                    &root.fades,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_lyrics(cx))),
            )
        })
        .when(buttons.queue, |el| {
            el.child({
                let store = root.queue_view.button.clone();
                let probe = gpui::canvas(move |bounds, _, _| store.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .inset_0();
                control(
                    "queue",
                    "icons/queue.svg",
                    HEART,
                    root.queue_view.open.then(theme::accent),
                    &root.fades,
                )
                .relative()
                .child(probe)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_up_next(cx)))
            })
        })
        .when(!buttons.queue, |el| {
            // The queue still opens from the keyboard, above the dock's right end.
            let store = root.queue_view.button.clone();
            el.child(
                canvas(move |bounds, _, _| store.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .top(px((ART - CONTROL) / 2.))
                    .right_0()
                    .w_0()
                    .h(px(CONTROL)),
            )
        })
        .when(buttons.like, |el| {
            el.child(
                control(
                    "like",
                    if liked {
                        "icons/heart_fill.svg"
                    } else {
                        "icons/heart.svg"
                    },
                    HEART,
                    liked.then(theme::icon_hover),
                    &root.fades,
                )
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_like(window, cx)),
                ),
            )
        });
    let track = super::menu::context(track.id("player-track"), item, cx);

    let pill = div()
        .id("player")
        .occlude()
        .relative()
        .w_full()
        .max_w(px({
            let full = (root.viewport - 2. * theme::EDGE).max(0.);
            let target = match root.settings.dock {
                crate::settings::Dock::Normal => full.min(
                    root.settings
                        .content_limit()
                        .unwrap_or(crate::settings::CONTENT_WIDTH as f32)
                        - 2. * theme::EDGE,
                ),
                crate::settings::Dock::Wide => full,
            };
            root.fades.glide(
                "dock-width",
                target,
                std::time::Duration::from_millis(360),
                target,
            );
            root.fades.value_or("dock-width", target)
        }))
        .h(px(HEIGHT))
        .rounded(px(RADIUS))
        .shadow(vec![gpui::BoxShadow {
            color: gpui::hsla(0., 0., 0., 0.3),
            offset: gpui::point(px(0.), px(8.)),
            blur_radius: px(24.),
            spread_radius: px(0.),
            inset: false,
        }])
        .child(glass(RADIUS, 0.))
        .child(
            div()
                .absolute()
                .inset_0()
                .px(px(INSET))
                .flex()
                .items_center()
                .gap(px(16.))
                .child(controls)
                .child(timeline)
                .when(buttons.volume, |el| {
                    el.child(super::volume::render(root, cx))
                })
                .child(track),
        );

    Some(
        div()
            .absolute()
            .bottom(px(16. - 36. * (1. - arrive)))
            .opacity(arrive)
            .left_0()
            .right_0()
            .px(px(theme::EDGE))
            .flex()
            .justify_center()
            .child(pill)
            .into_any_element(),
    )
}

fn dot(id: &'static str, on: bool, fades: &Fades) -> impl IntoElement {
    let target = if on { 1. } else { 0. };
    fades.glide(id, target, std::time::Duration::from_millis(240), target);
    let shown = fades.value_or(id, target);
    let size = 4. * shown;
    div()
        .absolute()
        .bottom(px(2.))
        .left(px(CONTROL / 2. - size / 2.))
        .size(px(size))
        .rounded_full()
        .bg(theme::accent())
        .opacity(shown)
}

fn badge() -> impl IntoElement {
    div()
        .absolute()
        .top(px(2.))
        .right(px(2.))
        .size(px(12.))
        .rounded_full()
        .bg(theme::accent())
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(8.))
        .line_height(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(theme::on_accent())
        .child("1")
}

pub fn control(
    id: &'static str,
    path: &'static str,
    size: f32,
    tint: Option<gpui::Rgba>,
    fades: &Fades,
) -> gpui::Stateful<gpui::Div> {
    button(id, path, CONTROL, size, tint, fades)
}

pub fn button(
    id: impl Into<SharedString>,
    path: &'static str,
    frame: f32,
    size: f32,
    tint: Option<gpui::Rgba>,
    fades: &Fades,
) -> gpui::Stateful<gpui::Div> {
    button_scaled(id, path, frame, size, tint, 1., fades)
}

#[allow(clippy::too_many_arguments)]
fn button_scaled(
    id: impl Into<SharedString>,
    path: &'static str,
    frame: f32,
    size: f32,
    tint: Option<gpui::Rgba>,
    extra: f32,
    fades: &Fades,
) -> gpui::Stateful<gpui::Div> {
    let id: SharedString = id.into();
    let (base, hover, press) = button_frame(id, frame, fades);
    let color =
        tint.unwrap_or_else(|| theme::mix(theme::icon(), theme::icon_hover(), hover.max(press)));
    let scale = (1. - PRESS_SHRINK * press) * extra;
    let nudge = if path == "icons/play.svg" {
        (size / 12.).round()
    } else {
        0.
    };
    base.child(if path == SPINNER {
        svg()
            .path(path)
            .size(px(size * 0.72))
            .text_color(color)
            .with_animation(
                "spinner",
                gpui::Animation::new(std::time::Duration::from_millis(900)).repeat(),
                |svg, delta| {
                    svg.with_transformation(gpui::Transformation::rotate(gpui::radians(
                        delta * std::f32::consts::TAU,
                    )))
                },
            )
            .into_any_element()
    } else {
        svg()
            .path(path)
            .size(px(size))
            .ml(px(nudge))
            .text_color(color)
            .with_transformation(gpui::Transformation::scale(gpui::size(scale, scale)))
            .into_any_element()
    })
}

pub fn link_button(
    id: impl Into<SharedString>,
    frame: f32,
    size: f32,
    stamp: Option<usize>,
    fades: &Fades,
) -> gpui::Stateful<gpui::Div> {
    let id: SharedString = id.into();
    if stamp.is_none() {
        return button(id, "icons/link.svg", frame, size, None, fades);
    }
    let (base, _, _) = button_frame(id.clone(), frame, fades);
    base.child(link_glyph(id, size, theme::fg(), stamp))
}

pub fn link_glyph(
    id: SharedString,
    size: f32,
    color: gpui::Rgba,
    stamp: Option<usize>,
) -> gpui::AnyElement {
    let side = size * crate::lottie::SPAN;
    let frames = match stamp {
        Some(_) => crate::lottie::link_copied(side),
        None => Default::default(),
    };
    match stamp {
        Some(stamp) if !frames.is_empty() => div()
            .flex_none()
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .child(
                gpui::img(frames[0].clone())
                    .flex_none()
                    .size(px(side))
                    .with_animation(
                        SharedString::from(format!("{id}-copied-{stamp}")),
                        gpui::Animation::new(crate::lottie::DURATION),
                        move |_, delta| {
                            let last = frames.len() - 1;
                            let index = ((delta * last as f32).round() as usize).min(last);
                            gpui::img(frames[index].clone()).flex_none().size(px(side))
                        },
                    ),
            )
            .into_any_element(),
        _ => svg()
            .path("icons/link.svg")
            .size(px(size))
            .text_color(color)
            .into_any_element(),
    }
}

fn button_frame(
    id: SharedString,
    frame: f32,
    fades: &Fades,
) -> (gpui::Stateful<gpui::Div>, f32, f32) {
    let hover = fades.value(&id);
    let press_id = SharedString::from(format!("{id}-press"));
    let press = fades.value(&press_id);
    let down = fades.press(press_id.clone(), true);
    let up = fades.press(press_id.clone(), false);
    let up_out = fades.press(press_id, false);
    let element = div()
        .id(id.clone())
        .flex_none()
        .size(px(frame))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_hover(fades.hover(id))
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            down(&event.button, window, cx)
        })
        .on_mouse_up(MouseButton::Left, move |event, window, cx| {
            up(&event.button, window, cx)
        })
        .on_mouse_up_out(MouseButton::Left, move |event, window, cx| {
            up_out(&event.button, window, cx)
        });
    (element, hover, press)
}

impl Root {
    fn ratio_at(&self, x: Pixels) -> Option<f32> {
        let bounds = self.progress_bounds.get();
        let width = f32::from(bounds.size.width);
        (width > 0.).then(|| (f32::from(x - bounds.origin.x) / width).clamp(0., 1.))
    }

    fn start_scrub(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if let Some(ratio) = self.ratio_at(x) {
            let duration = self.status.duration_ms.max(1) as f32;
            let current = (self.status.position_ms as f32 / duration).clamp(0., 1.);
            self.scrub = Some(ratio);
            self.fades.jump(PROGRESS_SHOWN, current);
            self.fades.glide(PROGRESS_SHOWN, ratio, GLIDE, current);
            self.fades.swell(PROGRESS_PRESS, 1., 0.);
            cx.notify();
        }
    }

    fn scrub_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if self.scrub.is_some()
            && let Some(ratio) = self.ratio_at(x)
        {
            self.scrub = Some(ratio);
            self.fades.glide(PROGRESS_SHOWN, ratio, FOLLOW, ratio);
            cx.notify();
        }
    }

    fn finish_scrub(&mut self, cx: &mut Context<Self>) {
        if let Some(ratio) = self.scrub.take() {
            self.fades.tween(PROGRESS_PRESS, 0., SETTLE, 0.);
            self.seek(ratio, cx);
            cx.notify();
        }
    }
}
