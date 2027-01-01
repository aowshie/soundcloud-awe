use std::collections::HashSet;
use std::time::Duration;

use gpui::{
    AnimationExt, AnyElement, ClickEvent, Context, FontWeight, MouseButton, MouseDownEvent, Pixels,
    Point, SharedString, Window, div, prelude::*, px, svg,
};

use super::Root;
use crate::api::{self, Item};
use crate::theme;

const WIDTH: f32 = 228.;
const ROW: f32 = 34.;
const CREATE: &str = "playlist-create";
const PAD: f32 = 6.;
const EDGE: f32 = 8.;
const LIST_MAX: usize = 8;
const DIVIDER: f32 = 9.;

pub struct Menu {
    item: Item,
    at: Point<Pixels>,
    adding: bool,
    pending: HashSet<u64>,
    from: Option<u64>,
    stamp: usize,
}

#[derive(Clone, Copy)]
enum Entry {
    Repost,
    Copy,
    Next,
    Playlist,
    Station,
    Edit,
    Remove,
}

impl Root {
    pub(super) fn open_menu(&mut self, item: Item, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu_stamp = self.menu_stamp.wrapping_add(1);
        self.playlist_draft = false;
        let me = self.library.user_id;
        let from = match (self.page, item.track_id) {
            (super::Page::Playlist(key), Some(track)) => self
                .playlist_view
                .as_ref()
                .filter(|view| view.key == key)
                .and_then(|view| view.detail.as_ref())
                .filter(|detail| me.is_some() && detail.item.user_id == me)
                .filter(|detail| {
                    detail
                        .tracks
                        .iter()
                        .any(|entry| entry.track_id == Some(track))
                })
                .and_then(|detail| api::playlist_number(&detail.item.id)),
            _ => None,
        };
        self.menu = Some(Menu {
            item,
            at,
            adding: false,
            pending: HashSet::new(),
            from,
            stamp: self.menu_stamp,
        });
        self.playlist_name.update(cx, |input, cx| input.clear(cx));
        cx.notify();
    }

    /// Whether the field for a new playlist's name is on screen.
    pub(super) fn naming_playlist(&self) -> bool {
        self.menu.as_ref().is_some_and(|menu| menu.adding) || self.drafting_playlist()
    }

