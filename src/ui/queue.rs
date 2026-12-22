use super::*;
impl Root {
    pub(super) fn play_list(&mut self, list: List, index: usize, cx: &mut Context<Self>) {
        let items = self.list_items(list);
        self.play_from(&items, index, Some(list), cx);
    }

    pub(super) fn likes_source(list: Option<List>) -> bool {
        matches!(list, Some(List::Liked | List::MyLikes))
    }

    pub(super) fn extend_queue(&mut self, source: List, items: &[Item]) {
        let Some(now) = self.now.as_mut().filter(|now| match source {
            List::Liked | List::MyLikes => Self::likes_source(now.source),
            other => now.source == Some(other),
        }) else {
            return;
        };
        let mut known: HashSet<String> = now.queue.iter().map(|item| item.id.clone()).collect();
        let fresh: Vec<Item> = items
            .iter()
            .filter(|item| item.track_id.is_some() && known.insert(item.id.clone()))
            .cloned()
            .collect();
        now.original.extend(fresh.iter().cloned());
        let mut fresh = fresh;
        if self.shuffle {
            shuffle_slice(&mut fresh);
        }
        now.queue.extend(fresh);
    }

    pub(super) fn top_up_queue(&mut self, cx: &mut Context<Self>) {
        let Some(now) = self.now.as_ref() else {
            return;
        };
        if now.index + QUEUE_AHEAD < now.queue.len() {
            return;
        }
        if Self::likes_source(now.source) {
            if self.likes_view.is_none() {
                self.load_likes(false, cx);
            } else if self
                .likes_view
                .as_ref()
                .is_some_and(|view| !view.loading && view.next.is_some())
            {
                self.load_likes(true, cx);
            }
        } else if let Some(more) = now
            .more
            .as_ref()
            .filter(|more| !more.loading && (!more.started || more.next.is_some()))
        {
            let (user, next, request) = (more.user, more.next.clone(), now.queue_id);
            self.continue_likes(user, next, request, cx);
        } else if let Some((user, tab)) = now.tab
            && let Some(next) = self
                .user_view
                .as_ref()
                .filter(|view| view.id == user && !view.more)
                .and_then(|view| view.next.get(&tab).cloned())
        {
            self.load_tab(tab, Some(next), cx);
        }
    }

