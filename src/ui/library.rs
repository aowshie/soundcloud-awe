use gpui::{AnyElement, ClickEvent, Context, FontWeight, SharedString, div, prelude::*, px, svg};

use super::feed::{self, link_text};
use super::pages::{self, person_card, segments};
use super::{Lib, List, Owned, Page, Root, artwork, skeleton};
use crate::api::{Item, Profile, Recent};
use crate::theme;

const TILE_MIN: f32 = 160.;
const GAP: f32 = 24.;
const TEXT: f32 = 48.;
const PLAY: f32 = 44.;
const LIKE_ROWS: usize = 2;
const FIELD_WIDTH: f32 = 240.;

struct Grid {
    columns: usize,
    size: f32,
}

fn grid(root: &Root) -> Grid {
    let width = root.grid_width.get().max(TILE_MIN);
    let columns = (((width + GAP) / (TILE_MIN + GAP)).floor() as usize).max(1);
    let size = ((width - GAP * (columns - 1) as f32) / columns as f32).floor();
    Grid { columns, size }
}

fn probe(root: &Root) -> impl IntoElement {
    let probe = root.grid_width.clone();
    gpui::canvas(
        move |bounds, window, _| {
            let measured = f32::from(bounds.size.width);
            if (probe.replace(measured) - measured).abs() > 0.5 {
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

pub fn render(tab: Lib, root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let tabs: Vec<(Lib, &'static str)> = Lib::ALL.iter().map(|&tab| (tab, tab.label())).collect();
    let bar = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(segments(
            "library-tab",
            &tabs,
            tab,
            root,
            cx,
            |this, tab, cx| {
                this.library_filter.update(cx, |input, cx| input.clear(cx));
                this.library_query.clear();
                this.show(Page::Library(tab), cx)
            },
        ));
    let shape = grid(root);
    let content = match tab {
        Lib::Overview => overview(&shape, root, cx),
        Lib::Likes => likes(&shape, root, cx),
        Lib::Playlists => playlists(&shape, root, cx),
        Lib::Albums => titled(
            heading("Hear the albums you've liked:", Vec::new(), root, cx),
            items_tab(
                "lib-albums",
                &root.library_view.collection.albums,
                &shape,
                root,
                cx,
            ),
        ),
        Lib::Stations => titled(
            heading("Hear the stations you've liked:", Vec::new(), root, cx),
            items_tab(
                "lib-stations",
                &root.library_view.collection.stations,
                &shape,
                root,
                cx,
            ),
        ),
        Lib::Following => titled(
            heading(
                "Hear what the people you follow have posted:",
                Vec::new(),
                root,
                cx,
            ),
            people_tab(&shape, root, cx),
        ),
        Lib::History => history(&shape, root, cx),
    };
    pages::page("library-page", root).child(bar).child(
        div()
            .w_full()
            .relative()
            .flex()
            .flex_col()
            .gap(px(40.))
            .child(probe(root))
            .child(content),
    )
}

fn waiting(root: &Root) -> bool {
    let view = &root.library_view;
    view.loading
        && view.loaded.is_none()
        && view.contexts.is_empty()
        && view.history.is_empty()
        && view.following.is_empty()
        && view.collection.playlists.is_empty()
        && view.collection.albums.is_empty()
        && view.collection.stations.is_empty()
}

fn empty() -> AnyElement {
    div()
        .text_color(theme::fg_3())
        .child(crate::i18n::tr("Nothing here yet."))
        .into_any_element()
}

fn skeletons(shape: &Grid, round: bool) -> AnyElement {
    div()
        .flex()
        .gap(px(GAP))
        .children((0..shape.columns).map(|_| {
            div()
                .flex_none()
                .w(px(shape.size))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .size(px(shape.size))
                        .rounded(px(if round { shape.size / 2. } else { 12. }))
                        .bg(theme::card()),
                )
                .child(skeleton(shape.size * 0.7, 12.))
                .child(skeleton(shape.size * 0.5, 12.))
        }))
        .into_any_element()
}

fn section(
    title: &'static str,
    more: Option<Lib>,
    body: AnyElement,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(20.))
                .line_height(px(28.))
                .font_weight(FontWeight::BOLD)
                .child(crate::i18n::tr(title)),
        )
        .when_some(more, |el, tab| {
            let key = SharedString::from(format!("lib-more-{title}"));
            let hover = root.fades.value(&key);
            el.child(
                root.fades
                    .pressable(div().id(key.clone()), &key)
                    .cursor_pointer()
                    .opacity(root.fades.dim(&key))
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::mix(theme::fg_2(), theme::fg(), hover))
                    .on_hover(root.fades.hover(key))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.show(Page::Library(tab), cx)
                    }))
                    .child(crate::i18n::tr("View all")),
            )
        });
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(header)
        .child(body)
        .into_any_element()
}

