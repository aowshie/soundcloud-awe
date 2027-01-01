//! Trackpad gestures on macOS: a two-finger swipe goes back or forward, a pinch zooms.
//!
//! AppKit reports the swipe as ordinary scrolling, so it has to be told apart from it here.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    Context, DispatchPhase, IntoElement, PinchEvent, Pixels, Point, ScrollDelta, ScrollEvent,
    ScrollHandle, TouchPhase, canvas, div, point, prelude::*, px, svg,
};

use super::{Root, ZOOM_MAX, ZOOM_MIN};
use crate::theme;

/// How far the fingers move before the gesture counts as a swipe or as scrolling.
const DECIDE: f32 = 10.;
/// How much more sideways than vertical a swipe has to be.
const SIDEWAYS: f32 = 1.5;
/// The distance that turns the page.
const COMMIT: f32 = 110.;
/// A quick flick turns it sooner.
const FLICK: f32 = 35.;
const FLICK_SPEED: f32 = 0.6;
/// Momentum events come every frame; a longer pause means a new scroll.
const MOMENTUM_GAP: Duration = Duration::from_millis(150);
const FADE: &str = "swipe";
const FADE_OUT: Duration = Duration::from_millis(220);
const MARK: f32 = 40.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    #[default]
    Idle,
    Deciding {
        moved: Point<f32>,
        since: Instant,
    },
    Tracking {
        back: bool,
        x: f32,
        since: Instant,
    },
    /// The swipe is over, but its momentum would still scroll what is under the pointer.
    Momentum {
        at: Instant,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// Ordinary scrolling, not ours.
    Pass,
    Swallow,
    Progress {
        back: bool,
        amount: f32,
    },
    Finish {
        back: bool,
        commit: bool,
    },
}

impl State {
    fn step(
        &mut self,
        delta: Point<f32>,
        phase: TouchPhase,
        now: Instant,
        allowed: impl FnOnce(bool) -> bool,
    ) -> Step {
        if phase == TouchPhase::Started {
            *self = State::Deciding {
                moved: delta,
                since: now,
            };
            return Step::Pass;
        }
        let over = matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled);
        match *self {
            State::Idle => Step::Pass,
            State::Deciding { moved, since } => {
                let moved = point(moved.x + delta.x, moved.y + delta.y);
                if over {
                    *self = State::Idle;
                    return Step::Pass;
                }
                if moved.x.abs().max(moved.y.abs()) < DECIDE {
                    *self = State::Deciding { moved, since };
                    return Step::Pass;
                }
                let back = moved.x > 0.;
                if moved.x.abs() < moved.y.abs() * SIDEWAYS || !allowed(back) {
                    *self = State::Idle;
                    return Step::Pass;
                }
                *self = State::Tracking {
                    back,
                    x: moved.x.abs(),
                    since,
                };
                Step::Progress {
                    back,
                    amount: (moved.x.abs() / COMMIT).min(1.),
                }
            }
            State::Tracking { back, x, since } => {
                let x = x + if back { delta.x } else { -delta.x };
                if over {
                    *self = State::Momentum { at: now };
                    let elapsed = now.duration_since(since).as_secs_f32() * 1000.;
                    let flick = x >= FLICK && x >= elapsed * FLICK_SPEED;
                    return Step::Finish {
                        back,
                        commit: phase == TouchPhase::Ended && (x >= COMMIT || flick),
                    };
                }
                *self = State::Tracking { back, x, since };
                Step::Progress {
                    back,
                    amount: (x / COMMIT).clamp(0., 1.),
                }
            }
            State::Momentum { at } => {
                if now.duration_since(at) > MOMENTUM_GAP || delta.y.abs() > delta.x.abs() {
                    *self = State::Idle;
                    return Step::Pass;
                }
                *self = State::Momentum { at: now };
                Step::Swallow
            }
        }
    }
}

#[derive(Default)]
pub struct Swipe {
    state: State,
    back: bool,
    /// The zoom a pinch has reached, before `zoom_to` rounds it.
    pinch: Option<f32>,
    /// The sideways scrolling rows painted in this frame.
    rows: Rc<RefCell<Vec<ScrollHandle>>>,
}

