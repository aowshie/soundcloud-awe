use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    Bounds, ClickEvent, Context, MouseButton, MouseDownEvent, Pixels, Point, canvas, div,
    prelude::*, px,
};

use super::Root;
use super::fade::{FOLLOW, GROW, SETTLE};
use super::player::CONTROL;
use super::slider::{self, Track};
use crate::theme;

const WIDTH: f32 = 88.;
const HIT: f32 = 20.;
const STEP: f32 = 0.05;
const MUTE: Duration = Duration::from_millis(170);
const THICKNESS: f32 = 6.;
const HOVER: &str = "volume-hover";
const PRESS: &str = "volume-press";
const ICON: &str = "volume";
const LEVEL: &str = "volume-level";
const MUTED: &str = "volume-muted";
const SCALE: f32 = 0.95;
const VIEW: (f32, f32) = (23., 17.);
const BODY_RIGHT: f32 = 9.89;
const WAVES: [(&str, f32, f32); 3] = [
    ("icons/speaker_wave1.svg", 0.0, 14.76),
    ("icons/speaker_wave2.svg", 0.34, 18.53),
    ("icons/speaker_wave3.svg", 0.67, 22.28),
];
const WAVE_SPAN: f32 = 0.12;
const REVEAL: &str = "volume-reveal";
const BOOST: &str = "volume-boost";
const PULL: &str = "volume-pull";
const REVEAL_TIME: Duration = Duration::from_millis(280);
const BOOST_TIME: Duration = Duration::from_millis(460);
const EXPAND: [f32; 3] = [110., 160., 220.];
const COLLAPSE: f32 = 110.;
const BASS: u8 = 3;
const LAST: f32 = 0.5;
const MAX_LEVEL: f32 = 2.5;
const DEAD: f32 = 8.;
const NUDGE: f32 = 4.;
const NUDGE_SOFT: f32 = 36.;
const SHAKE: f32 = 2.6;
const NOTCH: f32 = 2.;
const TIP: &str = "volume-tip";
const TIP_WIDTH: f32 = 160.;
const BROKEN: &str = "volume-broken";
const POPUP: f32 = 40.;

pub struct Volume {
    level: f32,
    restore: f32,
    dragging: bool,
    stage: u8,
    latched: bool,
    anchor: Option<(f32, f32)>,
    hovered: Rc<Cell<bool>>,
    popup: Rc<Cell<bool>>,
    shift: Rc<Cell<f32>>,
    clock: Instant,
    cursor: f32,
    bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Volume {
    pub fn new(level: Option<f32>) -> Self {
        let level = level
            .filter(|level| level.is_finite())
            .map_or(1., |level| level.clamp(0., 1.));
        Self {
            level,
            restore: if level > 0. { level } else { 1. },
            dragging: false,
            stage: 0,
            latched: false,
            anchor: None,
            hovered: Rc::new(Cell::new(false)),
            popup: Rc::new(Cell::new(false)),
            shift: Rc::new(Cell::new(0.)),
            clock: Instant::now(),
            cursor: 0.,
            bounds: Rc::new(Cell::new(Bounds::default())),
        }
    }
}

impl Volume {
    fn top(&self) -> f32 {
        span(self.stage.min(2) as f32)
    }
}

fn span(boost: f32) -> f32 {
    1. + boost.min(1.) + LAST * (boost - 1.).clamp(0., 1.)
}

fn gain(level: f32) -> f32 {
    level * level
}

fn warm(fill: gpui::Rgba, level: f32) -> gpui::Rgba {
    let over = (level - 1.).clamp(0., 1.);
    let yellow = theme::mix(fill, gpui::rgb(0xf5c542), (over * 2.5).min(1.));
    let red = theme::mix(
        yellow,
        gpui::rgb(0xf0483e),
        ((over - 0.4) / 0.6).clamp(0., 1.),
    );
    theme::mix(
        red,
        gpui::rgb(0xe0245e),
        ((level - 2.) / LAST).clamp(0., 1.),
    )
}

impl Root {
    fn set_volume(&mut self, level: f32, cx: &mut Context<Self>) {
        let level = level.clamp(0., self.volume.top());
        if self.volume.stage == BASS && level < self.volume.top() {
            self.volume.stage = 2;
        }
        crate::audio::set_bass(self.volume.stage == BASS);
        let shown = self.fades.value_or(LEVEL, self.volume.level);
        if self.volume.dragging {
            self.fades.glide(LEVEL, level, FOLLOW, shown);
        } else {
            self.fades.glide(LEVEL, level, MUTE, shown);
        }
        let muted = if level == 0. { 1. } else { 0. };
        self.fades.tween(MUTED, muted, MUTE, 0.);
        self.volume.level = level;
        self.audio.set_volume(gain(level));
        if !self.volume.dragging {
            self.store_volume(cx);
        }
        cx.notify();
    }