fn row(children: Vec<AnyElement>) -> AnyElement {
    div()
        .flex()
        .items_start()
        .gap(px(GAP))
        .children(children)
        .into_any_element()
}

fn overview(shape: &Grid, root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let view = &root.library_view;
    let mut sections: Vec<AnyElement> = Vec::new();
    let columns = shape.columns;
    if waiting(root) {
        return div()
            .flex()
            .flex_col()
            .gap(px(40.))
            .child(skeletons(shape, false))
            .child(skeletons(shape, false))
            .into_any_element();
    }
    if !view.contexts.is_empty() {
        let tiles = view
            .contexts
            .iter()
            .take(columns)
            .enumerate()
            .map(|(index, recent)| recent_tile("lib-recent", index, recent, shape.size, root, cx))
            .collect();
        sections.push(section("Recently played", None, row(tiles), root, cx));
    }
    let liked = root
        .likes_view
        .as_ref()
        .map(|view| view.items.as_slice())
        .unwrap_or_default();
    if !liked.is_empty() {
        let limit = columns * LIKE_ROWS;
        let overflow = liked.len() > limit;
        let shown = if overflow { limit - 1 } else { limit };
        let mut tiles: Vec<AnyElement> = liked
            .iter()
            .take(shown)
            .enumerate()
            .map(|(index, item)| {
                tile(
                    "lib-like",
                    index,
                    item,
                    shape.size,
                    Some((List::Liked, index)),
                    root,
                    cx,
                )
            })
            .collect();
        if overflow {
            tiles.push(view_all(liked.get(shown), shape.size, root, cx));
        }
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut tiles = tiles.into_iter();
        loop {
            let chunk: Vec<AnyElement> = tiles.by_ref().take(columns).collect();
            if chunk.is_empty() {
                break;
            }
            rows.push(row(chunk));
        }
        sections.push(section(
            "Likes",
            Some(Lib::Likes),
            div()
                .flex()
                .flex_col()
                .gap(px(GAP))
                .children(rows)
                .into_any_element(),
            root,
            cx,
        ));
    }
    for (title, items, tab, prefix) in [
        (
            "Playlists",
            &view.collection.playlists,
            Lib::Playlists,
            "lib-o-playlist",
        ),
        (
            "Albums",
            &view.collection.albums,
            Lib::Albums,
            "lib-o-album",
        ),
        (
            "Liked stations",
            &view.collection.stations,
            Lib::Stations,
            "lib-o-station",
        ),
    ] {
        if items.is_empty() {
            continue;
        }
        let tiles = items
            .iter()
            .take(columns)
            .enumerate()
            .map(|(index, item)| tile(prefix, index, item, shape.size, None, root, cx))
            .collect();
        sections.push(section(title, Some(tab), row(tiles), root, cx));
    }
    if !view.following.is_empty() {
        let tiles = view
            .following
            .iter()
            .take(columns)
            .map(|person| person_card(person, shape.size, root, cx).into_any_element())
            .collect();
        sections.push(section(
            "Following",
            Some(Lib::Following),
            row(tiles),
            root,
            cx,
        ));
    }
    if sections.is_empty() {
        return empty();
    }
    div()
        .flex()
        .flex_col()
        .gap(px(40.))
        .children(sections)
        .into_any_element()
}

fn recent_tile(
    prefix: &str,
    index: usize,
    recent: &Recent,
    size: f32,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    match recent {
        Recent::Item(item) => tile(prefix, index, item, size, None, root, cx),
        Recent::User(person) => person_card(person, size, root, cx).into_any_element(),
    }
}

