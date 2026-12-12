use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, SharedString, Window, canvas, div,
    prelude::*, px, svg,
};

use super::input::TextInput;
use super::{Page, Root, artwork};
use crate::api::{Conversation, Item, Message, Profile, Resolved};
use crate::theme;

const POPUP: f32 = 360.;
const POPUP_ROWS: usize = 6;
const LIST_W: f32 = 320.;
const AVATAR: f32 = 44.;
const MESSAGE_MAX: usize = 4000;

pub struct Thread {
    failed: bool,
    other: u64,
    messages: Option<Vec<Message>>,
    next: Option<String>,
    more: bool,
}

#[derive(Default)]
pub struct Chat {
    list: Option<Vec<Conversation>>,
    loading: bool,
    pub popup: bool,
    pub hovered: Rc<Cell<bool>>,
    thread: Option<Thread>,
    input: Option<Entity<TextInput>>,
    drafts: std::collections::HashMap<u64, Entity<TextInput>>,
    sending: std::collections::HashSet<u64>,
    inbox_failed: bool,
    failed: bool,
    scroll: super::scroll::Smooth,
    stick: Rc<Cell<bool>>,
    anchor: Rc<Cell<Option<f32>>>,
    list_scroll: super::scroll::Smooth,
    requested: Rc<Cell<bool>>,
    links: std::collections::HashMap<String, Link>,
    blocked: Option<std::collections::HashSet<u64>>,
    confirm: Option<u64>,
}

impl Chat {
    pub fn unread(&self) -> bool {
        self.list
            .as_ref()
            .is_some_and(|list| list.iter().any(|entry| !entry.read && !entry.mine))
    }
}

impl Root {
    pub(super) fn toggle_chat(&mut self, cx: &mut Context<Self>) {
        self.chat.popup = !self.chat.popup;
        if self.chat.popup {
            self.close_notices(cx);
            self.load_conversations(cx);
        }
        cx.notify();
    }

    fn close_chat(&mut self, cx: &mut Context<Self>) {
        if self.chat.popup {
            self.chat.popup = false;
            cx.notify();
        }
    }