    fn store_volume(&mut self, cx: &mut Context<Self>) {
        let level = (self.volume.level * 100.).round() / 100.;
        if self.settings.volume == Some(level) {
            return;
        }
        self.settings.volume = Some(level);
        self.applied.volume = Some(level);
        let settings = self.settings.clone();
        cx.background_spawn(crate::settings::save_latest(settings))
            .detach();
    }

    pub(super) fn restore_volume(&mut self) {
        self.audio.set_volume(gain(self.volume.level));
    }

    pub(super) fn step_volume(&mut self, up: bool, cx: &mut Context<Self>) {
        let step = if up { STEP } else { -STEP };
        self.set_volume(((self.volume.level + step) / STEP).round() * STEP, cx);
    }

    pub(super) fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        if self.volume.level > 0. {
            self.volume.restore = self.volume.level;
            self.set_volume(0., cx);
        } else {
            self.set_volume(self.volume.restore.max(0.1), cx);
        }
    }

    fn volume_axis(&self, position: Point<Pixels>) -> f32 {
        if self.settings.volume_vertical {
            -f32::from(position.y)
        } else {
            f32::from(position.x)
        }
    }

    fn volume_span(&self) -> Option<(f32, f32, f32)> {
        let bounds = self.volume.bounds.get();
        let (start, width) = if self.settings.volume_vertical {
            (
                -f32::from(bounds.origin.y + bounds.size.height),
                f32::from(bounds.size.height),
            )
        } else {
            (f32::from(bounds.origin.x), f32::from(bounds.size.width))
        };
        (width > 0.).then(|| {
            let left = start - self.volume.shift.get();
            (left, width, span(self.fades.value(BOOST)))
        })
    }

    fn volume_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((left, width, span)) = self.volume_span() else {
            return;
        };
        let x = self.volume_axis(position);
        self.volume.cursor = x;
        if self.volume.latched {
            self.fades.glide(PULL, 0., SETTLE, 0.);
            cx.notify();
            return;
        }
        let over = if x > left + width {
            x - left - width
        } else if x < left {
            x - left
        } else {
            0.
        };
        self.fades.jump(PULL, over);
        let level = match self.volume.anchor {
            Some((from, start)) => start + (x - from) / width * span,
            None => (x - left) / width * span,
        };
        let top = self.volume.top();
        let level = level.clamp(0., top);
        let stage = self.volume.stage;
        if stage < BASS && level >= top && over >= EXPAND[stage as usize] {
            self.volume.stage = stage + 1;
            self.volume.latched = true;
            self.fades
                .tween(BOOST, self.volume.stage.min(2) as f32, BOOST_TIME, 0.);
            self.fades.glide(PULL, 0., BOOST_TIME, over);
            self.set_volume(top, cx);
            return;
        }
        if stage > 0 && level <= 0. && over <= -COLLAPSE {
            self.volume.stage = stage.min(2) - 1;
            self.volume.latched = true;
            self.fades
                .tween(BOOST, self.volume.stage as f32, BOOST_TIME, 0.);
            self.fades.glide(PULL, 0., BOOST_TIME, over);
            self.set_volume(0., cx);
            return;
        }
        self.set_volume(level, cx);
    }

    fn press_volume(&mut self, x: Point<Pixels>, cx: &mut Context<Self>) {
        self.fades.swell(PRESS, 1., 0.);
        self.volume.anchor = None;
        if let Some((left, width, span)) = self.volume_span() {
            let at = self.volume_axis(x);
            if (at - left) / width * span > self.volume.level.max(1.) {
                self.volume.anchor = Some((at, self.volume.level));
            }
        }
        self.volume_at(x, cx);
        self.volume.dragging = true;
    }

    fn release_volume(&mut self, cx: &mut Context<Self>) {
        if self.volume.dragging {
            self.volume.dragging = false;
            self.volume.latched = false;
            self.volume.anchor = None;
            let pull = self.fades.value(PULL);
            self.fades.glide(PULL, 0., SETTLE, pull);
            self.store_volume(cx);
            self.fades.tween(PRESS, 0., SETTLE, 0.);
            cx.notify();
        }
    }
}