fn tile(
    prefix: &str,
    index: usize,
    item: &Item,
    size: f32,
    play: Option<(List, usize)>,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    let playable = item.track_id.is_some() && play.is_some();
    let set = item.track_id.is_none() && item.id.contains("playlist");
    let target = root.item_page(item);
    let current =
        (playable && root.current_track() == item.track_id) || (set && root.playing_set(item));
    let playing =
        current && (root.status.playing || root.now.as_ref().is_some_and(|now| now.loading));
    let button = SharedString::from(format!("{prefix}-tile-play-{index}"));
    let chosen = item.clone();
    let key = SharedString::from(format!("{prefix}-tile-{index}"));
    let hover = root.fades.value(&key);
    let shown = hover.max(if current { 1. } else { 0. });
    let art = super::menu::context(root.fades.pressable(div().id(key.clone()), &key), item, cx)
        .relative()
        .size(px(size))
        .rounded(px(12.))
        .overflow_hidden()
        .bg(theme::card())
        .opacity(root.fades.dim(&key))
        .when(playable || target.is_some(), |el| el.cursor_pointer())
        .on_hover(root.fades.hover(key.clone()))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if current && playable {
                this.toggle(cx);
            } else if let Some((list, at)) = play.filter(|_| playable) {
                this.play_list(list, at, cx);
            } else if let Some(page) = target {
                this.open(page, cx);
            }
        }))
        .child(artwork(root.image(item.artwork.as_ref(), size), size, 12.))
        .when(playable || set, |el| {
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme::shade(0.3))
                    .opacity(shown)
                    .child(
                        root.fades
                            .pressable(div().id(button.clone()), &button)
                            .size(px(PLAY))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(theme::fg())
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                if set {
                                    cx.stop_propagation();
                                    this.play_set(chosen.clone(), cx);
                                }
                            }))
                            .child(super::cover::glyph(
                                playing,
                                current && root.buffering(),
                                18.,
                                theme::bg(),
                                root.fades.pressed(&key).max(root.fades.pressed(&button)),
                            )),
                    ),
            )
        })
        .children(super::cover::quick_actions(
            &format!("{prefix}-tile-{index}"),
            item,
            hover,
            root,
            cx,
        ));
    let liked = item
        .track_id
        .is_some_and(|id| root.library.liked.contains(&id));
    div()
        .flex_none()
        .w(px(size))
        .flex()
        .flex_col()
        .child(art)
        .child(
            div()
                .mt(px(8.))
                .flex()
                .items_center()
                .gap(px(6.))
                .when(item.private, |el| {
                    el.child(
                        svg()
                            .flex_none()
                            .path("icons/lock.svg")
                            .size(px(12.))
                            .text_color(theme::fg_3()),
                    )
                })
                .when(liked, |el| {
                    el.child(
                        svg()
                            .flex_none()
                            .path("icons/heart_fill.svg")
                            .size(px(12.))
                            .text_color(theme::fg_3()),
                    )
                })
                .child(div().flex_1().min_w_0().child(link_text(
                    format!("{prefix}-title-{index}"),
                    item.title.clone(),
                    target,
                    14.,
                    20.,
                    theme::fg(),
                    true,
                    root,
                    cx,
                ))),
        )
        .child(link_text(
            format!("{prefix}-artist-{index}"),
            item.subtitle.clone(),
            item.user_id.map(Page::User),
            13.,
            18.,
            theme::fg_2(),
            false,
            root,
            cx,
        ))
        .into_any_element()
}

fn view_all(item: Option<&Item>, size: f32, root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let key = "lib-like-all";
    let hover = root.fades.value(key);
    div()
        .flex_none()
        .w(px(size))
        .child(
            root.fades
                .pressable(div().id(key), key)
                .relative()
                .size(px(size))
                .rounded(px(12.))
                .overflow_hidden()
                .bg(theme::card())
                .cursor_pointer()
                .opacity(root.fades.dim(key))
                .on_hover(root.fades.hover(key))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.show(Page::Library(Lib::Likes), cx)
                }))
                .children(
                    item.map(|item| artwork(root.image(item.artwork.as_ref(), size), size, 12.)),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme::shade(0.62 - 0.12 * hover))
                        .text_size(px(20.))
                        .line_height(px(28.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme::fg())
                        .child(crate::i18n::tr("View all")),
                ),
        )
        .into_any_element()
}