    pub(super) fn load_conversations(&mut self, cx: &mut Context<Self>) {
        let Some(me) = self.library.user_id else {
            return;
        };
        if self.chat.loading {
            return;
        }
        self.chat.loading = true;
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { session.conversations(me) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                this.chat.loading = false;
                this.chat.inbox_failed = found.is_none();
                if let Some(mut list) = found {
                    if let Some(open) = this.chat.thread.as_ref().map(|thread| thread.other)
                        && matches!(this.page, Page::Messages(id) if id == open)
                        && let Some(entry) = list.iter_mut().find(|entry| entry.other == open)
                    {
                        entry.read = true;
                    }
                    let avatars = list
                        .iter()
                        .filter_map(|entry| entry.avatar.clone())
                        .collect();
                    this.chat.list = Some(list);
                    this.request_images(avatars, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn enter_messages(&mut self, other: u64, cx: &mut Context<Self>) {
        if self.chat.list.is_none() || other == 0 {
            self.load_conversations(cx);
        }
        self.load_blocked(cx);
        if other == 0 {
            return;
        }
        if self.chat.thread.as_ref().map(|thread| thread.other) != Some(other) {
            if let (Some(thread), Some(input)) = (&self.chat.thread, self.chat.input.take())
                && !input.read(cx).text().is_empty()
            {
                self.chat.drafts.insert(thread.other, input);
            }
            self.chat.input = Some(self.chat.drafts.remove(&other).unwrap_or_else(|| {
                cx.new(|cx| TextInput::new(crate::i18n::tr("Write a message"), MESSAGE_MAX, cx))
            }));
            self.chat.thread = Some(Thread {
                other,
                messages: None,
                next: None,
                more: false,
                failed: false,
            });
            self.chat.failed = false;
            self.chat.anchor.set(None);
            self.chat.requested.set(false);
            self.lazy.borrow_mut().remove("chat");
        }
        self.load_thread(other, None, cx);
    }

    fn focus_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = self.chat.input.as_ref() {
            let focus = input.read(cx).focus_handle().clone();
            window.focus(&focus, cx);
        }
    }

    fn load_thread(&mut self, other: u64, offset: Option<String>, cx: &mut Context<Self>) {
        let Some(me) = self.library.user_id else {
            return;
        };
        let older = offset.is_some();
        if older {
            match self
                .chat
                .thread
                .as_mut()
                .filter(|thread| thread.other == other)
            {
                Some(thread) if !thread.more => thread.more = true,
                _ => return,
            }
        }
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { session.messages(me, other, offset.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let Some(thread) = this
                    .chat
                    .thread
                    .as_mut()
                    .filter(|thread| thread.other == other)
                else {
                    return;
                };
                if older {
                    thread.more = false;
                    this.chat.requested.set(false);
                }
                thread.failed = found.is_none();
                let Some((page, next)) = found else {
                    cx.notify();
                    return;
                };
                if older {
                    if let Some(messages) = thread.messages.as_mut() {
                        let mut merged = page;
                        merged.append(messages);
                        *messages = merged;
                    }
                    thread.next = next;
                    this.chat
                        .anchor
                        .set(Some(f32::from(this.chat.scroll.handle.max_offset().y)));
                    this.chat.requested.set(false);
                } else {
                    thread.messages = Some(page);
                    thread.next = next;
                    this.chat.stick.set(true);
                }
                if let Some(entry) = this
                    .chat
                    .list
                    .as_mut()
                    .and_then(|list| list.iter_mut().find(|entry| entry.other == other))
                {
                    entry.read = true;
                }
                this.resolve_links(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn resolve_links(&mut self, cx: &mut Context<Self>) {
        let Some(messages) = self
            .chat
            .thread
            .as_ref()
            .and_then(|thread| thread.messages.as_ref())
        else {
            return;
        };
        let mut wanted: Vec<String> = Vec::new();
        for message in messages {
            if let Some(link) = sc_link(&message.content)
                && !self.chat.links.contains_key(link)
                && !wanted.iter().any(|known| known == link)
                && wanted.len() < 20
            {
                wanted.push(link.to_owned());
            }
        }
        if wanted.is_empty() {
            return;
        }
        if self.chat.links.len() > 400 {
            self.chat.links.clear();
        }
        for link in &wanted {
            self.chat.links.insert(link.clone(), Link::Loading);
        }
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    wanted
                        .into_iter()
                        .map(|link| {
                            let resolved = match session.resolve(&link) {
                                Ok(Resolved::Track(id)) => session
                                    .track(id)
                                    .map(|detail| Link::Item(detail.item))
                                    .unwrap_or(Link::Failed),
                                Ok(Resolved::Playlist(urn)) => session
                                    .playlist(&urn, false)
                                    .map(|detail| Link::Item(detail.item))
                                    .unwrap_or(Link::Failed),
                                Ok(Resolved::User(id)) => {
                                    session.profile(id).map(Link::User).unwrap_or(Link::Failed)
                                }
                                Err(_) => Link::Failed,
                            };
                            (link, resolved)
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let mut images = Vec::new();
                for (link, resolved) in found {
                    match &resolved {
                        Link::Item(item) => images.extend(item.artwork.clone()),
                        Link::User(profile) => images.extend(profile.avatar.clone()),
                        _ => {}
                    }
                    this.chat.links.insert(link, resolved);
                }
                this.request_images(images, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn load_blocked(&mut self, cx: &mut Context<Self>) {
        if self.chat.blocked.is_some() {
            return;
        }
        self.chat.blocked = Some(Default::default());
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { session.blocked() })
                .await;
            if let Some(found) = found {
                this.update(cx, |this, cx| {
                    if !this.same_session(&origin) {
                        return;
                    }
                    this.chat.blocked = Some(found);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn toggle_block(&mut self, other: u64, window: &Window, cx: &mut Context<Self>) {
        let on = !self
            .chat
            .blocked
            .as_ref()
            .is_some_and(|set| set.contains(&other));
        let set = self.chat.blocked.get_or_insert_with(Default::default);
        if on {
            set.insert(other);
        } else {
            set.remove(&other);
        }
        cx.notify();
        self.perform(
            move |session| session.block_action(other, on),
            window.bounds(),
            cx,
            move |this, ok, _| {
                if !ok && let Some(set) = this.chat.blocked.as_mut() {
                    if on {
                        set.remove(&other);
                    } else {
                        set.insert(other);
                    }
                }
            },
        );
    }

    fn delete_chat(&mut self, other: u64, window: &Window, cx: &mut Context<Self>) {
        if self.chat.confirm != Some(other) {
            self.chat.confirm = Some(other);
            cx.notify();
            return;
        }
        self.chat.confirm = None;
        let Some(me) = self.library.user_id else {
            return;
        };
        self.perform(
            move |session| session.delete_conversation_action(me, other),
            window.bounds(),
            cx,
            move |this, ok, cx| {
                if ok {
                    if let Some(list) = this.chat.list.as_mut() {
                        list.retain(|entry| entry.other != other);
                    }
                    if this
                        .chat
                        .thread
                        .as_ref()
                        .is_some_and(|thread| thread.other == other)
                    {
                        this.chat.thread = None;
                    }
                    if this.page == Page::Messages(other) {
                        this.open(Page::Messages(0), cx);
                    }
                } else {
                    this.chat.failed = true;
                }
            },
        );
    }

    fn mark_read(&mut self, other: u64, window: &Window, cx: &mut Context<Self>) {
        let Some(me) = self.library.user_id else {
            return;
        };
        let unread = self
            .chat
            .list
            .as_ref()
            .and_then(|list| list.iter().find(|entry| entry.other == other))
            .is_some_and(|entry| !entry.read && !entry.mine);
        if !unread {
            return;
        }
        self.perform(
            move |session| session.read_conversation_action(me, other),
            window.bounds(),
            cx,
            |_, _, _| {},
        );
    }

    fn older_messages(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = self.chat.thread.as_ref() else {
            return;
        };
        if thread.more || thread.messages.is_none() {
            return;
        }
        let (other, Some(next)) = (thread.other, thread.next.clone()) else {
            return;
        };
        self.load_thread(other, Some(next), cx);
        cx.notify();
    }

    fn send_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(me), Some(thread), Some(input)) = (
            self.library.user_id,
            self.chat.thread.as_ref(),
            self.chat.input.as_ref(),
        ) else {
            return;
        };
        let other = thread.other;
        let text = input.read(cx).text().trim().to_owned();
        if text.is_empty() || !self.chat.sending.insert(other) {
            return;
        }
        let revision = input.read(cx).revision;
        let submitted = input.clone();
        self.chat.failed = false;
        cx.notify();
        let sent = text.clone();
        self.perform(
            move |session| session.send_message_action(me, other, &text),
            window.bounds(),
            cx,
            move |this, ok, cx| {
                this.chat.sending.remove(&other);
                if ok && submitted.read(cx).revision == revision {
                    submitted.update(cx, |input, cx| input.set_text("", cx));
                }
                if this
                    .chat
                    .thread
                    .as_ref()
                    .is_none_or(|thread| thread.other != other)
                {
                    if ok {
                        this.load_conversations(cx);
                    }
                    cx.notify();
                    return;
                }
                if ok {
                    if let Some(Thread {
                        messages: Some(messages),
                        ..
                    }) = this
                        .chat
                        .thread
                        .as_mut()
                        .filter(|thread| thread.other == other)
                    {
                        messages.push(Message {
                            mine: true,
                            content: sent,
                            sent_at: String::new(),
                        });
                    }
                    this.chat.stick.set(true);
                    this.load_thread(other, None, cx);
                    this.load_conversations(cx);
                } else {
                    this.chat.failed = true;
                }
                cx.notify();
            },
        );
    }
}

fn conversation_row(
    prefix: &str,
    index: usize,
    entry: &Conversation,
    active: bool,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    let key = SharedString::from(format!("{prefix}-chat-{index}"));
    let hover = root.fades.value(&key);
    let other = entry.other;
    let unread = !entry.read && !entry.mine;
    let preview = if entry.mine {
        format!("{}: {}", crate::i18n::tr("You"), entry.last)
    } else {
        entry.last.clone()
    };
    root.fades
        .pressable(div().id(key.clone()), &key)
        .p(px(8.))
        .flex()
        .items_center()
        .gap(px(12.))
        .rounded(px(12.))
        .cursor_pointer()
        .bg(if active {
            theme::glass_hover()
        } else {
            theme::mix(theme::clear(), theme::glass_hover(), hover)
        })
        .on_hover(root.fades.hover(key))
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.chat.popup = false;
            this.mark_read(other, window, cx);
            this.open(Page::Messages(other), cx);
            this.focus_chat(window, cx);
        }))
        .child(
            div()
                .flex_none()
                .size(px(AVATAR))
                .rounded_full()
                .overflow_hidden()
                .child(artwork(
                    root.image(entry.avatar.as_ref(), AVATAR),
                    AVATAR,
                    AVATAR / 2.,
                )),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(entry.name.clone()),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(12.))
                                .text_color(theme::fg_3())
                                .child(super::ago(&entry.sent_at)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .text_color(if unread { theme::fg() } else { theme::fg_3() })
                                .child(preview.replace('\n', " ")),
                        )
                        .when(unread, |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .size(px(8.))
                                    .rounded_full()
                                    .bg(theme::accent()),
                            )
                        }),
                ),
        )
        .into_any_element()
}

fn retry(other: Option<u64>, cx: &mut Context<Root>) -> AnyElement {
    div()
        .id("messages-retry")
        .cursor_pointer()
        .text_color(theme::fg())
        .child(crate::i18n::tr("Try again"))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            if let Some(id) = other {
                let offset = this.chat.thread.as_ref().and_then(|t| t.next.clone());
                this.load_thread(id, offset, cx)
            } else {
                this.load_conversations(cx)
            }
        }))
        .into_any_element()
}
pub fn popup(root: &Root, cx: &mut Context<Root>) -> Option<AnyElement> {
    let target = if root.chat.popup { 1. } else { 0. };
    root.fades.tween(
        "chat-popup",
        target,
        std::time::Duration::from_millis(180),
        0.,
    );
    let shown = root.fades.value_or("chat-popup", 0.);
    if !root.chat.popup && shown < 0.01 {
        return None;
    }
    let hovered = root.chat.hovered.clone();
    let body: AnyElement = match root.chat.list.as_ref() {
        None if root.chat.inbox_failed => retry(None, cx),
        Some(list) if !list.is_empty() => div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(
                list.iter()
                    .take(POPUP_ROWS)
                    .enumerate()
                    .map(|(index, entry)| conversation_row("popup", index, entry, false, root, cx)),
            )
            .into_any_element(),
        _ => div()
            .py(px(24.))
            .text_color(theme::fg_3())
            .child(if root.chat.loading || root.chat.list.is_none() {
                crate::i18n::tr("Loading\u{2026}")
            } else {
                crate::i18n::tr("No messages yet.")
            })
            .into_any_element(),
    };
    let all_key = "chat-view-all";
    let all_hover = root.fades.value(all_key);
    Some(
        div()
            .id("chat-popup")
            .absolute()
            .top(px(56. - 8. * (1. - shown)))
            .right(px({
                let end = root.bar_room.get().2;
                if end > 0. {
                    (root.viewport - end).max(0.)
                } else {
                    140.
                }
            }))
            .w(px(POPUP))
            .opacity(shown)
            .occlude()
            .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                if !hovered.get() {
                    this.close_chat(cx);
                }
            }))
            .child(
                div()
                    .relative()
                    .p(px(12.))
                    .rounded(px(16.))
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(super::popover(16., shown))
                    .child(
                        div()
                            .px(px(4.))
                            .text_size(px(20.))
                            .line_height(px(28.))
                            .font_weight(FontWeight::BOLD)
                            .child(crate::i18n::tr("Messages")),
                    )
                    .child(body)
                    .child(
                        div().pb(px(4.)).flex().justify_center().child(
                            root.fades
                                .pressable(div().id(all_key), all_key)
                                .opacity(root.fades.dim(all_key))
                                .cursor_pointer()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::mix(theme::fg_2(), theme::fg(), all_hover))
                                .on_hover(root.fades.hover(all_key))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.close_chat(cx);
                                    this.open(Page::Messages(0), cx);
                                }))
                                .child(crate::i18n::tr("View all messages")),
                        ),
                    ),
            )
            .into_any_element(),
    )
}

