use std::cell::Cell;
use std::rc::Rc;

use gpui::{Bounds, Pixels, Rgba, Window, canvas, fill, point, prelude::*, px, size};

pub struct Track {
    pub progress: f32,
    pub thickness: f32,
    pub offset: f32,
    pub base: Rgba,
    pub fill: Rgba,
    pub vertical: bool,
}

pub fn track(spec: Track, store: Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
    canvas(
        move |bounds, _, _| store.set(bounds),
        move |bounds, _, window, _| paint(&spec, bounds, window),
    )
    .absolute()
    .inset_0()
}

fn paint(spec: &Track, bounds: Bounds<Pixels>, window: &mut Window) {
    let thickness = px(spec.thickness);
    if spec.vertical {
        let left = bounds.center().x + px(spec.offset) - thickness / 2.;
        let height = bounds.size.height;
        let full = Bounds::new(point(left, bounds.top()), size(thickness, height));
        window.paint_quad_smooth(fill(full, spec.base).corner_radii(thickness / 2.));
        let filled = height * spec.progress.clamp(0., 1.);
        if filled > px(0.) {
            let radius = thickness.min(filled) / 2.;
            let bar = Bounds::new(
                point(left, bounds.bottom() - filled),
                size(thickness, filled),
            );
            window.paint_quad_smooth(fill(bar, spec.fill).corner_radii(radius));
        }
        return;
    }
    let top = bounds.center().y + px(spec.offset) - thickness / 2.;
    let width = bounds.size.width;
    let full = Bounds::new(point(bounds.left(), top), size(width, thickness));
    window.paint_quad_smooth(fill(full, spec.base).corner_radii(thickness / 2.));
    let filled = width * spec.progress.clamp(0., 1.);
    if filled > px(0.) {
        let radius = thickness.min(filled) / 2.;
        let bar = Bounds::new(point(bounds.left(), top), size(filled, thickness));
        window.paint_quad_smooth(fill(bar, spec.fill).corner_radii(radius));
    }
}

pub fn follow(
    window: &mut Window,
    entity: gpui::WeakEntity<super::Root>,
    moved: fn(&mut super::Root, gpui::Point<Pixels>, &mut gpui::Context<super::Root>),
    released: fn(&mut super::Root, &mut gpui::Context<super::Root>),
) {
    let moving = entity.clone();
    window.on_mouse_event(move |event: &gpui::MouseMoveEvent, _, _, cx| {
        moving
            .update(cx, |this, cx| moved(this, event.position, cx))
            .ok();
    });
    window.on_mouse_event(move |event: &gpui::MouseUpEvent, _, _, cx| {
        if event.button == gpui::MouseButton::Left {
            entity.update(cx, released).ok();
        }
    });
}
