use super::*;
impl Session {
    pub fn track_likes(
        &self,
        user_id: u64,
        offset: Option<&str>,
    ) -> Result<(Vec<Item>, Option<String>), ApiError> {
        self.paged(&format!("/users/{user_id}/track_likes?limit=200"), offset)
    }

    pub fn feed_page(&self, offset: Option<&str>) -> Result<(Vec<Item>, Option<String>), ApiError> {
        self.paged("/stream?limit=40", offset)
    }

    fn paged(
        &self,
        path: &str,
        offset: Option<&str>,
    ) -> Result<(Vec<Item>, Option<String>), ApiError> {
        let mut path = format!("{path}&linked_partitioning=1");
        if let Some(offset) = offset.filter(|offset| valid_offset(offset)) {
            path.push_str("&offset=");
            path.push_str(offset);
        }
        let page: Page<Entry> = self.get(&path)?;
        let next = continuation(page.next_href.as_deref(), offset);
        let items: Vec<Item> = page
            .collection
            .into_iter()
            .filter_map(|entry| entry.track.or(entry.playlist).or(Some(entry.raw)))
            .filter_map(item)
            .collect();
        Ok((items, next))
    }

    pub fn user_tab_page(
        &self,
        user_id: u64,
        tab: Tab,
        offset: Option<&str>,
    ) -> Result<(Vec<Item>, Option<String>), ApiError> {
        let path = match tab {
            Tab::All => format!("/stream/users/{user_id}?limit=24"),
            Tab::Popular => format!("/users/{user_id}/toptracks?limit=24"),
            Tab::Tracks => format!("/users/{user_id}/tracks?limit=24"),
            Tab::Albums => format!("/users/{user_id}/albums?limit=24"),
            Tab::Playlists => format!("/users/{user_id}/playlists_without_albums?limit=24"),
            Tab::Reposts => format!("/stream/users/{user_id}/reposts?limit=24"),
            Tab::Likes => format!("/users/{user_id}/likes?limit=40"),
        };
        self.paged(&path, offset)
    }

    pub fn all_likes(&self, user_id: u64, cap: usize) -> Vec<Item> {
        let mut items = Vec::new();
        let mut offset: Option<String> = None;
        for _ in 0..12 {
            let Ok((page, next)) = self.paged(
                &format!("/users/{user_id}/likes?limit=200"),
                offset.as_deref(),
            ) else {
                break;
            };
            items.extend(page);
            match next {
                Some(next) if items.len() < cap => offset = Some(next),
                _ => break,
            }
        }
        items.truncate(cap);
        items
    }
}