pub enum Link {
    Loading,
    Item(Item),
    User(Profile),
    Failed,
}

pub fn sc_link(text: &str) -> Option<&str> {
    text.split_whitespace().find(|word| {
        word.len() <= 512
            && (word.starts_with("https://soundcloud.com/")
                || word.starts_with("https://on.soundcloud.com/")
                || word.starts_with("https://m.soundcloud.com/"))
    })
}

fn link_card(index: usize, link: &Link, root: &Root, cx: &mut Context<Root>) -> Option<AnyElement> {
    const ART: f32 = 52.;
    let key = SharedString::from(format!("chat-card-{index}"));
    let hover = root.fades.value(&key);
    let base = |key: SharedString| {
        root.fades
            .pressable(div().id(key.clone()), &key)
            .mt(px(6.))
            .w(px(340.))
            .max_w_full()
            .p(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(12.))
            .cursor_pointer()
            .bg(theme::mix(theme::shade(0.18), theme::shade(0.28), hover))
            .on_hover(root.fades.hover(key))
    };
    match link {
        Link::Loading => Some(
            div()
                .mt(px(6.))
                .text_size(px(12.))
                .text_color(theme::fg_3())
                .child(crate::i18n::tr("Loading\u{2026}"))
                .into_any_element(),
        ),
        Link::Failed => None,
        Link::User(profile) => {
            let user = profile.id;
            Some(
                base(key)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.open(Page::User(user), cx)
                    }))
                    .child(
                        div()
                            .flex_none()
                            .size(px(ART))
                            .rounded_full()
                            .overflow_hidden()
                            .child(artwork(
                                root.image(profile.avatar.as_ref(), ART),
                                ART,
                                ART / 2.,
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(profile.name.clone()),
                            )
                            .children(profile.followers.map(|count| {
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme::fg_3())
                                    .child(format!(
                                        "{} {}",
                                        super::feed::compact(count),
                                        crate::i18n::tr("followers")
                                    ))
                            })),
                    )
                    .into_any_element(),
            )
        }
        Link::Item(item) => {
            let track = item.track_id.is_some();
            let current = (track && root.current_track() == item.track_id)
                || (!track && root.playing_set(item));
            let playing = current && root.status.playing;
            let page = root.item_page(item);
            let chosen = item.clone();
            let art_key = format!("chat-card-art-{index}");
            let art = super::cover::art(
                &art_key,
                super::cover::Art {
                    image: root.image(item.artwork.as_ref(), ART),
                    size: ART,
                    radius: 8.,
                    hover,
                    current,
                    playing,
                    loading: current && root.buffering(),
                },
                root,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if current {
                    this.toggle(cx);
                } else if chosen.track_id.is_some() {
                    this.play(std::slice::from_ref(&chosen), 0, cx);
                } else {
                    this.play_set(chosen.clone(), cx);
                }
            }));
            Some(
                super::menu::context(base(key), item, cx)
                    .when_some(page, |el, page| {
                        el.on_click(
                            cx.listener(move |this, _: &ClickEvent, _, cx| this.open(page, cx)),
                        )
                    })
                    .child(art)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(theme::fg_3())
                                    .child(item.subtitle.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(item.title.clone()),
                            )
                            .when(item.duration_ms > 0, |el| {
                                el.child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme::fg_3())
                                        .child(super::duration(item.duration_ms)),
                                )
                            }),
                    )
                    .into_any_element(),
            )
        }
    }
}

