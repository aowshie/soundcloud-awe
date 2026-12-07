use std::cell::Cell;
use std::rc::Rc;

use gpui::{DispatchPhase, ScrollEvent, ScrollHandle, canvas, point, prelude::*, px};

const STEP: f32 = 36.;
const EASE: f32 = 0.2;
const SETTLE: f32 = 0.5;

#[derive(Clone, Default)]
pub struct Smooth {
    pub handle: ScrollHandle,
    target: Rc<Cell<Option<f32>>>,
}

impl Smooth {
    pub fn reset(&self) {
        self.target.set(None);
        self.handle.set_offset(point(px(0.), px(0.)));
    }

    pub fn driver(&self) -> impl IntoElement {
        let handle = self.handle.clone();
        let target = self.target.clone();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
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
        .inset_0()
    }
}