    pub(super) fn continue_likes(
        &mut self,
        user: u64,
        next: Option<String>,
        request: u64,
        cx: &mut Context<Self>,
    ) {
        if let Some(more) = self.now.as_mut().and_then(|now| now.more.as_mut()) {
            more.loading = true;
        }
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let page = cx
                .background_executor()
                .spawn(async move { session.user_tab_page(user, api::Tab::Likes, next.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let Some(now) = this.now.as_mut().filter(|now| now.queue_id == request) else {
                    return;
                };
                let Some(more) = now.more.as_mut() else {
                    return;
                };
                more.loading = false;
                let Ok((items, next)) = page else {
                    more.resume = false;
                    cx.notify();
                    return;
                };
                more.started = true;
                more.next = next.filter(|_| !items.is_empty());
                let resume = std::mem::take(&mut more.resume);
                let finished = more.next.is_none();
                let mut known: HashSet<u64> =
                    now.queue.iter().filter_map(|item| item.track_id).collect();
                let fresh: Vec<Item> = items
                    .into_iter()
                    .filter(|item| item.track_id.is_some_and(|id| known.insert(id)))
                    .collect();
                let images: Vec<String> = fresh
                    .iter()
                    .filter_map(|item| item.artwork.clone())
                    .collect();
                let added = !fresh.is_empty();
                now.original.extend(fresh.iter().cloned());
                let mut fresh = fresh;
                if this.shuffle {
                    shuffle_slice(&mut fresh);
                }
                now.queue.extend(fresh);
                this.request_images(images, cx);
                if resume {
                    if added {
                        this.advance(false, cx);
                    } else if finished {
                        this.autoplay_related(cx);
                    } else if let Some(more) = this.now.as_mut().and_then(|now| now.more.as_mut()) {
                        more.resume = true;
                    }
                }
                this.top_up_queue(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn autoplay_related(&mut self, cx: &mut Context<Self>) {
        let Some(now) = self.now.as_mut().filter(|now| !now.autoplay) else {
            return;
        };
        let Some(track_id) = now.queue.get(now.index).and_then(|item| item.track_id) else {
            return;
        };
        now.autoplay = true;
        let request = now.request;
        let played: HashSet<u64> = now.queue.iter().filter_map(|item| item.track_id).collect();
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let related = cx
                .background_executor()
                .spawn(async move { session.related(track_id) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let Some(now) = this
                    .now
                    .as_mut()
                    .filter(|now| now.request == request && now.autoplay)
                else {
                    return;
                };
                now.autoplay = false;
                let Some(next) = related
                    .into_iter()
                    .find(|item| item.track_id.is_some_and(|id| !played.contains(&id)))
                else {
                    return;
                };
                let art = next.artwork.clone();
                now.original.push(next.clone());
                now.queue.push(next);
                now.index = now.queue.len() - 1;
                this.start_current(cx);
                if let Some(url) = art {
                    this.request_images(vec![url], cx);
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn play_list_at(
        &mut self,
        list: List,
        index: usize,
        ratio: f32,
        cx: &mut Context<Self>,
    ) {
        self.start_ratio = Some(ratio);
        self.play_list(list, index, cx);
        self.start_ratio = None;
    }

    pub(super) fn play(&mut self, items: &[Item], index: usize, cx: &mut Context<Self>) {
        self.play_from(items, index, None, cx)
    }
    fn play_from(
        &mut self,
        items: &[Item],
        index: usize,
        source: Option<List>,
        cx: &mut Context<Self>,
    ) {
        let Some(chosen) = items.get(index).filter(|item| item.track_id.is_some()) else {
            return;
        };
        let chosen_id = chosen.id.clone();
        let queue: Vec<Item> = items
            .iter()
            .filter(|item| item.track_id.is_some())
            .cloned()
            .collect();
        let index = queue
            .iter()
            .position(|item| item.id == chosen_id)
            .unwrap_or(0);
        let request = self.now.as_ref().map_or(0, |now| now.request + 1);

        let (queue, index) = match source {
            Some(List::MyLikes) => match self.likes_view.as_ref() {
                Some(view) if !view.items.is_empty() => {
                    let full: Vec<Item> = view
                        .items
                        .iter()
                        .filter(|item| item.track_id.is_some())
                        .cloned()
                        .collect();
                    match full.iter().position(|item| item.id == chosen_id) {
                        Some(found) => (full, found),
                        None => (queue, index),
                    }
                }
                _ => (queue, index),
            },
            _ => (queue, index),
        };
        let tab = match source {
            Some(List::Profile) => self.user_view.as_ref().map(|view| (view.id, view.tab)),
            _ => None,
        };
        let liker = match source {
            Some(List::Likes) => self.user_view.as_ref().map(|view| view.id),
            Some(List::People) => self
                .people_view
                .as_ref()
                .filter(|view| view.kind == People::Likes)
                .map(|view| view.id),
            _ => None,
        };
        let more = liker.map(|user| Continuation {
            user,
            next: None,
            started: false,
            loading: false,
            resume: false,
        });
        let original = queue.clone();
        let (queue, index) = if self.shuffle {
            shuffled(&queue, index)
        } else {
            (queue, index)
        };
        self.now = Some(NowPlaying {
            queue,
            original,
            index,
            loading: true,
            failed: false,
            protected: false,
            request,
            queue_id: request,
            waiting: false,
            history_pending: false,
            source,
            tab,
            more,
            autoplay: false,
        });
        self.start_current(cx);
        self.top_up_queue(cx);
    }

    pub(super) fn shuffle_list(&mut self, list: List, cx: &mut Context<Self>) {
        let items = self.list_items(list);
        let playable = items.iter().filter(|item| item.track_id.is_some()).count();
        if playable == 0 {
            return;
        }
        self.shuffle = true;
        let pick = (RandomState::new().hash_one(playable) % playable as u64) as usize;
        let index = items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.track_id.is_some())
            .nth(pick)
            .map_or(0, |(index, _)| index);
        self.play_from(&items, index, Some(list), cx);
    }

    pub(super) fn play_shelf(&mut self, shelf: usize, index: usize, cx: &mut Context<Self>) {
        if let Some(items) = self
            .library
            .shelves
            .get(shelf)
            .map(|shelf| shelf.items.clone())
        {
            self.play(&items, index, cx);
        }
    }

    pub(super) fn start_current(&mut self, cx: &mut Context<Self>) {
        if let Some(played) = self
            .now
            .as_ref()
            .and_then(|now| now.queue.get(now.index))
            .filter(|item| item.track_id.is_some())
            .cloned()
        {
            if let Some(art) = played.artwork.clone() {
                self.request_hero(art, cx);
            }
            if let Some(wave) = played.waveform.clone() {
                self.request_waves(vec![wave], cx);
            }
        }
        let Some(now) = self.now.as_mut() else {
            return;
        };
        let Some(track_id) = now.queue.get(now.index).and_then(|item| item.track_id) else {
            return;
        };
        now.begin_track();
        now.loading = true;
        now.failed = false;
        now.protected = false;
        let request = now.request;
        let length = now.queue.get(now.index).map_or(0, |item| item.duration_ms);
        let start_ms = self
            .start_ratio
            .take()
            .map_or(0, |ratio| (length as f32 * ratio.clamp(0., 1.)) as u64);
        self.audio.stop();
        self.status = Status::default();
        self.prefetched
            .retain(|_, entry| entry.at.elapsed() < PREFETCH_TTL);
        if let Some(entry) = self.prefetched.remove(&track_id) {
            now.loading = false;
            self.audio.load(entry.hls, start_ms, entry.head);
            self.prefetch_next(cx);
            cx.notify();
            return;
        }
        cx.notify();
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let stream = cx
                .background_executor()
                .spawn(async move { session.stream(track_id) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let Some(now) = this.now.as_mut().filter(|now| now.request == request) else {
                    return;
                };
                now.loading = false;
                match stream {
                    Ok(hls) => {
                        this.audio.load(Arc::new(hls), start_ms, Vec::new());
                        this.prefetch_next(cx);
                    }
                    Err(ApiError::Protected) => {
                        now.protected = true;
                        if this.settings.general.support_drm && crate::web::available() {
                            this.audio.load_web(track_id, start_ms);
                        } else {
                            now.failed = true;
                        }
                    }
                    Err(_) => now.failed = true,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn prefetch_next(&mut self, cx: &mut Context<Self>) {
        let Some(now) = self.now.as_ref() else {
            return;
        };
        let next = if now.index + 1 < now.queue.len() {
            now.index + 1
        } else if self.repeat == Repeat::All {
            0
        } else {
            return;
        };
        let Some(track_id) = now.queue.get(next).and_then(|item| item.track_id) else {
            return;
        };
        let request = now.request;
        if self.prefetched.contains_key(&track_id)
            || self.prefetching.len() >= 2
            || !self.prefetching.insert(track_id)
        {
            return;
        }
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { session.prefetch(track_id) })
                .await;
            this.update(cx, |this, _| {
                if !this.same_session(&origin) {
                    return;
                }
                this.prefetching.remove(&track_id);
                if this.now.as_ref().is_none_or(|now| now.request != request) {
                    return;
                }
                if let Ok((hls, head)) = result {
                    let bytes = head.iter().map(Vec::capacity).sum::<usize>()
                        + hls.init.as_ref().map_or(0, String::capacity)
                        + hls
                            .segments
                            .iter()
                            .map(|s| size_of::<api::Segment>() + s.url.capacity())
                            .sum::<usize>();
                    if bytes > 8 * 1024 * 1024 || this.current_track() == Some(track_id) {
                        return;
                    }
                    this.prefetched.clear();
                    this.prefetched.insert(
                        track_id,
                        Prefetched {
                            at: Instant::now(),
                            hls: Arc::new(hls),
                            head,
                        },
                    );
                }
            })
            .ok();
        })
        .detach();
    }
    pub(super) fn starting(&self) -> bool {
        self.now.as_ref().is_some_and(|now| {
            !now.failed && (now.loading || (!self.status.loaded && !self.status.failed))
        })
    }

    pub(super) fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.starting() {
            return;
        }
        let Some(now) = self.now.as_ref() else {
            return;
        };
        if now.failed {
            self.start_current(cx);
        } else if self.status.ended {
            self.audio.seek(0);
        } else if self.status.playing {
            self.audio.pause();
            self.status.playing = false;
            cx.notify();
        } else {
            self.audio.resume();
            self.status.playing = self.status.loaded;
            cx.notify();
        }
    }

    pub(super) fn next(&mut self, cx: &mut Context<Self>) {
        self.advance(self.repeat != Repeat::Off, cx);
    }

    pub(super) fn advance(&mut self, wrap: bool, cx: &mut Context<Self>) {
        let Some(now) = self.now.as_mut() else {
            return;
        };
        if now.index + 1 < now.queue.len() {
            now.index += 1;
            self.start_current(cx);
            self.top_up_queue(cx);
        } else if Self::likes_source(now.source)
            && self
                .likes_view
                .as_ref()
                .is_none_or(|v| v.loading || v.next.is_some())
        {
            now.waiting = true;
            self.top_up_queue(cx);
        } else if wrap && !now.queue.is_empty() {
            now.index = 0;
            self.start_current(cx);
        } else if let Some(more) = now
            .more
            .as_mut()
            .filter(|more| more.loading || !more.started || more.next.is_some())
        {
            more.resume = true;
            self.top_up_queue(cx);
        } else {
            self.autoplay_related(cx);
        }
    }

    pub(super) fn finished(&mut self, cx: &mut Context<Self>) {
        match self.repeat {
            Repeat::One => self.audio.seek(0),
            Repeat::All => self.advance(true, cx),
            Repeat::Off => self.advance(false, cx),
        }
    }

    pub(super) fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        self.shuffle = !self.shuffle;
        if let Some(now) = self.now.as_mut()
            && let Some(current) = now.queue.get(now.index).map(|item| item.id.clone())
        {
            let position = now
                .original
                .iter()
                .position(|item| item.id == current)
                .unwrap_or(0);
            (now.queue, now.index) = if self.shuffle {
                shuffled(&now.original, position)
            } else {
                (now.original.clone(), position)
            };
        }
        cx.notify();
    }

    pub(super) fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        cx.notify();
    }

    pub(super) fn current_track(&self) -> Option<u64> {
        self.now
            .as_ref()
            .and_then(|now| now.queue.get(now.index))
            .and_then(|item| item.track_id)
    }

    pub(super) fn previous(&mut self, cx: &mut Context<Self>) {
        let Some(now) = self.now.as_mut() else {
            return;
        };
        now.autoplay = false;
        now.waiting = false;
        if let Some(more) = &mut now.more {
            more.resume = false;
        }
        if self.status.position_ms > RESTART_THRESHOLD_MS || now.index == 0 {
            self.audio.seek(0);
        } else {
            now.index -= 1;
            self.start_current(cx);
        }
    }

    pub(super) fn seek(&mut self, ratio: f32, cx: &mut Context<Self>) {
        if self.status.duration_ms > 0 && !self.starting() {
            let target = (self.status.duration_ms as f32 * ratio) as u64;
            self.status.position_ms = target;
            self.status_at = std::time::Instant::now();
            self.audio.seek(target);
            cx.notify();
        }
    }

    pub(super) fn watch_audio(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(STATUS_POLL).await;
                let alive = this.update(cx, |this, cx| {
                    this.poll_tray(cx);
                    this.poll_taskbar(cx);
                    this.poll_media(cx);
                    // Also loads lyrics for the Discord status while the window is hidden.
                    this.lyrics_tick(cx);
                    this.sync_discord();
                    this.audio.tick();
                    let status = this.audio.status();
                    if this.now.as_ref().is_none_or(|now| now.loading) || status == this.status {
                        return;
                    }
                    this.polls = this.polls.wrapping_add(1);
                    if let Some(now) = this.now.as_mut()
                        && now.confirm_playback(this.status, status)
                        && let Some(item) = now.queue.get(now.index).cloned()
                    {
                        this.note_played(item, cx);
                    }
                    let moved_only = Status {
                        position_ms: this.status.position_ms,
                        ..status
                    } == this.status;
                    if moved_only
                        && (!this.hwnd.is_some_and(crate::native::visible)
                            || (!this.active && this.polls % BACKGROUND_POLLS != 0))
                    {
                        this.status = status;
                        this.status_at = std::time::Instant::now();
                        return;
                    }
                    this.status_at = std::time::Instant::now();
                    let finished = status.ended && !this.status.ended;
                    let failed = status.failed && !this.status.failed;
                    this.status = status;
                    if let Some(now) = this.now.as_mut()
                        && failed
                    {
                        now.failed = true;
                    }
                    if finished {
                        this.finished(cx);
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
    }
}

impl NowPlaying {
    fn begin_track(&mut self) {
        self.request += 1;
        self.autoplay = false;
        self.waiting = false;
        self.history_pending = true;
        if let Some(more) = &mut self.more {
            more.resume = false;
        }
    }
    fn confirm_playback(&mut self, old: Status, new: Status) -> bool {
        !self.loading
            && !self.failed
            && new.loaded
            && new.playing
            && !new.buffering
            && !new.failed
            && new.position_ms > old.position_ms
            && std::mem::take(&mut self.history_pending)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_tracks_keeps_page_request_but_cancels_autoplay() {
        let mut now = NowPlaying {
            queue_id: 7,
            request: 8,
            autoplay: true,
            waiting: true,
            more: Some(Continuation {
                user: 1,
                next: Some("cursor".into()),
                started: true,
                loading: true,
                resume: true,
            }),
            ..Default::default()
        };
        now.begin_track();
        assert_eq!(now.request, 9);
        assert_eq!(now.queue_id, 7);
        assert!(!now.waiting && !now.autoplay);
        let more = now.more.unwrap();
        assert!(more.loading && !more.resume);
        assert_eq!(more.next.as_deref(), Some("cursor"));
    }
    #[test]
    fn history_needs_playback_and_only_fires_once() {
        let mut now = NowPlaying::default();
        now.begin_track();
        let old = Status::default();
        let status = Status {
            loaded: true,
            playing: true,
            position_ms: 10,
            ..old
        };
        assert!(!now.confirm_playback(
            old,
            Status {
                failed: true,
                ..status
            }
        ));
        assert!(!now.confirm_playback(
            old,
            Status {
                buffering: true,
                ..status
            }
        ));
        assert!(!now.confirm_playback(status, status));
        assert!(now.confirm_playback(old, status));
        assert!(!now.confirm_playback(old, status));
    }
}