    pub(super) fn create_playlist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = self.playlist_name.read(cx).text().trim().to_owned();
        let item = self.menu.as_ref().map(|menu| menu.item.clone());
        if item.is_none() && !self.drafting_playlist() {
            return;
        }
        if title.is_empty() || !self.pending_actions.insert(CREATE.to_owned()) {
            return;
        }
        self.playlist_name.update(cx, |input, cx| input.clear(cx));
        cx.notify();
        self.perform(
            {
                let title = title.clone();
                move |session| {
                    let source = item.as_ref().map(|item| (item.id.as_str(), item.track_id));
                    session.create_playlist_action(&title, source)
                }
            },
            window.bounds(),
            cx,
            move |this, done, cx| {
                this.pending_actions.remove(CREATE);
                if done {
                    this.playlist_draft = false;
                    this.load_own_playlists(cx);
                    this.refresh_tab(api::Tab::Playlists, true, cx);
                    this.library_view.loaded = None;
                    if matches!(this.page, super::Page::Library(_)) {
                        this.load_library_view(cx);
                    }
                } else {
                    if this.drafting_playlist() {
                        this.playlist_name
                            .update(cx, |input, cx| input.set_text(&title, cx));
                    }
                    crate::native::warn(
                        "Could not create the playlist.",
                        "Не удалось создать плейлист.",
                    );
                }
                cx.notify();
            },
        );
    }

    /// Whether the profile's own Playlists tab shows the field for a new playlist.
    pub(super) fn drafting_playlist(&self) -> bool {
        self.playlist_draft
            && self.menu.is_none()
            && matches!(self.page, super::Page::User(_))
            && self.user_view.as_ref().is_some_and(|view| {
                view.tab == api::Tab::Playlists && Some(view.id) == self.library.user_id
            })
    }

    pub(super) fn draft_playlist(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.playlist_draft = true;
        self.playlist_name.update(cx, |input, cx| input.clear(cx));
        let focus = self.playlist_name.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn creating_playlist(&self) -> bool {
        self.pending_actions.contains(CREATE)
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn load_reposts(&mut self, cx: &mut Context<Self>) {
        if self.library.user_id.is_none() {
            return;
        }
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { session.reposted() })
                .await;
            if let Some((tracks, sets)) = found {
                this.update(cx, |this, cx| {
                    if !this.same_session(&origin) {
                        return;
                    }
                    this.reposted = tracks;
                    this.reposted_sets = sets;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn load_own_playlists(&mut self, cx: &mut Context<Self>) {
        let Some(me) = self.library.user_id else {
            return;
        };
        if self.own_loading {
            return;
        }
        self.own_loading = true;
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { session.own_playlists(me) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                this.own_loading = false;
                this.own_playlists = Some(found);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn item_reposted(&self, item: &Item) -> bool {
        match item.track_id {
            Some(track) => self.reposted.contains(&track),
            None => {
                api::playlist_number(&item.id).is_some_and(|id| self.reposted_sets.contains(&id))
            }
        }
    }

    pub(super) fn toggle_repost(&mut self, item: Item, window: &Window, cx: &mut Context<Self>) {
        if self.library.user_id.is_none() {
            self.sign_in(window, cx);
            return;
        }
        let on = !self.item_reposted(&item);
        let key = item
            .track_id
            .map(|id| (true, id))
            .or_else(|| api::playlist_number(&item.id).map(|id| (false, id)));
        let Some((track, id)) = key else {
            return;
        };
        let key = format!("repost:{track}:{id}");
        if !self.pending_actions.insert(key.clone()) {
            return;
        }
        let apply = move |this: &mut Root, value: bool| {
            let set = if track {
                &mut this.reposted
            } else {
                &mut this.reposted_sets
            };
            if value {
                set.insert(id);
            } else {
                set.remove(&id);
            }
        };
        apply(self, on);
        let me = self.library.user_id;
        let shown = item.clone();
        if let Some(view) = self.user_view.as_mut().filter(|view| Some(view.id) == me)
            && let Some(list) = view.tabs.get_mut(&api::Tab::Reposts)
        {
            list.retain(|entry| entry.id != shown.id);
            if on {
                list.insert(0, shown);
            }
        }
        cx.notify();
        self.perform(
            move |session| session.repost_action(&item, on),
            window.bounds(),
            cx,
            move |this, done, _| {
                this.pending_actions.remove(&key);
                if !done {
                    apply(this, !on);
                }
            },
        );
    }

    fn play_next(&mut self, item: Item, cx: &mut Context<Self>) {
        if item.track_id.is_none() {
            let session = self.session.clone();
            let origin = session.clone();
            let urn = item.id.clone();
            cx.spawn(async move |this, cx| {
                let found = cx
                    .background_executor()
                    .spawn(async move { session.playlist(&urn, false) })
                    .await;
                if let Ok(detail) = found {
                    this.update(cx, |this, cx| {
                        if !this.same_session(&origin) {
                            return;
                        }
                        this.queue_next(detail.tracks, cx)
                    })
                    .ok();
                }
            })
            .detach();
            return;
        }
        self.queue_next(vec![item], cx);
    }

    fn queue_next(&mut self, items: Vec<Item>, cx: &mut Context<Self>) {
        let items: Vec<Item> = items
            .into_iter()
            .filter(|item| item.track_id.is_some())
            .collect();
        if items.is_empty() {
            return;
        }
        match self.now.as_mut() {
            Some(now) if !now.queue.is_empty() => {
                let mut at = (now.index + 1).min(now.queue.len());
                for item in items {
                    if now
                        .queue
                        .get(now.index)
                        .is_some_and(|playing| playing.id == item.id)
                    {
                        continue;
                    }
                    if let Some(found) = now
                        .queue
                        .iter()
                        .position(|queued| queued.id == item.id)
                        .filter(|found| *found > now.index)
                    {
                        now.queue.remove(found);
                        if found < at {
                            at -= 1;
                        }
                    }
                    at = at.min(now.queue.len());
                    now.queue.insert(at, item.clone());
                    at += 1;
                    if !now.original.iter().any(|queued| queued.id == item.id) {
                        now.original.push(item);
                    }
                }
                cx.notify();
            }
            _ => self.play(&items, 0, cx),
        }
    }

    fn change_playlist(
        &mut self,
        playlist: u64,
        source: Item,
        remove: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.playlist_writes.insert(playlist) {
            return;
        }
        let stamp = self.menu.as_ref().map(|menu| menu.stamp);
        if let Some(menu) = self.menu.as_mut() {
            menu.pending.insert(playlist);
            cx.notify();
        }
        let track = source.track_id;
        self.perform(
            move |session| match (remove, source.track_id) {
                (true, Some(track)) => session.remove_from_playlist_action(playlist, track),
                (true, None) => Err(api::ApiError::Format),
                (false, _) => session.add_to_playlist_action(playlist, &source.id, source.track_id),
            },
            window.bounds(),
            cx,
            move |this, done, cx| {
                this.playlist_writes.remove(&playlist);
                if !done {
                    this.own_playlists = None;
                    this.playlist_changed(playlist, cx);
                    crate::native::warn(
                        "Playlist update failed. Check the track count and reload.",
                        "Не удалось обновить плейлист. Проверьте число треков и обновите страницу.",
                    );
                }
                if let Some(menu) = this.menu.as_mut().filter(|menu| Some(menu.stamp) == stamp) {
                    menu.pending.remove(&playlist);
                }
                if done {
                    match (track, this.own_playlists.as_mut()) {
                        (Some(track), Some(list)) => {
                            if let Some(entry) = list.iter_mut().find(|entry| entry.id == playlist)
                            {
                                if remove {
                                    entry.tracks.retain(|id| *id != track);
                                    entry.count = entry.count.saturating_sub(1);
                                } else if !entry.tracks.contains(&track) {
                                    entry.tracks.push(track);
                                    entry.count += 1;
                                }
                            }
                        }
                        _ => this.own_playlists = None,
                    }
                    this.playlist_changed(playlist, cx);
                }
                cx.notify();
            },
        );
    }

    fn open_station(&mut self, item: &Item, cx: &mut Context<Self>) {
        let Some(track) = item.track_id else {
            return;
        };
        let page = self.playlist_page(&format!(
            "soundcloud:system-playlists:track-stations:{track}"
        ));
        self.open(page, cx);
    }

    fn run_entry(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        let item = menu.item.clone();
        let from = menu.from;
        if let Entry::Playlist = entry {
            if self.library.user_id.is_none() {
                self.close_menu(cx);
                self.sign_in(window, cx);
                return;
            }
            menu.adding = !menu.adding;
            if menu.adding && self.own_playlists.is_none() {
                self.load_own_playlists(cx);
            }
            cx.notify();
            return;
        }
        self.close_menu(cx);
        match entry {
            Entry::Repost => self.toggle_repost(item, window, cx),
            Entry::Copy => {
                if let Some(link) = item.permalink.clone() {
                    let key = item.track_id.unwrap_or_else(|| Root::link_key(&item));
                    self.copy_link(key, link, cx);
                }
            }
            Entry::Next => self.play_next(item, cx),
            Entry::Station => self.open_station(&item, cx),
            Entry::Edit => match item.track_id {
                Some(track) => self.edit_track(track, window, cx),
                None => {
                    if let Some(id) = api::playlist_number(&item.id) {
                        self.edit_playlist(id, window, cx)
                    }
                }
            },
            Entry::Remove => {
                if let Some(playlist) = from {
                    self.change_playlist(playlist, item, true, window, cx)
                }
            }
            Entry::Playlist => {}
        }
    }
}

pub fn context<E: InteractiveElement>(element: E, item: &Item, cx: &mut Context<Root>) -> E {
    let item = item.clone();
    element.on_mouse_down(
        MouseButton::Right,
        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            this.open_menu(item.clone(), event.position, cx)
        }),
    )
}

pub fn more_button(
    id: impl Into<SharedString>,
    frame: f32,
    size: f32,
    item: &Item,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::Stateful<gpui::Div> {
    let item = item.clone();
    super::player::button(id, "icons/more.svg", frame, size, None, &root.fades).on_click(
        cx.listener(move |this, event: &ClickEvent, _, cx| {
            cx.stop_propagation();
            let open = this
                .menu
                .as_ref()
                .is_some_and(|menu| menu.item.id == item.id);
            if open {
                this.close_menu(cx);
            } else {
                this.open_menu(item.clone(), event.position(), cx);
            }
        }),
    )
}

pub fn render(root: &Root, cx: &mut Context<Root>) -> Option<AnyElement> {
    let menu = root.menu.as_ref()?;
    let item = &menu.item;
    let track = item.track_id.is_some();
    let system = item.id.contains(":system-playlists:");
    let mut entries: Vec<(Entry, &'static str, String, bool)> = Vec::new();
    if !system && (track || api::playlist_number(&item.id).is_some()) {
        let reposted = root.item_reposted(item);
        entries.push((
            Entry::Repost,
            "icons/repeat.svg",
            crate::i18n::tr(if reposted { "Reposted" } else { "Repost" }).to_owned(),
            reposted,
        ));
    }
    if item.permalink.is_some() && !system {
        entries.push((
            Entry::Copy,
            "icons/link.svg",
            crate::i18n::tr("Copy link").to_owned(),
            false,
        ));
    }
    entries.push((
        Entry::Next,
        "icons/next_up.svg",
        crate::i18n::tr("Add to Next up").to_owned(),
        false,
    ));
    if root.library.user_id.is_some() {
        entries.push((
            Entry::Playlist,
            "icons/playlist_add.svg",
            crate::i18n::tr("Add to playlist").to_owned(),
            menu.adding,
        ));
    }
    if track {
        entries.push((
            Entry::Station,
            "icons/station.svg",
            crate::i18n::tr("Station").to_owned(),
            false,
        ));
    }
    if menu.from.is_some() {
        entries.push((
            Entry::Remove,
            "icons/trash.svg",
            crate::i18n::tr("Remove from playlist").to_owned(),
            false,
        ));
    }
    let editable = item.track_id.is_some() || api::playlist_number(&item.id).is_some();
    if editable && item.user_id.is_some() && item.user_id == root.library.user_id {
        entries.push((
            Entry::Edit,
            "icons/edit.svg",
            crate::i18n::tr("Edit").to_owned(),
            false,
        ));
    }
    if entries.is_empty() {
        return None;
    }
    let mut rows: Vec<AnyElement> = entries
        .into_iter()
        .enumerate()
        .map(|(index, (entry, icon, label, active))| {
            let key = SharedString::from(format!("menu-{}-{index}", menu.stamp));
            let hover = root.fades.value(&key);
            root.fades
                .pressable(div().id(key.clone()), &key)
                .h(px(ROW))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if active {
                    theme::fg()
                } else {
                    theme::mix(theme::fg_2(), theme::fg(), hover)
                })
                .bg(theme::mix(theme::clear(), theme::glass_hover(), hover))
                .on_hover(root.fades.hover(key))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.run_entry(entry, window, cx)
                }))
                .child(
                    svg()
                        .path(icon)
                        .flex_none()
                        .size(px(16.))
                        .text_color(if active {
                            theme::icon_hover()
                        } else {
                            theme::mix(theme::icon(), theme::icon_hover(), hover)
                        }),
                )
                .child(div().flex_1().min_w_0().truncate().child(label))
                .into_any_element()
        })
        .collect();
    let mut height = rows.len() as f32 * ROW + 2. * PAD;
    if menu.adding {
        height += DIVIDER + ROW;
        rows.push(
            div()
                .my(px(4.))
                .h(px(1.))
                .bg(theme::stroke())
                .into_any_element(),
        );
        rows.push(name_field(root, cx));
        match root.own_playlists.as_ref() {
            None => {
                height += ROW;
                rows.push(note(crate::i18n::tr("Loading...")))
            }
            Some(list) if list.is_empty() => {}
            Some(list) => {
                let mut sets: Vec<AnyElement> = Vec::new();
                let own = api::playlist_number(&item.id);
                for entry in list.iter().filter(|entry| Some(entry.id) != own) {
                    let key = SharedString::from(format!("menu-list-{}-{}", menu.stamp, entry.id));
                    let hover = root.fades.value(&key);
                    let playlist = entry.id;
                    let source = item.clone();
                    let busy = menu.pending.contains(&playlist);
                    let inside = item
                        .track_id
                        .is_some_and(|track| entry.tracks.contains(&track));
                    sets.push(
                        root.fades
                            .pressable(div().id(key.clone()), &key)
                            .flex_none()
                            .h(px(ROW))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .rounded(px(8.))
                            .cursor_pointer()
                            .text_size(px(13.))
                            .text_color(theme::mix(theme::fg_2(), theme::fg(), hover))
                            .bg(theme::mix(theme::clear(), theme::glass_hover(), hover))
                            .on_hover(root.fades.hover(key))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.change_playlist(playlist, source.clone(), inside, window, cx)
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(entry.title.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .min_w(px(16.))
                                    .flex()
                                    .justify_end()
                                    .text_size(px(12.))
                                    .text_color(theme::fg_3())
                                    .child(if busy {
                                        svg()
                                            .path("icons/spinner.svg")
                                            .size(px(13.))
                                            .text_color(theme::fg_2())
                                            .with_animation(
                                                "menu-busy",
                                                gpui::Animation::new(Duration::from_millis(900))
                                                    .repeat(),
                                                |svg, delta| {
                                                    svg.with_transformation(
                                                        gpui::Transformation::rotate(
                                                            gpui::radians(
                                                                delta * std::f32::consts::TAU,
                                                            ),
                                                        ),
                                                    )
                                                },
                                            )
                                            .into_any_element()
                                    } else if inside {
                                        svg()
                                            .path(if hover > 0.5 {
                                                "icons/close.svg"
                                            } else {
                                                "icons/check.svg"
                                            })
                                            .size(px(14.))
                                            .text_color(theme::fg())
                                            .into_any_element()
                                    } else {
                                        div().child(entry.count.to_string()).into_any_element()
                                    }),
                            )
                            .into_any_element(),
                    );
                }
                let shown = sets.len().min(LIST_MAX) as f32 * ROW;
                height += shown;
                rows.push(
                    div()
                        .id("menu-playlists")
                        .h(px(shown))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .children(sets)
                        .into_any_element(),
                );
            }
        }
    }
    let viewport_h = root.viewport_h;
    let x = f32::from(menu.at.x)
        .min(root.viewport - WIDTH - EDGE)
        .max(EDGE);
    let below = f32::from(menu.at.y);
    let y = if below + height + EDGE > viewport_h {
        (below - height).max(EDGE)
    } else {
        below
    };
    Some(
        gpui::deferred(
            div()
                .id("item-menu")
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(WIDTH))
                .p(px(PAD))
                .rounded(px(14.))
                .overflow_hidden()
                .occlude()
                .flex()
                .flex_col()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_menu(cx)))
                .child(super::popover(14., 1.))
                .children(rows),
        )
        .with_priority(2)
        .into_any_element(),
    )
}