fn bubble(
    index: usize,
    message: &Message,
    avatar: Option<(bool, Option<&String>)>,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    const FACE: f32 = 28.;
    let found = sc_link(&message.content);
    let card = found
        .and_then(|link| root.chat.links.get(link))
        .and_then(|link| link_card(index, link, root, cx));
    let only_link = found.is_some_and(|link| link == message.content.trim()) && card.is_some();
    let plain_link = if found.is_none() {
        message
            .content
            .trim()
            .strip_prefix("https://")
            .filter(|rest| !rest.contains(char::is_whitespace))
            .map(|rest| format!("https://{rest}"))
    } else {
        None
    };
    let key = SharedString::from(format!("chat-msg-{index}"));
    let hover = root.fades.value(&key);
    let face = avatar.map(|(shown, url)| {
        div()
            .flex_none()
            .size(px(FACE))
            .rounded_full()
            .overflow_hidden()
            .when(shown, |el| {
                el.child(artwork(root.image(url, FACE), FACE, FACE / 2.))
            })
    });
    let body = div()
        .id(key.clone())
        .max_w(px(520.))
        .min_w_0()
        .px(px(14.))
        .py(px(9.))
        .rounded(px(18.))
        .flex()
        .flex_col()
        .gap(px(3.))
        .bg(if message.mine {
            theme::fade(theme::accent(), 0.22)
        } else {
            theme::glass_hover()
        })
        .when_some(plain_link.clone(), |el, link| {
            el.cursor_pointer()
                .on_hover(root.fades.hover(key.clone()))
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(&link)))
        })
        .when(!only_link, |el| {
            el.child(
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .when(plain_link.is_some(), |el| {
                        el.underline()
                            .text_color(theme::mix(theme::fg_2(), theme::fg(), hover))
                    })
                    .children(
                        message
                            .content
                            .lines()
                            .map(|line| div().child(line.to_owned())),
                    ),
            )
        })
        .children(card)
        .when(!message.sent_at.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(11.))
                    .text_color(theme::fg_3())
                    .when(message.mine, |el| el.text_right())
                    .child(super::ago(&message.sent_at)),
            )
        });
    div()
        .flex()
        .items_end()
        .gap(px(8.))
        .when(message.mine, |el| el.justify_end())
        .children(face)
        .child(body)
        .into_any_element()
}

