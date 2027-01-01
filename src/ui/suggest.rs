//! Suggestions under the search field: the typed text, people followed who match it, and
//! SoundCloud's own query completions, as on the website.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, FontWeight, KeyDownEvent, Pixels, Point, SharedString,
    Window, canvas, div, prelude::*, px, svg,
};

use super::{Page, Root, artwork};
use crate::api::{self, Profile};
use crate::theme;

/// Waits for a pause in typing before asking for completions.
const PAUSE: Duration = Duration::from_millis(130);
const PEOPLE_FRESH: Duration = Duration::from_secs(300);
const PEOPLE: usize = 3;
const QUERIES: usize = 9;
const CACHE: usize = 128;
const ROW: f32 = 38.;
const PAD: f32 = 6.;
const AVATAR: f32 = 26.;
/// Below the field, and the least room kept under the list.
const TOP: f32 = 44.;
const BELOW: f32 = 170.;
const OPEN: &str = "suggest-open";

#[derive(Clone)]
enum Row {
    /// Searches for the text as typed.
    Typed(String),
    Person(Box<Profile>),
    Query(String),
}

impl Row {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Row::Typed(_), Row::Typed(_)) => true,
            (Row::Person(a), Row::Person(b)) => a.id == b.id,
            (Row::Query(a), Row::Query(b)) => a == b,
            _ => false,
        }
    }
}

#[derive(Default)]
pub struct Suggest {
    text: String,
    queries: Vec<String>,
    selected: usize,
    cache: HashMap<String, Vec<String>>,
    people: Vec<Profile>,
    people_at: Option<Instant>,
    /// What was last drawn, kept while the list fades out.
    shown: RefCell<Vec<Row>>,
    /// Where the open list is; empty while closed.
    area: Rc<Cell<Bounds<Pixels>>>,
}

impl Suggest {
    /// A press on the list must not count as one outside the field: that would take the focus
    /// and close the list before the click lands.
    pub(super) fn contains(&self, at: Point<Pixels>) -> bool {
        self.area.get().contains(&at)
    }
}

/// How well a person matches: lower is better, `None` is no match.
fn rank(person: &Profile, text: &str) -> Option<u8> {
    let full = format!("{} {}", person.first_name, person.last_name);
    [&person.name, &person.permalink, &full]
        .into_iter()
        .filter_map(|name| {
            let name = name.to_lowercase();
            if name.starts_with(text) {
                Some(0)
            } else if name
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| word.starts_with(text))
            {
                Some(1)
            } else if text.chars().count() > 1 && name.contains(text) {
                Some(2)
            } else {
                None
            }
        })
        .min()
}

fn matching<'a>(people: impl Iterator<Item = &'a Profile>, text: &str) -> Vec<&'a Profile> {
    let text = text.to_lowercase();
    let mut found: Vec<(u8, &Profile)> = Vec::new();
    for person in people {
        if let Some(rank) = rank(person, &text)
            && !found.iter().any(|(_, seen)| seen.id == person.id)
        {
            found.push((rank, person));
        }
    }
    found.sort_by_key(|(rank, _)| *rank);
    found.truncate(PEOPLE);
    found.into_iter().map(|(_, person)| person).collect()
}

impl Root {
    fn suggestions(&self) -> Vec<Row> {
        let text = &self.suggest.text;
        if text.is_empty() || api::soundcloud_link(text).is_some() {
            return Vec::new();
        }
        let people = self.library.account.iter().chain(&self.suggest.people);
        let lower = text.to_lowercase();
        let room = ((self.viewport_h - BELOW) / ROW).max(1.) as usize;
        std::iter::once(Row::Typed(text.clone()))
            .chain(
                matching(people, text)
                    .into_iter()
                    .map(|person| Row::Person(Box::new(person.clone()))),
            )
            .chain(
                self.suggest
                    .queries
                    .iter()
                    .filter(|query| query.to_lowercase() != lower)
                    .take(QUERIES)
                    .map(|query| Row::Query(query.clone())),
            )
            .take(room)
            .collect()
    }