fn name_field(root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let ready = !root.playlist_name.read(cx).text().trim().is_empty();
    let busy = root.pending_actions.contains(CREATE);
    let focus = root.playlist_name.read(cx).focus_handle().clone();
    div()
        .id("menu-new-playlist")
        .h(px(ROW))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(10.))
        .cursor_text()
        .text_size(px(13.))
        .on_click(move |_, window, cx| window.focus(&focus, cx))
        .on_action(cx.listener(|this, _: &super::input::Submit, window, cx| {
            this.create_playlist(window, cx)
        }))
        .on_action(cx.listener(|this, _: &super::input::Cancel, _, cx| this.close_menu(cx)))
        .child(
            svg()
                .path("icons/edit.svg")
                .flex_none()
                .size(px(14.))
                .text_color(theme::icon()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .opacity(if busy { 0.5 } else { 1. })
                .child(root.playlist_name.clone()),
        )
        .when(ready && !busy, |el| {
            el.child(
                super::player::button(
                    "menu-create-playlist",
                    "icons/check.svg",
                    24.,
                    14.,
                    Some(theme::fg()),
                    &root.fades,
                )
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.create_playlist(window, cx)
                })),
            )
        })
        .into_any_element()
}

fn note(text: &'static str) -> AnyElement {
    div()
        .h(px(ROW))
        .px(px(10.))
        .flex()
        .items_center()
        .text_size(px(13.))
        .text_color(theme::fg_3())
        .child(text)
        .into_any_element()
}
