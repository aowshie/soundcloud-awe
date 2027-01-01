mod account;
mod account_cache;
mod action;
mod cache;
mod connect;
mod cover;
mod edit;
mod equalizer;
mod fade;
mod feed;
mod field;
mod home;
mod input;
mod lazy;
mod library;
mod lyrics;
mod menu;
mod messages;
mod navigation;
mod notices;
mod pages;
mod peek;
mod picture;
mod player;
mod profile;
mod queue;
mod scroll;
mod select;
mod settings;
mod side;
mod sign_in;
mod slider;
mod suggest;
mod swipe;
mod switch;
mod top_bar;
mod up_next;
mod volume;

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Bounds, Context, IntoElement, Pixels, Render, RenderImage, Window, div, img,
    prelude::*, px,
};

use crate::api::{self, ApiError, Item, Library, Session};
use crate::audio::{Audio, Status};
use crate::thumb::{self, Thumbs};
use crate::{theme, token};

const IMAGE_WORKERS: usize = 8;
const UPDATE_COOLDOWN: Duration = Duration::from_secs(30);
const IMAGE_CAP: usize = 420;
const AMBIENT_FRAME: Duration = Duration::from_millis(40);
const HERO_CAP: usize = 40;
const STATUS_POLL: Duration = Duration::from_millis(100);
const BACKGROUND_POLLS: u32 = 4;
const PREFETCH_TTL: Duration = Duration::from_secs(600);
const SIDE_MIN: f32 = 1080.;
const NOTICES: usize = 50;
/// Stands for the title in `copied`, which otherwise holds the id of what was copied.
const TITLE_COPY: u64 = u64::MAX - 1;
const COPIED_TIME: Duration = Duration::from_millis(1600);
const COMMENT_MAX: usize = 1000;
const SEARCH_MAX: usize = 200;
const HISTORY_MAX: usize = 32;
const NEAR_END: f32 = 1600.;
const PAGE_RETRY: Duration = Duration::from_secs(6);
const UPDATE_POLL: Duration = Duration::from_secs(10 * 60);
const UPDATE_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const SIDE_ITEMS: usize = 3;
const LISTED_TRIES: usize = 5;
const LISTED_AFTER: Duration = Duration::from_millis(900);
const SKIP_MAX: u8 = 5;
const REVIVE_EVERY: Duration = Duration::from_secs(60);

fn people_kind(kind: People) -> Option<api::PeopleKind> {
    match kind {
        People::Likes => None,
        People::Followers => Some(api::PeopleKind::Followers),
        People::Following => Some(api::PeopleKind::Following),
        People::Likers => Some(api::PeopleKind::Likers),
    }
}
const FOLLOWER_FACES: usize = 8;
const FANS_LIMIT: usize = 12;
pub const SET_ROWS: usize = 5;
pub const HERO: f32 = 280.;
const PAGE: &str = "page";
const PAGE_FADE: Duration = Duration::from_millis(260);
const RESTART_THRESHOLD_MS: u64 = 3000;
const SEEK_STEP_MS: i64 = 5000;
const STALE: Duration = Duration::from_secs(120);
const LIBRARY_CONTEXTS: usize = 30;
const LIBRARY_FOLLOWING: usize = 60;
const LIBRARY_HISTORY: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    Home,
    Feed,
    Track(u64),
    User(u64),
    Search,
    Playlist(u64),
    People(People, u64),
    Notifications,
    Messages(u64),
    Library(Lib),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Owned {
    All,
    Created,
    Liked,
}

pub fn matches_words(words: &[&str], title: &str, subtitle: &str) -> bool {
    words.is_empty() || {
        let haystack = format!("{title} {subtitle}").to_lowercase();
        words.iter().all(|word| haystack.contains(word))
    }
}

/// The likes as the open page lists them. Only the Likes tab has the filter field: the overview
/// lists them all, so a filter left there must not change which track a tile plays.
fn likes_shown<'a>(page: Page, query: &str, items: &'a [Item]) -> Vec<&'a Item> {
    let query = match page {
        Page::Library(Lib::Likes) => query.to_lowercase(),
        _ => String::new(),
    };
    let words: Vec<&str> = query.split_whitespace().collect();
    items
        .iter()
        .filter(|item| matches_words(&words, &item.title, &item.subtitle))
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lib {
    Overview,
    Likes,
    Playlists,
    Albums,
    Stations,
    Following,
    History,
}

impl Lib {
    pub const ALL: [Lib; 7] = [
        Lib::Overview,
        Lib::Likes,
        Lib::Playlists,
        Lib::Albums,
        Lib::Stations,
        Lib::Following,
        Lib::History,
    ];

    pub fn label(self) -> &'static str {
        crate::i18n::tr(match self {
            Lib::Overview => "Overview",
            Lib::Likes => "Likes",
            Lib::Playlists => "Playlists",
            Lib::Albums => "Albums",
            Lib::Stations => "Stations",
            Lib::Following => "Following",
            Lib::History => "History",
        })
    }
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct LibraryView {
    contexts: Vec<api::Recent>,
    history: Vec<Item>,
    collection: api::Collection,
    following: Vec<api::Profile>,
    #[serde(skip)]
    loading: bool,
    #[serde(skip)]
    loaded: Option<Instant>,
}

