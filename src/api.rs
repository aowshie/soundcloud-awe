use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::http;
pub mod auth;
mod messages;
mod pagination;
mod playlist;

const SITE: &str = "https://soundcloud.com";
const API: &str = "https://api-v2.soundcloud.com";
const LIBRARY_PAGES: usize = 5;
const GRAPH: &str = "https://graph.soundcloud.com/graphql";
const ASSETS: &str = "https://a-v2.sndcdn.com/assets/";
const FOLLOWING_PAGES: usize = 25;
const PAGE_LIMIT: u64 = 2 * 1024 * 1024;
const SCRIPT_LIMIT: u64 = 8 * 1024 * 1024;
const MEDIA_LIMIT: u64 = 16 * 1024 * 1024;
const MEDIA_STALL: std::time::Duration = std::time::Duration::from_secs(6);
const WAVE_LIMIT: u64 = 512 * 1024;
const WAVE_POINTS: usize = 480;
const COOKIE_MAX: usize = 512;

pub use auth::Credentials;

type Persist = Box<dyn Fn(&Credentials, &Credentials) + Send + Sync>;

pub struct Session {
    credentials: Mutex<Option<Credentials>>,
    /// Held while renewing, so a single-use refresh token is spent once.
    renewal: Mutex<auth::Backoff>,
    account_key: Option<String>,
    persist: Option<Persist>,
    client_id: Mutex<Option<String>>,
}

#[derive(serde::Serialize)]
pub struct Action {
    pub method: &'static str,
    pub url: String,
    pub body: Option<String>,
    pub token: String,
    pub graph: bool,
    pub form: bool,
}

fn form_encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[derive(Debug)]
pub enum ApiError {
    Unauthorized,
    Network,
    Status(u16),
    Format,
    Protected,
    NoClientId,
}

#[derive(Clone, Default, serde::Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub track_id: Option<u64>,
    pub title: String,
    pub subtitle: String,
    pub artwork: Option<String>,
    pub duration_ms: u64,
    pub waveform: Option<String>,
    pub permalink: Option<String>,
    pub plays: Option<u64>,
    pub likes: Option<u64>,
    pub reposts: Option<u64>,
    pub comments: Option<u64>,
    pub user_id: Option<u64>,
    pub created: String,
    pub genre: String,
    /// A private playlist or track, shown with a lock.
    #[serde(default)]
    pub private: bool,
}

#[derive(Clone)]
pub struct Conversation {
    pub other: u64,
    pub name: String,
    pub avatar: Option<String>,
    pub last: String,
    pub sent_at: String,
    pub mine: bool,
    pub read: bool,
}

#[derive(Clone)]
pub struct Message {
    pub mine: bool,
    pub content: String,
    pub sent_at: String,
}

#[derive(Clone)]
pub struct OwnPlaylist {
    pub id: u64,
    pub title: String,
    pub count: u64,
    pub tracks: Vec<u64>,
}

pub fn playlist_number(urn: &str) -> Option<u64> {
    urn.strip_prefix("soundcloud:playlists:")
        .and_then(|id| id.parse::<u64>().ok())
}

#[derive(Clone)]
pub struct TrackDetail {
    pub item: Item,
    pub description: String,
    pub created: String,
    pub reposts: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum CommentSort {
    #[default]
    Newest,
    Oldest,
    Timestamp,
}

#[derive(Clone)]
pub struct CommentEntry {
    pub id: u64,
    pub reply: bool,
    pub permalink: String,
    pub created: String,
    pub user_id: Option<u64>,
    pub user: String,
    pub avatar: Option<String>,
    pub body: String,
    pub at_ms: u64,
}

#[derive(Clone, serde::Serialize, Deserialize)]
pub struct Profile {
    pub id: u64,
    pub name: String,
    pub avatar: Option<String>,
    pub followers: Option<u64>,
    pub followings: Option<u64>,
    pub tracks: Option<u64>,
    pub likes: Option<u64>,
    pub description: String,
    pub city: String,
    pub banner: Option<String>,
    pub permalink: String,
    pub first_name: String,
    pub last_name: String,
    pub country: String,
}

#[derive(Clone, serde::Serialize, Deserialize)]
pub enum Recent {
    Item(Item),
    User(Profile),
}

#[derive(Clone, Default, serde::Serialize, Deserialize)]
pub struct Collection {
    pub created: HashSet<String>,
    pub playlists: Vec<Item>,
    pub albums: Vec<Item>,
    pub stations: Vec<Item>,
}

#[derive(Clone, Default, serde::Serialize)]
pub struct ProfileEdit {
    pub username: String,
    pub permalink: String,
    pub first_name: String,
    pub last_name: String,
    pub city: String,
    pub country_code: String,
    pub description: String,
}

#[derive(Clone)]
pub struct Link {
    pub title: String,
    pub url: String,
}

#[derive(Deserialize)]
struct RawPresign {
    url: String,
    fields: std::collections::BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct RawLink {
    title: Option<String>,
    url: Option<String>,
    network: Option<String>,
}

#[derive(Deserialize)]
struct Entry {
    #[serde(flatten)]
    raw: RawItem,
    track: Option<RawItem>,
    playlist: Option<RawItem>,
}

#[derive(Clone)]
pub struct UserComment {
    pub track_id: Option<u64>,
    pub track: String,
    pub body: String,
    pub created: String,
}

pub struct PlaylistDetail {
    pub item: Item,
    pub description: String,
    pub tracks: Vec<Item>,
    pub count: u64,
    pub duration_ms: u64,
    pub featured: Vec<Profile>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    Follow,
    Like,
    Repost,
    Comment,
    Mention,
}

impl Notice {
    pub const ALL: [Notice; 5] = [
        Notice::Follow,
        Notice::Like,
        Notice::Repost,
        Notice::Comment,
        Notice::Mention,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Notice::Follow => crate::i18n::tr("Follows"),
            Notice::Like => crate::i18n::tr("Likes"),
            Notice::Repost => crate::i18n::tr("Reposts"),
            Notice::Comment => crate::i18n::tr("Comments"),
            Notice::Mention => crate::i18n::tr("Mentions"),
        }
    }
}

#[derive(Clone)]
pub struct Notification {
    pub kind: Notice,
    pub user: Profile,
    pub item: Option<Item>,
    pub body: String,
    pub created: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchKind {
    Tracks,
    People,
    Albums,
    Playlists,
}
#[derive(Default)]
pub struct Found {
    pub people: Vec<Profile>,
    pub tracks: Vec<Item>,
    pub albums: Vec<Item>,
    pub playlists: Vec<Item>,
    pub totals: [Option<u64>; 4],
    pub next: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tab {
    All,
    Popular,
    Tracks,
    Albums,
    Playlists,
    Reposts,
    Likes,
}

impl Tab {
    pub const SHOWN: [Tab; 7] = [
        Tab::All,
        Tab::Popular,
        Tab::Tracks,
        Tab::Albums,
        Tab::Playlists,
        Tab::Reposts,
        Tab::Likes,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::All => crate::i18n::tr("All"),
            Tab::Popular => crate::i18n::tr("Popular tracks"),
            Tab::Tracks => crate::i18n::tr("Tracks"),
            Tab::Albums => crate::i18n::tr("Albums"),
            Tab::Playlists => crate::i18n::tr("Playlists"),
            Tab::Reposts => crate::i18n::tr("Reposts"),
            Tab::Likes => crate::i18n::tr("Likes"),
        }
    }
}

#[derive(Clone, serde::Serialize, Deserialize)]
pub struct Shelf {
    pub id: String,
    pub title: String,
    pub items: Vec<Item>,
}

#[derive(Clone, Default, serde::Serialize, Deserialize)]
pub struct Library {
    pub account: Option<Profile>,
    pub followings: HashSet<u64>,
    pub suggested: Vec<Profile>,
    pub avatar: Option<String>,
    pub shelves: Vec<Shelf>,
    pub feed: Vec<Item>,
    pub user_id: Option<u64>,
    pub liked: HashSet<u64>,
    /// Where the feed continues.
    #[serde(skip)]
    pub feed_next: Option<String>,
}

#[derive(Deserialize)]
struct RawUser {
    id: Option<u64>,
    #[serde(default)]
    permalink: Option<String>,
    username: Option<String>,
    avatar_url: Option<String>,
}

#[derive(Deserialize)]
struct RawItem {
    kind: Option<String>,
    urn: Option<String>,
    id: Option<serde_json::Value>,
    title: Option<String>,
    short_title: Option<String>,
    short_description: Option<String>,
    artwork_url: Option<String>,
    calculated_artwork_url: Option<String>,
    duration: Option<u64>,
    user: Option<RawUser>,
    waveform_url: Option<String>,
    permalink_url: Option<String>,
    playback_count: Option<u64>,
    likes_count: Option<u64>,
    comment_count: Option<u64>,
    description: Option<String>,
    created_at: Option<String>,
    reposts_count: Option<u64>,
    genre: Option<String>,
    publisher_metadata: Option<RawPublisher>,
    sharing: Option<String>,
    /// A playlist's tracks; the first few come in full, the rest as bare ids.
    tracks: Option<Vec<RawCoverTrack>>,
}

#[derive(Deserialize)]
struct RawCoverTrack {
    title: Option<String>,
    artwork_url: Option<String>,
    user: Option<RawUser>,
}

impl RawItem {
    /// A playlist without its own artwork shows its first track's, as SoundCloud does:
    /// the track's artwork, or else its uploader's avatar. `None` means the tracks are unknown.
    fn first_track_cover(&self) -> Option<Option<&str>> {
        let first = self.tracks.as_ref()?.first();
        let Some(first) = first else {
            return Some(None);
        };
        first.title.as_ref()?;
        Some(
            first.artwork_url.as_deref().or(first
                .user
                .as_ref()
                .and_then(|user| user.avatar_url.as_deref())),
        )
    }

