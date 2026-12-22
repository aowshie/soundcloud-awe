use super::*;
use crate::api::Credentials;

/// A session whose renewed tokens are written back to the saved sign-in.
pub(super) fn saved_session(credentials: Option<Credentials>) -> Session {
    Session::new(credentials).with_persist(token::replace)
}

impl Root {
    pub(super) fn same_session(&self, origin: &Arc<Session>) -> bool {
        Arc::ptr_eq(&self.session, origin)
    }
    pub(super) fn signed_in_now(&self) -> bool {
        self.session.signed_in()
    }

    // At Windows logon the credential store can be unavailable on the first read.
    // Keep guest startup responsive and never replace a later account choice.
    #[cfg(target_os = "windows")]
    pub(super) fn retry_saved_session(&mut self, cx: &mut Context<Self>) {
        self.restore_on_sign_in = true;
        let origin = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = token::retry_restore(async |delay| {
                cx.background_executor().timer(Duration::from_secs(delay)).await;
                cx.background_executor().spawn(async { token::restore() }).await
            }).await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) || !this.restore_on_sign_in {
                    return;
                }
                match result {
                    Ok(Some(token)) => this.switch_session(Some(token), cx),
                    Ok(None) => {}
                    Err(()) => crate::native::warn(
                        "Windows could not read your saved sign-in. Click Sign in to try again.",
                        "Не удалось прочитать сохранённый вход в Windows. Нажмите «Войти», чтобы повторить попытку.",
                    ),
                }
            }).ok();
        }).detach();
    }

    pub(super) fn sign_in(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(control) = &self.sign_in_window {
            control.activate();
            return;
        }
        #[cfg(target_os = "windows")]
        if std::mem::take(&mut self.restore_on_sign_in)
            && let Some(token) = token::load()
        {
            self.switch_session(Some(token), cx);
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
            if let Some(credentials) = found.as_deref().and_then(Credentials::decode) {
                this.signed_in(credentials, cx);
            }
        });
    }

    pub(super) fn signed_in(&mut self, credentials: Credentials, cx: &mut Context<Self>) {
        self.pending_login = Some(credentials.clone());
        self.switch_session(Some(credentials), cx);
    }

    pub(super) fn sign_out(&mut self, cx: &mut Context<Self>) {
        self.pending_login = None;
        token::forget();
        account_cache::clear();
        self.switch_session(None, cx);
    }

    pub(super) fn switch_session(
        &mut self,
        credentials: Option<Credentials>,
        cx: &mut Context<Self>,
    ) {
        #[cfg(target_os = "windows")]
        {
            self.restore_on_sign_in = false;
        }
        if let Some(control) = self.sign_in_window.take() {
            control.close();
        }
        for (_, control) in self.action_windows.drain() {
            control.close();
        }
        self.session = Arc::new(saved_session(credentials));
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
        self.suggest = Default::default();
        self.selection = None;
        self.picture = Default::default();
        self.comment.track = None;
        self.comment.reply = None;
        self.comment.reply_at = None;
        self.comment.sending = false;
        for input in [
            &self.comment.input,
            &self.search_input,
            &self.likes_filter,
            &self.library_filter,
            &self.playlist_name,
        ] {
            input.update(cx, |input, cx| input.set_text("", cx));
        }
        self.likes_query.clear();
        self.library_query.clear();
        self.library = Default::default();
        self.library_view = Default::default();
        self.page = Page::Home;
        self.history.clear();
        self.forward.clear();
        self.feed_more = Default::default();
        self.queue_view.open = false;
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