impl Swipe {
    /// Marks a row that scrolls sideways, which a swipe over it should do first.
    pub fn row(&self, handle: ScrollHandle) -> impl IntoElement + use<> {
        let rows = self.rows.clone();
        canvas(
            |_, _, _| {},
            move |_, _, _, _| rows.borrow_mut().push(handle),
        )
        .absolute()
        .size_0()
    }

    fn row_scrolls(&self, back: bool, position: Point<Pixels>) -> bool {
        self.rows.borrow().iter().any(|row| {
            let offset = f32::from(row.offset().x);
            let room = if back {
                -offset
            } else {
                f32::from(row.max_offset().x) + offset
            };
            row.bounds().contains(&position) && room > 1.
        })
    }
}

/// Follows "Swipe between pages" in the trackpad settings.
fn enabled() -> bool {
    #[cfg(target_os = "macos")]
    return crate::native::swipes_between_pages();
    #[cfg(not(target_os = "macos"))]
    false
}

impl Root {
    fn swipe_allowed(&self, back: bool, position: Point<Pixels>) -> bool {
        let covered = self.settings_open
            || self.menu.is_some()
            || self.entity_editor.is_some()
            || self.profile.covers();
        if covered || !enabled() {
            return false;
        }
        if self.lyrics_open {
            return back;
        }
        let pages = if back { &self.history } else { &self.forward };
        !pages.is_empty() && !self.swipe.row_scrolls(back, position)
    }

    fn swipe(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let ScrollDelta::Pixels(delta) = event.delta else {
            return;
        };
        if event.modifiers.shift || event.modifiers.secondary(cx) {
            return;
        }
        let mut state = self.swipe.state;
        let tracking = matches!(state, State::Tracking { .. });
        let step = state.step(
            delta.map(f32::from),
            event.touch_phase,
            Instant::now(),
            |back| self.swipe_allowed(back, event.position),
        );
        self.swipe.state = state;
        match step {
            Step::Pass => {
                // A new gesture began before the last one reported its end.
                if tracking {
                    self.fades.glide(FADE, 0., FADE_OUT, 0.);
                    cx.notify();
                }
                return;
            }
            Step::Swallow => {}
            Step::Progress { back, amount } => {
                self.swipe.back = back;
                self.fades.jump(FADE, amount);
                cx.notify();
            }
            Step::Finish { back, commit } => {
                self.fades.glide(FADE, 0., FADE_OUT, 0.);
                if commit {
                    if self.lyrics_open {
                        self.toggle_lyrics(cx);
                    } else if back {
                        self.back(cx);
                    } else {
                        self.go_forward(cx);
                    }
                }
                cx.notify();
            }
        }
        cx.stop_propagation();
    }

    fn pinch(&mut self, event: &PinchEvent, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let from = match event.phase {
            TouchPhase::Started => self.zoom,
            _ => self.swipe.pinch.unwrap_or(self.zoom),
        };
        let zoom = (from * (1. + event.delta)).clamp(ZOOM_MIN, ZOOM_MAX);
        let over = matches!(event.phase, TouchPhase::Ended | TouchPhase::Cancelled);
        self.swipe.pinch = (!over).then_some(zoom);
        // Zoom is kept in whole percents, and each change is saved.
        if (zoom - self.zoom).abs() >= 0.01 {
            self.zoom_to(zoom, window, cx);
        }
        cx.stop_propagation();
    }
}

