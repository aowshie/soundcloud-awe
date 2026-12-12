use super::*;
impl Root {
    pub(super) fn same_session(&self, origin: &Arc<Session>) -> bool {
        Arc::ptr_eq(&self.session, origin)
    }
    pub(super) fn signed_in_now(&self) -> bool {
        self.session.signed_in()
    }

    pub(super) fn sign_in(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(control) = &self.sign_in_window {
            control.activate();
            return;
        }
        let (control, events) = sign_in::open(window.bounds(), window.scale_factor());
        self.sign_in_window = Some(control);
        let origin = self.session.clone();
        Self::watch_web(events, cx, move |this, found, cx| {
            if !this.same_session(&origin) {
                return;
            }
            this.sign_in_window = None;
            if let Some(token) = found {
                this.signed_in(token, cx);
            }
        });
    }

    pub(super) fn signed_in(&mut self, token: String, cx: &mut Context<Self>) {
        token::save(&token);
        self.switch_session(Some(token), cx);
    }

    pub(super) fn sign_out(&mut self, cx: &mut Context<Self>) {
        token::forget();
        self.switch_session(None, cx);
    }

    pub(super) fn switch_session(&mut self, token: Option<String>, cx: &mut Context<Self>) {
        if let Some(control) = self.sign_in_window.take() {
            control.close();
        }
        for (_, control) in self.action_windows.drain() {
            control.close();
        }
        self.session = Arc::new(Session::new(token));
        self.audio.reset_session();
        self.now = None;
        self.status = Status::default();
        self.discord.set(None);
        self.scrub = None;
        self.wave_scrub = None;
        self.profile_menu = false;
        self.menu = None;
        self.entity_editor = None;
        self.last_failure = None;
        self.chat = Default::default();
        self.profile = Default::default();
        self.peek = Default::default();
        self.comment.track = None;
        self.comment.reply = None;
        self.comment.reply_at = None;
        self.comment.sending = false;
        for input in [
            &self.comment.input,
            &self.search_input,
            &self.likes_filter,
            &self.library_filter,
        ] {
            input.update(cx, |input, cx| input.set_text("", cx));
        }
        self.likes_query.clear();
        self.library_query.clear();
        self.library = Default::default();
        self.library_view = Default::default();
        self.page = Page::Home;
        self.history.clear();
        self.lazy.borrow_mut().clear();
        self.home_scroll.reset();
        self.feed_scroll.reset();
        self.detail_scroll.reset();
        self.fetched.clear();
        self.track_view = None;
        self.user_view = None;
        self.people_view = None;
        self.likes_view = None;
        self.people_counts = None;
        self.search_view = None;
        self.playlist_view = None;
        self.notifications.clear();
        self.notice_popup = false;
        self.notices_loading = false;
        self.pending_likes.clear();
        self.pending_actions.clear();
        self.playlist_writes.clear();
        self.own_playlists = None;
        self.own_loading = false;
        self.reposted.clear();
        self.reposted_sets.clear();
        self.liked_sets.clear();
        self.playlist_urns.borrow_mut().clear();
        self.sets.clear();
        self.prefetched.clear();
        self.prefetching.clear();
        self.requested.retain(|key| !key.starts_with("set:"));
        self.load(cx);
    }
}