fn action_pill(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    danger: bool,
    root: &Root,
) -> gpui::Stateful<gpui::Div> {
    let hover = root.fades.value(id);
    root.fades
        .pressable(div().id(id), id)
        .flex_none()
        .h(px(32.))
        .pl(px(10.))
        .pr(px(14.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded_full()
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .bg(theme::mix(theme::glass(), theme::glass_hover(), hover))
        .text_color(if danger {
            gpui::rgb(0xff6b5e)
        } else {
            theme::mix(theme::fg_2(), theme::fg(), hover)
        })
        .on_hover(root.fades.hover(id))
        .child(svg().path(icon).size(px(14.)).text_color(if danger {
            gpui::rgb(0xff6b5e)
        } else {
            theme::mix(theme::icon(), theme::icon_hover(), hover)
        }))
        .child(crate::i18n::tr(label))
}

fn header(other: u64, name: String, root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    const FACE: f32 = 40.;
    let avatar = root
        .chat
        .list
        .as_ref()
        .and_then(|list| list.iter().find(|entry| entry.other == other))
        .and_then(|entry| entry.avatar.clone());
    let blocked = root
        .chat
        .blocked
        .as_ref()
        .is_some_and(|set| set.contains(&other));
    let confirm = root.chat.confirm == Some(other);
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(12.))
        .pb(px(12.))
        .border_b_1()
        .border_color(theme::stroke())
        .child(
            div()
                .id("chat-face")
                .flex_none()
                .size(px(FACE))
                .rounded_full()
                .overflow_hidden()
                .cursor_pointer()
                .on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.open(Page::User(other), cx)
                    }),
                )
                .child(artwork(root.image(avatar.as_ref(), FACE), FACE, FACE / 2.)),
        )
        .child(div().flex_1().min_w_0().child(super::feed::link_text(
            "chat-name".into(),
            name,
            Some(Page::User(other)),
            17.,
            22.,
            theme::fg(),
            true,
            root,
            cx,
        )))
        .child(
            action_pill(
                "chat-block",
                "icons/close.svg",
                if blocked { "Unblock" } else { "Block" },
                false,
                root,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.toggle_block(other, window, cx)
            })),
        )
        .child(
            action_pill(
                "chat-delete",
                "icons/trash.svg",
                if confirm { "Confirm delete" } else { "Delete" },
                confirm,
                root,
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.delete_chat(other, window, cx)
            }))
            .on_hover({
                let entity = cx.weak_entity();
                let fade = root.fades.hover("chat-delete");
                move |inside: &bool, window: &mut Window, cx: &mut gpui::App| {
                    fade(inside, window, cx);
                    if !*inside {
                        entity
                            .update(cx, |this, cx| {
                                if this.chat.confirm.take().is_some() {
                                    cx.notify();
                                }
                            })
                            .ok();
                    }
                }
            }),
        )
}