fn grid_rows<T>(
    name: &'static str,
    items: &[T],
    key: impl Fn(&T) -> String,
    shape: &Grid,
    root: &Root,
    mut build: impl FnMut(usize, &T) -> AnyElement,
) -> AnyElement {
    let columns = shape.columns;
    let rows: Vec<SharedString> = items
        .chunks(columns)
        .map(|chunk| SharedString::from(format!("{columns}-{}", key(&chunk[0]))))
        .collect();
    super::lazy::list(
        &root.lazy,
        name,
        &root.detail_scroll.handle,
        rows,
        shape.size + TEXT + 8.,
        GAP,
        |row| {
            let start = row * columns;
            let end = (start + columns).min(items.len());
            div()
                .flex()
                .items_start()
                .gap(px(GAP))
                .children((start..end).map(|index| build(index, &items[index])))
                .into_any_element()
        },
    )
}

fn items_tab(
    name: &'static str,
    items: &[Item],
    shape: &Grid,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    if waiting(root) {
        return skeletons(shape, false);
    }
    if items.is_empty() {
        return empty();
    }
    let query = root.library_query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let items: Vec<Item> = items
        .iter()
        .filter(|item| super::matches_words(&words, &item.title, &item.subtitle))
        .cloned()
        .collect();
    if items.is_empty() {
        return nothing_found();
    }
    grid_rows(
        name,
        &items,
        |item| item.id.clone(),
        shape,
        root,
        |index, item| tile(name, index, item, shape.size, None, root, cx),
    )
}

fn nothing_found() -> AnyElement {
    div()
        .text_color(theme::fg_3())
        .child(crate::i18n::tr("Nothing found."))
        .into_any_element()
}

fn playlists(shape: &Grid, root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let collection = &root.library_view.collection;
    let kind = root.playlist_kind;
    let items: Vec<Item> = collection
        .playlists
        .iter()
        .filter(|item| match kind {
            Owned::All => true,
            Owned::Created => collection.created.contains(&item.id),
            Owned::Liked => !collection.created.contains(&item.id),
        })
        .cloned()
        .collect();
    let options = [
        (Owned::All, "All"),
        (Owned::Created, "Created"),
        (Owned::Liked, "Liked"),
    ];
    let kinds = segments(
        "lib-playlist-kind",
        &options,
        kind,
        root,
        cx,
        |this, kind, cx| {
            this.playlist_kind = kind;
            cx.notify()
        },
    );
    titled(
        heading(
            "Hear your own playlists and the playlists you've liked:",
            vec![kinds],
            root,
            cx,
        ),
        items_tab("lib-playlists", &items, shape, root, cx),
    )
}

fn titled(header: AnyElement, body: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(24.))
        .child(header)
        .child(body)
        .into_any_element()
}

fn heading(
    title: &'static str,
    extras: Vec<AnyElement>,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(20.))
                .line_height(px(28.))
                .font_weight(FontWeight::BOLD)
                .truncate()
                .child(crate::i18n::tr(title)),
        )
        .children(extras)
        .child(
            super::field::field(
                "library-filter",
                &root.library_filter,
                Some("icons/search.svg"),
                root,
                cx,
            )
            .flex_none()
            .w(px(FIELD_WIDTH))
            .h(px(36.))
            .rounded_full(),
        )
        .into_any_element()
}

fn people_tab(shape: &Grid, root: &Root, cx: &mut Context<Root>) -> AnyElement {
    if waiting(root) {
        return skeletons(shape, true);
    }
    if root.library_view.following.is_empty() {
        return empty();
    }
    let query = root.library_query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let people: Vec<Profile> = root
        .library_view
        .following
        .iter()
        .filter(|person| super::matches_words(&words, &person.name, &person.city))
        .cloned()
        .collect();
    if people.is_empty() {
        return nothing_found();
    }
    grid_rows(
        "lib-following",
        &people,
        |person| person.id.to_string(),
        shape,
        root,
        |_, person| person_card(person, shape.size, root, cx).into_any_element(),
    )
}

fn toggle(
    key: &'static str,
    icon: &'static str,
    on: bool,
    grid: bool,
    root: &Root,
    cx: &mut Context<Root>,
) -> impl IntoElement {
    let hover = root.fades.value(key);
    root.fades
        .pressable(div().id(key), key)
        .size(px(36.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .cursor_pointer()
        .opacity(root.fades.dim(key))
        .bg(if on {
            theme::glass_active()
        } else {
            theme::mix(theme::clear(), theme::glass(), hover)
        })
        .on_hover(root.fades.hover(key))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if this.likes_grid != grid {
                this.likes_grid = grid;
                cx.notify();
            }
        }))
        .child(svg().path(icon).size(px(18.)).text_color(if on {
            theme::fg()
        } else {
            theme::fg_3()
        }))
}