/// Has to be painted before anything that scrolls, to see the events first.
pub fn listener(root: &Root, cx: &mut Context<Root>) -> impl IntoElement + use<> {
    let entity = cx.entity().downgrade();
    let rows = root.swipe.rows.clone();
    canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            rows.borrow_mut().clear();
            let this = entity.clone();
            window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    let _ = this.update(cx, |this, cx| this.swipe(event, cx));
                }
            });
            window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    let _ = entity.update(cx, |this, cx| this.pinch(event, window, cx));
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// The arrow that comes out of the edge while the fingers move.
pub fn mark(root: &Root) -> Option<impl IntoElement + use<>> {
    let shown = root.fades.value(FADE);
    if shown <= 0.01 {
        return None;
    }
    let back = root.swipe.back;
    let inset = px(-MARK + (MARK + 16.) * shown);
    Some(
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .when(back, |el| el.left(inset))
            .when(!back, |el| el.right(inset))
            .flex()
            .items_center()
            .opacity(shown)
            .child(
                div()
                    .size(px(MARK))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme::mix(theme::player(), theme::player_hover(), shown))
                    .child(
                        svg()
                            .path(if back {
                                "icons/back.svg"
                            } else {
                                "icons/chevron_right.svg"
                            })
                            .size(px(18.))
                            .text_color(theme::fg()),
                    ),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds a whole gesture, one event every `every` milliseconds, and returns its last step.
    fn gesture(state: &mut State, moves: &[(f32, f32)], every: u64, allowed: bool) -> Step {
        let mut now = Instant::now();
        state.step(point(0., 0.), TouchPhase::Started, now, |_| allowed);
        for &(x, y) in moves {
            now += Duration::from_millis(every);
            state.step(point(x, y), TouchPhase::Moved, now, |_| allowed);
        }
        state.step(point(0., 0.), TouchPhase::Ended, now, |_| allowed)
    }

    fn finish(back: bool, commit: bool) -> Step {
        Step::Finish { back, commit }
    }

    #[test]
    fn long_swipes_turn_the_page_both_ways() {
        let mut state = State::default();
        assert_eq!(
            gesture(&mut state, &[(12., 1.); 12], 30, true),
            finish(true, true)
        );
        assert_eq!(
            gesture(&mut state, &[(-12., 1.); 12], 30, true),
            finish(false, true)
        );
    }

    #[test]
    fn a_flick_is_enough_but_a_slow_nudge_is_not() {
        let mut state = State::default();
        assert_eq!(
            gesture(&mut state, &[(20., 0.); 3], 8, true),
            finish(true, true)
        );
        assert_eq!(
            gesture(&mut state, &[(20., 0.); 3], 100, true),
            finish(true, false)
        );
    }

    #[test]
    fn moving_the_fingers_back_calls_it_off() {
        let mut moves = vec![(15., 0.); 10];
        moves.extend([(-15., 0.); 9]);
        assert_eq!(
            gesture(&mut State::default(), &moves, 16, true),
            finish(true, false)
        );
    }

    #[test]
    fn scrolling_is_left_alone() {
        let mut state = State::default();
        for (moves, allowed) in [([(1., 12.); 12], true), ([(9., 9.); 12], true)] {
            assert_eq!(gesture(&mut state, &moves, 16, allowed), Step::Pass);
        }
        // Nowhere to go, or a row under the pointer takes it.
        assert_eq!(gesture(&mut state, &[(12., 0.); 12], 16, false), Step::Pass);
        // A mouse that reports pixels but no phases.
        let step = state.step(point(50., 0.), TouchPhase::Moved, Instant::now(), |_| true);
        assert_eq!(step, Step::Pass);
    }

    #[test]
    fn a_cancelled_swipe_does_nothing() {
        let now = Instant::now();
        let mut state = State::Tracking {
            back: true,
            x: 300.,
            since: now,
        };
        let step = state.step(point(0., 0.), TouchPhase::Cancelled, now, |_| true);
        assert_eq!(step, finish(true, false));
    }

    #[test]
    fn momentum_is_swallowed_until_the_next_scroll() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let momentum = State::Momentum { at: start };
        let moved = TouchPhase::Moved;

        let mut state = momentum;
        assert_eq!(
            state.step(point(30., 0.), moved, at(16), |_| true),
            Step::Swallow
        );
        assert_eq!(
            state.step(point(0., 0.), moved, at(32), |_| true),
            Step::Swallow
        );
        assert_eq!(
            state.step(point(5., 0.), moved, at(400), |_| true),
            Step::Pass
        );

        let mut state = momentum;
        assert_eq!(
            state.step(point(1., 9.), moved, at(16), |_| true),
            Step::Pass
        );
        assert_eq!(state, State::Idle);
    }
}
