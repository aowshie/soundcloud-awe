use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{App, InteractiveElement, MouseButton, SharedString, Window, canvas, prelude::*};

pub const HOVER: Duration = Duration::from_millis(200);
pub const GROW: Duration = Duration::from_millis(200);
pub const PRESS_IN: Duration = Duration::from_millis(90);
pub const PRESS_OUT: Duration = Duration::from_millis(240);
pub const SWELL_TIME: Duration = Duration::from_millis(240);
pub const SETTLE: Duration = Duration::from_millis(280);
pub const GLIDE: Duration = Duration::from_millis(180);
pub const FOLLOW: Duration = Duration::from_millis(70);

type Curve = (f32, f32, f32, f32);

const PRESS_DIM: f32 = 0.4;
const CURVE: Curve = (0.25, 0.1, 0.25, 1.);
const SWELL: Curve = (0.42, 0., 0.2, 1.);
const GLIDE_CURVE: Curve = (0.2, 0.8, 0.2, 1.);

#[derive(Clone, Default)]
pub struct Fades {
    inner: Rc<RefCell<HashMap<SharedString, Tween>>>,
}

struct Tween {
    from: f32,
    to: f32,
    value: f32,
    start: Instant,
    duration: Duration,
    curve: Curve,
}

impl Tween {
    fn finished(&self) -> bool {
        self.value == self.to
    }
}

impl Fades {
    pub fn value(&self, id: &str) -> f32 {
        self.value_or(id, 0.)
    }

    pub fn value_or(&self, id: &str, default: f32) -> f32 {
        self.inner
            .borrow()
            .get(id)
            .map_or(default, |tween| tween.value)
    }

    pub fn tween(&self, id: impl Into<SharedString>, to: f32, duration: Duration, initial: f32) {
        self.tween_curve(id, to, duration, initial, CURVE);
    }

    pub fn swell(&self, id: impl Into<SharedString>, to: f32, initial: f32) {
        self.tween_curve(id, to, SWELL_TIME, initial, SWELL);
    }

    pub fn glide(&self, id: impl Into<SharedString>, to: f32, duration: Duration, initial: f32) {
        self.tween_curve(id, to, duration, initial, GLIDE_CURVE);
    }

    pub fn moving(&self, id: &str) -> bool {
        self.inner
            .borrow()
            .get(id)
            .is_some_and(|tween| !tween.finished())
    }

    fn tween_curve(
        &self,
        id: impl Into<SharedString>,
        to: f32,
        duration: Duration,
        initial: f32,
        curve: Curve,
    ) {
        let mut inner = self.inner.borrow_mut();
        let tween = inner.entry(id.into()).or_insert(Tween {
            from: initial,
            to: initial,
            value: initial,
            start: Instant::now(),
            duration,
            curve,
        });
        if tween.to != to {
            tween.from = tween.value;
            tween.to = to;
            tween.start = Instant::now();
            tween.duration = duration;
            tween.curve = curve;
        }
    }

    pub fn jump(&self, id: impl Into<SharedString>, value: f32) {
        self.inner.borrow_mut().insert(
            id.into(),
            Tween {
                from: value,
                to: value,
                value,
                start: Instant::now(),
                duration: Duration::ZERO,
                curve: CURVE,
            },
        );
    }

    pub fn hover(
        &self,
        id: impl Into<SharedString>,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        self.hover_with(id, HOVER)
    }

    pub fn hover_with(
        &self,
        id: impl Into<SharedString>,
        duration: Duration,
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let fades = self.clone();
        let id = id.into();
        move |hovered, window, _| {
            fades.tween(id.clone(), if *hovered { 1. } else { 0. }, duration, 0.);
            window.refresh();
        }
    }

    pub fn press(
        &self,
        id: impl Into<SharedString>,
        down: bool,
    ) -> impl Fn(&gpui::MouseButton, &mut Window, &mut App) + 'static {
        let fades = self.clone();
        let id = id.into();
        move |_, window, _| {
            let (target, duration) = if down {
                (1., PRESS_IN)
            } else {
                (0., PRESS_OUT)
            };
            fades.tween(id.clone(), target, duration, 0.);
            window.refresh();
        }
    }

    pub fn pressed(&self, id: &str) -> f32 {
        self.value(&format!("{id}-press"))
    }

    pub fn dim(&self, id: &str) -> f32 {
        1. - PRESS_DIM * self.pressed(id)
    }

    pub fn pressable<E: InteractiveElement>(&self, element: E, id: &str) -> E {
        let key = SharedString::from(format!("{id}-press"));
        let down = self.press(key.clone(), true);
        let up = self.press(key.clone(), false);
        let out = self.press(key, false);
        element
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                down(&event.button, window, cx)
            })
            .on_mouse_up(MouseButton::Left, move |event, window, cx| {
                up(&event.button, window, cx)
            })
            .on_mouse_up_out(MouseButton::Left, move |event, window, cx| {
                out(&event.button, window, cx)
            })
    }

    pub fn driver(&self) -> impl IntoElement {
        let fades = self.clone();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                if fades.step() {
                    window.request_animation_frame();
                }
                let fades = fades.clone();
                window.on_mouse_event(move |_: &gpui::MouseUpEvent, phase, window, _| {
                    if phase == gpui::DispatchPhase::Capture {
                        return;
                    }
                    let held: Vec<SharedString> = fades
                        .inner
                        .borrow()
                        .iter()
                        .filter(|(key, tween)| key.ends_with("-press") && tween.to > 0.)
                        .map(|(key, _)| key.clone())
                        .collect();
                    if held.is_empty() {
                        return;
                    }
                    for key in held {
                        fades.tween(key, 0., PRESS_OUT, 0.);
                    }
                    window.refresh();
                });
            },
        )
        .size_0()
    }

    fn step(&self) -> bool {
        let now = Instant::now();
        let mut inner = self.inner.borrow_mut();
        let mut moving = false;
        for tween in inner.values_mut() {
            if tween.finished() {
                continue;
            }
            let total = tween.duration.as_secs_f32();
            let progress = if total > 0. {
                ((now - tween.start).as_secs_f32() / total).min(1.)
            } else {
                1.
            };
            tween.value = if progress >= 1. {
                tween.to
            } else {
                tween.from + (tween.to - tween.from) * ease(progress, tween.curve)
            };
            moving |= !tween.finished();
        }
        inner.retain(|_, tween| !(tween.finished() && tween.to == 0. && tween.from != 0.));
        moving || inner.values().any(|tween| !tween.finished())
    }
}

fn ease(x: f32, curve: Curve) -> f32 {
    let (x1, y1, x2, y2) = curve;
    let bezier = |t: f32, a: f32, b: f32| {
        let u = 1. - t;
        3. * u * u * t * a + 3. * u * t * t * b + t * t * t
    };
    let slope = |t: f32, a: f32, b: f32| {
        let u = 1. - t;
        3. * u * u * a + 6. * u * t * (b - a) + 3. * t * t * (1. - b)
    };
    let mut t = x;
    for _ in 0..8 {
        let error = bezier(t, x1, x2) - x;
        let derivative = slope(t, x1, x2);
        if error.abs() < 1e-4 || derivative.abs() < 1e-6 {
            break;
        }
        t = (t - error / derivative).clamp(0., 1.);
    }
    bezier(t, y1, y2)
}
