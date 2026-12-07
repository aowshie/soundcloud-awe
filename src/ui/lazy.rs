use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{AnyElement, ScrollHandle, SharedString, canvas, div, prelude::*, px};

const FIRST: f32 = 2400.;

#[derive(Default)]
pub struct Lazy {
    top: Cell<Option<f32>>,
    heights: RefCell<HashMap<SharedString, f32>>,
}

pub type Store = RefCell<HashMap<&'static str, Rc<Lazy>>>;

pub fn list(
    store: &Store,
    name: &'static str,
    handle: &ScrollHandle,
    keys: Vec<SharedString>,
    estimate: f32,
    gap: f32,
    mut build: impl FnMut(usize) -> AnyElement,
) -> AnyElement {
    let lazy = store.borrow_mut().entry(name).or_default().clone();
    let viewport = handle.bounds();
    let offset = f32::from(handle.offset().y);
    let (from, to) = match lazy.top.get() {
        Some(top) if f32::from(viewport.size.height) > 0. => {
            let screen = top + offset;
            let start = f32::from(viewport.origin.y);
            let height = f32::from(viewport.size.height);
            (start - screen - height, start + 2. * height - screen)
        }
        _ => (0., FIRST),
    };
    let mut children = Vec::new();
    let mut y = 0.;
    {
        let heights = lazy.heights.borrow();
        for (index, key) in keys.into_iter().enumerate() {
            let height = heights.get(&key).copied().unwrap_or(estimate);
            if y + height >= from && y <= to {
                let cell = lazy.clone();
                children.push(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(y))
                        .child(build(index))
                        .child(
                            canvas(
                                move |bounds, window, _| {
                                    let measured = f32::from(bounds.size.height);
                                    let mut heights = cell.heights.borrow_mut();
                                    let known = heights.insert(key, measured);
                                    if known.is_none_or(|known| (known - measured).abs() > 0.5) {
                                        window.refresh();
                                    }
                                },
                                |_, _, _, _| {},
                            )
                            .absolute()
                            .inset_0(),
                        )
                        .into_any_element(),
                );
            }
            y += height + gap;
        }
    }
    let total = (y - gap).max(0.);
    let probe = handle.clone();
    div()
        .relative()
        .flex_none()
        .w_full()
        .h(px(total))
        .children(children)
        .child(
            canvas(
                move |bounds, window, _| {
                    let top = f32::from(bounds.origin.y) - f32::from(probe.offset().y);
                    if lazy
                        .top
                        .replace(Some(top))
                        .is_none_or(|old| (old - top).abs() > 0.5)
                    {
                        window.refresh();
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .into_any_element()
}
