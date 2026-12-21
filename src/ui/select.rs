//! Text that can be selected with the mouse and copied, like text on a web page.

use std::ops::Range;

use gpui::{
    Context, HighlightStyle, MouseButton, MouseDownEvent, Pixels, Point, SharedString, StyledText,
    TextLayout, canvas, div, prelude::*,
};
use unicode_segmentation::UnicodeSegmentation;

use super::Root;
use crate::theme;

pub struct Selection {
    id: SharedString,
    text: SharedString,
    anchor: usize,
    head: usize,
    dragging: bool,
}

impl Selection {
    fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    fn picked(&self) -> Option<&str> {
        let range = self.range();
        (!range.is_empty()).then(|| self.text.get(range)).flatten()
    }
}

impl Root {
    /// Whether text was just selected in `id`, so a press there was a selection, not a click.
    pub(super) fn selected_in(&self, id: &str) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|selection| selection.id == id && selection.picked().is_some())
    }

    pub(super) fn copy_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.selection.as_ref().and_then(Selection::picked) {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned()));
        }
    }

    /// A press anywhere starts afresh; the text under it then makes a new selection.
    pub(super) fn clear_selection(&mut self) -> bool {
        self.selection.take().is_some()
    }
}

/// The nearest character boundary at or before `at`.
fn boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn index(layout: &TextLayout, text: &str, at: Point<Pixels>) -> usize {
    let found = layout.index_for_position(at).unwrap_or_else(|near| near);
    boundary(text, found)
}

fn word(text: &str, at: usize) -> (usize, usize) {
    text.split_word_bound_indices()
        .find(|(start, word)| at >= *start && at < start + word.len())
        .or_else(|| text.split_word_bound_indices().next_back())
        .map_or((0, 0), |(start, word)| (start, start + word.len()))
}

/// Text that can be selected. `link` keeps the press going to the element's own click, which
/// should then check [`Root::selected_in`]; plain text keeps the press to itself.
pub fn text(
    id: impl Into<SharedString>,
    text: impl Into<SharedString>,
    link: bool,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::Stateful<gpui::Div> {
    let id: SharedString = id.into();
    let text: SharedString = text.into();
    let mine = root
        .selection
        .as_ref()
        .filter(|selection| selection.id == id && selection.text == text);
    let range = mine.map(Selection::range).filter(|range| !range.is_empty());
    let dragging = mine.is_some_and(|selection| selection.dragging);
    let styled = StyledText::new(text.clone()).with_highlights(range.map(|range| {
        (
            range,
            HighlightStyle {
                background_color: Some(theme::selection().into()),
                ..Default::default()
            },
        )
    }));
    let layout = styled.layout().clone();
    let pressed = {
        let layout = layout.clone();
        let text = text.clone();
        let id = id.clone();
        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
            let at = index(&layout, &text, event.position);
            let (anchor, head) = match event.click_count {
                1 => (at, at),
                2 => word(&text, at),
                _ => (0, text.len()),
            };
            this.selection = Some(Selection {
                id: id.clone(),
                text: text.clone(),
                anchor,
                head,
                dragging: event.click_count == 1,
            });
            if !link {
                cx.stop_propagation();
            }
            cx.notify();
        })
    };
    let entity = cx.entity().downgrade();
    div()
        .id(id)
        .when(!link, |el| el.cursor_text())
        .on_mouse_down(MouseButton::Left, pressed)
        .child(styled)
        .when(dragging, |el| {
            // Follows the mouse past the text's edges until the button is let go.
            el.child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let moving = entity.clone();
                        window.on_mouse_event(move |event: &gpui::MouseMoveEvent, _, _, cx| {
                            moving
                                .update(cx, |this, cx| {
                                    let Some(selection) = this.selection.as_mut() else {
                                        return;
                                    };
                                    let head = index(&layout, &selection.text, event.position);
                                    if head != selection.head {
                                        selection.head = head;
                                        cx.notify();
                                    }
                                })
                                .ok();
                        });
                        window.on_mouse_event(move |event: &gpui::MouseUpEvent, _, _, cx| {
                            if event.button != MouseButton::Left {
                                return;
                            }
                            entity
                                .update(cx, |this, cx| {
                                    if let Some(selection) = this.selection.as_mut() {
                                        selection.dragging = false;
                                        cx.notify();
                                    }
                                })
                                .ok();
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_boundaries() {
        let text = "привет, world!";
        assert_eq!(word(text, 3), (0, "привет".len()));
        let world = text.find("world").unwrap();
        assert_eq!(word(text, world + 2), (world, world + 5));
        assert_eq!(boundary(text, 1), 0);
        assert_eq!(boundary(text, 999), text.len());
        assert_eq!(word("", 0), (0, 0));
    }
}
