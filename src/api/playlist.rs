use super::*;
const LIMIT: usize = 500;

pub(super) fn ids(value: &serde_json::Value) -> Result<Vec<u64>, ApiError> {
    let list = value["tracks"].as_array().ok_or(ApiError::Format)?;
    if list.len() > LIMIT || value["track_count"].as_u64() != Some(list.len() as u64) {
        return Err(ApiError::Format);
    }
    let mut seen = HashSet::new();
    list.iter()
        .map(|entry| {
            entry["id"]
                .as_u64()
                .filter(|id| *id > 0 && seen.insert(*id))
                .ok_or(ApiError::Format)
        })
        .collect()
}

pub(super) fn append(mut tracks: Vec<u64>, adding: Vec<u64>) -> Result<Vec<u64>, ApiError> {
    let before = tracks.len();
    for id in adding {
        if !tracks.contains(&id) {
            tracks.push(id)
        }
    }
    if tracks.len() == before || tracks.len() > LIMIT {
        return Err(ApiError::Format);
    }
    Ok(tracks)
}

impl Session {
    pub fn own_playlists(&self, me: u64) -> Vec<OwnPlaylist> {
        let Ok(value) = self
            .get::<serde_json::Value>(&format!("/users/{me}/playlists_without_albums?limit=100"))
        else {
            return Vec::new();
        };
        value["collection"]
            .as_array()
            .map(|list| {
                list.iter()
                    .take(200)
                    .filter_map(|entry| {
                        Some(OwnPlaylist {
                            id: entry["id"].as_u64()?,
                            title: clean(entry["title"].as_str()?, 120),
                            count: entry["track_count"].as_u64().unwrap_or(0),
                            tracks: entry["tracks"]
                                .as_array()
                                .map(|list| {
                                    list.iter()
                                        .take(500)
                                        .filter_map(|track| track["id"].as_u64())
                                        .collect()
                                })
                                .unwrap_or_default(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn playlist_track_ids(&self, playlist: u64) -> Result<Vec<u64>, ApiError> {
        let value: serde_json::Value = self.get(&format!("/playlists/{playlist}"))?;
        ids(&value)
    }

    /// Creates a private playlist, empty or holding `source`: an item's id and track number.
    pub fn create_playlist_action(
        &self,
        title: &str,
        source: Option<(&str, Option<u64>)>,
    ) -> Result<Action, ApiError> {
        let tracks = match source {
            Some((id, track)) => append(Vec::new(), self.track_ids_of(id, track)?)?,
            None => Vec::new(),
        };
        let body = serde_json::json!({
            "playlist": { "title": title, "sharing": "private", "tracks": tracks }
        });
        self.action("POST", "/playlists", Some(body.to_string()))
    }

    fn track_ids_of(&self, source: &str, track: Option<u64>) -> Result<Vec<u64>, ApiError> {
        if let Some(track) = track {
            return Ok(vec![track]);
        }
        let detail = self.playlist(source, false)?;
        if detail.count != detail.tracks.len() as u64 {
            return Err(ApiError::Format);
        }
        detail
            .tracks
            .iter()
            .map(|item| item.track_id.ok_or(ApiError::Format))
            .collect()
    }

    pub fn add_to_playlist_action(
        &self,
        playlist: u64,
        source: &str,
        track: Option<u64>,
    ) -> Result<Action, ApiError> {
        let adding = self.track_ids_of(source, track)?;
        let tracks = append(self.playlist_track_ids(playlist)?, adding)?;
        self.playlist_tracks_action(playlist, &tracks)
    }

    pub fn remove_from_playlist_action(
        &self,
        playlist: u64,
        track: u64,
    ) -> Result<Action, ApiError> {
        let mut tracks = self.playlist_track_ids(playlist)?;
        let before = tracks.len();
        tracks.retain(|id| *id != track);
        if tracks.len() == before {
            return Err(ApiError::Format);
        }
        self.playlist_tracks_action(playlist, &tracks)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn refuse_partial_or_ambiguous_lists() {
        for tracks in [
            json!([{"id":1}]),
            json!([{"id":1},{}]),
            json!([{"id":1},{"id":1}]),
        ] {
            assert!(ids(&json!({"tracks":tracks,"track_count":2})).is_err())
        }
        assert_eq!(
            ids(&json!({"tracks":[{"id":3},{"id":1}],"track_count":2})).unwrap(),
            vec![3, 1]
        );
    }
    #[test]
    fn additions_are_all_or_nothing() {
        assert!(append((1..500).collect(), vec![500, 501]).is_err());
        assert_eq!(append(vec![3, 2], vec![2, 1, 4]).unwrap(), vec![3, 2, 1, 4]);
    }
}