pub fn render(root: &Root, cx: &mut Context<Root>) -> gpui::AnyElement {
    let volume = &root.volume;
    let hover = root.fades.value(HOVER);
    let press = root.fades.value(PRESS);
    let wide = hover.max(press);
    let muted = root.fades.value(MUTED);
    let shown = root
        .fades
        .value_or(LEVEL, volume.level)
        .clamp(0., MAX_LEVEL);
    let dragging = volume.dragging;
    let vertical = root.settings.volume_vertical;
    let open = volume.hovered.get() || (vertical && volume.popup.get()) || dragging;
    root.fades
        .tween(REVEAL, if open { 1. } else { 0. }, REVEAL_TIME, 0.);
    let reveal = root.fades.value(REVEAL);
    let boost = root.fades.value(BOOST);
    let span = span(boost);
    let pull = root.fades.value(PULL);
    let stage = volume.stage;
    let reach = if pull > 0. && stage < BASS && volume.level >= volume.top() {
        EXPAND[stage as usize]
    } else if pull < 0. && stage > 0 && volume.level <= 0. {
        COLLAPSE
    } else {
        0.
    };
    let strain = if reach > 0. {
        ((pull.abs() - DEAD) / (reach - DEAD)).clamp(0., 1.)
    } else {
        0.
    };
    let amp = SHAKE * strain.powf(1.6);
    let time = volume.clock.elapsed().as_secs_f32();
    let jitter_x = amp * (0.62 * (time * 53.).sin() + 0.38 * (time * 87. + 1.3).sin());
    let jitter_y = amp * 0.5 * (time * 67. + 0.6).sin();
    let nudge = pull.signum() * NUDGE * (1. - (-pull.abs() / NUDGE_SOFT).exp());
    let shift = nudge + jitter_x;
    volume.shift.set(shift);
    let shaking = amp > 0.01;
    let fill = warm(
        theme::fade(
            theme::mix(theme::track_fill(), theme::icon_hover(), wide),
            1. - 0.5 * muted,
        ),
        shown,
    );
    let entity = cx.weak_entity();
    let driver = canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            if shaking {
                window.request_animation_frame();
            }
            if dragging {
                slider::follow(
                    window,
                    entity.clone(),
                    |this, position, cx| this.volume_at(position, cx),
                    |this, cx| this.release_volume(cx),
                );
            }
        },
    )
    .absolute()
    .inset_0();
    let width = WIDTH * span;
    let notch = (THICKNESS + 4.).min(HIT);

    let slider = div()
        .id("volume-slider")
        .relative()
        .flex_none()
        .when(vertical, |el| {
            el.top(px(-shift))
                .left(px(jitter_y))
                .w(px(HIT))
                .h(px(width))
        })
        .when(!vertical, |el| {
            el.left(px(shift)).top(px(jitter_y)).w(px(width)).h(px(HIT))
        })
        .cursor_pointer()
        .on_hover(root.fades.hover_with(HOVER, GROW))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.press_volume(event.position, cx)
            }),
        )
        .child(slider::track(
            Track {
                progress: shown / span,
                thickness: THICKNESS,
                offset: 0.,
                base: theme::track(),
                fill,
                vertical,
            },
            volume.bounds.clone(),
        ))
        .children(
            [(1., boost.min(1.)), (2., (boost - 1.).clamp(0., 1.))]
                .into_iter()
                .filter(|(_, alpha)| *alpha > 0.01)
                .map(|(mark, alpha)| {
                    let notch_el = div()
                        .absolute()
                        .rounded(px(NOTCH / 2.))
                        .bg(theme::fade(theme::player(), alpha));
                    if vertical {
                        notch_el
                            .bottom(gpui::relative(mark / span))
                            .mb(px(-NOTCH / 2.))
                            .left(px((HIT - notch) / 2.))
                            .h(px(NOTCH))
                            .w(px(notch))
                    } else {
                        notch_el
                            .left(gpui::relative(mark / span))
                            .ml(px(-NOTCH / 2.))
                            .top(px((HIT - notch) / 2.))
                            .w(px(NOTCH))
                            .h(px(notch))
                    }
                }),
        )
        .child(driver);

    root.fades.tween(
        TIP,
        if dragging { 1. } else { 0. },
        Duration::from_millis(160),
        0.,
    );
    let tip = root.fades.value(TIP);
    let slider = if tip > 0.01 && vertical {
        let bounds = volume.bounds.get();
        let from_bottom = volume.cursor + f32::from(bounds.origin.y + bounds.size.height);
        let percent = (volume.level * 100.).round() as u32;
        let label = if volume.level > 1. && root.audio.web() {
            format!(
                "{percent}% · {}",
                crate::i18n::tr("max 100% for this track")
            )
        } else if stage == BASS {
            format!("{percent}% · {}", crate::i18n::tr("bass boost"))
        } else {
            format!("{percent}%")
        };
        slider.child(gpui::deferred(
            div()
                .absolute()
                .left(gpui::relative(1.))
                .ml(px(14. + 4. * tip))
                .bottom(px(from_bottom.clamp(0., width) - 7.))
                .w(px(TIP_WIDTH))
                .opacity(tip)
                .text_size(px(11.))
                .line_height(px(14.))
                .text_color(if volume.level > 1. {
                    warm(theme::fg_2(), volume.level)
                } else {
                    theme::fg_2()
                })
                .child(label),
        ))
    } else if tip > 0.01 {
        let origin = f32::from(volume.bounds.get().origin.x);
        let percent = (volume.level * 100.).round() as u32;
        let capped = volume.level > 1. && root.audio.web();
        let label = if capped {
            format!(
                "{percent}% · {}",
                crate::i18n::tr("max 100% for this track")
            )
        } else if stage == BASS {
            format!("{percent}% · {}", crate::i18n::tr("bass boost"))
        } else {
            format!("{percent}%")
        };
        slider.child(gpui::deferred(
            div()
                .absolute()
                .bottom(gpui::relative(1.))
                .mb(px(2. + 4. * tip))
                .left(px(volume.cursor - origin - TIP_WIDTH / 2.))
                .w(px(TIP_WIDTH))
                .flex()
                .justify_center()
                .opacity(tip)
                .child(
                    div()
                        .text_size(px(11.))
                        .line_height(px(14.))
                        .text_color(if volume.level > 1. {
                            warm(theme::fg_2(), volume.level)
                        } else {
                            theme::fg_2()
                        })
                        .child(label),
                ),
        ))
    } else {
        slider
    };
    let hovered = volume.hovered.clone();
    if vertical {
        let popup = volume.popup.clone();
        return div()
            .id("volume-group")
            .relative()
            .flex()
            .items_center()
            .on_hover(move |inside, window, _| {
                hovered.set(*inside);
                window.refresh();
            })
            .child(speaker(root, shown.min(1.), muted, cx))
            .when(reveal > 0.01, |el| {
                el.child(
                    gpui::deferred(
                        div()
                            .id("volume-popup")
                            .absolute()
                            .bottom(gpui::relative(1.))
                            .left(px((CONTROL - POPUP) / 2.))
                            .pb(px(4. + 6. * reveal))
                            .opacity(reveal)
                            .occlude()
                            .on_hover(move |inside, window, _| {
                                popup.set(*inside);
                                window.refresh();
                            })
                            .child(
                                div()
                                    .relative()
                                    .w(px(POPUP))
                                    .py(px(16.))
                                    .flex()
                                    .justify_center()
                                    .rounded(px(POPUP / 2.))
                                    .child(super::popover(POPUP / 2., 1.))
                                    .child(slider),
                            ),
                    )
                    .with_priority(1),
                )
            })
            .into_any_element();
    }
    div()
        .id("volume-group")
        .flex()
        .items_center()
        .gap(px(4. * reveal))
        .on_hover(move |inside, window, _| {
            hovered.set(*inside);
            window.refresh();
        })
        .child(speaker(root, shown.min(1.), muted, cx))
        .child(
            div()
                .flex_none()
                .w(px(width * reveal))
                .h(px(HIT))
                .opacity(reveal)
                .when(reveal < 0.999, |el| el.overflow_hidden())
                .child(slider),
        )
        .into_any_element()
}