    fn needs_cover(&self) -> bool {
        // Library entries may come without a kind; system playlists always have artwork.
        !matches!(self.kind.as_deref(), Some("track" | "system-playlist"))
            && self.artwork_url.is_none()
            && self.calculated_artwork_url.is_none()
            && self.first_track_cover().is_none()
    }
}

/// First-track covers found for playlists, by id, with their sharing, so reopening the library
/// does not look them up again.
#[allow(clippy::type_complexity)]
static COVERS: std::sync::Mutex<Option<HashMap<u64, (Option<String>, Option<String>)>>> =
    std::sync::Mutex::new(None);
const COVERS_MAX: usize = 512;

impl RawItem {
    fn take_cover(&mut self, (cover, sharing): (Option<String>, Option<String>)) {
        self.calculated_artwork_url = cover;
        self.sharing = self.sharing.take().or(sharing);
    }
}

#[derive(Deserialize)]
struct RawPublisher {
    artist: Option<String>,
}

#[derive(Deserialize)]
struct RawComment {
    id: Option<u64>,
    created_at: Option<String>,
    body: Option<String>,
    timestamp: Option<u64>,
    user: Option<RawUser>,
}

#[derive(Deserialize)]
struct RawCompletion {
    query: Option<String>,
    output: Option<String>,
}

#[derive(Deserialize)]
struct RawProfile {
    id: Option<u64>,
    username: Option<String>,
    avatar_url: Option<String>,
    followers_count: Option<u64>,
    followings_count: Option<u64>,
    track_count: Option<u64>,
    description: Option<String>,
    city: Option<String>,
    public_favorites_count: Option<u64>,
    likes_count: Option<u64>,
    permalink: Option<String>,
    first_name: Option<String>,
    last_name: Option<String>,
    country_code: Option<String>,
    visuals: Option<RawVisuals>,
}

#[derive(Deserialize)]
struct RawVisuals {
    visuals: Option<Vec<RawVisual>>,
}

#[derive(Deserialize)]
struct RawVisual {
    visual_url: Option<String>,
}

#[derive(Deserialize)]
struct RawContext {
    user: Option<RawProfile>,
    playlist: Option<RawItem>,
    system_playlist: Option<RawItem>,
}

#[derive(Deserialize)]
struct RawLibraryEntry {
    #[serde(rename = "type")]
    kind: Option<String>,
    playlist: Option<RawItem>,
    system_playlist: Option<RawItem>,
}

#[derive(Deserialize)]
struct RawActivity {
    #[serde(rename = "type")]
    kind: Option<String>,
    created_at: Option<String>,
    user: Option<RawProfile>,
    track: Option<RawItem>,
    playlist: Option<RawItem>,
    comment: Option<RawActivityComment>,
}

#[derive(Deserialize)]
struct RawActivityComment {
    body: Option<String>,
    track: Option<RawItem>,
}

#[derive(Deserialize)]
struct RawSuggestion {
    user: Option<RawProfile>,
}

#[derive(Deserialize)]
struct RawPlaylist {
    #[serde(flatten)]
    base: RawItem,
    tracks: Option<Vec<RawItem>>,
    track_count: Option<u64>,
}

#[derive(Deserialize)]
struct RawUserComment {
    body: Option<String>,
    created_at: Option<String>,
    track: Option<RawCommentTrack>,
}

#[derive(Deserialize)]
struct RawCommentTrack {
    id: Option<u64>,
    title: Option<String>,
}

#[derive(Deserialize)]
struct Page<T> {
    collection: Vec<T>,
    #[serde(default)]
    total_results: Option<u64>,
    #[serde(default)]
    next_href: Option<String>,
}

#[derive(Deserialize)]
struct Selection {
    urn: Option<String>,
    title: Option<String>,
    items: Option<Page<RawItem>>,
}

#[derive(Clone)]
pub struct Hls {
    /// fMP4 init segment for AAC streams; MP3 streams have none.
    pub init: Option<String>,
    pub segments: Vec<Segment>,
    pub duration_ms: u64,
}

#[derive(Clone)]
pub struct Segment {
    pub url: String,
    pub start_ms: u64,
}

#[derive(Deserialize)]
struct RawMediaTrack {
    track_authorization: Option<String>,
    media: Option<RawMedia>,
}

#[derive(Deserialize)]
struct RawMedia {
    transcodings: Vec<RawTranscoding>,
}

#[derive(Deserialize)]
struct RawTranscoding {
    url: String,
    preset: Option<String>,
    snipped: Option<bool>,
    format: RawFormat,
}

#[derive(Deserialize)]
struct RawFormat {
    protocol: String,
    mime_type: String,
}

#[derive(Deserialize)]
struct StreamLocation {
    url: String,
}

#[derive(Deserialize)]
struct Wrapped {
    track: Option<RawItem>,
    playlist: Option<RawItem>,
}

impl Session {
    pub fn new(credentials: Option<Credentials>) -> Self {
        Self {
            account_key: credentials.as_ref().map(Credentials::account_key),
            credentials: Mutex::new(credentials),
            renewal: Mutex::default(),
            persist: None,
            client_id: Mutex::new(None),
        }
    }

    /// Called with the old and new credentials after each renewal, before they are used.
    pub fn with_persist(
        mut self,
        persist: impl Fn(&Credentials, &Credentials) + Send + Sync + 'static,
    ) -> Self {
        self.persist = Some(Box::new(persist));
        self
    }

    pub fn signed_in(&self) -> bool {
        self.credentials().is_some()
    }

    pub fn credentials(&self) -> Option<Credentials> {
        self.credentials.lock().ok()?.clone()
    }

    /// A session that cannot store renewed tokens must not spend the single-use refresh token.
    fn can_renew(&self) -> bool {
        self.persist.is_some() && self.credentials().is_some_and(|c| c.refresh.is_some())
    }

    /// The access token, renewed first when it is about to expire.
    fn token(&self) -> Option<String> {
        let credentials = self.credentials()?;
        if credentials.stale(auth::now())
            && self.can_renew()
            && let Ok(token) = self.renew(&credentials.access)
        {
            return Some(token);
        }
        Some(credentials.access)
    }

    fn access(&self) -> Result<String, ApiError> {
        self.token().ok_or(ApiError::Unauthorized)
    }

    /// Replaces `stale` with a renewed access token. `Unauthorized` means sign in again.
    fn renew(&self, stale: &str) -> Result<String, ApiError> {
        let mut backoff = self.renewal.lock().map_err(|_| ApiError::Network)?;
        let credentials = self.credentials().ok_or(ApiError::Unauthorized)?;
        if credentials.access != stale {
            return Ok(credentials.access);
        }
        if !self.can_renew() {
            return Err(ApiError::Unauthorized);
        }
        let now = auth::now();
        if backoff.waiting(now) {
            return Err(ApiError::Network);
        }
        match auth::renew(&credentials, || self.client_id(None).unwrap_or_default()) {
            Ok(renewed) => {
                if let Some(persist) = &self.persist {
                    persist(&credentials, &renewed);
                }
                let token = renewed.access.clone();
                if let Ok(mut current) = self.credentials.lock() {
                    *current = Some(renewed);
                }
                backoff.reset();
                Ok(token)
            }
            Err(auth::Failure::Rejected) => {
                if let Ok(mut current) = self.credentials.lock()
                    && let Some(current) = current.as_mut()
                {
                    current.refresh = None;
                }
                Err(ApiError::Unauthorized)
            }
            Err(auth::Failure::Transient(hint)) => {
                backoff.fail(now, hint);
                Err(ApiError::Network)
            }
        }
    }

    /// Runs `call` with the access token, renewing it once if the server rejects it.
    fn authed<T>(&self, call: impl Fn(&str) -> Result<T, ApiError>) -> Result<T, ApiError> {
        let token = self.access()?;
        match call(&token) {
            Err(ApiError::Status(401)) if self.can_renew() => call(&self.renew(&token)?),
            result => result,
        }
    }

    pub fn cache_mac(&self) -> Option<hmac::Hmac<sha2::Sha256>> {
        use hmac::Mac;
        let mut mac =
            hmac::Hmac::<sha2::Sha256>::new_from_slice(self.account_key.as_ref()?.as_bytes())
                .ok()?;
        mac.update(b"soundcloud-library-v1");
        Some(mac)
    }

