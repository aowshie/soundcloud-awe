use super::*;
impl Root {
    pub(super) fn open(&mut self, page: Page, cx: &mut Context<Self>) {
        self.dismiss_peek();
        self.close_menu(cx);
        if self.page == page {
            // Going to the page already under the lyrics just uncovers it.
            if std::mem::take(&mut self.lyrics_open) {
                cx.notify();
            }
            return;
        }
        self.forward.clear();
        self.remember();
        self.show(page, cx);
    }

    pub(super) fn back(&mut self, cx: &mut Context<Self>) {
        self.dismiss_peek();
        self.close_menu(cx);
        if let Some(page) = self.history.pop() {
            self.forward.push(self.page);
            self.show(page, cx);
        }
    }

    pub(super) fn go_forward(&mut self, cx: &mut Context<Self>) {
        self.dismiss_peek();
        self.close_menu(cx);
        if let Some(page) = self.forward.pop() {
            self.remember();
            self.show(page, cx);
        }
    }

    fn remember(&mut self) {
        self.history.push(self.page);
        if self.history.len() > HISTORY_MAX {
            self.history.remove(0);
        }
    }

    pub(super) fn show(&mut self, page: Page, cx: &mut Context<Self>) {
        // Any page change, a repeated search included, reveals the page under the lyrics.
        self.lyrics_open = false;
        self.playlist_draft = false;
        let sibling = match (self.page, page) {
            (Page::Library(_), Page::Library(_)) => true,
            (Page::People(from, a), Page::People(to, b)) => {
                a == b && from != People::Likers && to != People::Likers
            }
            _ => false,
        };
        self.page = page;
        if !sibling {
            self.fades.jump(PAGE, 0.);
            self.fades.glide(PAGE, 1., PAGE_FADE, 0.);
        }
        match page {
            Page::Track(id) if self.track_view.as_ref().is_none_or(|view| view.id != id) => {
                self.detail_scroll.reset();
                self.load_track(id, false, cx);
            }
            Page::User(id) if self.user_view.as_ref().is_none_or(|view| view.id != id) => {
                self.detail_scroll.reset();
                self.load_user(id, false, cx);
            }
            Page::Playlist(key)
                if self
                    .playlist_view
                    .as_ref()
                    .is_none_or(|view| view.key != key) =>
            {
                self.detail_scroll.reset();
                self.load_playlist(key, false, cx);
            }
            Page::People(kind, id)
                if self
                    .people_view
                    .as_ref()
                    .is_none_or(|view| view.kind != kind || view.id != id) =>
            {
                self.detail_scroll.reset();
                self.load_people(kind, id, false, cx);
            }
            Page::Track(_)
            | Page::User(_)
            | Page::Search
            | Page::Playlist(_)
            | Page::People(..) => self.detail_scroll.reset(),
            Page::Notifications => {
                self.detail_scroll.reset();
                self.load_notifications(cx);
            }
            Page::Messages(other) => {
                self.detail_scroll.reset();
                self.enter_messages(other, cx);
            }
            Page::Library(_) => {
                self.detail_scroll.reset();
                if self
                    .library_view
                    .loaded
                    .is_none_or(|at| at.elapsed() > STALE)
                {
                    self.load_library_view(cx);
                }
                let stale = self
                    .likes_view
                    .as_ref()
                    .is_none_or(|view| view.failed || view.known != self.library.liked.len());
                if stale {
                    self.load_likes(false, cx);
                }
            }
            _ => {}
        }
        if self
            .fetched
            .get(&page)
            .is_none_or(|at| at.elapsed() > STALE)
        {
            self.reload(page, cx);
        }
        cx.notify();
    }
}