fn likes(shape: &Grid, root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let toolbar = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(20.))
                .line_height(px(28.))
                .font_weight(FontWeight::BOLD)
                .truncate()
                .child(crate::i18n::tr("Hear the tracks you've liked:")),
        )
        .child({
            let key = "lib-shuffle";
            let hover = root.fades.value(key);
            root.fades
                .pressable(div().id(key), key)
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .cursor_pointer()
                .opacity(root.fades.dim(key))
                .bg(theme::mix(theme::clear(), theme::glass(), hover))
                .on_hover(root.fades.hover(key))
                .on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.shuffle_list(List::Liked, cx)),
                )
                .child(
                    svg()
                        .path("icons/shuffle.svg")
                        .size(px(18.))
                        .text_color(if root.shuffle {
                            theme::accent()
                        } else {
                            theme::mix(theme::fg_3(), theme::fg(), hover)
                        }),
                )
        })
        .child(toggle(
            "lib-view-grid",
            "icons/grid.svg",
            root.likes_grid,
            true,
            root,
            cx,
        ))
        .child(toggle(
            "lib-view-list",
            "icons/list.svg",
            !root.likes_grid,
            false,
            root,
            cx,
        ))
        .child(
            super::field::field(
                "likes-filter",
                &root.likes_filter,
                Some("icons/search.svg"),
                root,
                cx,
            )
            .w(px(FIELD_WIDTH))
            .h(px(36.))
            .rounded_full(),
        );
    let body = div().flex().flex_col().gap(px(24.)).child(toolbar);
    let Some(view) = root.likes_view.as_ref() else {
        return body.child(skeletons(shape, false)).into_any_element();
    };
    if view.items.is_empty() {
        return body
            .child(if view.loading {
                skeletons(shape, false)
            } else {
                empty()
            })
            .into_any_element();
    }
    let shown = root.liked_items();
    if shown.is_empty() {
        return body
            .child(
                div()
                    .text_color(theme::fg_3())
                    .child(crate::i18n::tr("Nothing found.")),
            )
            .into_any_element();
    }
    let list = if root.likes_grid {
        grid_rows(
            "lib-likes-grid",
            &shown,
            |item| item.id.clone(),
            shape,
            root,
            |index, item| {
                tile(
                    "lib-likes",
                    index,
                    item,
                    shape.size,
                    Some((List::Liked, index)),
                    root,
                    cx,
                )
            },
        )
    } else {
        super::lazy::list(
            &root.lazy,
            "lib-likes-list",
            &root.detail_scroll.handle,
            shown
                .iter()
                .map(|item| SharedString::from(item.id.clone()))
                .collect(),
            220.,
            8.,
            |index| super::feed::card(List::Liked, index, shown[index], root, cx),
        )
    };
    body.child(list)
        .when(view.loading, |el| el.child(skeletons(shape, false)))
        .into_any_element()
}

fn history(shape: &Grid, root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let view = &root.library_view;
    let items = root.history_items();
    let query = root.library_query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut body = div().flex().flex_col().gap(px(40.));
    if waiting(root) {
        body = body.child(skeletons(shape, false));
    } else if !view.contexts.is_empty() {
        let tiles = view
            .contexts
            .iter()
            .filter(|recent| match recent {
                Recent::Item(item) => super::matches_words(&words, &item.title, &item.subtitle),
                Recent::User(person) => super::matches_words(&words, &person.name, ""),
            })
            .take(shape.columns)
            .enumerate()
            .map(|(index, recent)| recent_tile("lib-h-recent", index, recent, shape.size, root, cx))
            .collect();
        body = body.child(section("Recently played:", None, row(tiles), root, cx));
    }
    let tracks = if items.is_empty() {
        empty()
    } else {
        super::lazy::list(
            &root.lazy,
            "history",
            &root.detail_scroll.handle,
            items
                .iter()
                .map(|item| SharedString::from(item.id.clone()))
                .collect(),
            220.,
            8.,
            |index| feed::card(List::History, index, items[index], root, cx),
        )
    };
    body.child(titled(
        heading("Hear the tracks you've played:", Vec::new(), root, cx),
        tracks,
    ))
    .into_any_element()
}