fn speaker(root: &Root, shown: f32, muted: f32, cx: &mut Context<Root>) -> impl IntoElement {
    let hover = root.fades.value(ICON);
    let bass = root.volume.stage == BASS;
    root.fades
        .tween(BROKEN, if bass { 1. } else { 0. }, BOOST_TIME, 0.);
    let broken = root.fades.value(BROKEN);
    let color = theme::fade(
        theme::mix(
            theme::mix(theme::icon(), theme::icon_hover(), hover),
            gpui::rgb(0xf0483e),
            broken,
        ),
        1. - 0.45 * muted,
    );
    let presence: Vec<f32> = WAVES
        .iter()
        .map(|(_, threshold, _)| ((shown - threshold) / WAVE_SPAN).clamp(0., 1.))
        .collect();
    let mut right = BODY_RIGHT;
    let mut previous = BODY_RIGHT;
    for ((_, _, edge), amount) in WAVES.iter().zip(&presence) {
        right += (edge - previous) * amount;
        previous = *edge;
    }
    let full = WAVES[2].2;
    let shift = (full - right) / 2. * SCALE;
    let (width, height) = (VIEW.0 * SCALE, VIEW.1 * SCALE);
    let layer = |path: &'static str, alpha: f32| {
        gpui::svg()
            .path(path)
            .absolute()
            .top_0()
            .left(px(shift))
            .w(px(width))
            .h(px(height))
            .text_color(theme::fade(color, alpha))
    };
    div()
        .id(ICON)
        .size(px(CONTROL))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .on_hover(root.fades.hover(ICON))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_mute(cx)))
        .child(
            div()
                .relative()
                .w(px(width))
                .h(px(height))
                .child(layer("icons/speaker_body.svg", 1.))
                .children(
                    WAVES
                        .iter()
                        .zip(presence)
                        .filter(|(_, amount)| *amount > 0.)
                        .map(|((path, _, _), amount)| layer(path, amount)),
                ),
        )
}