pub enum Updating {
    Idle,
    Checking,
    Latest,
    Available(crate::update::Update),
    Installing,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum People {
    Likes,
    Following,
    Followers,
    Likers,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum List {
    Feed,
    Detail,
    Related,
    Profile,
    Likes,
    Search,
    Playlist,
    History,
    MyLikes,
    Liked,
    People,
    Set(u64),
}

pub struct TrackView {
    id: u64,
    detail: Option<api::TrackDetail>,
    comments: Vec<api::CommentEntry>,
    timed: Vec<api::CommentEntry>,
    related: Vec<Item>,
    likers: Vec<api::Profile>,
    loading: bool,
    expanded: bool,
    sort: api::CommentSort,
    comment_likes: HashMap<u64, (u64, bool)>,
}

pub struct LikesView {
    items: Vec<Item>,
    next: Option<String>,
    loading: bool,
    failed: bool,
    known: usize,
}

/// Loading the next page of a list; a failed page is asked for again after a pause.
#[derive(Default)]
struct Paging {
    loading: bool,
    failed: Option<Instant>,
}

impl Paging {
    fn idle(&self) -> bool {
        !self.loading && self.failed.is_none_or(|at| at.elapsed() > PAGE_RETRY)
    }

    fn start(&mut self) {
        self.loading = true;
        self.failed = None;
    }

    fn done(&mut self, ok: bool) {
        self.loading = false;
        self.failed = (!ok).then(Instant::now);
    }
}

pub struct PlaylistView {
    key: u64,
    detail: Option<api::PlaylistDetail>,
    owner: Option<api::Profile>,
    loading: bool,
}

pub struct PeopleView {
    kind: People,
    id: u64,
    owner: Option<String>,
    avatar: Option<String>,
    people: Vec<api::Profile>,
    items: Vec<Item>,
    next: Option<String>,
    more: Paging,
    loading: bool,
}

pub struct UserView {
    id: u64,
    profile: Option<api::Profile>,
    tab: api::Tab,
    tabs: HashMap<api::Tab, Vec<Item>>,
    next: HashMap<api::Tab, String>,
    tab_failed: Option<api::Tab>,
    tab_loading: bool,
    more: bool,
    links: Vec<api::Link>,
    likes: Vec<Item>,
    followings: Vec<api::Profile>,
    followers: Vec<api::Profile>,
    fans: Vec<api::Profile>,
    fans_at: usize,
    comments: Vec<api::UserComment>,
    loading: bool,
}

impl UserView {
    fn items(&self) -> &[Item] {
        self.tabs
            .get(&self.tab)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    Tracks,
    People,
    Albums,
    Playlists,
}

impl Scope {
    pub const SHOWN: [Scope; 5] = [
        Scope::All,
        Scope::Tracks,
        Scope::People,
        Scope::Albums,
        Scope::Playlists,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Scope::All => crate::i18n::tr("All"),
            Scope::Tracks => crate::i18n::tr("Tracks"),
            Scope::People => crate::i18n::tr("People"),
            Scope::Albums => crate::i18n::tr("Albums"),
            Scope::Playlists => crate::i18n::tr("Playlists"),
        }
    }
}

pub struct SearchView {
    generation: Rc<()>,
    pending: usize,
    failed_sections: usize,
    query: String,
    scope: Scope,
    found: api::Found,
    loading: bool,
    next: HashMap<api::SearchKind, String>,
    more: Paging,
}

impl SearchView {
    fn items(&self) -> &[Item] {
        match self.scope {
            Scope::Albums => &self.found.albums,
            Scope::Playlists => &self.found.playlists,
            _ => &self.found.tracks,
        }
    }

    /// What scrolling on loads more of.
    fn kind(&self) -> Option<api::SearchKind> {
        match self.scope {
            Scope::All => None,
            Scope::Tracks => Some(api::SearchKind::Tracks),
            Scope::People => Some(api::SearchKind::People),
            Scope::Albums => Some(api::SearchKind::Albums),
            Scope::Playlists => Some(api::SearchKind::Playlists),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Off,
    All,
    One,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Loading,
    Ready,
    Cached,
    Failed,
    SessionUnverified,
}

pub struct Root {
    page: Page,
    state: State,
    session: Arc<Session>,
    library: Library,
    images: HashMap<String, Thumbs>,
    wanted: std::cell::RefCell<Vec<String>>,
    frame: u64,
    heroes: HashMap<String, Arc<RenderImage>>,
    profile: profile::State,
    ambients: HashMap<String, (Arc<RenderImage>, Arc<RenderImage>)>,
    ambient_live: Cell<bool>,
    /// Set while a karaoke line is filling, for full-rate frames.
    karaoke_live: Cell<bool>,
    ambient_tick: bool,
    active: bool,
    polls: u32,
    epoch: Instant,
    scale: f32,
    requested: HashSet<String>,
    image_failures: HashMap<String, u8>,
    action_windows: HashMap<usize, crate::web::Control>,
    action_seq: usize,
    sign_in_window: Option<crate::web::Control>,
    pending_login: Option<crate::api::Credentials>,
    cache_revision: u64,
    #[cfg(target_os = "windows")]
    restore_on_sign_in: bool,
    prefetching: HashSet<u64>,
    prefetched: HashMap<u64, Prefetched>,
    waves: cache::Cache<Vec<f32>>,
    comment: Comment,
    copied: Option<u64>,
    menu: Option<menu::Menu>,
    last_failure: Option<String>,
    chat: messages::Chat,
    entity_editor: Option<edit::Editor>,
    peek: peek::Peek,
    menu_stamp: usize,
    reposted: HashSet<u64>,
    reposted_sets: HashSet<u64>,
    own_playlists: Option<Vec<api::OwnPlaylist>>,
    pending_likes: HashMap<u64, bool>,
    pending_actions: HashSet<String>,
    playlist_writes: HashSet<u64>,
    own_loading: bool,
    copy_stamp: usize,
    liked_sets: HashSet<String>,
    start_ratio: Option<f32>,

    wave_scrub: Option<WaveScrub>,
    wave_hover: Option<(String, f32)>,
    wave_live: Cell<Option<(u64, Instant)>>,
    audio: Audio,
    now: Option<NowPlaying>,
    status: Status,
    /// When `status` last changed, to estimate the position between polls.
    status_at: Instant,
    lyrics_open: bool,
    lyrics: HashMap<u64, lyrics::Fetched>,
    lyric_view: lyrics::View,
    eq_view: equalizer::View,
    queue_view: up_next::View,
    playlist_name: gpui::Entity<input::TextInput>,
    /// The profile's Playlists tab asks for a new playlist's name.
    playlist_draft: bool,
    progress_bounds: Rc<Cell<Bounds<Pixels>>>,
    scrub: Option<f32>,
    shuffle: bool,
    repeat: Repeat,
    volume: volume::Volume,
    fades: fade::Fades,
    home_scroll: scroll::Smooth,
    shelf_scrolls: std::cell::RefCell<HashMap<String, gpui::ScrollHandle>>,
    swipe: swipe::Swipe,
    lazy: lazy::Store,
    feed_scroll: scroll::Smooth,
    detail_scroll: scroll::Smooth,
    settings_scroll: scroll::Smooth,
    settings_closed: HashSet<&'static str>,
    history: Vec<Page>,
    forward: Vec<Page>,
    feed_more: Paging,
    switch_spans: switch::Spans,
    viewport: f32,
    people_counts: Option<(u64, [Option<u64>; 3])>,
    grid_width: Rc<std::cell::Cell<f32>>,
    library_view: LibraryView,
    likes_grid: bool,
    viewport_h: f32,
    sticky: side::Sticky,
    feed_side: bool,
    settings: crate::settings::Settings,
    applied: crate::settings::Settings,
    updating: Updating,
    checked_at: Option<std::time::Instant>,
    /// The last check that got an answer.
    update_known: Option<Instant>,
    settings_open: bool,
    settings_screen: settings::Screen,
    rpc_details: gpui::Entity<input::TextInput>,
    rpc_state: gpui::Entity<input::TextInput>,
    icon_images: Vec<[Arc<gpui::Image>; 2]>,
    fetched: HashMap<Page, Instant>,
    refreshing: Option<Page>,
    zoom: f32,
    zoom_now: f32,
    zoom_changed: Option<Instant>,
    zoom_task: Option<gpui::Task<()>>,
    hwnd: Option<isize>,
    tray: Option<crate::tray::Tray>,
    taskbar: Option<crate::taskbar::Taskbar>,
    media: Option<crate::media::Media>,
    focus: gpui::FocusHandle,
    discord: crate::discord::Discord,
    notifications: Vec<api::Notification>,
    notices_loading: bool,
    notice_popup: bool,
    notice_filter: Option<api::Notice>,
    filter_menu: bool,
    profile_menu: bool,
    bell_hovered: Rc<Cell<bool>>,
    bar_room: Rc<Cell<(f32, f32, f32)>>,
    selection: Option<select::Selection>,
    picture: picture::Picture,
    track_view: Option<TrackView>,
    playlist_view: Option<PlaylistView>,
    sets: cache::Cache<api::PlaylistDetail>,
    people_view: Option<PeopleView>,
    playlist_urns: std::cell::RefCell<HashMap<u64, String>>,
    /// The cover of each page a list links to, so it starts loading as the page opens.
    page_art: std::cell::RefCell<HashMap<Page, String>>,
    suggested_offset: usize,
    user_view: Option<UserView>,
    search_view: Option<SearchView>,
    search_input: gpui::Entity<input::TextInput>,
    suggest: suggest::Suggest,
    likes_view: Option<LikesView>,
    likes_filter: gpui::Entity<input::TextInput>,
    library_filter: gpui::Entity<input::TextInput>,
    width_input: gpui::Entity<input::TextInput>,
    library_query: String,
    playlist_kind: Owned,
    likes_query: String,
    placeholders: Option<bool>,
    field_hovered: Rc<Cell<bool>>,
}

struct Prefetched {
    at: Instant,
    hls: Arc<api::Hls>,
    head: Vec<Vec<u8>>,
}

pub struct WaveScrub {
    id: String,
    list: List,
    index: usize,
    current: bool,
    bounds: Bounds<Pixels>,
    ratio: f32,
}

pub struct Comment {
    input: gpui::Entity<input::TextInput>,
    track: Option<u64>,
    sending: bool,
    reply_at: Option<u64>,
    reply: Option<u64>,
}

gpui::actions!(
    player,
    [
        TogglePlay,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        CopySelection,
        NextTrack,
        PreviousTrack,
        SeekForward,
        SeekBackward,
        VolumeUp,
        VolumeDown,
        ToggleMute,
        ToggleLike,
        ToggleShuffle,
        CycleRepeat,
        ShowQueue,
        FocusSearch,
        GoBack,
        GoForward
    ]
);

/// Jumps to this many tenths of the track.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = player, no_json)]
struct SeekTenth(u8);

const ZOOM_MIN: f32 = 0.5;
const ZOOM_MAX: f32 = 1.5;
const ZOOM_STEP: f32 = 0.1;
const ZOOM_TOAST: Duration = Duration::from_millis(1400);

/// The site's own shortcuts. The letters are bound by their Russian layout keys as well.
fn shortcuts() -> Vec<gpui::KeyBinding> {
    use gpui::KeyBinding;
    let context = Some("Player && !TextInput");
    let mut keys = vec![
        KeyBinding::new("shift-right", NextTrack, context),
        KeyBinding::new("shift-left", PreviousTrack, context),
        KeyBinding::new("right", SeekForward, context),
        KeyBinding::new("left", SeekBackward, context),
        KeyBinding::new("shift-up", VolumeUp, context),
        KeyBinding::new("shift-down", VolumeDown, context),
    ];
    for key in ["m", "ь"] {
        keys.push(KeyBinding::new(key, ToggleMute, context));
    }
    for key in ["l", "д"] {
        keys.push(KeyBinding::new(key, ToggleLike, context));
    }
    for key in ["q", "й"] {
        keys.push(KeyBinding::new(key, ShowQueue, context));
    }
    for key in ["s", "ы"] {
        keys.push(KeyBinding::new(key, FocusSearch, context));
    }
    for key in ["shift-l", "shift-д"] {
        keys.push(KeyBinding::new(key, CycleRepeat, context));
    }
    for key in ["shift-s", "shift-ы"] {
        keys.push(KeyBinding::new(key, ToggleShuffle, context));
    }
    for (tenth, key) in ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
        .into_iter()
        .enumerate()
    {
        keys.push(KeyBinding::new(key, SeekTenth(tenth as u8), context));
    }
    keys
}

pub fn bind_keys(cx: &mut gpui::App) {
    input::bind(cx);
    cx.bind_keys([
        gpui::KeyBinding::new("space", TogglePlay, Some("Player && !TextInput")),
        gpui::KeyBinding::new("ctrl-c", CopySelection, Some("Player && !TextInput")),
        gpui::KeyBinding::new("alt-left", GoBack, Some("Player && !TextInput")),
        gpui::KeyBinding::new("alt-right", GoForward, Some("Player && !TextInput")),
        gpui::KeyBinding::new("ctrl-=", ZoomIn, None),
        gpui::KeyBinding::new("ctrl-+", ZoomIn, None),
        gpui::KeyBinding::new("ctrl-shift-=", ZoomIn, None),
        gpui::KeyBinding::new("ctrl--", ZoomOut, None),
        gpui::KeyBinding::new("ctrl-0", ZoomReset, None),
    ]);
    cx.bind_keys(shortcuts());
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        gpui::KeyBinding::new("cmd-c", CopySelection, Some("Player && !TextInput")),
        gpui::KeyBinding::new("cmd-=", ZoomIn, None),
        gpui::KeyBinding::new("cmd-+", ZoomIn, None),
        gpui::KeyBinding::new("cmd-shift-=", ZoomIn, None),
        gpui::KeyBinding::new("cmd--", ZoomOut, None),
        gpui::KeyBinding::new("cmd-0", ZoomReset, None),
    ]);
}

#[derive(Default)]
pub struct NowPlaying {
    queue: Vec<Item>,
    original: Vec<Item>,
    index: usize,
    loading: bool,
    failed: bool,
    protected: bool,
    /// Where the track stopped when it failed.
    resume_ms: u64,
    /// The queue moved here by itself, so a track that can't play is skipped.
    auto: bool,
    skipped: u8,
    revived: Option<Instant>,
    request: u64,
    queue_id: u64,
    waiting: bool,
    history_pending: bool,
    source: Option<List>,
    tab: Option<(u64, api::Tab)>,
    more: Option<Continuation>,
    autoplay: bool,
}

struct Continuation {
    user: u64,
    next: Option<String>,
    started: bool,
    loading: bool,
    resume: bool,
}

const QUEUE_AHEAD: usize = 3;

impl Root {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::lottie::set_scale(window.scale_factor());
        crate::lottie::warm(&[14., 15., 16., 18.]);
        let zoom = crate::settings::load()
            .zoom
            .unwrap_or(1.)
            .clamp(ZOOM_MIN, ZOOM_MAX);
        if (zoom - 1.).abs() > 0.001 {
            window.set_zoom(zoom, cx);
        }
        let mut root = Self {
            page: Page::Home,
            state: State::Loading,
            session: Arc::new(account::saved_session(token::load())),
            library: Library::default(),
            images: HashMap::new(),
            wanted: std::cell::RefCell::new(Vec::new()),
            frame: 0,
            heroes: HashMap::new(),
            profile: profile::State::default(),
            ambients: HashMap::new(),
            ambient_live: Cell::new(false),
            karaoke_live: Cell::new(false),
            ambient_tick: false,
            active: true,
            polls: 0,
            epoch: Instant::now(),
            scale: 1.,
            requested: HashSet::new(),
            image_failures: HashMap::new(),
            action_windows: HashMap::new(),
            action_seq: 0,
            sign_in_window: None,
            pending_login: None,
            cache_revision: 0,
            #[cfg(target_os = "windows")]
            restore_on_sign_in: false,
            waves: cache::Cache::new(4 * 1024 * 1024),
            comment: Comment {
                input: cx.new(|cx| {
                    input::TextInput::new(crate::i18n::tr("Write a comment"), COMMENT_MAX, cx)
                }),
                track: None,
                sending: false,
                reply_at: None,
                reply: None,
            },
            copied: None,
            menu: None,
            last_failure: None,
            chat: messages::Chat::default(),
            entity_editor: None,
            peek: peek::Peek::default(),
            menu_stamp: 0,
            reposted: HashSet::new(),
            reposted_sets: HashSet::new(),
            own_playlists: None,
            pending_likes: HashMap::new(),
            pending_actions: HashSet::new(),
            playlist_writes: HashSet::new(),
            own_loading: false,
            copy_stamp: 0,
            liked_sets: HashSet::new(),
            start_ratio: None,

            wave_scrub: None,
            wave_hover: None,
            wave_live: Cell::new(None),
            prefetching: HashSet::new(),
            prefetched: HashMap::new(),
            audio: Audio::new(),
            now: None,
            status: Status::default(),
            progress_bounds: Rc::new(Cell::new(Bounds::default())),
            scrub: None,
            shuffle: false,
            repeat: Repeat::Off,
            volume: volume::Volume::new(None),
            fades: fade::Fades::default(),
            home_scroll: scroll::Smooth::default(),
            shelf_scrolls: std::cell::RefCell::new(HashMap::new()),
            swipe: Default::default(),
            lazy: Default::default(),
            feed_scroll: scroll::Smooth::default(),
            detail_scroll: scroll::Smooth::default(),
            settings_scroll: scroll::Smooth::default(),
            settings_closed: HashSet::new(),
            history: Vec::new(),
            forward: Vec::new(),
            feed_more: Paging::default(),
            switch_spans: Default::default(),
            viewport: 0.,
            people_counts: None,
            grid_width: Rc::default(),
            library_view: LibraryView::default(),
            likes_grid: true,
            viewport_h: 0.,
            sticky: Default::default(),
            feed_side: false,
            settings: crate::settings::load(),
            applied: crate::settings::load(),
            updating: Updating::Idle,
            checked_at: None,
            update_known: None,
            settings_open: false,
            status_at: Instant::now(),
            lyrics_open: false,
            lyrics: HashMap::new(),
            lyric_view: lyrics::View::default(),
            eq_view: equalizer::View::default(),
            queue_view: up_next::View::default(),
            playlist_draft: false,
            playlist_name: cx
                .new(|cx| input::TextInput::new(crate::i18n::tr("New playlist"), 100, cx)),
            settings_screen: settings::Screen::Main,
            rpc_details: cx
                .new(|cx| input::TextInput::new("{title}", crate::settings::TEMPLATE_MAX, cx)),
            width_input: cx.new(|cx| input::TextInput::new("1240", 4, cx)),
            rpc_state: cx
                .new(|cx| input::TextInput::new("{artist}", crate::settings::TEMPLATE_MAX, cx)),
            icon_images: settings::icon_images(window.scale_factor()),
            fetched: HashMap::new(),
            refreshing: None,
            zoom,
            zoom_now: zoom,
            zoom_changed: None,
            zoom_task: None,
            hwnd: crate::native::hwnd(window),
            tray: None,
            taskbar: crate::native::hwnd(window).and_then(crate::taskbar::Taskbar::new),
            media: crate::native::hwnd(window).and_then(crate::media::Media::new),
            discord: crate::discord::Discord::new(),
            notifications: Vec::new(),
            notices_loading: false,
            notice_popup: false,
            notice_filter: None,
            filter_menu: false,
            profile_menu: false,
            bell_hovered: Rc::new(Cell::new(false)),
            bar_room: Rc::new(Cell::new((0., 0., 0.))),
            selection: None,
            picture: Default::default(),
            track_view: None,
            playlist_view: None,
            sets: cache::Cache::new(32 * 1024 * 1024),
            people_view: None,
            playlist_urns: std::cell::RefCell::new(HashMap::new()),
            page_art: Default::default(),
            suggested_offset: 0,
            user_view: None,
            search_view: None,
            suggest: Default::default(),
            search_input: cx.new(|cx| {
                input::TextInput::new(crate::i18n::tr("Search or paste a link"), SEARCH_MAX, cx)
            }),
            likes_view: None,
            likes_filter: cx
                .new(|cx| input::TextInput::new(crate::i18n::tr("Filter"), SEARCH_MAX, cx)),
            likes_query: String::new(),
            library_filter: cx
                .new(|cx| input::TextInput::new(crate::i18n::tr("Filter"), SEARCH_MAX, cx)),
            library_query: String::new(),
            playlist_kind: Owned::All,
            placeholders: None,
            field_hovered: Rc::new(Cell::new(false)),
            focus: cx.focus_handle(),
        };
        window.focus(&root.focus, cx);
        root.volume = volume::Volume::new(root.settings.volume);
        root.restore_volume();
        #[cfg(target_os = "windows")]
        if !root.signed_in_now() {
            root.retry_saved_session(cx);
        }
        root.load(cx);
        root.watch_audio(cx);
        root.watch_updates(cx);
        root.apply_settings(cx);
        let (details, state) = (
            root.settings.discord.details.clone(),
            root.settings.discord.state.clone(),
        );
        root.rpc_details
            .update(cx, |input, cx| input.set_text(&details, cx));
        root.rpc_state
            .update(cx, |input, cx| input.set_text(&state, cx));
        let width = root
            .settings
            .content_width
            .unwrap_or(crate::settings::CONTENT_WIDTH)
            .to_string();
        root.width_input
            .update(cx, |input, cx| input.set_text(&width, cx));
        let handle = cx.entity().downgrade();
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() && window.focused(cx).is_none() {
                window.focus(&this.focus, cx);
            }
            cx.notify()
        })
        .detach();
        window.on_window_should_close(cx, move |_, cx| {
            let Some(root) = handle.upgrade() else {
                return true;
            };
            let root = root.read(cx);
            match (
                root.settings.general.close_to_tray && root.tray.is_some(),
                root.hwnd,
            ) {
                (true, Some(hwnd)) => {
                    crate::native::hide(hwnd);
                    false
                }
                _ => true,
            }
        });
        if root.settings.general.start_minimized {
            match (root.tray.is_some(), root.hwnd) {
                (true, Some(hwnd)) => crate::native::hide(hwnd),
                _ => window.minimize_window(),
            }
        }
        root
    }

    fn zoom_to(&mut self, target: f32, window: &mut Window, cx: &mut Context<Self>) {
        let target =
            ((target.clamp(ZOOM_MIN, ZOOM_MAX) * 100.).round() / 100.).clamp(ZOOM_MIN, ZOOM_MAX);
        self.zoom_changed = Some(Instant::now());
        cx.notify();
        if (target - self.zoom).abs() < 0.001 {
            return;
        }
        self.zoom = target;
        self.settings.zoom = ((target - 1.).abs() > 0.001).then_some(target);
        self.save_settings(cx);
        if self.zoom_task.is_some() {
            return;
        }
        self.zoom_task = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(8))
                    .await;
                let done = this
                    .update_in(cx, |this, window, cx| {
                        let gap = this.zoom - this.zoom_now;
                        let done = gap.abs() < 0.002;
                        this.zoom_now = if done {
                            this.zoom
                        } else {
                            this.zoom_now + gap * 0.28
                        };
                        window.set_zoom(this.zoom_now, cx);
                        if done {
                            this.zoom_task = None;
                        }
                        done
                    })
                    .unwrap_or(true);
                if done {
                    break;
                }
            }
        }));
    }

    fn zoom_driver(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity().downgrade();
        gpui::canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let entity = entity.clone();
                window.on_mouse_event(move |event: &gpui::ScrollEvent, phase, window, cx| {
                    if phase != gpui::DispatchPhase::Capture || !event.modifiers.secondary(cx) {
                        return;
                    }
                    cx.stop_propagation();
                    let steps = match event.delta {
                        gpui::ScrollDelta::Lines(lines) => lines.y.signum(),
                        gpui::ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / 120.,
                    };
                    if steps == 0. {
                        return;
                    }
                    entity
                        .update(cx, |this, cx| {
                            this.zoom_to(this.zoom + steps * ZOOM_STEP, window, cx)
                        })
                        .ok();
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn zoom_toast(&self, window: &mut Window) -> Option<impl IntoElement + use<>> {
        let elapsed = self.zoom_changed?.elapsed();
        if elapsed > ZOOM_TOAST {
            return None;
        }
        window.request_animation_frame();
        let left = (ZOOM_TOAST - elapsed).as_secs_f32();
        let shown = (left / 0.25).min(elapsed.as_secs_f32() / 0.12).min(1.);
        Some(
            div()
                .absolute()
                .top(px(64.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .opacity(shown)
                .child(
                    div()
                        .relative()
                        .px(px(14.))
                        .py(px(6.))
                        .rounded_full()
                        .border_1()
                        .border_color(theme::stroke())
                        .bg(theme::fade(
                            theme::mix(theme::bg(), theme::card(), 0.5),
                            0.96,
                        ))
                        .text_size(px(13.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(theme::fg())
                        .child(format!("{}%", (self.zoom * 100.).round() as i32)),
                ),
        )
    }

    fn settle(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.refreshing == Some(page) {
            self.refreshing = None;
            cx.notify();
        }
    }

    fn reload(&mut self, page: Page, cx: &mut Context<Self>) {
        match page {
            Page::Track(id) => self.load_track(id, true, cx),
            Page::User(id) => {
                self.load_user(id, true, cx);
                self.refresh_tabs(cx);
            }
            Page::Playlist(key) => self.load_playlist(key, true, cx),
            Page::People(kind, id) => self.load_people(kind, id, true, cx),
            _ => {}
        }
    }

    fn refresh_page(&mut self, cx: &mut Context<Self>) {
        if self.refreshing.is_some() || self.state == State::Loading {
            return;
        }
        if self.state != State::Ready {
            self.load(cx);
            return;
        }
        let page = self.page;
        self.refreshing = Some(page);
        self.requested.retain(|key| !key.starts_with("set:"));
        self.own_playlists = None;
        cx.notify();
        match page {
            Page::Home | Page::Feed => self.refresh_library(cx),
            Page::Notifications => {
                self.load_notifications(cx);
                self.refreshing = None;
            }
            Page::Messages(other) => {
                self.load_conversations(cx);
                self.enter_messages(other, cx);
                self.refreshing = None;
            }
            Page::User(_)
                if self
                    .user_view
                    .as_ref()
                    .is_some_and(|v| v.tab_failed == Some(v.tab)) =>
            {
                self.refreshing = None;
                if let Some(v) = &self.user_view {
                    self.load_tab(v.tab, v.next.get(&v.tab).cloned(), cx);
                }
            }
            Page::Library(_) => {
                if self
                    .likes_view
                    .as_ref()
                    .is_some_and(|v| v.failed && v.next.is_some())
                {
                    self.refreshing = None;
                    self.load_likes(true, cx);
                    return;
                }
                self.load_likes(false, cx);
                self.load_library_view(cx);
                self.refreshing = None;
            }
            Page::Search => {
                self.refreshing = None;
                if let Some(v) = &self.search_view {
                    self.search_for(v.query.clone(), cx);
                }
            }
            _ => {
                self.refresh_liked(cx);
                self.reload(page, cx);
            }
        }
    }

    fn refresh_liked(&mut self, cx: &mut Context<Self>) {
        if self.library.user_id.is_none() {
            return;
        }
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let liked = cx
                .background_executor()
                .spawn(async move { session.liked_ids() })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                if let Ok(liked) = liked {
                    this.library.liked = liked;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn refresh_library(&mut self, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let old = self.library.clone();
        cx.spawn(async move |this, cx| {
            let request_session = session.clone();
            let result = cx
                .background_executor()
                .spawn(async move { request_session.library(&old) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&session) || this.state != State::Ready {
                    return;
                }
                match result {
                    Ok(library) => {
                        this.library = library;
                        this.cache_account(cx);
                        this.fetch_images(cx);
                        this.fetch_waves(cx);
                        let feed = this.library.feed.clone();
                        this.request_sets(&feed, cx);
                    }
                    Err(ApiError::Unauthorized) => this.state = State::SessionUnverified,
                    Err(_) if this.library.account.is_some() => this.state = State::Cached,
                    Err(_) => {}
                }
                this.settle(Page::Home, cx);
                this.settle(Page::Feed, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn forget_unliked(&mut self, track: u64) {
        let gone = |item: &Item| item.track_id == Some(track);
        let own = self.library.user_id;
        if let Some(view) = self
            .people_view
            .as_mut()
            .filter(|view| view.kind == People::Likes && Some(view.id) == own)
        {
            view.items.retain(|item| !gone(item));
        }
        if let Some(view) = self.user_view.as_mut().filter(|view| Some(view.id) == own) {
            view.likes.retain(|item| !gone(item));
        }
        if let Some(view) = self.likes_view.as_mut() {
            view.items.retain(|item| !gone(item));
        }
        if let Some(shelf) = self
            .library
            .shelves
            .iter_mut()
            .find(|shelf| shelf.id == "likes")
        {
            shelf.items.retain(|item| !gone(item));
        }
    }

    /// Shows a like or unlike everywhere the account's likes are listed, right away rather
    /// than on the next visit: the profile's Likes tab and side panel, the Likes page and the
    /// library shelf, and the like counts.
    fn reflect_like(&mut self, track: u64, liked: bool) {
        let Some(own) = self.library.user_id else {
            return;
        };
        let item = if liked { self.known_item(track) } else { None };
        let is = |item: &Item| item.track_id == Some(track);
        let apply = |list: &mut Vec<Item>, cap: Option<usize>| -> bool {
            let had = list.iter().any(is);
            if liked && !had {
                let Some(item) = item.clone() else {
                    return false;
                };
                list.insert(0, item);
                if let Some(cap) = cap {
                    list.truncate(cap);
                }
                true
            } else if !liked && had {
                list.retain(|item| !is(item));
                true
            } else {
                false
            }
        };
        let step = |count: &mut Option<u64>| {
            if let Some(n) = count {
                *n = if liked { *n + 1 } else { n.saturating_sub(1) };
            }
        };
        // Callers only reflect real changes, so the counts move even for a track not listed.
        if let Some(view) = self.user_view.as_mut().filter(|view| view.id == own) {
            let cap = view.likes.len().max(3);
            apply(&mut view.likes, Some(cap));
            if let Some(list) = view.tabs.get_mut(&api::Tab::Likes) {
                apply(list, None);
            }
            if let Some(profile) = view.profile.as_mut() {
                step(&mut profile.likes);
            }
        }
        if let Some(view) = self
            .people_view
            .as_mut()
            .filter(|view| view.kind == People::Likes && view.id == own)
        {
            apply(&mut view.items, None);
        }
        if let Some(view) = self.likes_view.as_mut() {
            apply(&mut view.items, None);
        }
        if let Some(shelf) = self
            .library
            .shelves
            .iter_mut()
            .find(|shelf| shelf.id == "likes")
        {
            apply(&mut shelf.items, None);
        }
        if let Some(account) = self.library.account.as_mut() {
            step(&mut account.likes);
        }
    }

    /// A track the app already shows somewhere, to list it as liked without a request.
    fn known_item(&self, track: u64) -> Option<Item> {
        let is = |item: &&Item| item.track_id == Some(track);
        let now = self
            .now
            .as_ref()
            .into_iter()
            .flat_map(|now| now.queue.iter());
        let user = self
            .user_view
            .iter()
            .flat_map(|view| view.tabs.values().flatten().chain(&view.likes));
        let people = self.people_view.iter().flat_map(|view| view.items.iter());
        let likes = self.likes_view.iter().flat_map(|view| view.items.iter());
        let shelves = self
            .library
            .shelves
            .iter()
            .flat_map(|shelf| shelf.items.iter());
        now.chain(user)
            .chain(people)
            .chain(likes)
            .chain(shelves)
            .find(is)
            .cloned()
    }

    fn mark_likes_stale(&mut self) {
        if let Some(own) = self.library.user_id {
            self.fetched.remove(&Page::People(People::Likes, own));
            self.fetched.remove(&Page::User(own));
        }
    }

    fn load_track(&mut self, id: u64, quiet: bool, cx: &mut Context<Self>) {
        self.fetched.insert(Page::Track(id), Instant::now());
        if quiet && self.track_view.as_ref().is_some_and(|view| view.id == id) {
            self.fetch_track(id, true, cx);
            return;
        }
        self.prefetch_hero(Page::Track(id), cx);
        self.track_view = Some(TrackView {
            id,
            detail: None,
            comments: Vec::new(),
            timed: Vec::new(),
            related: Vec::new(),
            likers: Vec::new(),
            loading: true,
            expanded: false,
            sort: api::CommentSort::Newest,
            comment_likes: HashMap::new(),
        });
        self.fetch_track(id, false, cx);
    }

    fn fetch_track(&mut self, id: u64, quiet: bool, cx: &mut Context<Self>) {
        let sort = self
            .track_view
            .as_ref()
            .map_or(api::CommentSort::Newest, |view| view.sort);
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let (detail, comments, related, likers, comment_likes, timed) = cx
                .background_executor()
                .spawn(async move {
                    std::thread::scope(|scope| {
                        let detail = scope.spawn(|| session.track(id).ok());
                        let related = scope.spawn(|| session.related(id));
                        let likers = scope.spawn(|| session.likers(id, 50));
                        let timed = scope.spawn(|| session.timed_comments(id));
                        let comments = session.comments(id, sort);
                        let timed = joined(timed);
                        let ids: Vec<u64> = comments
                            .iter()
                            .chain(&timed)
                            .map(|comment| comment.id)
                            .collect::<HashSet<u64>>()
                            .into_iter()
                            .collect();
                        let comment_likes = session.comment_likes(id, &ids);
                        (
                            joined(detail),
                            comments,
                            joined(related),
                            joined(likers),
                            comment_likes,
                            timed,
                        )
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                this.settle(Page::Track(id), cx);
                if quiet && detail.is_none() {
                    return;
                }
                let Some(view) = this.track_view.as_mut().filter(|view| view.id == id) else {
                    return;
                };
                let mut images: Vec<String> = Vec::new();
                let mut waves: Vec<String> = Vec::new();
                for item in detail.iter().map(|detail| &detail.item).chain(&related) {
                    images.extend(item.artwork.clone());
                    waves.extend(item.waveform.clone());
                }
                images.extend(
                    comments
                        .iter()
                        .chain(&timed)
                        .filter_map(|comment| comment.avatar.clone()),
                );
                let hero = detail
                    .as_ref()
                    .and_then(|detail| detail.item.artwork.clone());
                view.detail = detail;
                if view.sort == sort {
                    view.comments = comments;
                }
                view.timed = timed;
                view.related = related;
                view.likers = likers;
                view.comment_likes = comment_likes;
                view.loading = false;
                this.request_images(images, cx);
                this.request_waves(waves, cx);
                if let Some(url) = hero {
                    this.request_hero(url, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn sort_comments(&mut self, sort: api::CommentSort, cx: &mut Context<Self>) {
        let Some(view) = self.track_view.as_mut() else {
            return;
        };
        if view.sort == sort {
            return;
        }
        view.sort = sort;
        let id = view.id;
        self.reload_comments(id, cx);
    }

    fn reload_comments(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(sort) = self
            .track_view
            .as_ref()
            .filter(|view| view.id == id)
            .map(|view| view.sort)
        else {
            return;
        };
        cx.notify();
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let (comments, likes) = cx
                .background_executor()
                .spawn(async move {
                    let comments = session.comments(id, sort);
                    let ids: Vec<u64> = comments.iter().map(|comment| comment.id).collect();
                    let likes = session.comment_likes(id, &ids);
                    (comments, likes)
                })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let Some(view) = this
                    .track_view
                    .as_mut()
                    .filter(|view| view.id == id && view.sort == sort)
                else {
                    return;
                };
                let images: Vec<String> = comments
                    .iter()
                    .filter_map(|comment| comment.avatar.clone())
                    .collect();
                view.comments = comments;
                view.comment_likes.extend(likes);
                this.request_images(images, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn toggle_comment_like(&mut self, comment: u64, window: &mut Window, cx: &mut Context<Self>) {
        let parent = window.bounds();
        if self.library.user_id.is_none() {
            self.sign_in(window, cx);
            return;
        }
        let Some(view) = self.track_view.as_mut() else {
            return;
        };
        let track = view.id;
        let key = format!("comment:{comment}");
        if !self.pending_actions.insert(key.clone()) {
            return;
        }
        let entry = view.comment_likes.entry(comment).or_insert((0, false));
        let liked = !entry.1;
        *entry = (
            if liked {
                entry.0 + 1
            } else {
                entry.0.saturating_sub(1)
            },
            liked,
        );
        cx.notify();
        self.perform(
            move |session| session.comment_like_action(track, comment, liked),
            parent,
            cx,
            move |this, done, _| {
                this.pending_actions.remove(&key);
                if done {
                    return;
                }
                if let Some(entry) = this
                    .track_view
                    .as_mut()
                    .filter(|view| view.id == track)
                    .and_then(|view| view.comment_likes.get_mut(&comment))
                {
                    *entry = (
                        if liked {
                            entry.0.saturating_sub(1)
                        } else {
                            entry.0 + 1
                        },
                        !liked,
                    );
                }
            },
        );
    }

    fn reply_comment(
        &mut self,
        track: u64,
        comment: u64,
        permalink: String,
        at: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_comment(track, window, cx);
        if self.comment.track != Some(track) {
            return;
        }
        self.comment.reply = Some(comment);
        self.comment.reply_at = Some(at);
        let text = format!("@{permalink} ");
        self.comment
            .input
            .update(cx, |input, cx| input.set_text(&text, cx));
        cx.notify();
    }

    fn playlist_page(&self, urn: &str) -> Page {
        let key = urn.bytes().fold(0xcbf29ce484222325u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
        self.playlist_urns
            .borrow_mut()
            .entry(key)
            .or_insert_with(|| urn.to_owned());
        Page::Playlist(key)
    }

    fn item_page(&self, item: &Item) -> Option<Page> {
        let page = match item.track_id {
            Some(id) => Some(Page::Track(id)),
            None if item.id.contains("playlist") => Some(self.playlist_page(&item.id)),
            None => None,
        }?;
        if let Some(url) = &item.artwork {
            let mut known = self.page_art.borrow_mut();
            if known.len() > 4000 {
                known.clear();
            }
            known.entry(page).or_insert_with(|| url.clone());
        }
        Some(page)
    }

    /// Starts loading the big cover of a page being opened, before the page itself is in.
    fn prefetch_hero(&mut self, page: Page, cx: &mut Context<Self>) {
        let url = self.page_art.borrow().get(&page).cloned();
        if let Some(url) = url {
            self.request_hero(url, cx);
        }
    }

    /// A big cover: the small copy until the sharp one is in, which then fades in over it
    /// instead of swapping at once.
    fn hero_art(&self, url: Option<&String>, size: f32, radius: f32) -> AnyElement {
        let sharp = url.and_then(|url| self.heroes.get(url).cloned());
        let (Some(url), Some(sharp)) = (url, sharp) else {
            return artwork(self.image(url, size), size, radius);
        };
        let key = gpui::SharedString::from(format!("hero-in-{url}"));
        let base = self.image(Some(url), size);
        // Nothing to fade from: show it straight away.
        let initial = if base.is_some() { 0. } else { 1. };
        self.fades
            .glide(key.clone(), 1., Duration::from_millis(220), initial);
        let shown = self.fades.value_or(&key, 1.);
        if shown >= 0.999 || base.is_none() {
            return artwork(Some(sharp), size, radius);
        }
        div()
            .relative()
            .flex_none()
            .size(px(size))
            .child(artwork(base, size, radius))
            .child(div().absolute().inset_0().opacity(shown).child(artwork(
                Some(sharp),
                size,
                radius,
            )))
            .into_any_element()
    }

    fn load_playlist(&mut self, key: u64, quiet: bool, cx: &mut Context<Self>) {
        self.fetched.insert(Page::Playlist(key), Instant::now());
        self.prefetch_hero(Page::Playlist(key), cx);
        let keep = quiet
            && self
                .playlist_view
                .as_ref()
                .is_some_and(|view| view.key == key);
        if !keep {
            self.playlist_view = Some(PlaylistView {
                key,
                detail: None,
                owner: None,
                loading: true,
            });
        }
        let Some(urn) = self.playlist_urns.borrow().get(&key).cloned() else {
            return;
        };
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let detail = cx
                .background_executor()
                .spawn(async move { session.playlist(&urn, true).ok() })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                this.settle(Page::Playlist(key), cx);
                if keep && detail.is_none() {
                    return;
                }
                let Some(view) = this.playlist_view.as_mut().filter(|view| view.key == key) else {
                    return;
                };
                let mut images: Vec<String> = Vec::new();
                if let Some(detail) = &detail {
                    images.extend(detail.tracks.iter().filter_map(|item| item.artwork.clone()));
                    images.extend(detail.featured.iter().filter_map(|p| p.avatar.clone()));
                }
                let hero = detail
                    .as_ref()
                    .and_then(|detail| detail.item.artwork.clone());
                let owner = detail
                    .as_ref()
                    .and_then(|detail| detail.item.user_id)
                    .filter(|user| view.owner.as_ref().is_none_or(|owner| owner.id != *user));
                view.detail = detail;
                view.loading = false;
                if let Some(user) = owner {
                    this.load_playlist_owner(key, user, cx);
                }
                this.request_images(images, cx);
                if let Some(url) = hero {
                    this.request_hero(url, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn load_playlist_owner(&mut self, key: u64, user: u64, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { session.profile(user).ok() })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let Some(owner) = found else {
                    return;
                };
                let avatar = owner.avatar.clone();
                if let Some(view) = this.playlist_view.as_mut().filter(|view| view.key == key) {
                    view.owner = Some(owner);
                }
                if let Some(avatar) = avatar {
                    this.request_images(vec![avatar], cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn open_likes(&mut self, cx: &mut Context<Self>) {
        match self.library.user_id {
            Some(id) => self.open(Page::People(People::Likes, id), cx),
            None => self.open(Page::Library(Lib::Likes), cx),
        }
    }

    fn load_library_view(&mut self, cx: &mut Context<Self>) {
        if self.state == State::Cached {
            return;
        }
        let Some(user) = self.library.user_id else {
            return;
        };
        if self.library_view.loading {
            return;
        }
        self.library_view.loading = true;
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let (contexts, history, collection, following) = cx
                .background_executor()
                .spawn(async move {
                    std::thread::scope(|scope| {
                        let contexts = scope.spawn(|| session.contexts(LIBRARY_CONTEXTS));
                        let collection = scope.spawn(|| session.collection());
                        let following =
                            scope.spawn(|| session.library_followings(user, LIBRARY_FOLLOWING));
                        let history = scope.spawn(|| session.play_history(LIBRARY_HISTORY));
                        (
                            joined(contexts),
                            joined(history),
                            joined(collection),
                            joined(following),
                        )
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                if contexts.is_none()
                    && history.is_none()
                    && collection.is_none()
                    && following.is_none()
                {
                    this.library_view.loading = false;
                    cx.notify();
                    return;
                }
                // An empty response clears a section. A failed request keeps its last snapshot.
                let previous = std::mem::take(&mut this.library_view);
                let contexts = contexts.unwrap_or(previous.contexts);
                let history = history.unwrap_or(previous.history);
                let collection = collection.unwrap_or(previous.collection);
                let following = following.unwrap_or(previous.following);
                let mut images: Vec<String> = contexts
                    .iter()
                    .filter_map(|recent| match recent {
                        api::Recent::Item(item) => item.artwork.clone(),
                        api::Recent::User(user) => user.avatar.clone(),
                    })
                    .collect();
                images.extend(
                    collection
                        .playlists
                        .iter()
                        .chain(&collection.albums)
                        .chain(&collection.stations)
                        .filter_map(|item| item.artwork.clone()),
                );
                images.extend(following.iter().filter_map(|person| person.avatar.clone()));
                images.extend(history.iter().filter_map(|item| item.artwork.clone()));
                let waves: Vec<String> = history
                    .iter()
                    .filter_map(|item| item.waveform.clone())
                    .collect();
                this.request_waves(waves, cx);
                this.library_view = LibraryView {
                    contexts,
                    history,
                    collection,
                    following,
                    loading: false,
                    loaded: Some(Instant::now()),
                };
                this.cache_account(cx);
                this.request_images(images, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn load_people(&mut self, kind: People, id: u64, quiet: bool, cx: &mut Context<Self>) {
        self.fetched.insert(Page::People(kind, id), Instant::now());
        let keep = quiet
            && self
                .people_view
                .as_ref()
                .is_some_and(|view| view.kind == kind && view.id == id);
        if !keep {
            let (owner, avatar) = self
                .people_view
                .as_ref()
                .filter(|view| {
                    view.id == id && (view.kind == People::Likers) == (kind == People::Likers)
                })
                .map(|view| (view.owner.clone(), view.avatar.clone()))
                .unwrap_or_default();
            self.people_view = Some(PeopleView {
                kind,
                id,
                owner,
                avatar,
                people: Vec::new(),
                items: Vec::new(),
                next: None,
                more: Paging::default(),
                loading: true,
            });
        }
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let (owner, avatar, counts, (people, next), items) = cx
                .background_executor()
                .spawn(async move {
                    std::thread::scope(|scope| {
                        let head = scope.spawn(|| match kind {
                            People::Likers => session
                                .track(id)
                                .map(|detail| (detail.item.title, detail.item.artwork, None))
                                .unwrap_or_default(),
                            _ => session
                                .profile(id)
                                .map(|profile| {
                                    let counts =
                                        [profile.likes, profile.followings, profile.followers];
                                    (profile.name, profile.avatar, Some(counts))
                                })
                                .unwrap_or_default(),
                        });
                        let (people, items) = match people_kind(kind) {
                            None => ((Vec::new(), None), session.all_likes(id, 2000)),
                            Some(kind) => (
                                session.people_page(kind, id, None).unwrap_or_default(),
                                Vec::new(),
                            ),
                        };
                        let (owner, avatar, counts) = joined(head);
                        (owner, avatar, counts, people, items)
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                this.settle(Page::People(kind, id), cx);
                if keep && people.is_empty() && items.is_empty() {
                    return;
                }
                let Some(view) = this
                    .people_view
                    .as_mut()
                    .filter(|view| view.kind == kind && view.id == id)
                else {
                    return;
                };
                let images: Vec<String> = avatar.iter().cloned().collect();
                let waves = items
                    .iter()
                    .filter_map(|item| item.waveform.clone())
                    .collect();
                view.owner = (!owner.is_empty()).then_some(owner);
                if let Some(counts) = counts {
                    this.people_counts = Some((id, counts));
                }
                view.avatar = avatar;
                view.people = people;
                view.next = next;
                view.more = Paging::default();
                view.items = items;
                view.loading = false;
                this.request_images(images, cx);
                this.request_waves(waves, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn toggle_follow(&mut self, user: u64, window: &Window, cx: &mut Context<Self>) {
        if self.library.user_id.is_none() {
            self.sign_in(window, cx);
            return;
        }
        let follow = !self.library.followings.contains(&user);
        self.send_follow(user, follow, window.bounds(), cx);
    }

    fn send_follow(
        &mut self,
        user: u64,
        follow: bool,
        parent: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let key = format!("follow:{user}");
        if !self.pending_actions.insert(key.clone()) {
            return;
        }
        if follow {
            self.library.followings.insert(user);
        } else {
            self.library.followings.remove(&user);
        }
        cx.notify();
        self.perform(
            move |session| session.follow_action(user, follow),
            parent,
            cx,
            move |this, done, _| {
                this.pending_actions.remove(&key);
                if !done {
                    if follow {
                        this.library.followings.remove(&user);
                    } else {
                        this.library.followings.insert(user);
                    }
                }
            },
        );
    }

    fn refresh_suggested(&mut self, cx: &mut Context<Self>) {
        self.suggested_offset = (self.suggested_offset + 3) % 30;
        let offset = self.suggested_offset;
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let people = cx
                .background_executor()
                .spawn(async move { session.suggested(offset) })
                .await;
            if people.is_empty() {
                return;
            }
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let images = people.iter().filter_map(|p| p.avatar.clone()).collect();
                this.library.suggested = people;
                this.request_images(images, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn set_for(&self, key: u64) -> Option<Arc<api::PlaylistDetail>> {
        let urns = self.playlist_urns.borrow();
        urns.get(&key).and_then(|urn| self.sets.get(urn)).cloned()
    }

    fn set_detail(&self, item: &Item) -> Option<(u64, Arc<api::PlaylistDetail>)> {
        if item.track_id.is_some() {
            return None;
        }
        let set = self.sets.get(&item.id)?.clone();
        match self.playlist_page(&item.id) {
            Page::Playlist(key) => Some((key, set)),
            _ => None,
        }
    }

    fn playing_set(&self, item: &Item) -> bool {
        self.set_detail(item).is_some_and(|(key, _)| {
            self.now
                .as_ref()
                .is_some_and(|now| now.source == Some(List::Set(key)))
        })
    }

    fn play_set(&mut self, item: Item, cx: &mut Context<Self>) {
        if self.playing_set(&item) {
            self.toggle(cx);
            return;
        }
        if let Some((key, _)) = self.set_detail(&item) {
            self.play_list(List::Set(key), 0, cx);
            return;
        }
        let session = self.session.clone();
        let origin = session.clone();
        let urn = item.id.clone();
        cx.spawn(async move |this, cx| {
            let detail = cx
                .background_executor()
                .spawn(async move { session.playlist(&urn, false).ok() })
                .await;
            let Some(detail) = detail else {
                return;
            };
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let images = detail
                    .tracks
                    .iter()
                    .take(SET_ROWS)
                    .filter_map(|item| item.artwork.clone())
                    .collect();
                this.sets.store(item.id.clone(), detail);
                this.request_images(images, cx);
                if let Some((key, _)) = this.set_detail(&item) {
                    this.play_list(List::Set(key), 0, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn request_sets(&mut self, items: &[Item], cx: &mut Context<Self>) {
        let urns: Vec<String> = items
            .iter()
            .filter(|item| item.track_id.is_none() && item.id.contains("playlist"))
            .map(|item| item.id.clone())
            .filter(|urn| {
                self.sets.get(urn).is_none() && self.requested.insert(format!("set:{urn}"))
            })
            .collect();
        self.fetch_sets(urns, cx);
    }

    pub(super) fn playlist_changed(&mut self, playlist: u64, cx: &mut Context<Self>) {
        let urn = format!("soundcloud:playlists:{playlist}");
        self.fetched
            .retain(|page, _| !matches!(page, Page::Playlist(_)));
        if self.sets.get(&urn).is_some() {
            self.requested.insert(format!("set:{urn}"));
            self.fetch_sets(vec![urn.clone()], cx);
        } else {
            self.requested.remove(&format!("set:{urn}"));
        }
        let open = self
            .playlist_view
            .as_ref()
            .filter(|view| {
                view.detail
                    .as_ref()
                    .is_some_and(|detail| detail.item.id == urn)
            })
            .map(|view| view.key);
        if let Some(key) = open {
            self.load_playlist(key, true, cx);
        }
    }

    fn fetch_sets(&mut self, urns: Vec<String>, cx: &mut Context<Self>) {
        if urns.is_empty() {
            return;
        }
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            for urn in urns {
                if !this
                    .update(cx, |this, _| this.same_session(&origin))
                    .unwrap_or(false)
                {
                    return;
                }
                let fetch = urn.clone();
                let session = session.clone();
                let detail = cx
                    .background_executor()
                    .spawn(async move { session.playlist(&fetch, false).ok() })
                    .await;
                let alive = this.update(cx, |this, cx| {
                    if !this.same_session(&origin) {
                        return;
                    }
                    this.requested.remove(&format!("set:{urn}"));
                    let Some(detail) = detail else {
                        return;
                    };
                    let shown = detail.tracks.iter().take(SET_ROWS);
                    let images = shown
                        .clone()
                        .filter_map(|item| item.artwork.clone())
                        .collect();
                    let waves = shown.filter_map(|item| item.waveform.clone()).collect();
                    this.sets.store(urn, detail);
                    this.request_images(images, cx);
                    this.request_waves(waves, cx);
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn shelf_scroll(&self, id: &str) -> gpui::ScrollHandle {
        self.shelf_scrolls
            .borrow_mut()
            .entry(id.to_owned())
            .or_default()
            .clone()
    }

    fn slide_shelf(&mut self, id: &str, forward: bool, cx: &mut Context<Self>) {
        let handle = self.shelf_scroll(id);
        let current = f32::from(handle.offset().x);
        let max = f32::from(handle.max_offset().x).max(0.);
        let step = (f32::from(handle.bounds().size.width) * 0.8).max(200.);
        let target = if forward {
            current - step
        } else {
            current + step
        }
        .clamp(-max, 0.);
        let key = format!("shelf-x-{id}");
        self.fades.jump(key.clone(), current);
        self.fades.glide(key, target, home::SLIDE, current);
        cx.notify();
    }

    fn shelf_items(&self, id: &str) -> &[Item] {
        self.library
            .shelves
            .iter()
            .find(|shelf| shelf.id == id)
            .map(|shelf| shelf.items.as_slice())
            .unwrap_or_default()
    }

    fn seek_comment(&mut self, track: u64, at_ms: u64, cx: &mut Context<Self>) {
        let total = self
            .track_view
            .as_ref()
            .and_then(|view| view.detail.as_ref())
            .map_or(0, |detail| detail.item.duration_ms);
        if self.current_track() == Some(track) && self.status.duration_ms > 0 {
            self.seek(at_ms as f32 / self.status.duration_ms as f32, cx);
            if !self.status.playing {
                self.toggle(cx);
            }
        } else if total > 0 {
            self.play_list_at(List::Detail, 0, at_ms as f32 / total as f32, cx);
        }
    }

    fn request_hero(&mut self, url: String, cx: &mut Context<Self>) {
        let key = format!("hero:{url}");
        if self.heroes.contains_key(&url) || !self.requested.insert(key.clone()) {
            return;
        }
        let scale = self.scale;
        cx.spawn(async move |this, cx| {
            let source = url.replace("-t300x300.", "-t500x500.");
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let (_, bytes) = api::image(&source)?;
                    let hero = thumb::single(&bytes, scale, HERO)?;
                    Some((hero, thumb::ambient(&bytes)))
                })
                .await;
            this.update(cx, |this, cx| {
                this.requested.remove(&key);
                if let Some((image, ambient)) = loaded {
                    if this.heroes.len() >= HERO_CAP {
                        this.heroes.clear();
                        this.ambients.clear();
                    }
                    if let Some(ambient) = ambient {
                        this.ambients.insert(url.clone(), ambient);
                    }
                    this.heroes.insert(url, image);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn load_user(&mut self, id: u64, quiet: bool, cx: &mut Context<Self>) {
        self.fetched.insert(Page::User(id), Instant::now());
        let keep = quiet && self.user_view.as_ref().is_some_and(|view| view.id == id);
        if !keep {
            self.user_view = Some(UserView {
                id,
                profile: self
                    .library
                    .account
                    .as_ref()
                    .filter(|p| p.id == id)
                    .cloned(),
                tab: api::Tab::All,
                tabs: HashMap::new(),
                next: HashMap::new(),
                tab_failed: None,
                tab_loading: true,
                more: false,
                links: Vec::new(),
                likes: Vec::new(),
                followings: Vec::new(),
                followers: Vec::new(),
                fans: Vec::new(),
                fans_at: 0,
                comments: Vec::new(),
                loading: true,
            });
        }
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let (profile, first_page, likes, followings, comments, links, followers, fans) = cx
                .background_executor()
                .spawn(async move {
                    std::thread::scope(|scope| {
                        let profile = scope.spawn(|| session.profile(id).ok());
                        let all = scope.spawn(|| session.user_tab_page(id, api::Tab::All, None));
                        let followings = scope.spawn(|| session.followings(id, SIDE_ITEMS));
                        let comments = scope.spawn(|| session.user_comments(id, SIDE_ITEMS));
                        let links = scope.spawn(|| session.links(id));
                        let followers = scope.spawn(|| session.followers(id, FOLLOWER_FACES));
                        let fans = scope.spawn(|| session.fans_also_like(id, FANS_LIMIT));
                        let mut likes = session.user_tab(id, api::Tab::Likes);
                        likes.truncate(SIDE_ITEMS);
                        (
                            joined(profile),
                            all.join().ok().and_then(Result::ok),
                            likes,
                            joined(followings),
                            joined(comments),
                            joined(links),
                            joined(followers),
                            joined(fans),
                        )
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                this.settle(Page::User(id), cx);
                if keep && profile.is_none() {
                    return;
                }
                let Some(view) = this.user_view.as_mut().filter(|view| view.id == id) else {
                    return;
                };
                let (all, next) = match first_page {
                    Some(page) => {
                        if view.tab_failed == Some(api::Tab::All) {
                            view.tab_failed = None;
                        }
                        page
                    }
                    None => {
                        view.tab_failed = Some(api::Tab::All);
                        (
                            view.tabs.remove(&api::Tab::All).unwrap_or_default(),
                            view.next.remove(&api::Tab::All),
                        )
                    }
                };
                let mut images: Vec<String> = profile
                    .iter()
                    .chain(&followings)
                    .chain(&followers)
                    .chain(&fans)
                    .filter_map(|person| person.avatar.clone())
                    .collect();
                images.extend(
                    all.iter()
                        .chain(&likes)
                        .filter_map(|item| item.artwork.clone()),
                );
                let waves = all
                    .iter()
                    .filter_map(|item| item.waveform.clone())
                    .collect();
                let decor = profile
                    .as_ref()
                    .map(|profile| (profile.banner.clone(), profile.avatar.clone()));
                view.profile = profile.or_else(|| {
                    this.library
                        .account
                        .as_ref()
                        .filter(|p| p.id == id)
                        .cloned()
                });
                let sets = all.clone();
                view.tabs.insert(api::Tab::All, all);
                view.next.remove(&api::Tab::All);
                if let Some(next) = next {
                    view.next.insert(api::Tab::All, next);
                }
                view.likes = likes;
                view.followings = followings;
                view.followers = followers;
                if view.fans.len() != fans.len() {
                    view.fans_at = 0;
                }
                view.fans = fans;
                view.comments = comments;
                view.links = links;
                view.loading = false;
                view.tab_loading = false;
                this.request_sets(&sets, cx);
                this.request_images(images, cx);
                this.request_waves(waves, cx);
                if let Some((banner, avatar)) = decor {
                    match banner {
                        Some(banner) => this.request_banner(banner, cx),
                        None => {
                            if let Some(avatar) = avatar {
                                this.request_hero(avatar, cx)
                            }
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn next_fans(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self.user_view.as_mut()
            && view.fans.len() > SIDE_ITEMS
        {
            view.fans_at = (view.fans_at + SIDE_ITEMS) % view.fans.len();
            cx.notify();
        }
    }

    fn select_tab(&mut self, tab: api::Tab, cx: &mut Context<Self>) {
        let Some(view) = self.user_view.as_mut() else {
            return;
        };
        if view.tab == tab {
            if view.tab_failed == Some(tab) && !view.more {
                let offset = view.next.get(&tab).cloned();
                self.load_tab(tab, offset, cx);
            }
            return;
        }
        view.tab = tab;
        self.playlist_draft = false;
        cx.notify();
        if view.tabs.contains_key(&tab) {
            return;
        }
        view.tab_loading = true;
        self.load_tab(tab, None, cx);
    }

    /// Brings the open tab up to date; the others load again when they are opened. The first
    /// tab comes with the profile itself.
    fn refresh_tabs(&mut self, cx: &mut Context<Self>) {
        let Some(view) = self.user_view.as_mut() else {
            return;
        };
        let tab = view.tab;
        let keep = |other: &api::Tab| *other == api::Tab::All || *other == tab;
        view.tabs.retain(|other, _| keep(other));
        view.next.retain(|other, _| keep(other));
        if tab != api::Tab::All {
            self.refresh_tab(tab, false, cx);
        }
    }

    /// Loads the start of a profile tab again, in place of the list on screen. After something
    /// was `added`, SoundCloud may take a moment to list it, so that is waited for.
    fn refresh_tab(&mut self, tab: api::Tab, added: bool, cx: &mut Context<Self>) {
        let own = self.library.user_id;
        let Some(view) = self
            .user_view
            .as_ref()
            .filter(|view| !added || Some(view.id) == own)
        else {
            return;
        };
        // A tab that was never opened loads when it is.
        let Some(known) = view.tabs.get(&tab) else {
            return;
        };
        let known: HashSet<String> = known.iter().map(|item| item.id.clone()).collect();
        let id = view.id;
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let attempts = if added { LISTED_TRIES } else { 1 };
            let mut found = None;
            for attempt in 0..attempts {
                if attempt > 0 {
                    cx.background_executor().timer(LISTED_AFTER).await;
                }
                let session = session.clone();
                let page = cx
                    .background_executor()
                    .spawn(async move { session.user_tab_page(id, tab, None) })
                    .await;
                if let Ok(page) = page {
                    let listed = page.0.iter().any(|item| !known.contains(&item.id));
                    found = Some(page);
                    if listed {
                        break;
                    }
                }
            }
            let Some((items, next)) = found else {
                return;
            };
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let Some(view) = this.user_view.as_mut().filter(|view| view.id == id) else {
                    return;
                };
                let Some(list) = view.tabs.get_mut(&tab) else {
                    return;
                };
                let images = items
                    .iter()
                    .filter_map(|item| item.artwork.clone())
                    .collect();
                let waves = items
                    .iter()
                    .filter_map(|item| item.waveform.clone())
                    .collect();
                let sets = items.clone();
                if added {
                    // Pages loaded further down stay.
                    put_first(list, items);
                } else if !view.more {
                    *list = items;
                    match next {
                        Some(next) => view.next.insert(tab, next),
                        None => view.next.remove(&tab),
                    };
                }
                this.request_sets(&sets, cx);
                this.request_images(images, cx);
                this.request_waves(waves, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn load_tab(&mut self, tab: api::Tab, offset: Option<String>, cx: &mut Context<Self>) {
        let Some(view) = self.user_view.as_mut() else {
            return;
        };
        let id = view.id;
        if offset.is_some() {
            view.more = true;
        }
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let request = offset.clone();
            let page = cx
                .background_executor()
                .spawn(async move { session.user_tab_page(id, tab, request.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let Some(view) = this.user_view.as_mut().filter(|view| view.id == id) else {
                    return;
                };
                let Ok((items, next)) = page else {
                    view.more = false;
                    view.tab_loading = false;
                    view.tab_failed = Some(tab);
                    cx.notify();
                    return;
                };
                if view.tab_failed == Some(tab) {
                    view.tab_failed = None;
                }
                let images = items
                    .iter()
                    .filter_map(|item| item.artwork.clone())
                    .collect();
                let waves = items
                    .iter()
                    .filter_map(|item| item.waveform.clone())
                    .collect();
                let sets = items.clone();
                let user = view.id;
                let list = view.tabs.entry(tab).or_default();
                let mut seen: HashSet<String> = list.iter().map(|item| item.id.clone()).collect();
                list.extend(
                    items
                        .into_iter()
                        .filter(|item| seen.insert(item.id.clone())),
                );
                match next {
                    Some(next) => view.next.insert(tab, next),
                    None => view.next.remove(&tab),
                };
                if offset.is_some() {
                    view.more = false;
                } else if view.tab == tab {
                    view.tab_loading = false;
                }
                if this
                    .now
                    .as_ref()
                    .is_some_and(|now| now.tab == Some((user, tab)))
                {
                    this.extend_queue(List::Profile, &sets);
                }
                this.request_sets(&sets, cx);
                this.request_images(images, cx);
                this.request_waves(waves, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn more_user_if_near_end(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.page, Page::User(_)) {
            return;
        }
        let Some((tab, next)) = self.user_view.as_ref().and_then(|view| {
            (!view.more && !view.tab_loading && view.tab_failed != Some(view.tab))
                .then(|| {
                    view.next
                        .get(&view.tab)
                        .map(|next| (view.tab, next.clone()))
                })
                .flatten()
        }) else {
            return;
        };
        let handle = &self.detail_scroll.handle;
        let left = f32::from(handle.max_offset().y) + f32::from(handle.offset().y);
        if left < 1200. {
            self.load_tab(tab, Some(next), cx);
        }
    }

    fn run_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.search_input.read(cx).text().trim().to_owned();
        if query.is_empty() {
            return;
        }
        window.focus(&self.focus, cx);
        if api::soundcloud_link(&query).is_some() {
            self.search_input.update(cx, |input, cx| input.clear(cx));
            self.open_link(query, cx);
            return;
        }
        self.search_for(query, cx);
    }

    fn open_link(&mut self, url: String, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let origin = session.clone();
        let request = url.clone();
        cx.spawn(async move |this, cx| {
            let resolved = cx
                .background_executor()
                .spawn(async move { session.resolve(&request) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let page = match resolved {
                    Ok(api::Resolved::Track(id)) => Page::Track(id),
                    Ok(api::Resolved::User(id)) => Page::User(id),
                    Ok(api::Resolved::Playlist(urn)) => this.playlist_page(&urn),
                    Err(_) => return this.search_for(url, cx),
                };
                this.open(page, cx);
            })
            .ok();
        })
        .detach();
    }

    fn search_for(&mut self, query: String, cx: &mut Context<Self>) {
        let generation = Rc::new(());
        self.search_view = Some(SearchView {
            generation: generation.clone(),
            pending: 4,
            failed_sections: 0,
            query: query.clone(),
            scope: Scope::All,
            found: api::Found::default(),
            loading: true,
            next: HashMap::new(),
            more: Paging::default(),
        });
        if self.page == Page::Search {
            self.show(Page::Search, cx);
        } else {
            self.open(Page::Search, cx);
        }
        use api::SearchKind::*;
        for kind in [Tracks, People, Albums, Playlists] {
            let session = self.session.clone();
            let origin = session.clone();
            let generation = generation.clone();
            let query = query.clone();
            cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move { session.search_section(&query, kind, None) })
                    .await;
                this.update(cx, |this, cx| {
                    if !this.same_session(&origin) {
                        return;
                    }
                    let Some(view) = this
                        .search_view
                        .as_mut()
                        .filter(|v| Rc::ptr_eq(&v.generation, &generation))
                    else {
                        return;
                    };
                    view.pending -= 1;
                    if view.pending == 0 {
                        view.loading = false;
                    }
                    cx.notify();
                    let Ok(found) = result else {
                        view.failed_sections += 1;
                        return;
                    };
                    view.loading = false;
                    let items = found
                        .tracks
                        .iter()
                        .chain(&found.albums)
                        .chain(&found.playlists);
                    let images = found
                        .people
                        .iter()
                        .filter_map(|p| p.avatar.clone())
                        .chain(items.clone().filter_map(|i| i.artwork.clone()))
                        .collect();
                    let waves = items.filter_map(|i| i.waveform.clone()).collect();
                    for (slot, total) in view.found.totals.iter_mut().zip(found.totals) {
                        if total.is_some() {
                            *slot = total;
                        }
                    }
                    if let Some(next) = found.next {
                        view.next.insert(kind, next);
                    }
                    view.found.tracks.extend(found.tracks);
                    view.found.people.extend(found.people);
                    view.found.albums.extend(found.albums);
                    view.found.playlists.extend(found.playlists);
                    if matches!(view.scope, Scope::Albums | Scope::Playlists) {
                        let sets = view.items().to_vec();
                        this.request_sets(&sets, cx);
                    }
                    this.request_images(images, cx);
                    this.request_waves(waves, cx);
                })
                .ok();
            })
            .detach();
        }
    }

    fn near_end(handle: &gpui::ScrollHandle) -> bool {
        f32::from(handle.bounds().size.height) > 0.
            && f32::from(handle.max_offset().y) + f32::from(handle.offset().y) < NEAR_END
    }

    fn more_search_if_near_end(&mut self, cx: &mut Context<Self>) {
        if self.page != Page::Search || !Self::near_end(&self.detail_scroll.handle) {
            return;
        }
        let Some(view) = self
            .search_view
            .as_mut()
            .filter(|view| !view.loading && view.more.idle())
        else {
            return;
        };
        let Some((kind, next)) = view
            .kind()
            .and_then(|kind| Some((kind, view.next.get(&kind)?.clone())))
        else {
            return;
        };
        view.more.start();
        let generation = view.generation.clone();
        let query = view.query.clone();
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { session.search_section(&query, kind, Some(&next)) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let Some(view) = this
                    .search_view
                    .as_mut()
                    .filter(|view| Rc::ptr_eq(&view.generation, &generation))
                else {
                    return;
                };
                view.more.done(result.is_ok());
                cx.notify();
                let Ok(found) = result else {
                    return;
                };
                let empty = match kind {
                    api::SearchKind::People => found.people.is_empty(),
                    api::SearchKind::Tracks => found.tracks.is_empty(),
                    api::SearchKind::Albums => found.albums.is_empty(),
                    api::SearchKind::Playlists => found.playlists.is_empty(),
                };
                match found.next.filter(|_| !empty) {
                    Some(next) => view.next.insert(kind, next),
                    None => view.next.remove(&kind),
                };
                let known: HashSet<u64> = view.found.people.iter().map(|p| p.id).collect();
                view.found.people.extend(
                    found
                        .people
                        .into_iter()
                        .filter(|person| !known.contains(&person.id)),
                );
                let mut waves = Vec::new();
                let mut sets = Vec::new();
                for (list, items) in [
                    (&mut view.found.tracks, found.tracks),
                    (&mut view.found.albums, found.albums),
                    (&mut view.found.playlists, found.playlists),
                ] {
                    let fresh = unseen(list, items);
                    waves.extend(fresh.iter().filter_map(|item| item.waveform.clone()));
                    sets.extend(fresh.iter().filter(|item| item.track_id.is_none()).cloned());
                    list.extend(fresh);
                }
                this.request_sets(&sets, cx);
                this.request_waves(waves, cx);
            })
            .ok();
        })
        .detach();
    }

    fn more_feed_if_near_end(&mut self, cx: &mut Context<Self>) {
        if self.page == Page::Feed && Self::near_end(&self.feed_scroll.handle) {
            self.load_more_feed(cx);
        }
    }

    fn load_more_feed(&mut self, cx: &mut Context<Self>) {
        if self.state != State::Ready || !self.feed_more.idle() {
            return;
        }
        let Some(next) = self.library.feed_next.clone() else {
            return;
        };
        self.feed_more.start();
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let request = next.clone();
            let result = cx
                .background_executor()
                .spawn(async move { session.feed_page(Some(&request)) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                this.feed_more.done(result.is_ok());
                cx.notify();
                // A refresh meanwhile started the feed over.
                if this.library.feed_next.as_ref() != Some(&next) {
                    return;
                }
                let Ok((items, next)) = result else {
                    return;
                };
                this.library.feed_next = next.filter(|_| !items.is_empty());
                let fresh = unseen(&this.library.feed, items);
                this.library.feed.extend(fresh.iter().cloned());
                this.extend_queue(List::Feed, &fresh);
                this.request_sets(&fresh, cx);
                let waves = fresh
                    .iter()
                    .filter_map(|item| item.waveform.clone())
                    .collect();
                this.request_waves(waves, cx);
            })
            .ok();
        })
        .detach();
    }

    fn select_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if let Some(view) = self.search_view.as_mut()
            && view.scope != scope
        {
            view.scope = scope;
            view.more.failed = None;
            if matches!(scope, Scope::Albums | Scope::Playlists) {
                let sets = view.items().to_vec();
                self.request_sets(&sets, cx);
            }
            cx.notify();
        }
    }

    fn list_items(&self, list: List) -> Vec<Item> {
        match list {
            List::Feed => self.library.feed.clone(),
            List::Playlist => self
                .playlist_view
                .as_ref()
                .and_then(|view| view.detail.as_ref())
                .map(|detail| detail.tracks.clone())
                .unwrap_or_default(),
            List::History => self.history_items().into_iter().cloned().collect(),
            List::Set(key) => self
                .set_for(key)
                .map(|set| set.tracks.clone())
                .unwrap_or_default(),
            List::People => self
                .people_view
                .as_ref()
                .map(|view| view.items.clone())
                .unwrap_or_default(),
            List::MyLikes => self.shelf_items("likes").to_vec(),
            List::Liked => self.liked_items().into_iter().cloned().collect(),
            List::Detail => self
                .track_view
                .as_ref()
                .and_then(|view| view.detail.as_ref())
                .map(|detail| vec![detail.item.clone()])
                .unwrap_or_default(),
            List::Related => self
                .track_view
                .as_ref()
                .map(|view| view.related.clone())
                .unwrap_or_default(),
            List::Profile => self
                .user_view
                .as_ref()
                .map(|view| view.items().to_vec())
                .unwrap_or_default(),
            List::Likes => self
                .user_view
                .as_ref()
                .map(|view| view.likes.clone())
                .unwrap_or_default(),
            List::Search => self
                .search_view
                .as_ref()
                .map(|view| view.items().to_vec())
                .unwrap_or_default(),
        }
    }

    fn history_items(&self) -> Vec<&Item> {
        if self.page != Page::Library(Lib::History) {
            return self.shelf_items("recent").iter().collect();
        }
        let items: &[Item] = if self.library_view.history.is_empty() {
            self.shelf_items("recent")
        } else {
            &self.library_view.history
        };
        let query = self.library_query.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        items
            .iter()
            .filter(|item| matches_words(&words, &item.title, &item.subtitle))
            .collect()
    }

    fn note_played(&mut self, item: Item, cx: &mut Context<Self>) {
        let Some(track) = item.track_id else {
            return;
        };
        if self.library.user_id.is_none() {
            return;
        }
        let session = self.session.clone();
        cx.background_spawn(async move {
            let _ = session.add_play(track);
        })
        .detach();
        let place = |list: &mut Vec<Item>, cap: usize| {
            list.retain(|old| old.track_id != Some(track));
            list.insert(0, item.clone());
            list.truncate(cap);
        };
        if let Some(shelf) = self
            .library
            .shelves
            .iter_mut()
            .find(|shelf| shelf.id == "recent")
        {
            place(&mut shelf.items, 24);
        }
        if !self.library_view.history.is_empty() {
            place(&mut self.library_view.history, LIBRARY_HISTORY);
        }
    }

    fn liked_items(&self) -> Vec<&Item> {
        let Some(view) = self.likes_view.as_ref() else {
            return Vec::new();
        };
        likes_shown(self.page, &self.likes_query, &view.items)
    }

    fn load_likes(&mut self, more: bool, cx: &mut Context<Self>) {
        let Some(user) = self.library.user_id else {
            return;
        };
        let offset = match (&self.likes_view, more) {
            (Some(view), _) if view.loading => return,
            (Some(view), true) => match view.next.clone() {
                Some(next) => Some(next),
                None => return,
            },
            _ => None,
        };
        let known = self.library.liked.len();
        match self.likes_view.as_mut() {
            Some(view) => view.loading = true,
            None => {
                self.likes_view = Some(LikesView {
                    items: Vec::new(),
                    next: None,
                    loading: true,
                    failed: false,
                    known,
                })
            }
        }
        cx.notify();
        let session = self.session.clone();
        let origin = session.clone();
        let request = offset.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { session.track_likes(user, request.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let Some(view) = this.likes_view.as_mut() else {
                    return;
                };
                view.loading = false;
                match result {
                    Ok((items, next)) => {
                        if !more {
                            view.items.clear();
                            view.known = known;
                        }
                        let images: Vec<String> = items
                            .iter()
                            .filter_map(|item| item.artwork.clone())
                            .collect();
                        let mut seen: HashSet<String> =
                            view.items.iter().map(|item| item.id.clone()).collect();
                        let fresh: Vec<Item> = items
                            .into_iter()
                            .filter(|item| seen.insert(item.id.clone()))
                            .collect();
                        view.items.extend(fresh.iter().cloned());
                        view.next = next;
                        view.failed = false;
                        let waves: Vec<String> = fresh
                            .iter()
                            .filter_map(|item| item.waveform.clone())
                            .collect();
                        this.extend_queue(List::Liked, &fresh);
                        if this.now.as_ref().is_some_and(|now| now.waiting) {
                            this.advance(this.repeat == Repeat::All, cx);
                        }
                        this.request_images(images, cx);
                        this.request_waves(waves, cx);
                    }
                    Err(_) => {
                        view.failed = true;
                        if let Some(now) = &mut this.now {
                            now.waiting = false;
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    fn more_people_if_near_end(&mut self, cx: &mut Context<Self>) {
        let Page::People(kind, id) = self.page else {
            return;
        };
        let Some(api_kind) = people_kind(kind) else {
            return;
        };
        let Some(next) = self
            .people_view
            .as_ref()
            .filter(|view| view.kind == kind && view.id == id && !view.loading && view.more.idle())
            .and_then(|view| view.next.clone())
        else {
            return;
        };
        if !Self::near_end(&self.detail_scroll.handle) {
            return;
        }
        if let Some(view) = self.people_view.as_mut() {
            view.more.start();
        }
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { session.people_page(api_kind, id, Some(&next)) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let Some(view) = this
                    .people_view
                    .as_mut()
                    .filter(|view| view.kind == kind && view.id == id)
                else {
                    return;
                };
                view.more.done(result.is_ok());
                cx.notify();
                let Ok((people, next)) = result else {
                    return;
                };
                let known: HashSet<u64> = view.people.iter().map(|person| person.id).collect();
                let fresh = people.len();
                view.people.extend(
                    people
                        .into_iter()
                        .filter(|person| !known.contains(&person.id)),
                );
                view.next = next.filter(|_| fresh > 0);
            })
            .ok();
        })
        .detach();
    }

    fn more_likes_if_near_end(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.page, Page::Library(Lib::Likes))
            || self
                .likes_view
                .as_ref()
                .is_none_or(|view| view.loading || view.failed || view.next.is_none())
        {
            return;
        }
        let handle = &self.detail_scroll.handle;
        let left = f32::from(handle.max_offset().y) + f32::from(handle.offset().y);
        if left < 1200. {
            self.load_likes(true, cx);
        }
    }

    fn liked(&self) -> bool {
        self.current_track()
            .is_some_and(|track| self.library.liked.contains(&track))
    }

    fn toggle_like(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(track) = self.current_track() {
            self.toggle_like_for(track, window, cx);
        }
    }

    fn load_liked_sets(&mut self, cx: &mut Context<Self>) {
        if self.library.user_id.is_none() {
            return;
        }
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { session.liked_sets() })
                .await;
            if let Some(found) = found {
                this.update(cx, |this, cx| {
                    if !this.same_session(&origin) {
                        return;
                    }
                    this.liked_sets = found;
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    pub fn item_liked(&self, item: &Item) -> bool {
        match item.track_id {
            Some(track) => self.library.liked.contains(&track),
            None => self.liked_sets.contains(&item.id),
        }
    }

    pub fn buffering(&self) -> bool {
        self.starting()
    }

    pub fn item_likeable(item: &Item) -> bool {
        item.track_id.is_some()
            || item.id.starts_with("soundcloud:playlists:")
            || item.id.starts_with("soundcloud:system-playlists:")
    }

    pub fn link_key(item: &Item) -> u64 {
        item.track_id.unwrap_or_else(|| {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::hash::DefaultHasher::new();
            item.id.hash(&mut hasher);
            hasher.finish() | (1 << 63)
        })
    }

    fn toggle_item_like(&mut self, item: &Item, window: &Window, cx: &mut Context<Self>) {
        if let Some(track) = item.track_id {
            self.toggle_like_for(track, window, cx);
            return;
        }
        let Some(user) = self.library.user_id else {
            self.sign_in(window, cx);
            return;
        };
        let urn = item.id.clone();
        let key = format!("set:{urn}");
        if !self.pending_actions.insert(key.clone()) {
            return;
        }
        let liked = !self.liked_sets.contains(&urn);
        if liked {
            self.liked_sets.insert(urn.clone());
        } else {
            self.liked_sets.remove(&urn);
        }
        self.library_view.loaded = None;
        cx.notify();
        let request = urn.clone();
        self.perform(
            move |session| session.set_like_action(user, &request, liked),
            window.bounds(),
            cx,
            move |this, done, cx| {
                this.pending_actions.remove(&key);
                if !done {
                    if liked {
                        this.liked_sets.remove(&urn);
                    } else {
                        this.liked_sets.insert(urn);
                    }
                    cx.notify();
                }
            },
        );
    }

    fn toggle_like_for(&mut self, track: u64, window: &Window, cx: &mut Context<Self>) {
        let Some(user) = self.library.user_id else {
            self.sign_in(window, cx);
            return;
        };
        let liked = !self
            .pending_likes
            .get(&track)
            .copied()
            .unwrap_or_else(|| self.library.liked.contains(&track));
        self.send_like(user, track, liked, window.bounds(), cx);
    }

    fn send_like(
        &mut self,
        user: u64,
        track: u64,
        liked: bool,
        parent: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if self.pending_likes.insert(track, liked).is_some() {
            return;
        }
        if liked {
            self.library.liked.insert(track);
        } else {
            self.library.liked.remove(&track);
        }
        self.reflect_like(track, liked);
        cx.notify();
        self.perform(
            move |session| session.like_action(user, track, liked),
            parent,
            cx,
            move |this, done, cx| {
                let target = this.pending_likes.remove(&track).unwrap_or(liked);
                if done && target != liked {
                    this.send_like(user, track, target, parent, cx);
                    return;
                }
                if !done {
                    if liked {
                        this.library.liked.remove(&track);
                    } else {
                        this.library.liked.insert(track);
                    }
                    this.reflect_like(track, !liked);
                    return;
                }
                if !liked {
                    this.forget_unliked(track);
                }
                this.mark_likes_stale();
            },
        );
    }

    fn perform(
        &mut self,
        build: impl FnOnce(&Session) -> Result<api::Action, ApiError> + Send + 'static,
        parent: Bounds<Pixels>,
        cx: &mut Context<Self>,
        finish: impl FnOnce(&mut Self, bool, &mut Context<Self>) + 'static,
    ) {
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let action = cx
                .background_executor()
                .spawn(async move { build(&session) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let opened = action
                    .ok()
                    .and_then(|action| action::open(&action, parent, this.scale));
                match opened {
                    Some((control, events)) => {
                        this.action_seq += 1;
                        let id = this.action_seq;
                        this.action_windows.insert(id, control);
                        Self::watch_web(events, cx, move |this, found, cx| {
                            this.action_windows.remove(&id);
                            if !this.same_session(&origin) {
                                return;
                            }
                            let ok = found.as_deref() == Some("ok");
                            this.last_failure = if ok {
                                None
                            } else {
                                Some(
                                    found
                                        .map(|text| {
                                            text.trim_start_matches("fail:")
                                                .chars()
                                                .take(160)
                                                .collect()
                                        })
                                        .unwrap_or_else(|| "no response".to_owned()),
                                )
                            };
                            finish(this, ok, cx)
                        })
                    }
                    None => {
                        this.last_failure = Some("request was not built".to_owned());
                        finish(this, false, cx);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    fn watch_web(
        events: std::sync::mpsc::Receiver<crate::web::Event>,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Option<String>, &mut Context<Self>) + 'static,
    ) {
        cx.spawn(async move |this, cx| {
            let mut found = None;
            loop {
                cx.background_executor().timer(sign_in::POLL).await;
                match events.try_recv() {
                    Ok(crate::web::Event::Found(value)) => found = Some(value),
                    Ok(crate::web::Event::Closed)
                    | Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            }
            this.update(cx, |this, cx| {
                done(this, found, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.state = State::Loading;
        self.refreshing = None;
        cx.notify();
        let session = self.session.clone();
        let restore_cache =
            session.signed_in() && self.pending_login.is_none() && self.library.user_id.is_none();
        cx.spawn(async move |this, cx| {
            if restore_cache {
                let reader = session.clone();
                let snapshot = cx
                    .background_executor()
                    .spawn(async move { account_cache::Snapshot::read(&reader) })
                    .await;
                if let Some(snapshot) = snapshot {
                    this.update(cx, |this, cx| {
                        if this.same_session(&session) {
                            this.library = snapshot.library;
                            this.library_view = snapshot.view;
                            this.fetch_images(cx);
                            cx.notify();
                        }
                    })
                    .ok();
                }
            }
            let request_session = session.clone();
            let mut result = cx
                .background_executor()
                .spawn(async move { request_session.home() })
                .await;
            if let Ok(library) = &mut result {
                if library.account.is_some()
                    && !this
                        .update(cx, |this, _| {
                            if !this.same_session(&session) {
                                return false;
                            }
                            // Renewal may already have replaced the pair seen at sign-in.
                            if let Some(signed_in) = this.pending_login.take() {
                                token::save(&session.credentials().unwrap_or(signed_in));
                                account_cache::clear();
                            }
                            true
                        })
                        .unwrap_or(false)
                {
                    return;
                }
                let worker = session.clone();
                library.shelves = cx
                    .background_executor()
                    .spawn(async move { worker.selections() })
                    .await;
            }
            if let Ok(library) = &mut result
                && library.user_id.is_some()
            {
                let preview = library.clone();
                if !this
                    .update(cx, |this, cx| {
                        if !this.same_session(&session) {
                            return false;
                        }
                        if this.library.user_id.is_none() {
                            this.library = preview;
                        }
                        this.fetch_images(cx);
                        cx.notify();
                        true
                    })
                    .unwrap_or(false)
                {
                    return;
                }
                let mut full = std::mem::take(library);
                let Ok(old) = this.update(cx, |this, _| this.library.clone()) else {
                    return;
                };
                let worker = session.clone();
                *library = cx
                    .background_executor()
                    .spawn(async move {
                        worker.complete_library(&mut full, &old);
                        full
                    })
                    .await;
            }
            this.update(cx, |this, cx| {
                if !this.same_session(&session) {
                    return;
                }
                match result {
                    Ok(library) => {
                        this.library = library;
                        this.state = State::Ready;
                        this.cache_account(cx);
                        if matches!(this.page, Page::Library(_)) {
                            this.load_library_view(cx);
                            this.load_likes(false, cx);
                        }
                        this.fetch_images(cx);
                        this.fetch_waves(cx);
                        let feed = this.library.feed.clone();
                        this.request_sets(&feed, cx);
                        this.load_notifications(cx);
                        this.load_liked_sets(cx);
                        this.load_reposts(cx);
                        this.load_conversations(cx);
                    }
                    Err(ApiError::Unauthorized) => this.state = State::SessionUnverified,
                    Err(_) if this.library.account.is_some() => this.state = State::Cached,
                    Err(_) => this.state = State::Failed,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn fetch_images(&mut self, cx: &mut Context<Self>) {
        let library = &self.library;
        let candidates: Vec<String> = library
            .avatar
            .iter()
            .cloned()
            .chain(
                library
                    .shelves
                    .iter()
                    .flat_map(|shelf| &shelf.items)
                    .chain(&library.feed)
                    .filter_map(|item| item.artwork.clone()),
            )
            .collect();
        self.request_images(candidates, cx);
    }

    fn request_images(&mut self, candidates: Vec<String>, cx: &mut Context<Self>) {
        let urls: Vec<String> = candidates
            .into_iter()
            .filter(|url| self.requested.insert(url.clone()))
            .collect();
        let scale = self.scale;
        for worker in 0..IMAGE_WORKERS {
            let batch: Vec<String> = urls
                .iter()
                .skip(worker)
                .step_by(IMAGE_WORKERS)
                .cloned()
                .collect();
            if batch.is_empty() {
                continue;
            }
            cx.spawn(async move |this, cx| {
                for url in batch {
                    let fetch_url = url.clone();
                    let thumbs = cx
                        .background_executor()
                        .spawn(async move {
                            api::image(&fetch_url).and_then(|(_, bytes)| thumb::make(&bytes, scale))
                        })
                        .await;
                    let Some(thumbs) = thumbs else {
                        let failed = url.clone();
                        let alive = this.update(cx, |this, cx| this.image_failed(failed, cx));
                        if alive.is_err() {
                            return;
                        }
                        continue;
                    };
                    let alive = this.update(cx, |this, cx| {
                        this.image_failures.remove(&url);
                        thumbs.used.set(this.frame);
                        this.images.insert(url, thumbs);
                        this.evict_images();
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

    fn image_failed(&mut self, url: String, cx: &mut Context<Self>) {
        let attempts = self.image_failures.entry(url.clone()).or_insert(0);
        *attempts += 1;
        if *attempts > 3 {
            return;
        }
        let delay = Duration::from_secs(3 * u64::from(*attempts));
        if self.image_failures.len() > 512 {
            self.image_failures.retain(|_, attempts| *attempts <= 3);
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| {
                this.requested.remove(&url);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn evict_images(&mut self) {
        if self.images.len() <= IMAGE_CAP {
            return;
        }
        let recent = self.frame.saturating_sub(2);
        let mut idle: Vec<(u64, String)> = self
            .images
            .iter()
            .filter(|(_, thumbs)| thumbs.used.get() < recent)
            .map(|(url, thumbs)| (thumbs.used.get(), url.clone()))
            .collect();
        idle.sort_unstable();
        let excess = self.images.len() - IMAGE_CAP * 4 / 5;
        for (_, url) in idle.into_iter().take(excess) {
            self.images.remove(&url);
            self.requested.remove(&url);
        }
    }

    fn fetch_waves(&mut self, cx: &mut Context<Self>) {
        let urls = self
            .library
            .feed
            .iter()
            .filter_map(|item| item.waveform.clone())
            .collect();
        self.request_waves(urls, cx);
    }

    fn request_waves(&mut self, candidates: Vec<String>, cx: &mut Context<Self>) {
        let urls: Vec<String> = candidates
            .into_iter()
            .filter(|url| self.waves.get(url).is_none() && self.requested.insert(url.clone()))
            .collect();
        if urls.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            for url in urls {
                let fetch_url = url.clone();
                let wave = cx
                    .background_executor()
                    .spawn(async move { api::waveform(&fetch_url) })
                    .await;
                let alive = this.update(cx, |this, cx| {
                    this.requested.remove(&url);
                    let Some(wave) = wave else {
                        return;
                    };
                    let bytes = wave.capacity() * size_of::<f32>();
                    this.waves.insert(url, wave, bytes);
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn copied_stamp(&self, id: u64) -> Option<usize> {
        (self.copied == Some(id)).then_some(self.copy_stamp)
    }

    fn wave(&self, url: Option<&String>) -> Option<Arc<Vec<f32>>> {
        url.and_then(|url| self.waves.get(url)).cloned()
    }

    fn copy_link(&mut self, track: u64, link: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(link));
        self.copied = Some(track);
        self.copy_stamp = self.copy_stamp.wrapping_add(1);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_TIME).await;
            this.update(cx, |this, cx| {
                if this.copied == Some(track) {
                    this.copied = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn copy_title(&mut self, title: String, cx: &mut Context<Self>) {
        self.copy_link(TITLE_COPY, title, cx);
    }

    fn load_notifications(&mut self, cx: &mut Context<Self>) {
        if self.notices_loading || self.library.user_id.is_none() {
            return;
        }
        self.notices_loading = true;
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let list = cx
                .background_executor()
                .spawn(async move { session.notifications(NOTICES) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let images = list
                    .iter()
                    .flat_map(|notice| {
                        [
                            notice.user.avatar.clone(),
                            notice.item.as_ref().and_then(|item| item.artwork.clone()),
                        ]
                    })
                    .flatten()
                    .collect();
                this.notices_loading = false;
                if !list.is_empty() {
                    this.notifications = list;
                }
                this.request_images(images, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn toggle_notices(&mut self, cx: &mut Context<Self>) {
        if self.notice_popup {
            self.close_notices(cx);
            return;
        }
        self.chat.popup = false;
        self.notice_popup = true;
        self.load_notifications(cx);
        cx.notify();
    }

    fn close_notices(&mut self, cx: &mut Context<Self>) {
        self.notice_popup = false;
        cx.notify();
    }

    #[cfg(target_os = "windows")]
    fn apply_streamer(&mut self, previous: bool) {
        if !crate::native::change_streamer(
            &mut self.settings.general.streamer_mode,
            previous,
            |on| {
                self.hwnd
                    .is_some_and(|hwnd| crate::native::protect(hwnd, on))
            },
        ) {
            if let Some(tray) = self.tray.as_mut() {
                tray.refresh(&self.settings);
            }
            let os = crate::native::OS_NAME;
            crate::native::warn(
                &format!("{os} could not change streamer mode. Check your capture before sharing."),
                &format!(
                    "{os} не удалось изменить режим стримера. Проверьте захват перед трансляцией."
                ),
            );
        }
    }
    fn save_settings(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "windows")]
        self.apply_streamer(self.applied.general.streamer_mode);
        let settings = self.settings.clone();
        cx.background_spawn(crate::settings::save_latest(settings))
            .detach();
        let previous = std::mem::replace(&mut self.applied, self.settings.clone());
        crate::settings::apply(&self.settings);
        let now = &self.settings;
        if let Some(hwnd) = self.hwnd
            && previous.app_icon != now.app_icon
        {
            crate::native::set_icon(hwnd, now.app_icon);
        }
        if !now.general.close_to_tray {
            self.tray = None;
        } else if self.tray.is_none() {
            self.tray = crate::tray::Tray::new(now);
        } else if (previous.app_icon != now.app_icon
            || previous.general.streamer_mode != now.general.streamer_mode
            || previous.general.language != now.general.language)
            && let Some(tray) = self.tray.as_mut()
        {
            tray.refresh(now);
        }
        if !now.discord.enabled {
            self.discord.set(None);
        }
        cx.notify();
    }

    fn apply_settings(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "windows")]
        {
            self.apply_streamer(false);
            if self.applied.general.streamer_mode != self.settings.general.streamer_mode {
                cx.background_spawn(crate::settings::save_latest(self.settings.clone()))
                    .detach();
            }
            self.applied.general.streamer_mode = self.settings.general.streamer_mode;
        }
        crate::settings::apply(&self.settings);
        if let Some(hwnd) = self.hwnd {
            crate::native::set_icon(hwnd, self.settings.app_icon);
        }
        if self.settings.general.close_to_tray {
            match self.tray.as_mut() {
                Some(tray) => tray.refresh(&self.settings),
                None => self.tray = crate::tray::Tray::new(&self.settings),
            }
        } else {
            self.tray = None;
        }
        if !self.settings.discord.enabled {
            self.discord.set(None);
        }
    }

    fn settings_go(&mut self, screen: settings::Screen, cx: &mut Context<Self>) {
        if self.settings_screen != screen {
            settings::animate(self);
            self.settings_screen = screen;
            self.settings_scroll.reset();
        }
        cx.notify();
    }

    fn settle_width_input(&mut self, window: &Window, cx: &mut Context<Self>) {
        let input = self.width_input.read(cx);
        if input.focus_handle().is_focused(window) {
            return;
        }
        let current = self
            .settings
            .content_width
            .unwrap_or(crate::settings::CONTENT_WIDTH)
            .clamp(crate::settings::CONTENT_MIN, crate::settings::CONTENT_MAX);
        let shown = current.to_string();
        if input.text().trim() != shown {
            self.width_input
                .update(cx, |input, cx| input.set_text(&shown, cx));
        }
    }

    fn sync_inputs(&mut self, cx: &mut Context<Self>) {
        let details = self.rpc_details.read(cx).text();
        let state = self.rpc_state.read(cx).text();
        if details != self.settings.discord.details || state != self.settings.discord.state {
            self.settings.discord.details = details.to_owned();
            self.settings.discord.state = state.to_owned();
            self.applied.discord = self.settings.discord.clone();
            let settings = self.settings.clone();
            cx.background_spawn(crate::settings::save_latest(settings))
                .detach();
        }
        self.sync_permalink(cx);
        self.sync_entity_permalink(cx);
        let typed = self.width_input.read(cx).text().trim().parse::<u32>().ok();
        if let Some(width) = typed.filter(|width| {
            (crate::settings::CONTENT_MIN..=crate::settings::CONTENT_MAX).contains(width)
                && self
                    .settings
                    .content_width
                    .unwrap_or(crate::settings::CONTENT_WIDTH)
                    != *width
        }) {
            self.settings.content_width = Some(width);
            self.save_settings(cx);
        }
        let query = self.likes_filter.read(cx).text();
        if query != self.likes_query {
            self.likes_query = query.to_owned();
        }
        let query = self.library_filter.read(cx).text();
        if query != self.library_query {
            self.library_query = query.to_owned();
        }
        let russian = crate::i18n::ru();
        if self.placeholders == Some(russian) {
            return;
        }
        self.placeholders = Some(russian);
        self.search_input.update(cx, |input, _| {
            input.set_placeholder(crate::i18n::tr("Search or paste a link"))
        });
        self.comment.input.update(cx, |input, _| {
            input.set_placeholder(crate::i18n::tr("Write a comment"))
        });
        self.likes_filter.update(cx, |input, _| {
            input.set_placeholder(crate::i18n::tr("Filter"))
        });
        self.library_filter.update(cx, |input, _| {
            input.set_placeholder(crate::i18n::tr("Filter"))
        });
        self.playlist_name.update(cx, |input, _| {
            input.set_placeholder(crate::i18n::tr("New playlist"))
        });
    }

    fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_open = !self.settings_open;
        if !self.settings_open {
            self.settings_screen = settings::Screen::Main;
        }
        cx.notify();
    }

    fn typing(&self, window: &Window, cx: &gpui::App) -> bool {
        [
            &self.rpc_details,
            &self.rpc_state,
            &self.search_input,
            &self.likes_filter,
            &self.library_filter,
            &self.width_input,
            &self.playlist_name,
            &self.comment.input,
        ]
        .into_iter()
        .any(|input| input.read(cx).focus_handle().is_focused(window))
    }

    fn poll_taskbar(&mut self, cx: &mut Context<Self>) {
        let active = self.now.is_some();
        let playing = self.status.playing || self.now.as_ref().is_some_and(|now| now.loading);
        let Some(taskbar) = self.taskbar.as_mut() else {
            return;
        };
        taskbar.sync(playing, active);
        for button in taskbar.clicks() {
            match button {
                crate::taskbar::Button::Previous => self.previous(cx),
                crate::taskbar::Button::Toggle => self.toggle(cx),
                crate::taskbar::Button::Next => self.next(cx),
            }
        }
    }

    /// Runs what the media keys asked for and keeps the system's media card up to date.
    fn poll_media(&mut self, cx: &mut Context<Self>) {
        use crate::media::Command;
        let Some(media) = self.media.as_ref() else {
            return;
        };
        for command in media.commands() {
            match command {
                Command::Play if !self.status.playing => self.toggle(cx),
                Command::Pause if self.status.playing => self.toggle(cx),
                Command::Play | Command::Pause => {}
                #[cfg(target_os = "macos")]
                Command::Toggle => self.toggle(cx),
                Command::Next => self.next(cx),
                Command::Previous => self.previous(cx),
                Command::Seek(ms) if self.status.duration_ms > 0 => {
                    let ratio = ms as f32 / self.status.duration_ms as f32;
                    self.seek(ratio.clamp(0., 1.), cx)
                }
                Command::Seek(_) => {}
            }
        }
        let starting = self.starting();
        let now = self
            .now
            .as_ref()
            .and_then(|now| now.queue.get(now.index))
            .map(|track| crate::media::Playing {
                title: track.title.clone(),
                artist: track.subtitle.clone(),
                artwork: track.artwork.clone(),
                playing: self.status.playing || starting,
                position_ms: if starting { 0 } else { self.status.position_ms },
                duration_ms: if self.status.duration_ms > 0 && !starting {
                    self.status.duration_ms
                } else {
                    track.duration_ms
                },
            });
        if let Some(media) = self.media.as_mut() {
            #[cfg(target_os = "windows")]
            media.sync(now);
            #[cfg(target_os = "macos")]
            {
                let now = now.map(|mut item| {
                    item.playing = self.status.playing && !self.status.buffering && !starting;
                    if self.settings.general.streamer_mode {
                        item.hide_track();
                    }
                    item
                });
                let cover = now
                    .as_ref()
                    .and_then(|item| item.artwork.as_ref())
                    .and_then(|url| {
                        self.heroes
                            .get(url)
                            .or_else(|| self.images.get(url).map(|thumbs| &thumbs.large))
                    });
                media.sync(now, cover.map(AsRef::as_ref));
            }
        }
    }

    fn poll_tray(&mut self, cx: &mut Context<Self>) {
        let Some(tray) = self.tray.as_ref() else {
            return;
        };
        for action in tray.poll() {
            match action {
                crate::tray::Action::Show => {
                    if let Some(hwnd) = self.hwnd {
                        crate::native::show(hwnd);
                    }
                }
                crate::tray::Action::Settings => {
                    if let Some(hwnd) = self.hwnd {
                        crate::native::show(hwnd);
                    }
                    self.settings_open = true;
                    cx.notify();
                }
                crate::tray::Action::Streamer => {
                    self.settings.general.streamer_mode = !self.settings.general.streamer_mode;
                    self.save_settings(cx);
                }
                crate::tray::Action::Quit => cx.quit(),
            }
        }
    }

    fn sync_discord(&mut self) {
        #[cfg(target_os = "macos")]
        if self.settings.general.streamer_mode {
            self.discord.set(None);
            return;
        }
        let lyric = self.discord_lyric();
        let track = self
            .now
            .as_ref()
            .and_then(|now| now.queue.get(now.index))
            .cloned();
        let duration = if self.status.duration_ms > 0 {
            self.status.duration_ms
        } else {
            track.as_ref().map_or(0, |track| track.duration_ms)
        };
        let presence = track.and_then(|track| {
            crate::discord::build(
                &self.settings.discord,
                &track,
                self.status.playing,
                self.status.position_ms,
                duration,
                lyric.as_deref(),
            )
        });
        self.discord.set(presence);
    }

    fn update_action(&mut self, cx: &mut Context<Self>) {
        match std::mem::replace(&mut self.updating, Updating::Idle) {
            Updating::Available(update) => self.install_update(update, cx),
            state @ (Updating::Checking | Updating::Installing) => self.updating = state,
            state @ (Updating::Latest | Updating::Failed)
                if self
                    .checked_at
                    .is_some_and(|at| at.elapsed() < UPDATE_COOLDOWN) =>
            {
                self.updating = state
            }
            _ => self.check_update(false, cx),
        }
        cx.notify();
    }

    /// Checks right at the start, whether or not SoundCloud loads, and then every few hours:
    /// the app can stay in the tray for days.
    fn watch_updates(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let alive = this.update(cx, |this, cx| {
                    let due = this
                        .update_known
                        .is_none_or(|at| at.elapsed() > UPDATE_EVERY);
                    let free = matches!(
                        this.updating,
                        Updating::Idle | Updating::Latest | Updating::Failed
                    );
                    if due && free && this.settings.general.check_updates_on_startup {
                        this.check_update(true, cx);
                    }
                });
                if alive.is_err() {
                    return;
                }
                cx.background_executor().timer(UPDATE_POLL).await;
            }
        })
        .detach();
    }

    fn check_update(&mut self, quiet: bool, cx: &mut Context<Self>) {
        self.updating = Updating::Checking;
        self.checked_at = Some(std::time::Instant::now());
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::update::check() })
                .await;
            this.update(cx, |this, cx| {
                if result.is_ok() {
                    this.update_known = Some(Instant::now());
                }
                this.updating = match result {
                    Ok(Some(update)) => Updating::Available(update),
                    Ok(None) if quiet => Updating::Idle,
                    Ok(None) => Updating::Latest,
                    Err(_) if quiet => Updating::Idle,
                    Err(_) => Updating::Failed,
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn install_update(&mut self, update: crate::update::Update, cx: &mut Context<Self>) {
        self.updating = Updating::Installing;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let path = crate::update::download(&update)?;
                    crate::update::run(&path)
                })
                .await;
            this.update(cx, |this, cx| match result {
                Ok(()) => cx.quit(),
                Err(_) => {
                    this.updating = Updating::Failed;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn toggle_feed_side(&mut self, cx: &mut Context<Self>) {
        self.feed_side = !self.feed_side;
        cx.notify();
    }

    pub fn bar_split(&self) -> bool {
        self.settings.content_bar && self.settings.content_limit().is_some() && self.signed_in_now()
    }

    pub fn bar_pads(&self) -> (f32, f32) {
        let shift = match self.settings.content_limit() {
            Some(limit) if self.settings.content_bar => ((self.viewport - limit) / 2.).max(0.),
            _ => return (0., 0.),
        };
        let titlebar = &self.settings.titlebar;
        let mac = titlebar.mac_buttons();
        let left = titlebar.buttons_side == crate::settings::Side::Left;
        let traffic = 14. * 3. + 9. * 2. + 10. + theme::EDGE;
        let (before, nav) = match (left, mac) {
            (false, _) => (0., theme::EDGE),
            (true, true) => (traffic, 12.),
            (true, false) => (12. + 40. * 3. + 4. * 2. + 8., 12.),
        };
        let after = match (left, mac) {
            (true, _) => 0.,
            (false, true) => traffic,
            (false, false) => 40. * 3. + 4. * 2. + 12.,
        };
        let account = 12. + if self.bar_split() { 32. + 12. } else { 0. };
        (
            (shift + theme::EDGE - before - nav).max(0.),
            (shift + theme::EDGE - after - account).max(0.),
        )
    }

    fn wide(&self) -> bool {
        self.settings
            .content_limit()
            .map_or(self.viewport, |limit| self.viewport.min(limit))
            >= SIDE_MIN
    }

    fn focus_comment(&mut self, track: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.library.user_id.is_none() {
            self.sign_in(window, cx);
            return;
        }
        if self.comment.track != Some(track) || self.comment.reply.is_some() {
            self.comment.track = Some(track);
            self.comment.reply_at = None;
            self.comment.reply = None;
            self.comment.input.update(cx, |input, cx| input.clear(cx));
        }
        let focus = self.comment.input.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    fn start_wave_scrub(&mut self, scrub: WaveScrub, cx: &mut Context<Self>) {
        self.wave_scrub = Some(scrub);
        cx.notify();
    }

    fn wave_scrub_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if let Some(scrub) = self.wave_scrub.as_mut()
            && let Some(ratio) = feed::ratio_in(scrub.bounds, x)
        {
            scrub.ratio = ratio;
            cx.notify();
        }
    }

    fn finish_wave_scrub(&mut self, cx: &mut Context<Self>) {
        let Some(scrub) = self.wave_scrub.take() else {
            return;
        };
        if scrub.current {
            self.seek(scrub.ratio, cx);
        } else {
            self.play_list_at(scrub.list, scrub.index, scrub.ratio, cx);
        }
        cx.notify();
    }

    fn outside_click(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.clear_selection() {
            cx.notify();
        }
        if self.field_hovered.get() || self.suggest.contains(window.mouse_position()) {
            return;
        }
        window.focus(&self.focus, cx);
        if self.comment.track.is_some() && self.comment.input.read(cx).text().is_empty() {
            self.comment.track = None;
        }
        cx.notify();
    }

    fn cancel_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if self.comment.reply.is_some() {
            self.comment.input.update(cx, |input, cx| input.clear(cx));
        }
        if self.comment.input.read(cx).text().is_empty() {
            self.comment.track = None;
            self.comment.reply_at = None;
            self.comment.reply = None;
        }
        cx.notify();
    }

    fn submit_comment(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(track) = self.comment.track else {
            return;
        };
        let body = self.comment.input.read(cx).text().trim().to_owned();
        if body.is_empty() || self.comment.sending {
            return;
        }
        let reply = self
            .comment
            .reply_at
            .take()
            .filter(|_| body.starts_with('@'));
        let at = if let Some(at) = reply {
            at
        } else if self.current_track() == Some(track) {
            self.status.position_ms
        } else {
            0
        };
        self.send_comment(track, body, at, window.bounds(), cx);
    }

    fn send_comment(
        &mut self,
        track: u64,
        body: String,
        at: u64,
        parent: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let revision = self.comment.input.read(cx).revision;
        self.comment.sending = true;
        cx.notify();
        self.perform(
            move |session| session.comment_action(track, &body, at),
            parent,
            cx,
            move |this, done, cx| {
                this.comment.sending = false;
                if done {
                    if this.comment.track == Some(track)
                        && this.comment.input.read(cx).revision == revision
                    {
                        this.comment.input.update(cx, |input, cx| input.clear(cx));
                        this.comment.reply = None;
                        this.comment.reply_at = None;
                    }
                    for item in &mut this.library.feed {
                        if item.track_id == Some(track) {
                            item.comments = Some(item.comments.unwrap_or(0) + 1);
                        }
                    }
                    if let Some(detail) = this
                        .track_view
                        .as_mut()
                        .and_then(|view| view.detail.as_mut())
                        .filter(|detail| detail.item.track_id == Some(track))
                    {
                        detail.item.comments = Some(detail.item.comments.unwrap_or(0) + 1);
                    }
                    this.reload_comments(track, cx);
                }
            },
        );
    }

    fn page_content(&self, page: Page, cx: &mut Context<Self>) -> AnyElement {
        match (self.state, page) {
            (State::Failed | State::SessionUnverified, _) => {
                connect::failed(&self.fades, self.state == State::SessionUnverified, cx)
                    .into_any_element()
            }
            (_, Page::Feed) if !self.signed_in_now() => {
                connect::sign_in_prompt(&self.fades, cx).into_any_element()
            }
            (State::Loading, Page::Home) if !self.library.shelves.is_empty() => {
                home::render(self, cx).into_any_element()
            }
            (State::Loading, Page::Home) => home::placeholder().into_any_element(),
            (State::Loading, Page::Feed) if self.library.feed.is_empty() => {
                feed::placeholder().into_any_element()
            }
            (_, Page::Library(_)) if !self.signed_in_now() => {
                connect::sign_in_prompt(&self.fades, cx).into_any_element()
            }
            (_, Page::Library(tab)) => library::render(tab, self, cx).into_any_element(),
            (State::Ready | State::Cached, Page::Home) => home::render(self, cx).into_any_element(),
            (_, Page::Feed) => feed::render(self, cx).into_any_element(),
            (_, Page::Track(_)) => pages::track(self, cx).into_any_element(),
            (_, Page::User(_)) => pages::user(self, cx).into_any_element(),
            (_, Page::Search) => pages::search(self, cx).into_any_element(),
            (_, Page::Playlist(_)) => pages::playlist(self, cx).into_any_element(),
            (_, Page::People(..)) => pages::people(self, cx).into_any_element(),
            (_, Page::Notifications) => notices::page(self, cx).into_any_element(),
            (_, Page::Messages(_)) => messages::page(self, cx).into_any_element(),
        }
    }

    fn image(&self, url: Option<&String>, size: f32) -> Option<Arc<RenderImage>> {
        let url = url?;
        match self.images.get(url) {
            Some(thumbs) => {
                thumbs.used.set(self.frame);
                Some(thumbs.pick(size))
            }
            None => {
                if !self.requested.contains(url) {
                    self.wanted.borrow_mut().push(url.clone());
                }
                None
            }
        }
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.scale = window.scale_factor();
        crate::lottie::set_scale(self.scale);
        self.frame += 1;
        self.active = window.is_window_active();
        theme::set_glass(self.settings.general.blur && self.active);
        let wanted = std::mem::take(&mut *self.wanted.borrow_mut());
        if !wanted.is_empty() {
            self.request_images(wanted, cx);
        }
        if !self.naming_playlist()
            && self
                .playlist_name
                .read(cx)
                .focus_handle()
                .is_focused(window)
        {
            window.focus(&self.focus, cx);
        }
        self.more_likes_if_near_end(cx);
        self.more_user_if_near_end(cx);
        self.more_people_if_near_end(cx);
        self.more_search_if_near_end(cx);
        self.more_feed_if_near_end(cx);
        self.lyrics_tick(cx);
        self.suggest_tick(cx);
        if self.ambient_live.replace(false) && !self.ambient_tick && window.is_window_active() {
            self.ambient_tick = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(AMBIENT_FRAME).await;
                this.update(cx, |this, cx| {
                    this.ambient_tick = false;
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        let shown = self.fades.value_or(PAGE, 1.).clamp(0., 1.);
        let width = f32::from(window.viewport_size().width);
        self.viewport = width;
        self.settle_width_input(window, cx);
        self.sync_inputs(cx);
        let target = if self.settings_open { 1. } else { 0. };
        self.fades
            .glide("settings-open", target, Duration::from_millis(380), target);
        let panel = self.fades.value_or("settings-open", target);
        self.viewport_h = f32::from(window.viewport_size().height);
        let limit = self.settings.content_limit();
        let content = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .when_some(limit, |el, limit| el.max_w(px(limit)))
            .flex()
            .flex_col()
            .opacity(shown)
            .child(self.page_content(self.page, cx));
        let account = top_bar::Account {
            user_id: self.library.user_id,
            signed_in: self.signed_in_now(),
            avatar: self.image(self.library.avatar.as_ref(), 32.),
            menu: self.profile_menu,
        };
        div()
            .key_context("Player")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &TogglePlay, _, cx| this.toggle(cx)))
            .on_action(cx.listener(|this, _: &CopySelection, _, cx| this.copy_selection(cx)))
            .on_action(cx.listener(|this, _: &NextTrack, _, cx| this.next(cx)))
            .on_action(cx.listener(|this, _: &PreviousTrack, _, cx| this.previous(cx)))
            .on_action(cx.listener(|this, _: &SeekForward, _, cx| this.seek_by(SEEK_STEP_MS, cx)))
            .on_action(cx.listener(|this, _: &SeekBackward, _, cx| this.seek_by(-SEEK_STEP_MS, cx)))
            .on_action(cx.listener(|this, action: &SeekTenth, _, cx| {
                this.seek(f32::from(action.0) / 10., cx)
            }))
            .on_action(cx.listener(|this, _: &VolumeUp, _, cx| this.step_volume(true, cx)))
            .on_action(cx.listener(|this, _: &VolumeDown, _, cx| this.step_volume(false, cx)))
            .on_action(cx.listener(|this, _: &ToggleMute, _, cx| this.toggle_mute(cx)))
            .on_action(cx.listener(|this, _: &ToggleLike, window, cx| {
                if this.now.is_some() {
                    this.toggle_like(window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleShuffle, _, cx| this.toggle_shuffle(cx)))
            .on_action(cx.listener(|this, _: &CycleRepeat, _, cx| this.cycle_repeat(cx)))
            .on_action(cx.listener(|this, _: &ShowQueue, _, cx| this.toggle_up_next(cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                let focus = this.search_input.read(cx).focus_handle().clone();
                window.focus(&focus, cx);
                // The last search stays in the field; typing replaces it.
                this.search_input.update(cx, |input, cx| input.mark_all(cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &GoBack, _, cx| this.back(cx)))
            .on_action(cx.listener(|this, _: &GoForward, _, cx| this.go_forward(cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| {
                this.zoom_to(this.zoom + ZOOM_STEP, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| {
                this.zoom_to(this.zoom - ZOOM_STEP, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ZoomReset, window, cx| this.zoom_to(1., window, cx)))
            .capture_any_mouse_down(cx.listener(|this, _: &gpui::MouseDownEvent, window, cx| {
                if !this.typing(window, cx) {
                    window.focus(&this.focus, cx);
                }
            }))
            .size_full()
            .relative()
            .bg(theme::bg())
            .text_color(theme::fg())
            .font_family(theme::FONT)
            .font_weight(gpui::FontWeight::MEDIUM)
            .text_size(px(14.))
            .line_height(px(20.))
            .child(outside_clicks(cx))
            .children(cfg!(target_os = "macos").then(|| swipe::listener(self, cx)))
            .on_mouse_down(
                gpui::MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.back(cx)),
            )
            .on_mouse_down(
                gpui::MouseButton::Navigate(gpui::NavigationDirection::Forward),
                cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.go_forward(cx)),
            )
            .child(
                div().absolute().inset_0().flex().child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .when(limit.is_some(), |el| el.items_center())
                        .child(content)
                        .when(matches!(self.state, State::Ready | State::Cached), |el| {
                            el.child(match self.page {
                                Page::Home => self.home_scroll.driver().into_any_element(),
                                Page::Feed => self.feed_scroll.driver().into_any_element(),
                                Page::Messages(_) => div().into_any_element(),
                                _ => self.detail_scroll.driver().into_any_element(),
                            })
                        }),
                ),
            )
            .child(vignette(180.).top_0().left_0().right_0().h(px(112.)))
            .child(vignette(0.).bottom_0().left_0().right_0().h(px(96.)))
            .child(vignette(90.).top_0().bottom_0().left_0().w(px(16.)))
            .child(vignette(270.).top_0().bottom_0().right_0().w(px(16.)))
            .child(self.fades.driver())
            .child(self.zoom_driver(cx))
            .children(self.zoom_toast(window))
            .children({
                let shown = lyrics::amount(self);
                (shown > 0.01)
                    .then(|| lyrics::render(self, shown, cx))
                    .flatten()
            })
            .when(
                self.karaoke_live.replace(false) && window.is_window_active(),
                |el| {
                    // Letter fill needs every frame; the ambient tick is too coarse.
                    window.request_animation_frame();
                    el
                },
            )
            .children(player::render(self, window, cx))
            .children(equalizer::render(self, cx))
            .children(up_next::render(self, cx))
            .when(panel > 0.01, |el| {
                el.child(settings::overlay(self, panel, cx))
            })
            .children(profile::overlays(self, cx))
            .children(edit::render(self, cx))
            .child(top_bar::render(self, account, window, cx))
            .when(self.state == State::Cached && !self.settings_open, |el| {
                el.child(
                    div()
                        .id("retry-account")
                        .absolute()
                        .top(px(62.))
                        .right(px(24.))
                        .rounded_full()
                        .bg(theme::glass())
                        .px(px(14.))
                        .py(px(7.))
                        .cursor_pointer()
                        .child(crate::i18n::tr("Showing saved data · Retry"))
                        .on_click(cx.listener(|this, _: &gpui::ClickEvent, _, cx| this.load(cx))),
                )
            })
            .children(swipe::mark(self))
            .children(notices::popup(self, cx))
            .children(messages::popup(self, cx))
            .children(peek::render(self, cx))
            .children(menu::render(self, cx))
            .children(picture::render(self, window, cx))
    }
}

/// Puts a fresh first page in front of a longer `list`, each item once.
fn put_first(list: &mut Vec<Item>, mut page: Vec<Item>) {
    let fresh: HashSet<String> = page.iter().map(|item| item.id.clone()).collect();
    page.extend(list.drain(..).filter(|item| !fresh.contains(&item.id)));
    *list = page;
}

/// The `items` that `list` does not have yet, each once.
fn unseen(list: &[Item], items: Vec<Item>) -> Vec<Item> {
    let mut seen: HashSet<String> = list.iter().map(|item| item.id.clone()).collect();
    items
        .into_iter()
        .filter(|item| seen.insert(item.id.clone()))
        .collect()
}

fn joined<T: Default>(handle: std::thread::ScopedJoinHandle<'_, T>) -> T {
    handle.join().unwrap_or_default()
}

fn outside_clicks(cx: &mut Context<Root>) -> impl IntoElement {
    let this = cx.entity().downgrade();
    gpui::canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            let this = this.clone();
            window.on_mouse_event(move |event: &gpui::MouseDownEvent, phase, window, cx| {
                if phase != gpui::DispatchPhase::Capture || event.button != gpui::MouseButton::Left
                {
                    return;
                }
                let _ = this.update(cx, |this, cx| this.outside_click(window, cx));
            });
        },
    )
    .absolute()
    .inset_0()
}

fn vignette(angle: f32) -> gpui::Div {
    div().absolute().bg(gpui::linear_gradient(
        angle,
        gpui::linear_color_stop(theme::shade(0.92), 0.),
        gpui::linear_color_stop(theme::shade(0.), 1.),
    ))
}

pub fn skeleton(width: f32, height: f32) -> impl IntoElement {
    div()
        .w(px(width))
        .h(px(height))
        .rounded(px(height / 2.))
        .bg(theme::glass())
}

pub fn artwork(image: Option<Arc<RenderImage>>, size: f32, radius: f32) -> AnyElement {
    match image {
        Some(image) => img(image)
            .flex_none()
            .size(px(size))
            .rounded(px(radius))
            .into_any_element(),
        None => div()
            .flex_none()
            .size(px(size))
            .rounded(px(radius))
            .bg(theme::card())
            .into_any_element(),
    }
}

pub fn ago(iso: &str) -> String {
    let Some(then) = timestamp(iso) else {
        return String::new();
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64);
    let seconds = (now - then).max(0);
    let (value, unit) = match seconds {
        0..60 => return crate::i18n::tr("just now").to_owned(),
        60..3_600 => (seconds / 60, "minute"),
        3_600..86_400 => (seconds / 3_600, "hour"),
        86_400..2_592_000 => (seconds / 86_400, "day"),
        2_592_000..31_536_000 => (seconds / 2_592_000, "month"),
        _ => (seconds / 31_536_000, "year"),
    };
    if crate::settings::russian() {
        let forms = match unit {
            "minute" => ["минуту", "минуты", "минут"],
            "hour" => ["час", "часа", "часов"],
            "day" => ["день", "дня", "дней"],
            "month" => ["месяц", "месяца", "месяцев"],
            _ => ["год", "года", "лет"],
        };
        let form = match (value % 10, value % 100) {
            (1, tail) if tail != 11 => forms[0],
            (2..=4, tail) if !(12..=14).contains(&tail) => forms[1],
            _ => forms[2],
        };
        return format!("{value} {form} назад");
    }
    let plural = if value == 1 { "" } else { "s" };
    format!("{value} {unit}{plural} ago")
}

fn timestamp(iso: &str) -> Option<i64> {
    let part = |range: std::ops::Range<usize>| iso.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (part(0..4)?, part(5..7)?, part(8..10)?);
    let (hour, minute, second) = (
        part(11..13).unwrap_or(0),
        part(14..16).unwrap_or(0),
        part(17..19).unwrap_or(0),
    );
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let year_of_era = shifted - era * 400;
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

pub fn duration(ms: u64) -> String {
    let seconds = ms / 1000;
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn heading(text: impl Into<gpui::SharedString>) -> impl IntoElement {
    div()
        .text_size(px(24.))
        .line_height(px(32.))
        .font_weight(gpui::FontWeight::BOLD)
        .child(text.into())
}

fn shuffle_slice(items: &mut [Item]) {
    let seed = RandomState::new();
    for index in (1..items.len()).rev() {
        let pick = (seed.hash_one(index) % (index as u64 + 1)) as usize;
        items.swap(index, pick);
    }
}
fn shuffled(items: &[Item], keep: usize) -> (Vec<Item>, usize) {
    let mut rest: Vec<Item> = items
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != keep)
        .map(|(_, item)| item.clone())
        .collect();
    shuffle_slice(&mut rest);
    let mut queue = Vec::with_capacity(items.len());
    queue.extend(items.get(keep).cloned());
    queue.extend(rest);
    (queue, 0)
}

const BLUR: f32 = 48.;
const SATURATION: f32 = 1.6;

pub fn popover(radius: f32, shown: f32) -> gpui::AnyElement {
    if theme::is_glass() {
        return glass_fade(radius, 0., shown).into_any_element();
    }
    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .bg(theme::popover())
        .border_1()
        .border_color(theme::stroke())
        .shadow_lg()
        .into_any_element()
}

pub fn glass(radius: f32, hover: f32) -> impl IntoElement {
    glass_fade(radius, hover, 1.)
}

pub fn glass_fade(radius: f32, hover: f32, shown: f32) -> impl IntoElement {
    let color = theme::mix(theme::player(), theme::player_hover(), hover);
    let tint = div().absolute().inset_0().rounded(px(radius));
    if !theme::is_glass() {
        return div()
            .absolute()
            .inset_0()
            .child(tint.bg(theme::solid(color)))
            .into_any_element();
    }
    let blur = ((shown - 0.4) / 0.6).clamp(0., 1.);
    let tint = tint.bg(color);
    div()
        .absolute()
        .inset_0()
        .child(
            gpui::canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    if blur > 0.01 {
                        window.paint_backdrop(
                            bounds,
                            gpui::Corners::all(px(radius)),
                            px(BLUR * blur),
                            1. + (SATURATION - 1.) * blur,
                        )
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
        .child(tint)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_new_playlist_goes_first_and_later_pages_stay() {
        let items = |ids: &[&str]| -> Vec<super::Item> {
            ids.iter()
                .map(|id| super::Item {
                    id: (*id).to_owned(),
                    ..Default::default()
                })
                .collect()
        };
        let mut list = items(&["a", "b", "c", "d"]);
        super::put_first(&mut list, items(&["new", "a", "b"]));
        let ids: Vec<&str> = list.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(ids, ["new", "a", "b", "c", "d"]);
    }

    #[test]
    fn a_filter_left_on_the_likes_tab_does_not_shift_the_overview() {
        use super::{Lib, Page, likes_shown};
        let items: Vec<super::Item> = [("1", "One"), ("2", "Two"), ("3", "Three")]
            .into_iter()
            .map(|(id, artist)| super::Item {
                id: id.to_owned(),
                subtitle: artist.to_owned(),
                ..Default::default()
            })
            .collect();
        let ids = |page| -> Vec<&str> {
            likes_shown(page, "three", &items)
                .iter()
                .map(|item| item.id.as_str())
                .collect()
        };
        assert_eq!(ids(Page::Library(Lib::Likes)), ["3"]);
        assert_eq!(ids(Page::Library(Lib::Overview)), ["1", "2", "3"]);
    }

    #[test]
    fn shortcuts_are_valid() {
        assert_eq!(super::shortcuts().len(), 28);
    }
}