    /// Applies a change to the list, keeping the same row picked if it is still there.
    fn change_suggestions(&mut self, change: impl FnOnce(&mut Suggest)) {
        let picked = self.suggestions().into_iter().nth(self.suggest.selected);
        change(&mut self.suggest);
        self.suggest.selected = picked
            .and_then(|picked| self.suggestions().iter().position(|row| row.same(&picked)))
            .unwrap_or(0);
    }

    /// Follows the search field's text; called on every render.
    pub(super) fn suggest_tick(&mut self, cx: &mut Context<Self>) {
        let text = self.search_input.read(cx).text().trim().to_owned();
        if text == self.suggest.text {
            return;
        }
        self.suggest.text = text.clone();
        self.suggest.selected = 0;
        if text.is_empty() || api::soundcloud_link(&text).is_some() {
            self.suggest.queries.clear();
            return;
        }
        self.load_shortcuts(cx);
        if let Some(known) = self.suggest.cache.get(&text.to_lowercase()) {
            self.suggest.queries = known.clone();
            return;
        }
        // The previous completions stay until the new ones are in, so the list does not blink.
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let current = this
                .read_with(cx, |this, _| this.suggest.text == text)
                .unwrap_or(false);
            if !current {
                return;
            }
            let asked = text.clone();
            let found = cx
                .background_executor()
                .spawn(async move { session.search_suggestions(&asked) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                if let Ok(found) = &found {
                    if this.suggest.cache.len() >= CACHE {
                        this.suggest.cache.clear();
                    }
                    this.suggest
                        .cache
                        .insert(text.to_lowercase(), found.clone());
                }
                if this.suggest.text == text {
                    this.change_suggestions(|suggest| suggest.queries = found.unwrap_or_default());
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn load_shortcuts(&mut self, cx: &mut Context<Self>) {
        let fresh = self
            .suggest
            .people_at
            .is_some_and(|at| at.elapsed() < PEOPLE_FRESH);
        if fresh || !self.signed_in_now() {
            return;
        }
        self.suggest.people_at = Some(Instant::now());
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { session.shortcuts() })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                match found {
                    Ok(people) => this.change_suggestions(|suggest| suggest.people = people),
                    // Asked again with the next letter.
                    Err(_) => this.suggest.people_at = None,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn suggest_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.modifiers.modified() {
            return;
        }
        let count = self.suggestions().len();
        if count == 0 {
            return;
        }
        let at = self.suggest.selected.min(count - 1);
        self.suggest.selected = match keys.key.as_str() {
            "down" => (at + 1) % count,
            "up" => (at + count - 1) % count,
            _ => return,
        };
        cx.stop_propagation();
        cx.notify();
    }

    /// Enter: opens the picked suggestion, or searches for what was typed.
    pub(super) fn submit_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Enter may come before a render has seen the last letters.
        let seen = self.search_input.read(cx).text().trim() == self.suggest.text;
        let picked = self.suggestions().into_iter().nth(self.suggest.selected);
        match picked.filter(|_| seen) {
            Some(row) => self.open_suggestion(row, window, cx),
            None => self.run_search(window, cx),
        }
    }

    fn open_suggestion(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        if let Row::Typed(_) = row {
            self.run_search(window, cx);
            return;
        }
        window.focus(&self.focus, cx);
        // A search stays in the field, so it can be seen and changed.
        self.search_input.update(cx, |input, cx| match &row {
            Row::Query(query) => input.set_text(query, cx),
            _ => input.clear(cx),
        });
        match row {
            Row::Person(person) => self.open(Page::User(person.id), cx),
            Row::Query(query) | Row::Typed(query) => self.search_for(query, cx),
        }
    }
}

/// The list, placed under the search field it is a child of.
pub fn render(root: &Root, focused: bool, cx: &mut Context<Root>) -> Option<AnyElement> {
    let rows = if focused {
        root.suggestions()
    } else {
        Vec::new()
    };
    let open = !rows.is_empty();
    let time = Duration::from_millis(if open { 160 } else { 110 });
    root.fades.glide(OPEN, if open { 1. } else { 0. }, time, 0.);
    let shown = root.fades.value_or(OPEN, 0.);
    if !open {
        root.suggest.area.set(Bounds::default());
    }
    if !open && shown <= 0.01 {
        root.suggest.shown.borrow_mut().clear();
        return None;
    }
    if open {
        *root.suggest.shown.borrow_mut() = rows;
    }
    let rows = root.suggest.shown.borrow().clone();
    let area = root.suggest.area.clone();
    let selected = root.suggest.selected.min(rows.len().saturating_sub(1));
    let list = rows
        .into_iter()
        .enumerate()
        .map(|(i, row)| line(i, row, open, open && i == selected, root, cx))
        .collect::<Vec<_>>();
    Some(
        gpui::deferred(
            div()
                .id("suggestions")
                .absolute()
                .top(px(TOP))
                .left_0()
                .w_full()
                .p(px(PAD))
                .rounded(px(18.))
                .overflow_hidden()
                .opacity(shown)
                .flex()
                .flex_col()
                .cursor_default()
                .when(open, |el| {
                    el.occlude().child(
                        canvas(move |bounds, _, _| area.set(bounds), |_, _, _, _| {})
                            .absolute()
                            .inset_0(),
                    )
                })
                .child(super::popover(18., shown))
                .children(list),
        )
        .with_priority(2)
        .into_any_element(),
    )
}

fn line(
    i: usize,
    row: Row,
    open: bool,
    picked: bool,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    let glyph = |path: &'static str| {
        div()
            .flex_none()
            .w(px(AVATAR))
            .flex()
            .justify_center()
            .child(svg().path(path).size(px(14.)).text_color(theme::fg_3()))
            .into_any_element()
    };
    let (lead, text, person) = match &row {
        Row::Typed(text) => (
            glyph("icons/search.svg"),
            if crate::settings::russian() {
                format!("Искать «{text}»")
            } else {
                format!("Search for “{text}”")
            },
            false,
        ),
        Row::Person(person) => (
            artwork(
                root.image(person.avatar.as_ref(), AVATAR),
                AVATAR,
                AVATAR / 2.,
            ),
            person.name.clone(),
            true,
        ),
        Row::Query(query) => (glyph("icons/search.svg"), query.clone(), false),
    };
    div()
        .id(SharedString::from(format!("suggest-{i}")))
        .relative()
        .flex_none()
        .h(px(ROW))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(px(12.))
        .when(picked, |el| el.bg(theme::glass_hover()))
        .child(lead)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::fg())
                .child(text),
        )
        .when(person, |el| el.child(glyph("icons/user.svg")))
        .when(open, |el| {
            el.cursor_pointer()
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if this.suggest.selected != i {
                        this.suggest.selected = i;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.open_suggestion(row.clone(), window, cx)
                }))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(id: u64, name: &str, permalink: &str) -> Profile {
        Profile {
            id,
            name: name.into(),
            avatar: None,
            followers: None,
            followings: None,
            tracks: None,
            likes: None,
            description: String::new(),
            city: String::new(),
            banner: None,
            permalink: permalink.into(),
            first_name: String::new(),
            last_name: String::new(),
            country: String::new(),
        }
    }

    #[test]
    fn people_match_by_name_best_first() {
        let people = [
            person(1, "meowaow", "x1"),
            person(2, "DJ Aowl", "x2"),
            person(3, "aowshie", "aowshie"),
            person(3, "aowshie", "aowshie"),
            person(4, "someone", "else"),
            person(5, "Кино", "kino-official"),
        ];
        let ids = |text: &str| -> Vec<u64> {
            matching(people.iter(), text).iter().map(|p| p.id).collect()
        };
        assert_eq!(ids("AOW"), [3, 2, 1]);
        assert_eq!(ids("кин"), [5]);
        assert_eq!(ids("kino"), [5]);
        assert!(ids("zzz").is_empty());
        // One letter only matches beginnings.
        assert_eq!(ids("w"), [0u64; 0]);
    }
}