pub fn page(root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let active = root.chat.thread.as_ref().map(|thread| thread.other);
    let list = div()
        .id("chat-list")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&root.chat.list_scroll.handle)
        .flex()
        .flex_col()
        .gap(px(2.))
        .children(match root.chat.list.as_ref() {
            None if root.chat.inbox_failed => vec![retry(None, cx)],
            Some(list) if !list.is_empty() => list
                .iter()
                .enumerate()
                .map(|(index, entry)| {
                    conversation_row("page", index, entry, active == Some(entry.other), root, cx)
                })
                .collect::<Vec<_>>(),
            _ => vec![
                div()
                    .text_color(theme::fg_3())
                    .child(if root.chat.loading || root.chat.list.is_none() {
                        crate::i18n::tr("Loading\u{2026}")
                    } else {
                        crate::i18n::tr("No messages yet.")
                    })
                    .into_any_element(),
            ],
        });
    let thread = match (root.chat.thread.as_ref(), root.chat.input.as_ref()) {
        (Some(thread), Some(input)) => {
            let other = thread.other;
            let name = root
                .chat
                .list
                .as_ref()
                .and_then(|list| list.iter().find(|entry| entry.other == other))
                .map(|entry| entry.name.clone())
                .unwrap_or_default();
            let send_hover = root.fades.value("chat-send");
            let sending = root.chat.sending.contains(&other);
            if root.chat.stick.get() {
                root.chat.scroll.stop();
                root.chat.scroll.handle.scroll_to_bottom();
            }
            if thread.next.is_some()
                && !thread.failed
                && !thread.more
                && thread.messages.is_some()
                && !root.chat.stick.get()
                && !root.chat.requested.get()
                && f32::from(root.chat.scroll.handle.offset().y) > -120.
            {
                root.chat.requested.set(true);
                cx.spawn(async move |this, cx| {
                    this.update(cx, |this, cx| this.older_messages(cx)).ok();
                })
                .detach();
            }
            let smooth = root.chat.scroll.clone();
            let anchor = root.chat.anchor.clone();
            let stick = root.chat.stick.clone();
            let probe = canvas(
                move |_, window, _| {
                    if let Some(before) = anchor.take() {
                        let grown = f32::from(smooth.handle.max_offset().y) - before;
                        smooth.nudge(-grown);
                        window.refresh();
                    }
                    stick.set(false);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_0();
            let messages: Vec<AnyElement> = match thread.messages.as_ref() {
                None if thread.failed => vec![],
                None => vec![
                    div()
                        .text_color(theme::fg_3())
                        .child(crate::i18n::tr("Loading\u{2026}"))
                        .into_any_element(),
                ],
                Some(list) => {
                    let face = root
                        .chat
                        .list
                        .as_ref()
                        .and_then(|list| list.iter().find(|entry| entry.other == thread.other))
                        .and_then(|entry| entry.avatar.as_ref());
                    let mut row = |index: usize| {
                        let message = &list[index];
                        let last = list.get(index + 1).is_none_or(|next| next.mine);
                        let avatar = (!message.mine).then_some((last, face));
                        bubble(index, message, avatar, root, cx)
                    };
                    if list.len() > 100 {
                        let keys = (0..list.len())
                            .map(|index| SharedString::from((list.len() - index).to_string()))
                            .collect();
                        vec![super::lazy::list(
                            &root.lazy,
                            "chat",
                            &root.chat.scroll.handle,
                            keys,
                            60.,
                            8.,
                            row,
                        )]
                    } else {
                        (0..list.len()).map(&mut row).collect()
                    }
                }
            };
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .gap(px(14.))
                .p(px(20.))
                .rounded(px(16.))
                .bg(theme::glass())
                .child(header(other, name, root, cx))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(
                            div()
                                .id("chat-scroll")
                                .relative()
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&root.chat.scroll.handle)
                                .child(probe)
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.))
                                        .when(thread.more, |el| {
                                            el.child(
                                                div()
                                                    .flex()
                                                    .justify_center()
                                                    .text_size(px(12.))
                                                    .text_color(theme::fg_3())
                                                    .child(crate::i18n::tr("Loading\u{2026}")),
                                            )
                                        })
                                        .when(thread.failed, |el| el.child(retry(Some(other), cx)))
                                        .children(messages),
                                ),
                        )
                        .child(root.chat.scroll.driver()),
                )
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .on_key_down(cx.listener(
                                    |this, event: &gpui::KeyDownEvent, window, cx| {
                                        if event.keystroke.key == "enter"
                                            && !event.keystroke.modifiers.shift
                                        {
                                            cx.stop_propagation();
                                            this.send_chat(window, cx);
                                        }
                                    },
                                ))
                                .child(super::field::field("chat-input", input, None, root, cx)),
                        )
                        .child(
                            root.fades
                                .pressable(div().id("chat-send"), "chat-send")
                                .flex_none()
                                .h(px(40.))
                                .px(px(18.))
                                .flex()
                                .items_center()
                                .rounded_full()
                                .cursor_pointer()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(13.))
                                .bg(theme::accent())
                                .text_color(theme::on_accent())
                                .opacity(if sending { 0.5 } else { 0.9 + 0.1 * send_hover })
                                .on_hover(root.fades.hover("chat-send"))
                                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                    this.send_chat(window, cx)
                                }))
                                .child(crate::i18n::tr("Send")),
                        ),
                )
                .when(root.chat.failed, |el| {
                    el.child(
                        div()
                            .flex_none()
                            .text_size(px(12.5))
                            .text_color(theme::fg_3())
                            .child(crate::i18n::tr("Couldn't send the message.")),
                    )
                })
                .into_any_element()
        }
        _ => div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .rounded(px(16.))
            .bg(theme::glass())
            .text_color(theme::fg_3())
            .child(
                svg()
                    .path("icons/mail.svg")
                    .size(px(28.))
                    .text_color(theme::fg_3()),
            )
            .child(crate::i18n::tr("Select a conversation"))
            .into_any_element(),
    };
    div()
        .id("messages-page")
        .flex_1()
        .min_h_0()
        .px(px(theme::EDGE))
        .pt(px(72.))
        .pb(px(112.))
        .flex()
        .flex_col()
        .gap(px(20.))
        .child(
            div()
                .flex_none()
                .text_size(px(28.))
                .line_height(px(36.))
                .font_weight(FontWeight::BOLD)
                .child(crate::i18n::tr("Messages")),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .gap(px(24.))
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .w(px(LIST_W))
                        .child(list)
                        .child(root.chat.list_scroll.driver()),
                )
                .child(thread),
        )
}
