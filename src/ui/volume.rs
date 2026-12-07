use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Bounds, ClickEvent, Context, MouseButton, MouseDownEvent, Pixels, canvas, div, prelude::*, px,
};

use super::Root;
use super::fade::{FOLLOW, GROW, SETTLE};
use super::player::CONTROL;
use super::slider::{self, Track};
use crate::theme;

const WIDTH: f32 = 88.;
const HIT: f32 = 20.;
const MUTE: std::time::Duration = std::time::Duration::from_millis(170);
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

pub struct Volume {
    level: f32,
    restore: f32,
    dragging: bool,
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
            bounds: Rc::new(Cell::new(Bounds::default())),
        }
    }
}

impl Root {
    fn set_volume(&mut self, level: f32, cx: &mut Context<Self>) {
        let level = level.clamp(0., 1.);
        let shown = self.fades.value_or(LEVEL, self.volume.level);
        if self.volume.dragging {
            self.fades.glide(LEVEL, level, FOLLOW, shown);
        } else {
            self.fades.glide(LEVEL, level, MUTE, shown);
        }
        let muted = if level == 0. { 1. } else { 0. };
        self.fades.tween(MUTED, muted, MUTE, 0.);
        self.volume.level = level;
        self.audio.set_volume(level * level);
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
        cx.background_spawn(async move { crate::settings::save_latest(settings) })
            .detach();
    }

    pub(super) fn restore_volume(&mut self) {
        self.audio.set_volume(self.volume.level * self.volume.level);
    }

    fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        if self.volume.level > 0. {
            self.volume.restore = self.volume.level;
            self.set_volume(0., cx);
        } else {
            self.set_volume(self.volume.restore.max(0.1), cx);
        }
    }

    fn volume_at(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let bounds = self.volume.bounds.get();
        let width = f32::from(bounds.size.width);
        if width > 0. {
            self.set_volume(f32::from(x - bounds.origin.x) / width, cx);
        }
    }

    fn press_volume(&mut self, x: Pixels, cx: &mut Context<Self>) {
        self.fades.swell(PRESS, 1., 0.);
        self.volume_at(x, cx);
        self.volume.dragging = true;
    }

    fn release_volume(&mut self, cx: &mut Context<Self>) {
        if self.volume.dragging {
            self.volume.dragging = false;
            self.store_volume(cx);
            self.fades.tween(PRESS, 0., SETTLE, 0.);
            cx.notify();
        }
    }
}

pub fn render(root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let volume = &root.volume;
    let hover = root.fades.value(HOVER);
    let press = root.fades.value(PRESS);
    let wide = hover.max(press);
    let muted = root.fades.value(MUTED);
    let shown = root.fades.value_or(LEVEL, volume.level).clamp(0., 1.);
    let fill = theme::fade(
        theme::mix(theme::track_fill(), theme::icon_hover(), wide),
        1. - 0.5 * muted,
    );
    let dragging = volume.dragging;
    let entity = cx.weak_entity();
    let driver = canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            if dragging {
                slider::follow(
                    window,
                    entity.clone(),
                    |this, position, cx| this.volume_at(position.x, cx),
                    |this, cx| this.release_volume(cx),
                );
            }
        },
    )
    .absolute()
    .inset_0();

    let slider = div()
        .id("volume-slider")
        .relative()
        .flex_none()
        .w(px(WIDTH))
        .h(px(HIT))
        .cursor_pointer()
        .on_hover(root.fades.hover_with(HOVER, GROW))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.press_volume(event.position.x, cx)
            }),
        )
        .child(slider::track(
            Track {
                progress: shown,
                thickness: THICKNESS,
                offset: 0.,
                base: theme::track(),
                fill,
            },
            volume.bounds.clone(),
        ))
        .child(driver);

    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .child(speaker(root, shown, muted, cx))
        .child(slider)
}

fn speaker(root: &Root, shown: f32, muted: f32, cx: &mut Context<Root>) -> impl IntoElement {
    let hover = root.fades.value(ICON);
    let color = theme::fade(
        theme::mix(theme::icon(), theme::icon_hover(), hover),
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
