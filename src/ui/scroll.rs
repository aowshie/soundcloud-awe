use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{
    CursorStyle, DispatchPhase, KeyDownEvent, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    Point, ScrollEvent, ScrollHandle, canvas, div, point, prelude::*, px, svg,
};

use crate::theme;

const STEP: f32 = 36.;
const EASE: f32 = 0.2;
const SETTLE: f32 = 0.5;
const DEAD: f32 = 12.;
const HOLD_MS: u128 = 280;
const SPEED: f32 = 9.;
const MARK: f32 = 30.;

#[derive(Clone, Copy)]
struct Auto {
    origin: Point<Pixels>,
    since: Instant,
    frame: Instant,
    sticky: bool,
}

#[derive(Clone, Default)]
pub struct Smooth {
    pub handle: ScrollHandle,
    target: Rc<Cell<Option<f32>>>,
    auto: Rc<Cell<Option<Auto>>>,
}

impl Smooth {
    pub fn nudge(&self, dy: f32) {
        let offset = self.handle.offset();
        self.handle.set_offset(point(offset.x, offset.y + px(dy)));
        if let Some(goal) = self.target.get() {
            self.target.set(Some(goal + dy));
        }
    }

    pub fn stop(&self) {
        self.target.set(None);
    }

    pub fn reset(&self) {
        self.target.set(None);
        self.auto.set(None);
        self.handle.set_offset(point(px(0.), px(0.)));
    }

    pub fn driver(&self) -> impl IntoElement {
        let handle = self.handle.clone();
        let target = self.target.clone();
        let auto = self.auto.clone();
        let mark = self.auto.get().map(|state| marker(state.origin));
        let surface = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                autoscroll(&handle, &auto, &target, &hitbox, window);
                if let Some(goal) = target.get() {
                    let offset = handle.offset();
                    let y = f32::from(offset.y);
                    let next = y + (goal - y) * EASE;
                    if (goal - next).abs() < SETTLE {
                        handle.set_offset(point(offset.x, px(goal)));
                        target.set(None);
                    } else {
                        handle.set_offset(point(offset.x, px(next)));
                    }
                    window.request_animation_frame();
                }
                let handle = handle.clone();
                let target = target.clone();
                let hitbox = hitbox.clone();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture
                        || !hitbox.is_hovered(window)
                        || event.modifiers.shift
                        || event.modifiers.secondary(cx)
                    {
                        return;
                    }
                    let delta = event.delta.pixel_delta(px(STEP));
                    if delta.y.abs() <= delta.x.abs() {
                        return;
                    }
                    let max = f32::from(handle.max_offset().y).max(0.);
                    let current = target.get().unwrap_or_else(|| f32::from(handle.offset().y));
                    target.set(Some((current + f32::from(delta.y)).clamp(-max, 0.)));
                    cx.stop_propagation();
                    window.refresh();
                });
            },
        )
        .absolute()
        .inset_0();
        div().absolute().inset_0().child(surface).children(mark)
    }
}

fn marker(origin: Point<Pixels>) -> impl IntoElement {
    let arrow = |turn: f32| {
        svg()
            .path("icons/chevron_right.svg")
            .size(px(11.))
            .text_color(theme::fg())
            .with_transformation(gpui::Transformation::rotate(gpui::radians(turn)))
    };
    gpui::deferred(
        gpui::anchored()
            .position(point(origin.x - px(MARK / 2.), origin.y - px(MARK / 2.)))
            .child(
                div()
                    .size(px(MARK))
                    .rounded_full()
                    .bg(theme::fade(theme::card(), 0.92))
                    .border_1()
                    .border_color(theme::stroke())
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(arrow(-std::f32::consts::FRAC_PI_2))
                    .child(arrow(std::f32::consts::FRAC_PI_2)),
            ),
    )
    .with_priority(2)
}

fn autoscroll(
    handle: &ScrollHandle,
    auto: &Rc<Cell<Option<Auto>>>,
    target: &Rc<Cell<Option<f32>>>,
    hitbox: &gpui::Hitbox,
    window: &mut gpui::Window,
) {
    if let Some(mut state) = auto.get() {
        let now = Instant::now();
        let elapsed = now.duration_since(state.frame).as_secs_f32().min(0.05);
        state.frame = now;
        auto.set(Some(state));
        let distance = f32::from(window.mouse_position().y - state.origin.y);
        let reach = (distance.abs() - DEAD).max(0.);
        if reach > 0. {
            let speed = reach.powf(1.25) * SPEED * distance.signum();
            let offset = handle.offset();
            let max = f32::from(handle.max_offset().y).max(0.);
            let next = (f32::from(offset.y) - speed * elapsed).clamp(-max, 0.);
            target.set(None);
            handle.set_offset(point(offset.x, px(next)));
        }
        window.set_cursor_style(CursorStyle::ResizeUpDown, hitbox);
        window.request_animation_frame();
    }
    let down = auto.clone();
    let hit = hitbox.clone();
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        if down.get().is_some() {
            down.set(None);
            cx.stop_propagation();
            window.refresh();
            return;
        }
        if event.button == MouseButton::Middle && hit.is_hovered(window) {
            let now = Instant::now();
            down.set(Some(Auto {
                origin: event.position,
                since: now,
                frame: now,
                sticky: false,
            }));
            cx.stop_propagation();
            window.refresh();
        }
    });
    let up = auto.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture || event.button != MouseButton::Middle {
            return;
        }
        let Some(mut state) = up.get() else {
            return;
        };
        if state.sticky {
            return;
        }
        let moved = f32::from((event.position.y - state.origin.y).abs()) > DEAD;
        if moved || state.since.elapsed().as_millis() > HOLD_MS {
            up.set(None);
        } else {
            state.sticky = true;
            up.set(Some(state));
        }
        cx.stop_propagation();
        window.refresh();
    });
    let key = auto.clone();
    window.on_key_event(move |event: &KeyDownEvent, phase, window, cx| {
        if phase == DispatchPhase::Capture && key.get().is_some() && event.keystroke.key == "escape"
        {
            key.set(None);
            cx.stop_propagation();
            window.refresh();
        }
    });
    let wheel = auto.clone();
    window.on_mouse_event(move |_: &ScrollEvent, phase, window, _| {
        if phase == DispatchPhase::Capture && wheel.get().is_some_and(|state| state.sticky) {
            wheel.set(None);
            window.refresh();
        }
    });
}