    pub fn library(&self, old: &Library) -> Result<Library, ApiError> {
        let mut library = self.home()?;
        library.shelves = self.selections();
        self.complete_library(&mut library, old);
        Ok(library)
    }
    pub fn home(&self) -> Result<Library, ApiError> {
        let account = self.signed_in().then(|| self.me()).transpose()?;
        Ok(Library {
            avatar: account.as_ref().and_then(|p| p.avatar.clone()),
            user_id: account.as_ref().map(|p| p.id),
            account,
            ..Library::default()
        })
    }
    /// Fills in the rest of the library. A part that fails to load keeps what `old` had, so one
    /// bad request does not wipe the likes or the feed.
    pub fn complete_library(&self, library: &mut Library, old: &Library) {
        if let Some(id) = library.user_id {
            let blank = Library::default();
            let old = if old.user_id == Some(id) { old } else { &blank };
            let kept = |id: &str| {
                old.shelves
                    .iter()
                    .find(|shelf| shelf.id == id)
                    .map(|shelf| shelf.items.clone())
                    .unwrap_or_default()
            };
            std::thread::scope(|scope| {
                let feed = scope.spawn(|| self.feed_page(None).ok());
                let liked = scope.spawn(|| self.liked_ids().ok());
                let recent = scope.spawn(|| self.try_wrapped("/me/play-history/tracks?limit=24"));
                let followings = scope.spawn(|| self.following_ids(id).ok());
                let at = usize::from(
                    library
                        .shelves
                        .first()
                        .is_some_and(|shelf| shelf.id.contains("personalized-tracks")),
                );
                library.shelves.insert(
                    at,
                    shelf(
                        "recent",
                        "Recently played",
                        recent
                            .join()
                            .ok()
                            .flatten()
                            .unwrap_or_else(|| kept("recent")),
                    ),
                );
                library.shelves.push(shelf(
                    "likes",
                    "Your likes",
                    self.try_wrapped(&format!("/users/{id}/track_likes?limit=24"))
                        .unwrap_or_else(|| kept("likes")),
                ));
                (library.feed, library.feed_next) = feed
                    .join()
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| (old.feed.clone(), old.feed_next.clone()));
                library.liked = liked
                    .join()
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| old.liked.clone());
                library.followings = followings
                    .join()
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| old.followings.clone());
                library.suggested = self.suggested(0);
            });
        }
        library.shelves.retain(|shelf| !shelf.items.is_empty());
    }

    /// Everyone the user follows, so the Follow buttons are right past the first page too.
    fn following_ids(&self, user_id: u64) -> Result<HashSet<u64>, ApiError> {
        let mut found = HashSet::new();
        let mut offset: Option<String> = None;
        for _ in 0..FOLLOWING_PAGES {
            let mut path = format!("/users/{user_id}/followings?limit=200&linked_partitioning=1");
            if let Some(offset) = &offset {
                path.push_str("&offset=");
                path.push_str(offset);
            }
            let page: Page<RawProfile> = self.get(&path)?;
            let before = found.len();
            found.extend(page.collection.into_iter().filter_map(|raw| raw.id));
            offset = continuation(page.next_href.as_deref(), offset.as_deref());
            if offset.is_none() || found.len() == before {
                break;
            }
        }
        Ok(found)
    }

    pub fn liked_ids(&self) -> Result<HashSet<u64>, ApiError> {
        self.get::<Page<u64>>("/me/track_likes/ids?limit=5000")
            .map(|page| page.collection.into_iter().collect())
    }

    pub fn stream(&self, track_id: u64) -> Result<Hls, ApiError> {
        let track: RawMediaTrack = self.get(&format!("/tracks/{track_id}"))?;
        let authorization = track
            .track_authorization
            .filter(|value| value.len() <= 4096 && value.bytes().all(|b| b.is_ascii_graphic()))
            .ok_or(ApiError::Format)?;
        let transcodings = track.media.ok_or(ApiError::Format)?.transcodings;
        let protected = transcodings
            .iter()
            .any(|t| t.format.protocol.ends_with("encrypted-hls"));
        let transcoding = pick_transcoding(transcodings).ok_or(if protected {
            ApiError::Protected
        } else {
            ApiError::Format
        })?;
        let path = transcoding
            .url
            .strip_prefix(API)
            .filter(|path| path.starts_with("/media/") && path.len() < 512)
            .ok_or(ApiError::Format)?;
        let location: StreamLocation = self.get(&format!(
            "{path}?track_authorization={}",
            encode(&authorization)
        ))?;
        if !allowed_media_host(&location.url) {
            return Err(ApiError::Format);
        }
        let playlist = fetch_text(&location.url, PAGE_LIMIT)?;
        parse_playlist(&playlist).ok_or(ApiError::Format)
    }

    pub fn track(&self, track_id: u64) -> Result<TrackDetail, ApiError> {
        let mut raw: RawItem = self.get(&format!("/tracks/{track_id}"))?;
        let description = clean_block(raw.description.take().unwrap_or_default(), 4000);
        let created = raw
            .created_at
            .take()
            .map(|date| clean(&date, 32))
            .unwrap_or_default();
        let reposts = raw.reposts_count;
        let item = item(raw).ok_or(ApiError::Format)?;
        Ok(TrackDetail {
            item,
            description,
            created,
            reposts,
        })
    }

    pub fn comments(&self, track_id: u64, sort: CommentSort) -> Vec<CommentEntry> {
        self.comment_page(track_id, sort, 50)
    }

    pub fn timed_comments(&self, track_id: u64) -> Vec<CommentEntry> {
        let mut comments = self.comment_page(track_id, CommentSort::Timestamp, 200);
        comments.retain(|comment| !comment.reply);
        comments
    }

    fn comment_page(&self, track_id: u64, sort: CommentSort, limit: u32) -> Vec<CommentEntry> {
        let sort = match sort {
            CommentSort::Newest => "newest",
            CommentSort::Oldest => "oldest",
            CommentSort::Timestamp => "track-timestamp",
        };
        let mut previous: Option<u64> = None;
        self.get::<Page<RawComment>>(&format!(
            "/tracks/{track_id}/comments?threaded=1&filter_replies=false&limit={limit}&sort={sort}"
        ))
        .map(|page| {
            page.collection
                .into_iter()
                .filter_map(|raw| {
                    let user = raw.user?;
                    let at_ms = raw.timestamp.unwrap_or(0);
                    let reply = previous == Some(at_ms);
                    previous = Some(at_ms);
                    Some(CommentEntry {
                        id: raw.id?,
                        reply,
                        permalink: clean(user.permalink.as_deref().unwrap_or_default(), 80)
                            .chars()
                            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                            .collect(),
                        created: clean(raw.created_at.as_deref().unwrap_or_default(), 32),
                        user_id: user.id,
                        user: clean(user.username.as_deref().unwrap_or_default(), 80),
                        avatar: user.avatar_url.as_deref().and_then(artwork_url),
                        body: clean_block(raw.body?, 2000),
                        at_ms,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
    }

    pub fn comment_likes(&self, track_id: u64, comments: &[u64]) -> HashMap<u64, (u64, bool)> {
        if !self.signed_in() || comments.is_empty() {
            return HashMap::new();
        }
        let query = "query UserInteractions($parentUrn: String!, $interactionTypeUrn: String!, $targetUrns: [String!]!) { user: userInteractions(parentUrn: $parentUrn, interactionTypeUrn: $interactionTypeUrn, targetUrns: $targetUrns) { interactionCounts { count interactionTypeValueUrn } targetUrn userInteraction } }";
        let mut likes = HashMap::new();
        for chunk in comments.chunks(100).take(4) {
            likes.extend(self.comment_like_chunk(track_id, chunk, query));
        }
        likes
    }

    fn comment_like_chunk(
        &self,
        track_id: u64,
        comments: &[u64],
        query: &str,
    ) -> HashMap<u64, (u64, bool)> {
        let urns: Vec<String> = comments
            .iter()
            .map(|id| format!("soundcloud:comments:{id}"))
            .collect();
        let body = serde_json::json!({
            "operationName": "UserInteractions",
            "query": query,
            "variables": {
                "parentUrn": format!("soundcloud:tracks:{track_id}"),
                "interactionTypeUrn": "sc:interactiontype:reaction",
                "targetUrns": urns,
            }
        });
        let Ok(value) = self.graphql(&body) else {
            return HashMap::new();
        };
        let mut likes = HashMap::new();
        for entry in value["data"]["user"].as_array().into_iter().flatten() {
            let Some(id) = entry["targetUrn"]
                .as_str()
                .and_then(|urn| urn.strip_prefix("soundcloud:comments:"))
                .and_then(|id| id.parse::<u64>().ok())
            else {
                continue;
            };
            let count = entry["interactionCounts"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|count| count["interactionTypeValueUrn"] == "sc:interactiontypevalue:like")
                .and_then(|count| count["count"].as_u64())
                .unwrap_or(0);
            let liked = entry["userInteraction"] == "sc:interactiontypevalue:like";
            likes.insert(id, (count, liked));
        }
        likes
    }

    pub fn comment_like_action(
        &self,
        track_id: u64,
        comment_id: u64,
        liked: bool,
    ) -> Result<Action, ApiError> {
        let (name, query) = if liked {
            (
                "UpsertInteraction",
                "mutation UpsertInteraction($input: InteractionInput!) { upsertInteraction(input: $input) { targetUrn } }",
            )
        } else {
            (
                "RemoveInteraction",
                "mutation RemoveInteraction($input: InteractionInput!) { removeInteraction(input: $input) }",
            )
        };
        let body = serde_json::json!({
            "operationName": name,
            "query": query,
            "variables": { "input": {
                "parentUrn": format!("soundcloud:tracks:{track_id}"),
                "interactionTypeUrn": "sc:interactiontype:reaction",
                "interactionTypeValueUrn": "sc:interactiontypevalue:like",
                "targetUrn": format!("soundcloud:comments:{comment_id}"),
            }}
        });
        Ok(Action {
            method: "POST",
            url: GRAPH.to_owned(),
            body: Some(body.to_string()),
            token: self.access()?,
            graph: true,
            form: false,
        })
    }

    fn protected<B>(
        &self,
        request: ureq::RequestBuilder<B>,
        token: &str,
    ) -> ureq::RequestBuilder<B> {
        request
            .config()
            .http_status_as_error(false)
            .build()
            .header("Accept", "application/json")
            .header("Origin", SITE)
            .header("Referer", "https://soundcloud.com/")
            .header("Authorization", format!("OAuth {token}"))
    }

    fn graphql(&self, body: &serde_json::Value) -> Result<serde_json::Value, ApiError> {
        self.authed(|token| self.graphql_with(token, body))
    }

    fn graphql_with(
        &self,
        token: &str,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value, ApiError> {
        let request = self
            .protected(http::agent().post(GRAPH), token)
            .header("Content-Type", "application/json")
            .header("Apollographql-Client-Name", "v2");
        let mut response = request.send(body.to_string()).map_err(http::error)?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(ApiError::Status(status));
        }
        let value: serde_json::Value = response
            .body_mut()
            .with_config()
            .limit(http::JSON_LIMIT)
            .read_json()
            .map_err(|_| ApiError::Format)?;
        if value["errors"]
            .as_array()
            .is_some_and(|errors| !errors.is_empty())
        {
            return Err(ApiError::Format);
        }
        Ok(value)
    }

    pub fn links(&self, user_id: u64) -> Vec<Link> {
        self.get::<Vec<RawLink>>(&format!("/users/soundcloud:users:{user_id}/web-profiles"))
            .map(|links| links.into_iter().filter_map(link).take(12).collect())
            .unwrap_or_default()
    }

    pub fn related(&self, track_id: u64) -> Vec<Item> {
        self.items(&format!("/tracks/{track_id}/related?limit=10"))
    }

    pub fn profile(&self, user_id: u64) -> Result<Profile, ApiError> {
        let raw: RawProfile = self.get(&format!("/users/{user_id}"))?;
        profile(raw).ok_or(ApiError::Format)
    }

    pub fn user_tab(&self, user_id: u64, tab: Tab) -> Vec<Item> {
        self.user_tab_page(user_id, tab, None).unwrap_or_default().0
    }

    pub fn followings(&self, user_id: u64, limit: usize) -> Vec<Profile> {
        self.library_followings(user_id, limit).unwrap_or_default()
    }

    pub fn library_followings(&self, user_id: u64, limit: usize) -> Option<Vec<Profile>> {
        self.get::<Page<RawProfile>>(&format!("/users/{user_id}/followings?limit={limit}"))
            .map(|page| page.collection.into_iter().filter_map(profile).collect())
            .ok()
    }

    pub fn notifications(&self, limit: usize) -> Vec<Notification> {
        if !self.signed_in() {
            return Vec::new();
        }
        self.get::<Page<RawActivity>>(&format!("/activities?limit={}", limit.min(100)))
            .map(|page| {
                page.collection
                    .into_iter()
                    .filter_map(notification)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn user_comments(&self, user_id: u64, limit: usize) -> Vec<UserComment> {
        self.get::<Page<RawUserComment>>(&format!("/users/{user_id}/comments?limit={limit}"))
            .map(|page| {
                page.collection
                    .into_iter()
                    .filter_map(|raw| {
                        let track = raw.track?;
                        Some(UserComment {
                            track_id: track.id,
                            track: clean(track.title.as_deref().unwrap_or_default(), 200),
                            body: clean(&raw.body?, 1000),
                            created: clean(raw.created_at.as_deref().unwrap_or_default(), 32),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// SoundCloud's completions for a search being typed.
    pub fn search_suggestions(&self, text: &str) -> Result<Vec<String>, ApiError> {
        let text = encode(text);
        let page =
            self.get::<Page<RawCompletion>>(&format!("/search/queries?q={text}&limit=10"))?;
        Ok(page
            .collection
            .into_iter()
            .filter_map(|raw| raw.query.or(raw.output))
            .map(|query| clean(&query, 100))
            .filter(|query| !query.trim().is_empty())
            .collect())
    }

    /// The people the user follows, in short, for finding them by name.
    pub fn shortcuts(&self) -> Result<Vec<Profile>, ApiError> {
        self.get::<Page<RawProfile>>("/me/shortcuts/followings")
            .map(|page| page.collection.into_iter().filter_map(profile).collect())
    }

    pub fn search_section(
        &self,
        query: &str,
        kind: SearchKind,
        offset: Option<&str>,
    ) -> Result<Found, ApiError> {
        let mut query = format!("{}&linked_partitioning=1", encode(query));
        if let Some(offset) = offset.filter(|offset| valid_offset(offset)) {
            query.push_str("&offset=");
            query.push_str(offset);
        }
        let mut out = Found::default();
        let (path, index, dest) = match kind {
            SearchKind::People => {
                let page =
                    self.get::<Page<RawProfile>>(&format!("/search/users?q={query}&limit=24"))?;
                out.next = continuation(page.next_href.as_deref(), offset);
                out.people = page.collection.into_iter().filter_map(profile).collect();
                out.totals[0] = page.total_results.or(Some(out.people.len() as u64));
                return Ok(out);
            }
            SearchKind::Tracks => ("tracks", 1, &mut out.tracks),
            SearchKind::Albums => ("albums", 2, &mut out.albums),
            SearchKind::Playlists => ("playlists_without_albums", 3, &mut out.playlists),
        };
        let page = self.get::<Page<RawItem>>(&format!("/search/{path}?q={query}&limit=24"))?;
        out.next = continuation(page.next_href.as_deref(), offset);
        *dest = page.collection.into_iter().filter_map(item).collect();
        out.totals[index] = page.total_results.or(Some(dest.len() as u64));
        Ok(out)
    }
    fn items(&self, path: &str) -> Vec<Item> {
        self.get::<Page<RawItem>>(path)
            .map(|page| page.collection.into_iter().filter_map(item).collect())
            .unwrap_or_default()
    }

    pub fn prefetch(&self, track_id: u64) -> Result<(Hls, Vec<Vec<u8>>), ApiError> {
        let hls = self.stream(track_id)?;
        let mut head = Vec::with_capacity(2);
        let urls = hls.init.iter().chain(hls.segments.first().map(|s| &s.url));
        for url in urls {
            match fetch_media(url) {
                Ok(data) => head.push(data),
                Err(_) => break,
            }
        }
        Ok((hls, head))
    }

    pub fn likers(&self, track_id: u64, limit: usize) -> Vec<Profile> {
        self.people(&format!("/tracks/{track_id}/likers?limit={limit}"))
    }

    pub fn followers(&self, user_id: u64, limit: usize) -> Vec<Profile> {
        self.people(&format!("/users/{user_id}/followers?limit={limit}"))
    }

    pub fn fans_also_like(&self, user_id: u64, limit: usize) -> Vec<Profile> {
        self.people(&format!(
            "/users/{user_id}/relatedartists?creators_only=true&page_items={limit}&limit={limit}"
        ))
    }

    pub fn suggested(&self, offset: usize) -> Vec<Profile> {
        self.get::<Page<RawSuggestion>>(&format!(
            "/me/suggested/users/who_to_follow?limit=3&offset={offset}"
        ))
        .map(|page| {
            page.collection
                .into_iter()
                .filter_map(|raw| raw.user.and_then(profile))
                .collect()
        })
        .unwrap_or_default()
    }

    pub fn people_page(
        &self,
        kind: PeopleKind,
        id: u64,
        offset: Option<&str>,
    ) -> Result<(Vec<Profile>, Option<String>), ApiError> {
        let mut path = match kind {
            PeopleKind::Followers => format!("/users/{id}/followers"),
            PeopleKind::Following => format!("/users/{id}/followings"),
            PeopleKind::Likers => format!("/tracks/{id}/likers"),
        };
        path.push_str("?limit=96&linked_partitioning=1");
        if let Some(offset) = offset.filter(|offset| valid_offset(offset)) {
            path.push_str("&offset=");
            path.push_str(offset);
        }
        self.get::<Page<RawProfile>>(&path).map(|page| {
            let next = continuation(page.next_href.as_deref(), offset);
            (
                page.collection.into_iter().filter_map(profile).collect(),
                next,
            )
        })
    }

    fn people(&self, path: &str) -> Vec<Profile> {
        self.get::<Page<RawProfile>>(path)
            .map(|page| page.collection.into_iter().filter_map(profile).collect())
            .unwrap_or_default()
    }

    pub fn playlist(&self, urn: &str, featured: bool) -> Result<PlaylistDetail, ApiError> {
        if urn.len() > 160
            || !urn
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'_'))
        {
            return Err(ApiError::Format);
        }
        let path = if urn.contains(":system-playlists:") {
            format!("/system-playlists/{urn}")
        } else {
            let id = urn.rsplit(':').next().unwrap_or_default();
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
                return Err(ApiError::Format);
            }
            format!("/playlists/{id}?representation=full")
        };
        let mut raw: RawPlaylist = self.get(&path)?;
        if raw.base.kind.is_none() {
            raw.base.kind = Some("system-playlist".to_owned());
        }
        let listed = raw.tracks.take().unwrap_or_default();
        let count = raw.track_count.unwrap_or(listed.len() as u64);
        let description = clean_block(raw.base.description.clone().unwrap_or_default(), 2000);
        let playlist_duration = raw.base.duration.unwrap_or(0);
        let head = item(raw.base).ok_or(ApiError::Format)?;
        let mut known: HashMap<u64, Item> = HashMap::new();
        let mut order: Vec<u64> = Vec::new();
        let mut missing: Vec<u64> = Vec::new();
        for raw in listed.into_iter().take(500) {
            let Some(id) = raw.id.as_ref().and_then(serde_json::Value::as_u64) else {
                continue;
            };
            order.push(id);
            if raw.title.is_some()
                && let Some(track) = item(raw)
            {
                known.insert(id, track);
            } else {
                missing.push(id);
            }
        }
        for chunk in missing.chunks(50) {
            let ids = chunk
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            if let Ok(tracks) = self.get::<Vec<RawItem>>(&format!("/tracks?ids={ids}")) {
                for raw in tracks {
                    if let Some(track) = item(raw)
                        && let Some(id) = track.track_id
                    {
                        known.insert(id, track);
                    }
                }
            }
        }
        let tracks: Vec<Item> = order.iter().filter_map(|id| known.remove(id)).collect();
        let duration_ms = if playlist_duration > 0 {
            playlist_duration
        } else {
            tracks.iter().map(|track| track.duration_ms).sum()
        };
        let mut counts: Vec<(u64, usize)> = Vec::new();
        for user in tracks.iter().filter_map(|track| track.user_id) {
            match counts.iter_mut().find(|(id, _)| *id == user) {
                Some(entry) => entry.1 += 1,
                None => counts.push((user, 1)),
            }
        }
        counts.sort_by_key(|entry| std::cmp::Reverse(entry.1));
        let featured = counts
            .iter()
            .take(if featured { 3 } else { 0 })
            .filter_map(|(user, _)| self.profile(*user).ok())
            .collect();
        Ok(PlaylistDetail {
            item: head,
            description,
            tracks,
            count,
            duration_ms,
            featured,
        })
    }

    pub fn follow_action(&self, user_id: u64, follow: bool) -> Result<Action, ApiError> {
        let method = if follow { "POST" } else { "DELETE" };
        self.action(method, &format!("/me/followings/{user_id}"), None)
    }

    pub fn like_action(
        &self,
        user_id: u64,
        track_id: u64,
        liked: bool,
    ) -> Result<Action, ApiError> {
        let method = if liked { "PUT" } else { "DELETE" };
        self.action(
            method,
            &format!("/users/{user_id}/track_likes/{track_id}"),
            None,
        )
    }

    pub fn set_like_action(
        &self,
        user_id: u64,
        urn: &str,
        liked: bool,
    ) -> Result<Action, ApiError> {
        let method = if liked { "PUT" } else { "DELETE" };
        if let Some(id) = urn
            .strip_prefix("soundcloud:playlists:")
            .and_then(|id| id.parse::<u64>().ok())
        {
            return self.action(
                method,
                &format!("/users/{user_id}/playlist_likes/{id}"),
                None,
            );
        }
        if urn.starts_with("soundcloud:system-playlists:")
            && urn.len() <= 160
            && urn
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'_' | b'.'))
        {
            return self.action(
                method,
                &format!("/users/{user_id}/system_playlist_likes/{}", encode(urn)),
                None,
            );
        }
        Err(ApiError::Format)
    }

    pub fn reposted(&self) -> Option<(HashSet<u64>, HashSet<u64>)> {
        let ids = |path: &str| -> Option<HashSet<u64>> {
            let value: serde_json::Value = self.get(path).ok()?;
            Some(
                value["collection"]
                    .as_array()?
                    .iter()
                    .filter_map(serde_json::Value::as_u64)
                    .collect(),
            )
        };
        Some((
            ids("/me/track_reposts/ids?limit=5000")?,
            ids("/me/playlist_reposts/ids?limit=5000").unwrap_or_default(),
        ))
    }

    pub fn repost_action(&self, item: &Item, on: bool) -> Result<Action, ApiError> {
        let method = if on { "PUT" } else { "DELETE" };
        if let Some(track) = item.track_id {
            return self.action(method, &format!("/me/track_reposts/{track}"), None);
        }
        let playlist = playlist_number(&item.id).ok_or(ApiError::Format)?;
        self.action(method, &format!("/me/playlist_reposts/{playlist}"), None)
    }

    /// "Artist — title" and artwork of tracks, for those a playlist lists only by id.
    pub fn track_names(&self, ids: &[u64]) -> HashMap<u64, (String, Option<String>)> {
        let mut found = HashMap::new();
        for chunk in ids.chunks(50) {
            let ids = chunk
                .iter()
                .map(u64::to_string)
                .collect::<Vec<_>>()
                .join(",");
            let Ok(tracks) = self.get::<Vec<RawItem>>(&format!("/tracks?ids={ids}")) else {
                continue;
            };
            for track in tracks.into_iter().filter_map(item) {
                if let Some(id) = track.track_id {
                    let name = if track.subtitle.is_empty() {
                        track.title
                    } else {
                        format!("{} — {}", track.subtitle, track.title)
                    };
                    found.insert(id, (name, track.artwork));
                }
            }
        }
        found
    }

    pub fn raw_entity(&self, playlist: bool, id: u64) -> Result<serde_json::Value, ApiError> {
        let kind = if playlist { "playlists" } else { "tracks" };
        self.get(&format!("/{kind}/{id}"))
    }

    pub fn update_action(
        &self,
        playlist: bool,
        id: u64,
        fields: serde_json::Value,
    ) -> Result<Action, ApiError> {
        let (path, body) = if playlist {
            (
                format!("/playlists/{id}"),
                serde_json::json!({ "playlist": fields }),
            )
        } else {
            (
                format!("/tracks/soundcloud:tracks:{id}"),
                serde_json::json!({ "track": fields }),
            )
        };
        self.action("PUT", &path, Some(body.to_string()))
    }

    pub fn artwork_action(
        &self,
        playlist: bool,
        id: u64,
        png_base64: String,
    ) -> Result<Action, ApiError> {
        let path = if playlist {
            format!("/playlists/soundcloud:playlists:{id}/artwork")
        } else {
            format!("/tracks/soundcloud:tracks:{id}/artwork")
        };
        let body = serde_json::json!({ "image_data": png_base64 }).to_string();
        self.action("PUT", &path, Some(body))
    }

    pub fn playlist_tracks_action(
        &self,
        playlist: u64,
        tracks: &[u64],
    ) -> Result<Action, ApiError> {
        let body = serde_json::json!({ "playlist": { "tracks": tracks } }).to_string();
        self.action("PUT", &format!("/playlists/{playlist}"), Some(body))
    }

    pub fn liked_sets(&self) -> Option<HashSet<String>> {
        let ids: serde_json::Value = self.get("/me/playlist_likes/ids?limit=5000").ok()?;
        let urns: serde_json::Value = self
            .get("/me/system_playlist_likes/urns?limit=1000")
            .unwrap_or_default();
        let list = |value: &serde_json::Value| -> Vec<serde_json::Value> {
            value
                .get("collection")
                .or(Some(value))
                .and_then(|value| value.as_array())
                .cloned()
                .unwrap_or_default()
        };
        let mut found = HashSet::new();
        for id in list(&ids).iter().take(10_000) {
            if let Some(id) = id
                .as_u64()
                .or_else(|| id.as_str().and_then(|s| s.parse().ok()))
            {
                found.insert(format!("soundcloud:playlists:{id}"));
            }
        }
        for urn in list(&urns).iter().take(10_000) {
            if let Some(urn) = urn
                .as_str()
                .filter(|urn| urn.starts_with("soundcloud:system-playlists:") && urn.len() <= 160)
            {
                found.insert(urn.to_owned());
            }
        }
        Some(found)
    }

    pub fn comment_action(
        &self,
        track_id: u64,
        body: &str,
        timestamp_ms: u64,
    ) -> Result<Action, ApiError> {
        let payload = format!("body={}&timestamp={timestamp_ms}", form_encode(body));
        let mut action = self.action(
            "POST",
            &format!("/tracks/{track_id}/comments"),
            Some(payload),
        )?;
        action.form = true;
        Ok(action)
    }

    fn action(
        &self,
        method: &'static str,
        path: &str,
        body: Option<String>,
    ) -> Result<Action, ApiError> {
        let token = self.access()?;
        let client_id = self.client_id(None)?;
        Ok(Action {
            method,
            url: format!("{API}{path}?client_id={client_id}&app_locale=en"),
            body,
            token,
            graph: false,
            form: false,
        })
    }

    pub fn contexts(&self, limit: usize) -> Option<Vec<Recent>> {
        let page = self
            .get::<Page<RawContext>>(&format!(
                "/me/play-history/contexts?limit={}",
                limit.min(50)
            ))
            .ok()?;
        let mut seen = HashSet::new();
        Some(
            page.collection
                .into_iter()
                .filter_map(|entry| {
                    if let Some(user) = entry.user {
                        return profile(user).map(Recent::User);
                    }
                    let mut raw = entry.playlist.or(entry.system_playlist)?;
                    if raw.kind.is_none() {
                        raw.kind = Some("system-playlist".into());
                    }
                    item(raw).map(Recent::Item)
                })
                .filter(|recent| {
                    seen.insert(match recent {
                        Recent::Item(item) => item.id.clone(),
                        Recent::User(user) => format!("user:{}", user.id),
                    })
                })
                .collect(),
        )
    }

    pub fn collection(&self) -> Option<Collection> {
        let mut collection = Collection::default();
        let mut offset: Option<String> = None;
        for _ in 0..LIBRARY_PAGES {
            let mut path = "/me/library/all?limit=100&linked_partitioning=1".to_owned();
            if let Some(next) = offset.as_deref().filter(|next| valid_offset(next)) {
                path.push_str("&offset=");
                path.push_str(next);
            }
            let page = self.get::<Page<RawLibraryEntry>>(&path).ok()?;
            let mut entries: Vec<(String, bool, RawItem)> = page
                .collection
                .into_iter()
                .filter_map(|entry| {
                    let system = entry.system_playlist.is_some();
                    let raw = entry.playlist.or(entry.system_playlist)?;
                    Some((entry.kind.unwrap_or_default(), system, raw))
                })
                .collect();
            self.fill_covers(entries.iter_mut().map(|(_, _, raw)| raw));
            for (kind, system, mut raw) in entries {
                if raw.kind.is_none() {
                    raw.kind = Some(
                        if system {
                            "system-playlist"
                        } else {
                            "playlist"
                        }
                        .into(),
                    );
                }
                let Some(item) = item(raw) else {
                    continue;
                };
                if kind.starts_with("album") {
                    collection.albums.push(item);
                } else if system && item.id.contains("station") {
                    collection.stations.push(item);
                } else {
                    if kind == "playlist" {
                        collection.created.insert(item.id.clone());
                    }
                    collection.playlists.push(item);
                }
            }
            offset = next_offset(page.next_href.as_deref());
            if offset.is_none() {
                break;
            }
        }
        Some(collection)
    }

    /// The library lists playlists without their tracks, so a playlist with no artwork of its
    /// own is looked up to show its first track's, a few at a time.
    fn fill_covers<'a>(&self, raws: impl Iterator<Item = &'a mut RawItem>) {
        const AT_ONCE: usize = 6;
        const MOST: usize = 60;
        let id = |raw: &RawItem| raw.id.as_ref().and_then(serde_json::Value::as_u64);
        let mut wanted: Vec<&mut RawItem> = Vec::new();
        {
            let known = COVERS.lock().ok();
            for raw in raws.filter(|raw| raw.needs_cover()) {
                let found = known
                    .as_ref()
                    .and_then(|known| known.as_ref()?.get(&id(raw)?).cloned());
                match found {
                    Some(cover) => raw.take_cover(cover),
                    None if wanted.len() < MOST && id(raw).is_some() => wanted.push(raw),
                    None => {}
                }
            }
        }
        for batch in wanted.chunks_mut(AT_ONCE) {
            std::thread::scope(|scope| {
                for raw in batch.iter_mut() {
                    let Some(playlist) = id(raw) else {
                        continue;
                    };
                    scope.spawn(move || {
                        let Ok(full) = self.get::<RawItem>(&format!("/playlists/{playlist}"))
                        else {
                            return;
                        };
                        let cover = (
                            full.artwork_url
                                .clone()
                                .or(full.first_track_cover().flatten().map(str::to_owned)),
                            full.sharing.clone(),
                        );
                        if let Ok(mut known) = COVERS.lock() {
                            let known = known.get_or_insert_with(HashMap::new);
                            if known.len() >= COVERS_MAX {
                                known.clear();
                            }
                            known.insert(playlist, cover.clone());
                        }
                        raw.take_cover(cover);
                    });
                }
            });
        }
    }

    pub fn play_history(&self, limit: usize) -> Option<Vec<Item>> {
        self.try_wrapped(&format!(
            "/me/play-history/tracks?limit={}",
            limit.clamp(1, 200)
        ))
    }

    pub fn add_play(&self, track_id: u64) -> Result<(), ApiError> {
        self.authed(|token| self.add_play_with(token, track_id))
    }

    fn add_play_with(&self, token: &str, track_id: u64) -> Result<(), ApiError> {
        let client_id = self.client_id(None)?;
        let body = serde_json::json!({ "track_urn": format!("soundcloud:tracks:{track_id}") });
        let response = self
            .protected(
                http::agent().post(format!(
                    "{API}/me/play-history?client_id={client_id}&app_locale=en"
                )),
                token,
            )
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(http::error)?;
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            Ok(())
        } else {
            Err(ApiError::Status(status))
        }
    }

    pub fn me(&self) -> Result<Profile, ApiError> {
        let raw: RawProfile = self.get("/me")?;
        profile(raw).ok_or(ApiError::Format)
    }

    pub fn profile_action(&self, edit: &ProfileEdit) -> Result<Action, ApiError> {
        let body = serde_json::to_string(edit).map_err(|_| ApiError::Format)?;
        self.action("PUT", "/me", Some(body))
    }

    pub fn avatar_action(&self, png_base64: String) -> Result<Action, ApiError> {
        let body = serde_json::json!({ "image_data": png_base64 }).to_string();
        self.action("PUT", "/me/profile/avatar", Some(body))
    }

    pub fn upload_banner(&self, jpeg: &[u8]) -> Result<String, ApiError> {
        let policy: RawPresign = self.get("/presign/visuals?contentType=image%2Fjpeg")?;
        let key = policy.fields.get("key").cloned().ok_or(ApiError::Format)?;
        let host = policy
            .url
            .strip_prefix("https://")
            .and_then(|rest| rest.split('/').next())
            .unwrap_or_default();
        if !(host.ends_with(".amazonaws.com")
            || host.ends_with(".soundcloud.com")
            || host.ends_with(".sndcdn.com"))
            || policy.url.len() > 512
            || policy.fields.len() > 32
        {
            return Err(ApiError::Format);
        }
        let boundary = format!("----scawe{:x}", jpeg.len() ^ 0x5bd1_e995);
        let mut body = Vec::with_capacity(jpeg.len() + 4096);
        for (name, value) in &policy.fields {
            if name.contains(['"', '\r', '\n']) || value.contains(['\r', '\n']) {
                return Err(ApiError::Format);
            }
            body.extend_from_slice(
                format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes(),
            );
        }
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"banner.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(jpeg);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        http::agent()
            .post(&policy.url)
            .header("Origin", SITE)
            .header("Referer", "https://soundcloud.com/")
            .header(
                "Content-Type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .send(&body[..])
            .map_err(|err| match err {
                ureq::Error::StatusCode(code) => ApiError::Status(code),
                _ => ApiError::Network,
            })?;
        let base = if policy.url.ends_with('/') {
            policy.url.clone()
        } else {
            format!("{}/", policy.url)
        };
        Ok(format!("{base}{key}"))
    }

    pub fn permalink_free(&self, permalink: &str, me: u64) -> Option<bool> {
        let url = format!("https://soundcloud.com/{permalink}");
        match self.get::<RawResolved>(&format!("/resolve?url={}", encode(&url))) {
            Ok(raw) => Some(raw.kind.as_deref() == Some("user") && raw.id == Some(me)),
            Err(ApiError::Status(404)) => Some(true),
            Err(_) => None,
        }
    }

    /// Whether a track or playlist of `owner` may take `permalink`: no other one has it.
    pub fn entity_permalink_free(
        &self,
        owner: &str,
        playlist: bool,
        permalink: &str,
        own: u64,
    ) -> Option<bool> {
        let sets = if playlist { "sets/" } else { "" };
        let url = format!("https://soundcloud.com/{owner}/{sets}{permalink}");
        let kind = if playlist { "playlist" } else { "track" };
        match self.get::<RawResolved>(&format!("/resolve?url={}", encode(&url))) {
            Ok(raw) => Some(raw.kind.as_deref() == Some(kind) && raw.id == Some(own)),
            Err(ApiError::Status(404)) => Some(true),
            Err(_) => None,
        }
    }

    pub fn banner_action(&self, image_url: &str) -> Result<Action, ApiError> {
        let body = serde_json::json!({ "image_url": image_url }).to_string();
        self.action("POST", "/visuals", Some(body))
    }

    pub fn selections(&self) -> Vec<Shelf> {
        let Ok(page) = self.get::<Page<Selection>>("/mixed-selections?limit=12") else {
            return Vec::new();
        };
        page.collection
            .into_iter()
            .enumerate()
            .filter(|(_, selection)| {
                !selection
                    .urn
                    .as_deref()
                    .is_some_and(|urn| urn.contains("recently-played"))
            })
            .filter_map(|(index, selection)| {
                let title = clean(selection.title.as_deref()?, 80);
                let items = selection
                    .items?
                    .collection
                    .into_iter()
                    .filter_map(item)
                    .collect();
                let id = selection
                    .urn
                    .map(|urn| clean(&urn, 96))
                    .unwrap_or_else(|| format!("selection-{index}"));
                Some(Shelf { id, title, items })
            })
            .collect()
    }

    fn try_wrapped(&self, path: &str) -> Option<Vec<Item>> {
        self.get::<Page<Wrapped>>(path)
            .map(|page| {
                page.collection
                    .into_iter()
                    .filter_map(|entry| entry.track.or(entry.playlist))
                    .filter_map(item)
                    .collect()
            })
            .ok()
    }

    /// What a link in a message points at, from the one `/resolve` answer, which already holds
    /// the whole track, playlist or profile.
    pub fn link_preview(&self, url: &str) -> Result<Preview, ApiError> {
        let url = expand_link(url)?;
        let raw: serde_json::Value = self.get(&format!("/resolve?url={}", encode(&url)))?;
        match raw["kind"].as_str() {
            Some("track" | "playlist") => {
                let mut raw: RawItem = serde_json::from_value(raw).map_err(|_| ApiError::Format)?;
                if raw.needs_cover() {
                    self.fill_covers(std::iter::once(&mut raw));
                }
                item(raw).map(Preview::Item).ok_or(ApiError::Format)
            }
            Some("user") => serde_json::from_value::<RawProfile>(raw)
                .ok()
                .and_then(profile)
                .map(Preview::User)
                .ok_or(ApiError::Format),
            _ => Err(ApiError::Format),
        }
    }

    pub fn resolve(&self, url: &str) -> Result<Resolved, ApiError> {
        let url = expand_link(url)?;
        let raw: RawResolved = self.get(&format!("/resolve?url={}", encode(&url)))?;
        match (raw.kind.as_deref(), raw.id) {
            (Some("track"), Some(id)) => Ok(Resolved::Track(id)),
            (Some("user"), Some(id)) => Ok(Resolved::User(id)),
            (Some("playlist"), id) => raw
                .urn
                .map(|urn| clean(&urn, 96))
                .or_else(|| id.map(|id| format!("soundcloud:playlists:{id}")))
                .map(Resolved::Playlist)
                .ok_or(ApiError::Format),
            _ => Err(ApiError::Format),
        }
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        let mut client_id = self.client_id(None)?;
        let mut token = self.token();
        let mut result = self.request(path, &client_id, token.as_deref());
        if matches!(result, Err(ApiError::Status(401)))
            && let Some(old) = &token
            && self.can_renew()
        {
            token = Some(self.renew(old)?);
            result = self.request(path, &client_id, token.as_deref());
        }
        if matches!(result, Err(ApiError::Status(401 | 403))) {
            client_id = self.client_id(Some(&client_id))?;
            result = self.request(path, &client_id, token.as_deref());
            if matches!(result, Err(ApiError::Status(401))) && token.is_some() {
                return Err(ApiError::Unauthorized);
            }
        }
        result
    }

    fn request<T: DeserializeOwned>(
        &self,
        path: &str,
        client_id: &str,
        token: Option<&str>,
    ) -> Result<T, ApiError> {
        let separator = if path.contains('?') { '&' } else { '?' };
        http::read_json(
            &format!("{API}{path}{separator}client_id={client_id}&app_locale=en"),
            token,
        )
    }

    fn client_id(&self, stale: Option<&str>) -> Result<String, ApiError> {
        let mut cached = self.client_id.lock().map_err(|_| ApiError::NoClientId)?;
        let expired = cached.is_none() || stale.is_some_and(|old| cached.as_deref() == Some(old));
        if expired {
            *cached = Some(discover_client_id()?);
        }
        cached.clone().ok_or(ApiError::NoClientId)
    }
}

fn discover_client_id() -> Result<String, ApiError> {
    let page = fetch_text(SITE, PAGE_LIMIT)?;
    let mut scripts: Vec<&str> = page
        .match_indices(ASSETS)
        .filter_map(|(start, _)| {
            let rest = &page[start..];
            let end = rest.find('"')?;
            let url = &rest[..end];
            (url.ends_with(".js")
                && url.len() < 200
                && url[ASSETS.len()..]
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.'))
            .then_some(url)
        })
        .collect();
    scripts.dedup();
    for url in scripts.into_iter().rev() {
        let Ok(script) = fetch_text(url, SCRIPT_LIMIT) else {
            continue;
        };
        if let Some(id) = find_client_id(&script) {
            return Ok(id);
        }
    }
    Err(ApiError::NoClientId)
}

fn find_client_id(script: &str) -> Option<String> {
    script
        .match_indices("client_id:\"")
        .find_map(|(start, needle)| {
            let id = script.get(start + needle.len()..start + needle.len() + 32)?;
            let closed = script.as_bytes().get(start + needle.len() + 32) == Some(&b'"');
            (closed && id.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| id.to_owned())
        })
}

fn fetch_text(url: &str, limit: u64) -> Result<String, ApiError> {
    let mut response = http::agent().get(url).call().map_err(http::error)?;
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_string()
        .map_err(|_| ApiError::Format)
}

fn pick_transcoding(transcodings: Vec<RawTranscoding>) -> Option<RawTranscoding> {
    transcodings
        .into_iter()
        .filter(|t| t.format.protocol == "hls")
        .filter_map(|t| {
            // Some tracks have no AAC transcoding at all; MP3 HLS is the fallback.
            let codec = if t.format.mime_type.starts_with("audio/mp4") {
                2
            } else if t.format.mime_type.starts_with("audio/mpeg") {
                1
            } else {
                return None;
            };
            Some((codec, t))
        })
        .max_by_key(|(codec, t)| {
            let full = !t.snipped.unwrap_or(false);
            let rate = match t.preset.as_deref() {
                Some("aac_256k") => 3,
                Some("aac_160k") => 2,
                Some("aac_96k") => 1,
                _ => 0,
            };
            (full, *codec, rate)
        })
        .map(|(_, t)| t)
}

fn parse_playlist(text: &str) -> Option<Hls> {
    let mut init = None;
    let mut segments = Vec::new();
    let mut pending_ms = None;
    let mut total_ms = 0u64;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
            if !rest.contains("METHOD=NONE") {
                return None;
            }
        } else if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            let uri = rest.split("URI=\"").nth(1)?.split('"').next()?;
            init = Some(uri.to_owned());
        } else if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let seconds: f64 = rest.split(',').next()?.parse().ok()?;
            pending_ms = Some((seconds * 1000.0).round().clamp(0.0, 600_000.0) as u64);
        } else if !line.is_empty() && !line.starts_with('#') {
            let duration_ms = pending_ms.take()?;
            if !allowed_media_host(line) || segments.len() >= 4096 {
                return None;
            }
            segments.push(Segment {
                url: line.to_owned(),
                start_ms: total_ms,
            });
            total_ms += duration_ms;
        }
    }
    let init = match init {
        Some(url) if allowed_media_host(&url) => Some(url),
        Some(_) => return None,
        None => None,
    };
    (!segments.is_empty()).then_some(Hls {
        init,
        segments,
        duration_ms: total_ms,
    })
}

pub fn fetch_media(url: &str) -> Result<Vec<u8>, ApiError> {
    if !allowed_media_host(url) {
        return Err(ApiError::Format);
    }
    // A stalled connection is dropped early, while there is still sound left to retry in.
    let mut response = http::agent()
        .get(url)
        .config()
        .timeout_connect(Some(MEDIA_STALL))
        .timeout_recv_response(Some(MEDIA_STALL))
        .timeout_per_read(Some(MEDIA_STALL))
        .build()
        .call()
        .map_err(http::error)?;
    response
        .body_mut()
        .with_config()
        .limit(MEDIA_LIMIT)
        .read_to_vec()
        .map_err(http::error)
}

fn allowed_media_host(url: &str) -> bool {
    url.len() <= 4096
        && host(url).is_some_and(|host| {
            host.ends_with(".soundcloud.cloud") || host.ends_with(".sndcdn.com")
        })
}

fn host(url: &str) -> Option<&str> {
    let host = url
        .strip_prefix("https://")?
        .split(['/', '?', '#'])
        .next()?;
    (!host.contains('@') && !host.contains(':')).then_some(host)
}

pub fn image(url: &str) -> Option<(gpui::ImageFormat, Vec<u8>)> {
    fetch_image(url).or_else(|| {
        url.contains("-t300x300.")
            .then(|| url.replace("-t300x300.", "-large."))
            .and_then(|fallback| fetch_image(&fallback))
    })
}

/// The picture at its best size, for copying or saving: the original upload when there is one.
pub fn full_image(url: &str) -> Option<(gpui::ImageFormat, Vec<u8>)> {
    const LIMIT: u64 = 24 * 1024 * 1024;
    let sized = |size: &str| -> Option<String> {
        let dot = url.rfind('.')?;
        let dash = url[..dot].rfind('-')?;
        Some(format!("{}-{size}{}", &url[..dash], &url[dot..]))
    };
    ["original", "t500x500"]
        .into_iter()
        .filter_map(sized)
        .chain(std::iter::once(url.to_owned()))
        .find_map(|candidate| fetch_image_within(&candidate, LIMIT))
}

fn fetch_image(url: &str) -> Option<(gpui::ImageFormat, Vec<u8>)> {
    fetch_image_within(url, http::IMAGE_LIMIT)
}

fn fetch_image_within(url: &str, limit: u64) -> Option<(gpui::ImageFormat, Vec<u8>)> {
    if !allowed_image_host(url) {
        return None;
    }
    let mut response = http::agent().get(url).call().ok()?;
    let kind = response.headers().get("content-type")?.to_str().ok()?;
    let format = match kind.split(';').next().unwrap_or_default().trim() {
        "image/jpeg" | "image/jpg" => gpui::ImageFormat::Jpeg,
        "image/png" => gpui::ImageFormat::Png,
        "image/webp" => gpui::ImageFormat::Webp,
        _ => return None,
    };
    let bytes = response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .ok()?;
    Some((format, bytes))
}

pub fn valid_cookie(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= COOKIE_MAX
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'~' | b'_' | b'-' | b'.'))
}

fn valid_offset(offset: &str) -> bool {
    !offset.is_empty()
        && offset.len() <= 128
        && offset
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'%'))
}

pub fn valid_token(token: &str) -> bool {
    (8..=2048).contains(&token.len())
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

fn shelf(id: &str, title: &str, items: Vec<Item>) -> Shelf {
    Shelf {
        id: id.to_owned(),
        title: title.to_owned(),
        items,
    }
}

fn item(raw: RawItem) -> Option<Item> {
    let kind = raw.kind.as_deref()?;
    if !matches!(kind, "track" | "playlist" | "system-playlist") {
        return None;
    }
    let id = match (&raw.urn, &raw.id) {
        (Some(urn), _) => clean(urn, 96),
        // The library leaves the urn out; the rest of the client knows playlists by it.
        (None, Some(serde_json::Value::Number(id))) if kind == "playlist" && id.is_u64() => {
            format!("soundcloud:playlists:{id}")
        }
        (None, Some(id)) => format!("{kind}:{}", clean(&id.to_string(), 64)),
        _ => return None,
    };
    let user = raw.user.as_ref();
    let title = raw
        .short_title
        .as_deref()
        .filter(|_| kind == "system-playlist")
        .or(raw.title.as_deref())?;
    let username = user.and_then(|user| user.username.as_deref());
    let artist = raw
        .publisher_metadata
        .as_ref()
        .and_then(|meta| meta.artist.as_deref())
        .map(str::trim)
        .filter(|artist| kind == "track" && !artist.is_empty())
        .filter(|artist| username.is_none_or(|name| !name.eq_ignore_ascii_case(artist)));
    let subtitle = match kind {
        "system-playlist" => raw.short_description.as_deref().or(raw.title.as_deref()),
        _ => artist.or(username),
    };
    let artwork = raw
        .artwork_url
        .as_deref()
        .or(raw.calculated_artwork_url.as_deref())
        .or(raw.first_track_cover().flatten())
        .or(user.and_then(|user| user.avatar_url.as_deref()))
        .and_then(artwork_url);
    let track_id = match (kind, &raw.id) {
        ("track", Some(serde_json::Value::Number(number))) => number.as_u64(),
        _ => None,
    };
    Some(Item {
        id,
        track_id,
        title: clean(title, 200),
        subtitle: clean(subtitle.unwrap_or_default(), 120),
        artwork,
        duration_ms: if kind == "track" {
            raw.duration.unwrap_or(0).min(24 * 3600 * 1000)
        } else {
            0
        },
        waveform: raw.waveform_url.as_deref().and_then(waveform_url),
        permalink: raw
            .permalink_url
            .filter(|url| url.len() <= 512 && url.starts_with("https://soundcloud.com/"))
            .filter(|url| url.bytes().all(|byte| byte.is_ascii_graphic())),
        plays: raw.playback_count,
        likes: raw.likes_count,
        reposts: raw.reposts_count,
        comments: raw.comment_count,
        user_id: user.and_then(|user| user.id),
        created: clean(raw.created_at.as_deref().unwrap_or_default(), 32),
        genre: clean(raw.genre.as_deref().unwrap_or_default(), 40),
        private: raw.sharing.as_deref() == Some("private"),
    })
}

fn waveform_url(url: &str) -> Option<String> {
    let path = url.strip_prefix("https://wave.sndcdn.com/")?;
    let stem = path
        .strip_suffix(".json")
        .or_else(|| path.strip_suffix(".png"))?;
    let safe = stem.len() <= 128
        && stem
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'));
    safe.then(|| format!("https://wave.sndcdn.com/{stem}.json"))
}

#[derive(Deserialize)]
struct RawWave {
    height: Option<u32>,
    samples: Vec<u32>,
}

pub fn waveform(url: &str) -> Option<Vec<f32>> {
    if !url.starts_with("https://wave.sndcdn.com/") {
        return None;
    }
    let text = fetch_text(url, WAVE_LIMIT).ok()?;
    let wave: RawWave = serde_json::from_str(&text).ok()?;
    if wave.samples.is_empty() || wave.samples.len() > 100_000 {
        return None;
    }
    let peak = wave
        .height
        .filter(|height| *height > 0)
        .unwrap_or_else(|| wave.samples.iter().copied().max().unwrap_or(1).max(1))
        as f32;
    let chunk = wave.samples.len().div_ceil(WAVE_POINTS);
    Some(
        wave.samples
            .chunks(chunk)
            .map(|part| (part.iter().copied().max().unwrap_or(0) as f32 / peak).clamp(0., 1.))
            .collect(),
    )
}

fn artwork_url(url: &str) -> Option<String> {
    if url.len() > 512 || !allowed_image_host(url) {
        return None;
    }
    Some(url.replace("-large.", "-t300x300."))
}

fn allowed_image_host(url: &str) -> bool {
    host(url).is_some_and(|host| host.ends_with(".sndcdn.com"))
}

fn notification(raw: RawActivity) -> Option<Notification> {
    let kind = raw.kind?;
    let kind = match kind.as_str() {
        "affiliation" => Notice::Follow,
        "comment" => Notice::Comment,
        "mention" => Notice::Mention,
        other if other.ends_with("-like") => Notice::Like,
        other if other.ends_with("-repost") => Notice::Repost,
        _ => return None,
    };
    let (body, from_comment) = match raw.comment {
        Some(comment) => (
            clean(comment.body.as_deref().unwrap_or_default(), 300),
            comment.track,
        ),
        None => (String::new(), None),
    };
    Some(Notification {
        kind,
        user: profile(raw.user?)?,
        item: raw.track.or(raw.playlist).or(from_comment).and_then(item),
        body,
        created: clean(raw.created_at.as_deref().unwrap_or_default(), 32),
    })
}

#[derive(Clone, Copy)]
pub enum PeopleKind {
    Followers,
    Following,
    Likers,
}

fn continuation(href: Option<&str>, offset: Option<&str>) -> Option<String> {
    next_offset(href).filter(|cursor| Some(cursor.as_str()) != offset)
}
fn next_offset(href: Option<&str>) -> Option<String> {
    href.and_then(|href| {
        href.split(['?', '&'])
            .find_map(|part| part.strip_prefix("offset="))
    })
    .filter(|offset| valid_offset(offset))
    .map(str::to_owned)
}

fn profile(raw: RawProfile) -> Option<Profile> {
    Some(Profile {
        id: raw.id?,
        name: clean(raw.username.as_deref()?, 80),
        avatar: raw.avatar_url.as_deref().and_then(artwork_url),
        followers: raw.followers_count,
        followings: raw.followings_count,
        tracks: raw.track_count,
        likes: raw.likes_count.or(raw.public_favorites_count),
        description: clean_block(raw.description.unwrap_or_default(), 2000),
        city: clean(raw.city.as_deref().unwrap_or_default(), 80),
        banner: raw
            .visuals
            .and_then(|visuals| visuals.visuals)
            .and_then(|list| list.into_iter().find_map(|visual| visual.visual_url))
            .filter(|url| url.len() < 512 && url.starts_with("https://i1.sndcdn.com/")),
        permalink: clean(raw.permalink.as_deref().unwrap_or_default(), 80),
        first_name: clean(raw.first_name.as_deref().unwrap_or_default(), 80),
        last_name: clean(raw.last_name.as_deref().unwrap_or_default(), 80),
        country: clean(raw.country_code.as_deref().unwrap_or_default(), 4),
    })
}

fn link(raw: RawLink) -> Option<Link> {
    let url = raw.url?;
    let safe = url.len() <= 512
        && (url.starts_with("https://") || url.starts_with("http://"))
        && url.bytes().all(|byte| byte.is_ascii_graphic());
    if !safe {
        return None;
    }
    let host = url
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next())
        .unwrap_or_default()
        .trim_start_matches("www.")
        .to_owned();
    let title = raw
        .title
        .filter(|title| !title.trim().is_empty())
        .or(raw.network.filter(|network| network != "personal"))
        .unwrap_or(host);
    Some(Link {
        title: clean(&title, 60),
        url,
    })
}

fn clean_block(text: String, max_chars: usize) -> String {
    text.chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub enum Resolved {
    Track(u64),
    User(u64),
    Playlist(String),
}

pub enum Preview {
    Item(Item),
    User(Profile),
}

/// The full address behind a link, a short on.soundcloud.com one included. A short link is
/// read from its redirect alone, without loading the page it leads to, and remembered.
fn expand_link(url: &str) -> Result<String, ApiError> {
    static SHORT: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let url = soundcloud_link(url).ok_or(ApiError::Format)?;
    if !url.starts_with("https://on.soundcloud.com/") {
        return Ok(url);
    }
    let known = SHORT.get_or_init(Default::default);
    if let Some(full) = known.lock().ok().and_then(|map| map.get(&url).cloned()) {
        return Ok(full);
    }
    let response = http::agent()
        .get(&url)
        .config()
        .max_redirects(0)
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(http::error)?;
    let full = response
        .headers()
        .get("location")
        .and_then(|value| value.to_str().ok())
        .and_then(soundcloud_link)
        .filter(|target| target.starts_with("https://soundcloud.com/"))
        .ok_or(ApiError::Format)?;
    if let Ok(mut map) = known.lock() {
        if map.len() > 1000 {
            map.clear();
        }
        map.insert(url, full.clone());
    }
    Ok(full)
}

#[derive(Deserialize)]
struct RawResolved {
    kind: Option<String>,
    id: Option<u64>,
    urn: Option<String>,
}

const LINK_MAX: usize = 400;

pub fn soundcloud_link(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() > LINK_MAX || text.contains(char::is_whitespace) {
        return None;
    }
    let rest = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .unwrap_or(text);
    let (host, path) = rest.split_once('/')?;
    let path = path.split(['?', '#']).next()?.trim_end_matches('/');
    if path.is_empty()
        || !path.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'%' | b'~')
        })
    {
        return None;
    }
    match host.to_ascii_lowercase().as_str() {
        "soundcloud.com" | "www.soundcloud.com" | "m.soundcloud.com" => {
            Some(format!("https://soundcloud.com/{path}"))
        }
        "on.soundcloud.com" => Some(format!("https://on.soundcloud.com/{path}")),
        _ => None,
    }
}

pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn sender_id(value: &serde_json::Value) -> Option<u64> {
    value.as_u64().or_else(|| value["id"].as_u64())
}

fn safe_cursor(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 256
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'%' | b'.' | b'-' | b'_' | b':'))
}

fn clean(text: &str, max_chars: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn lists_go_on_past_the_first_page() {
        let session = Session::new(None);
        for kind in [
            SearchKind::Tracks,
            SearchKind::People,
            SearchKind::Albums,
            SearchKind::Playlists,
        ] {
            let ids = |found: &Found| -> HashSet<String> {
                let items = found.tracks.iter().chain(&found.albums);
                items
                    .chain(&found.playlists)
                    .map(|item| item.id.clone())
                    .chain(found.people.iter().map(|person| person.id.to_string()))
                    .collect()
            };
            let first = session.search_section("ambient", kind, None).unwrap();
            let second = session
                .search_section("ambient", kind, first.next.as_deref())
                .unwrap();
            assert!(first.next.is_some() && first.next != second.next);
            assert!(ids(&second).difference(&ids(&first)).count() > 10);
        }
        assert!(session.following_ids(193).unwrap().len() > 200);
    }

    #[test]
    #[ignore]
    fn completions_load() {
        for text in ["aow", "кино", "a & b"] {
            let found = Session::new(None).search_suggestions(text).unwrap();
            println!("COMPLETIONS {text}: {found:?}");
        }
    }

    #[test]
    fn library_playlists_get_their_urn() {
        let parse = |json: &str| item(serde_json::from_str::<RawItem>(json).unwrap()).unwrap();
        let bare = parse(r#"{"kind":"playlist","id":2313926826,"title":"x","user":{"id":1}}"#);
        assert_eq!(bare.id, "soundcloud:playlists:2313926826");
        assert_eq!(playlist_number(&bare.id), Some(2313926826));
        let named =
            parse(r#"{"kind":"playlist","id":5,"urn":"soundcloud:playlists:5","title":"x"}"#);
        assert_eq!(named.id, "soundcloud:playlists:5");
        let system = parse(r#"{"kind":"system-playlist","id":"abc","title":"x"}"#);
        assert!(system.id.starts_with("system-playlist:"));
    }

    #[test]
    fn playlist_cover_comes_from_first_track() {
        let parse = |json: &str| item(serde_json::from_str::<RawItem>(json).unwrap()).unwrap();
        let user = r#""user":{"id":1,"username":"wtm","avatar_url":"https://i1.sndcdn.com/avatars-me-large.jpg"}"#;
        let own = parse(&format!(
            r#"{{"kind":"playlist","id":5,"title":"[","sharing":"private",{user},
            "artwork_url":null,"tracks":[{{"id":9,"title":"t","artwork_url":"https://i1.sndcdn.com/artworks-first-large.jpg"}}]}}"#
        ));
        assert!(own.artwork.unwrap().contains("artworks-first"));
        assert!(own.private);
        let bare = parse(&format!(
            r#"{{"kind":"playlist","id":5,"title":"B)",{user},
            "tracks":[{{"id":9,"title":"t","user":{{"avatar_url":"https://i1.sndcdn.com/avatars-up-large.jpg"}}}}]}}"#
        ));
        assert!(bare.artwork.unwrap().contains("avatars-up"));
        assert!(!bare.private);
        let stub: RawItem = serde_json::from_str(&format!(
            r#"{{"kind":"playlist","id":5,"title":"x",{user},"tracks":[{{"id":9}}]}}"#
        ))
        .unwrap();
        assert!(stub.needs_cover());
    }

    #[test]
    fn ignore_repeated_or_invalid_page_cursors() {
        assert_eq!(continuation(Some("/likes?offset=abc"), Some("abc")), None);
        assert_eq!(
            continuation(Some("/likes?offset=abc&limit=40"), Some("old")).as_deref(),
            Some("abc")
        );
        assert_eq!(continuation(Some("/likes?offset=bad/offset"), None), None);
    }
    #[test]
    fn only_sndcdn_images_pass() {
        assert!(allowed_image_host(
            "https://i1.sndcdn.com/artworks-x-large.jpg"
        ));
        assert!(!allowed_image_host("http://i1.sndcdn.com/a.jpg"));
        assert!(!allowed_image_host("https://evil.com/i1.sndcdn.com"));
        assert!(!allowed_image_host("https://user@i1.sndcdn.com/a.jpg"));
        assert!(!allowed_image_host("https://sndcdn.com.evil.com/a.jpg"));
    }

    #[test]
    fn text_is_cleaned_and_limited() {
        assert_eq!(clean("  a\u{0}b\nc  ", 10), "abc");
        assert_eq!(clean("абвгд", 3), "абв");
    }

    #[test]
    fn client_id_is_found_only_when_well_formed() {
        let id = "a".repeat(32);
        assert_eq!(
            find_client_id(&format!("x={{client_id:\"{id}\"}}")),
            Some(id.clone())
        );
        assert_eq!(find_client_id(&format!("client_id:\"{id}x\"")), None);
        assert_eq!(find_client_id("client_id:\"short\""), None);
    }

    #[test]
    #[ignore]
    fn anonymous_home_loads() {
        let library = Session::new(None).library(&Library::default()).unwrap();
        for shelf in &library.shelves {
            println!(
                "{} | {} items | first: {:?}",
                shelf.title,
                shelf.items.len(),
                shelf
                    .items
                    .first()
                    .map(|i| (&i.title, &i.subtitle, i.artwork.is_some()))
            );
        }
        assert!(!library.shelves.is_empty());
    }

    #[test]
    #[ignore]
    fn signed_in_home_loads() {
        let token = crate::token::load().expect("requires a saved SoundCloud session");
        let library = Session::new(Some(token))
            .library(&Library::default())
            .unwrap();
        let account = library.account.expect("missing verified profile");
        assert_eq!(Some(account.id), library.user_id);
    }

    #[test]
    fn playlist_is_parsed_and_keys_are_refused() {
        let text = "#EXTM3U
#EXT-X-MAP:URI=\"https://p.media-streaming.soundcloud.cloud/a/init.mp4?x=1\"
#EXTINF:10.0078,
https://p.media-streaming.soundcloud.cloud/a/data000.m4s?x=1
#EXTINF:4.5,
https://p.media-streaming.soundcloud.cloud/a/data001.m4s?x=1
#EXT-X-ENDLIST
";
        let hls = parse_playlist(text).unwrap();
        assert_eq!(hls.segments.len(), 2);
        assert_eq!(hls.segments[1].start_ms, 10008);
        assert_eq!(hls.duration_ms, 14508);
        assert!(
            parse_playlist(&text.replace(
                "#EXTM3U",
                "#EXTM3U
#EXT-X-KEY:METHOD=AES-128,URI=\"k\""
            ))
            .is_none()
        );
        assert!(
            parse_playlist(&text.replace(
                "p.media-streaming.soundcloud.cloud/a/data001",
                "evil.com/a/data001"
            ))
            .is_none()
        );
        assert!(
            parse_playlist(&text.replace(
                "p.media-streaming.soundcloud.cloud/a/init",
                "evil.com/a/init"
            ))
            .is_none()
        );
        let mp3 = parse_playlist(
            "#EXTM3U
#EXTINF:1.985,
https://cf-hls-media.sndcdn.com/media/0/31762/x.128.mp3?x=1
#EXT-X-ENDLIST
",
        )
        .unwrap();
        assert!(mp3.init.is_none());
        assert_eq!(mp3.duration_ms, 1985);
    }

    #[test]
    fn mp3_is_used_only_without_aac() {
        let raw = |mime: &str, preset: &str, snipped: bool| RawTranscoding {
            url: preset.into(),
            preset: Some(preset.into()),
            snipped: Some(snipped),
            format: RawFormat {
                protocol: "hls".into(),
                mime_type: mime.into(),
            },
        };
        let mp3 = || raw("audio/mpeg", "mp3_1_0", false);
        let aac = raw("audio/mp4; codecs=\"mp4a.40.2\"", "aac_160k", false);
        let pick = |list| pick_transcoding(list).map(|t| t.url);
        assert_eq!(pick(vec![mp3(), aac]).as_deref(), Some("aac_160k"));
        assert_eq!(pick(vec![mp3()]).as_deref(), Some("mp3_1_0"));
        let preview = raw("audio/mp4; codecs=\"mp4a.40.2\"", "aac_96k", true);
        assert_eq!(pick(vec![preview, mp3()]).as_deref(), Some("mp3_1_0"));
        let opus = raw("audio/ogg; codecs=\"opus\"", "opus_0_0", false);
        assert!(pick(vec![opus]).is_none());
    }

    #[test]
    fn tokens_are_validated() {
        assert!(valid_token("2-123456-7890-AbCdEf"));
        assert!(valid_token(&format!(
            "eyJ{}.eyJ{}.sig_-x",
            "a".repeat(400),
            "b".repeat(400)
        )));
        assert!(!valid_token("2-1 2"));
        assert!(!valid_token("x\"y"));
    }

    #[test]
    #[ignore]
    fn feed_waveforms() {
        let library = Session::new(crate::token::load())
            .library(&Library::default())
            .unwrap();
        for item in library.feed.iter().take(3) {
            let wave = item.waveform.as_deref().and_then(waveform);
            println!(
                "{} wave_url={} points={:?}",
                item.track_id.is_some(),
                item.waveform.is_some(),
                wave.map(|w| w.len())
            );
        }
    }

    #[test]
    #[ignore]
    fn detail_endpoints() {
        let session = Session::new(crate::token::load());
        let library = session.library(&Library::default()).unwrap();
        let item = library
            .feed
            .iter()
            .find(|item| item.track_id.is_some())
            .unwrap();
        let id = item.track_id.unwrap();
        let detail = session.track(id).unwrap();
        println!(
            "track ok desc={} created={}",
            detail.description.len(),
            detail.created
        );
        println!(
            "comments {}",
            session.comments(id, CommentSort::Newest).len()
        );
        println!("related {}", session.related(id).len());
        let user = item.user_id.unwrap();
        let profile = session.profile(user).unwrap();
        println!("profile followers={:?}", profile.followers);
        println!("user tracks {}", session.user_tab(user, Tab::Tracks).len());
        let found = session
            .search_section("lofi beats", SearchKind::Tracks, None)
            .unwrap();
        println!(
            "search people={} tracks={} albums={} playlists={} totals={:?}",
            found.people.len(),
            found.tracks.len(),
            found.albums.len(),
            found.playlists.len(),
            found.totals
        );
    }

    #[test]
    #[ignore]
    fn playlist_and_people() {
        let session = Session::new(crate::token::load());
        let library = session.library(&Library::default()).unwrap();
        println!(
            "suggested {} followings {}",
            library.suggested.len(),
            library.followings.len()
        );
        let playlists: Vec<&Item> = library
            .shelves
            .iter()
            .flat_map(|shelf| &shelf.items)
            .filter(|item| item.track_id.is_none())
            .take(3)
            .collect();
        for item in playlists {
            match session.playlist(&item.id, true) {
                Ok(detail) => println!(
                    "{} tracks={} count={} featured={} dur={}",
                    item.id,
                    detail.tracks.len(),
                    detail.count,
                    detail.featured.len(),
                    detail.duration_ms
                ),
                Err(error) => println!("{} ERR {error:?}", item.id),
            }
        }
        let me = library.user_id.unwrap();
        println!("followers {}", session.followers(me, 5).len());
    }

    #[test]
    #[ignore]
    fn links_resolve() {
        let session = Session::new(None);
        for url in [
            "https://soundcloud.com/forss/flickermood",
            "m.soundcloud.com/forss",
            "https://soundcloud.com/forss/sets/soulhack?si=abc",
        ] {
            let kind = match session.resolve(url) {
                Ok(Resolved::Track(id)) => format!("track {id}"),
                Ok(Resolved::User(id)) => format!("user {id}"),
                Ok(Resolved::Playlist(urn)) => format!("playlist {urn}"),
                Err(_) => "error".into(),
            };
            println!("{url} -> {kind}");
        }
        assert!(soundcloud_link("https://example.com/x").is_none());
        assert!(soundcloud_link("just words").is_none());
    }

    #[test]
    #[ignore]
    fn related_artists_load() {
        let session = Session::new(crate::token::load());
        let me = session
            .library(&Library::default())
            .unwrap()
            .user_id
            .unwrap();
        println!("me related={}", session.fans_also_like(me, 12).len());
        let (first, next) = session
            .people_page(PeopleKind::Followers, 1102200601, None)
            .unwrap();
        let (second, last) = session
            .people_page(PeopleKind::Followers, 1102200601, next.as_deref())
            .unwrap();
        println!(
            "followers pages {} {} more={} overlap={}",
            first.len(),
            second.len(),
            last.is_some(),
            second.iter().any(|p| first.iter().any(|q| q.id == p.id))
        );
        for person in session.followings(me, 6) {
            let related = session.fans_also_like(person.id, 12);
            println!(
                "{} tracks={:?} followers={:?} related={} first={:?}",
                person.id,
                person.tracks,
                person.followers,
                related.len(),
                related.first().map(|p| (&p.name, p.tracks))
            );
        }
    }
}
