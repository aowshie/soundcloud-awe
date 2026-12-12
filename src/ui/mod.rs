mod action;
mod connect;
mod cover;
mod fade;
mod feed;
mod field;
mod home;
mod input;
mod lazy;
mod library;
mod edit;
mod menu;
mod messages;
mod peek;
mod notices;
mod pages;
mod player;
mod profile;
mod scroll;
mod settings;
mod side;
mod sign_in;
mod slider;
mod switch;
mod top_bar;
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

const IMAGE_WORKERS: usize = 4;
const UPDATE_COOLDOWN: Duration = Duration::from_secs(30);
const IMAGE_CAP: usize = 420;
const AMBIENT_FRAME: Duration = Duration::from_millis(40);
const HERO_CAP: usize = 12;
const STATUS_POLL: Duration = Duration::from_millis(100);
const BACKGROUND_POLLS: u32 = 4;
const PREFETCH_TTL: Duration = Duration::from_secs(600);
const SIDE_MIN: f32 = 1080.;
const NOTICES: usize = 50;
const COPIED_TIME: Duration = Duration::from_millis(1600);
const COMMENT_MAX: usize = 1000;
const SEARCH_MAX: usize = 200;
const HISTORY_MAX: usize = 32;
const SIDE_ITEMS: usize = 3;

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
const PAGE_FADE: Duration = Duration::from_millis(220);
const PAGE_SHIFT: f32 = 8.;
const RESTART_THRESHOLD_MS: u64 = 3000;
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

#[derive(Default)]
pub struct LibraryView {
    contexts: Vec<api::Recent>,
    history: Vec<Item>,
    collection: api::Collection,
    following: Vec<api::Profile>,
    loading: bool,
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
    more: bool,
    loading: bool,
}

pub struct UserView {
    id: u64,
    profile: Option<api::Profile>,
    tab: api::Tab,
    tabs: HashMap<api::Tab, Vec<Item>>,
    next: HashMap<api::Tab, String>,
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
    query: String,
    scope: Scope,
    found: api::Found,
    loading: bool,
}

impl SearchView {
    fn items(&self) -> &[Item] {
        match self.scope {
            Scope::Albums => &self.found.albums,
            Scope::Playlists => &self.found.playlists,
            _ => &self.found.tracks,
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
    ambient_tick: bool,
    active: bool,
    polls: u32,
    epoch: Instant,
    scale: f32,
    requested: HashSet<String>,
    image_failures: HashMap<String, u8>,
    sign_in_window: Option<crate::web::Control>,
    prefetched: HashMap<u64, Prefetched>,
    waves: HashMap<String, Arc<Vec<f32>>>,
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
    own_loading: bool,
    copy_stamp: usize,
    liked_sets: HashSet<String>,
    start_ratio: Option<f32>,
    play_source: Option<List>,
    wave_scrub: Option<WaveScrub>,
    wave_hover: Option<(String, f32)>,
    wave_live: Cell<Option<(u64, Instant)>>,
    audio: Audio,
    now: Option<NowPlaying>,
    status: Status,
    progress_bounds: Rc<Cell<Bounds<Pixels>>>,
    scrub: Option<f32>,
    shuffle: bool,
    repeat: Repeat,
    volume: volume::Volume,
    fades: fade::Fades,
    home_scroll: scroll::Smooth,
    shelf_scrolls: std::cell::RefCell<HashMap<String, gpui::ScrollHandle>>,
    lazy: lazy::Store,
    feed_scroll: scroll::Smooth,
    detail_scroll: scroll::Smooth,
    settings_scroll: scroll::Smooth,
    settings_closed: HashSet<&'static str>,
    history: Vec<Page>,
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
    title_copied: bool,
    track_view: Option<TrackView>,
    playlist_view: Option<PlaylistView>,
    sets: HashMap<String, Arc<api::PlaylistDetail>>,
    people_view: Option<PeopleView>,
    playlist_urns: std::cell::RefCell<HashMap<u64, String>>,
    suggested_offset: usize,
    user_view: Option<UserView>,
    search_view: Option<SearchView>,
    search_input: gpui::Entity<input::TextInput>,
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

gpui::actions!(player, [TogglePlay, ZoomIn, ZoomOut, ZoomReset]);

const ZOOM_MIN: f32 = 0.5;
const ZOOM_MAX: f32 = 1.5;
const ZOOM_STEP: f32 = 0.1;
const ZOOM_TOAST: Duration = Duration::from_millis(1400);

pub fn bind_keys(cx: &mut gpui::App) {
    input::bind(cx);
    cx.bind_keys([
        gpui::KeyBinding::new("space", TogglePlay, Some("Player && !TextInput")),
        gpui::KeyBinding::new("ctrl-=", ZoomIn, None),
        gpui::KeyBinding::new("ctrl-+", ZoomIn, None),
        gpui::KeyBinding::new("ctrl-shift-=", ZoomIn, None),
        gpui::KeyBinding::new("ctrl--", ZoomOut, None),
        gpui::KeyBinding::new("ctrl-0", ZoomReset, None),
    ]);
}

pub struct NowPlaying {
    queue: Vec<Item>,
    original: Vec<Item>,
    index: usize,
    loading: bool,
    failed: bool,
    protected: bool,
    request: u64,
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
            session: Arc::new(Session::new(token::load())),
            library: Library::default(),
            images: HashMap::new(),
            wanted: std::cell::RefCell::new(Vec::new()),
            frame: 0,
            heroes: HashMap::new(),
            profile: profile::State::default(),
            ambients: HashMap::new(),
            ambient_live: Cell::new(false),
            ambient_tick: false,
            active: true,
            polls: 0,
            epoch: Instant::now(),
            scale: 1.,
            requested: HashSet::new(),
            image_failures: HashMap::new(),
            sign_in_window: None,
            waves: HashMap::new(),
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
            own_loading: false,
            copy_stamp: 0,
            liked_sets: HashSet::new(),
            start_ratio: None,
            play_source: None,
            wave_scrub: None,
            wave_hover: None,
            wave_live: Cell::new(None),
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
            lazy: Default::default(),
            feed_scroll: scroll::Smooth::default(),
            detail_scroll: scroll::Smooth::default(),
            settings_scroll: scroll::Smooth::default(),
            settings_closed: HashSet::new(),
            history: Vec::new(),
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
            settings_open: false,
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
            discord: crate::discord::Discord::new(),
            notifications: Vec::new(),
            notices_loading: false,
            notice_popup: false,
            notice_filter: None,
            filter_menu: false,
            profile_menu: false,
            bell_hovered: Rc::new(Cell::new(false)),
            bar_room: Rc::new(Cell::new((0., 0., 0.))),
            title_copied: false,
            track_view: None,
            playlist_view: None,
            sets: HashMap::new(),
            people_view: None,
            playlist_urns: std::cell::RefCell::new(HashMap::new()),
            suggested_offset: 0,
            user_view: None,
            search_view: None,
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
        root.load(cx);
        root.watch_audio(cx);
        root.apply_settings();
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

    fn open(&mut self, page: Page, cx: &mut Context<Self>) {
        self.dismiss_peek();
        self.close_menu(cx);
        if self.page == page {
            return;
        }
        self.history.push(self.page);
        if self.history.len() > HISTORY_MAX {
            self.history.remove(0);
        }
        self.show(page, cx);
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = self.history.pop() {
            self.show(page, cx);
        }
    }

    fn show(&mut self, page: Page, cx: &mut Context<Self>) {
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
            self.fades.tween(PAGE, 1., PAGE_FADE, 0.);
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
                    if phase != gpui::DispatchPhase::Capture || !event.modifiers.control {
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
            Page::User(id) => self.load_user(id, true, cx),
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
            Page::Library(_) => {
                self.load_likes(false, cx);
                self.load_library_view(cx);
                self.refreshing = None;
            }
            Page::Search => self.refreshing = None,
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
        cx.spawn(async move |this, cx| {
            let liked = cx
                .background_executor()
                .spawn(async move { session.liked_ids() })
                .await;
            this.update(cx, |this, cx| {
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
        cx.spawn(async move |this, cx| {
            let request_session = session.clone();
            let result = cx
                .background_executor()
                .spawn(async move { request_session.library() })
                .await;
            this.update(cx, |this, cx| {
                if !Arc::ptr_eq(&session, &this.session) || this.state != State::Ready {
                    return;
                }
                match result {
                    Ok(library) => {
                        this.library = library;
                        this.fetch_images(cx);
                        this.fetch_waves(cx);
                        let feed = this.library.feed.clone();
                        this.request_sets(&feed, cx);
                    }
                    Err(ApiError::Unauthorized) => this.state = State::SessionUnverified,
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
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let (detail, comments, related, likers, comment_likes, timed) = cx
                .background_executor()
                .spawn(async move {
                    std::thread::scope(|scope| {
                        let detail = scope.spawn(|| session.track(id).ok());
                        let related = scope.spawn(|| session.related(id));
                        let likers = scope.spawn(|| session.likers(id, 50));
                        let timed = scope.spawn(|| session.timed_comments(id));
                        let comments = session.comments(id, api::CommentSort::Newest);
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
                view.comments = comments;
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
        match item.track_id {
            Some(id) => Some(Page::Track(id)),
            None if item.id.contains("playlist") => Some(self.playlist_page(&item.id)),
            None => None,
        }
    }

    fn load_playlist(&mut self, key: u64, quiet: bool, cx: &mut Context<Self>) {
        self.fetched.insert(Page::Playlist(key), Instant::now());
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
        cx.spawn(async move |this, cx| {
            let detail = cx
                .background_executor()
                .spawn(async move { session.playlist(&urn, true).ok() })
                .await;
            this.update(cx, |this, cx| {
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
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { session.profile(user).ok() })
                .await;
            this.update(cx, |this, cx| {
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
        let Some(user) = self.library.user_id else {
            return;
        };
        if self.library_view.loading {
            return;
        }
        self.library_view.loading = true;
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let (contexts, history, collection, following) = cx
                .background_executor()
                .spawn(async move {
                    std::thread::scope(|scope| {
                        let contexts = scope.spawn(|| session.contexts(LIBRARY_CONTEXTS));
                        let collection = scope.spawn(|| session.collection());
                        let following = scope.spawn(|| session.followings(user, LIBRARY_FOLLOWING));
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
                more: false,
                loading: true,
            });
        }
        let session = self.session.clone();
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
                            Some(kind) => (session.people_page(kind, id, None), Vec::new()),
                        };
                        let (owner, avatar, counts) = joined(head);
                        (owner, avatar, counts, people, items)
                    })
                })
                .await;
            this.update(cx, |this, cx| {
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
                view.more = false;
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
        cx.spawn(async move |this, cx| {
            let people = cx
                .background_executor()
                .spawn(async move { session.suggested(offset) })
                .await;
            if people.is_empty() {
                return;
            }
            this.update(cx, |this, cx| {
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
                let images = detail
                    .tracks
                    .iter()
                    .take(SET_ROWS)
                    .filter_map(|item| item.artwork.clone())
                    .collect();
                this.sets.insert(item.id.clone(), Arc::new(detail));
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
            .filter(|urn| self.requested.insert(format!("set:{urn}")))
            .collect();
        self.fetch_sets(urns, cx);
    }

    pub(super) fn playlist_changed(&mut self, playlist: u64, cx: &mut Context<Self>) {
        let urn = format!("soundcloud:playlists:{playlist}");
        self.fetched.retain(|page, _| !matches!(page, Page::Playlist(_)));
        if self.sets.contains_key(&urn) {
            self.requested.insert(format!("set:{urn}"));
            self.fetch_sets(vec![urn.clone()], cx);
        } else {
            self.requested.remove(&format!("set:{urn}"));
        }
        let open = self
            .playlist_view
            .as_ref()
            .filter(|view| view.detail.as_ref().is_some_and(|detail| detail.item.id == urn))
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
        cx.spawn(async move |this, cx| {
            for urn in urns {
                let fetch = urn.clone();
                let session = session.clone();
                let detail = cx
                    .background_executor()
                    .spawn(async move { session.playlist(&fetch, false).ok() })
                    .await;
                let Some(detail) = detail else {
                    continue;
                };
                let alive = this.update(cx, |this, cx| {
                    let shown = detail.tracks.iter().take(SET_ROWS);
                    let images = shown
                        .clone()
                        .filter_map(|item| item.artwork.clone())
                        .collect();
                    let waves = shown.filter_map(|item| item.waveform.clone()).collect();
                    this.sets.insert(urn, Arc::new(detail));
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
        if self.heroes.contains_key(&url) {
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
            if let Some((image, ambient)) = loaded {
                this.update(cx, |this, cx| {
                    if this.heroes.len() >= HERO_CAP {
                        this.heroes.clear();
                        this.ambients.clear();
                    }
                    if let Some(ambient) = ambient {
                        this.ambients.insert(url.clone(), ambient);
                    }
                    this.heroes.insert(url, image);
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn hero(&self, url: Option<&String>) -> Option<Arc<RenderImage>> {
        url.and_then(|url| self.heroes.get(url).cloned())
            .or_else(|| self.image(url, HERO))
    }

    fn load_user(&mut self, id: u64, quiet: bool, cx: &mut Context<Self>) {
        self.fetched.insert(Page::User(id), Instant::now());
        let keep = quiet && self.user_view.as_ref().is_some_and(|view| view.id == id);
        if !keep {
            self.user_view = Some(UserView {
                id,
                profile: None,
                tab: api::Tab::All,
                tabs: HashMap::new(),
                next: HashMap::new(),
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
        cx.spawn(async move |this, cx| {
            let (profile, (all, next), likes, followings, comments, links, followers, fans) = cx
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
                            joined(all),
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
                this.settle(Page::User(id), cx);
                if keep && profile.is_none() {
                    return;
                }
                let Some(view) = this.user_view.as_mut().filter(|view| view.id == id) else {
                    return;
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
                view.profile = profile;
                let sets = all.clone();
                view.tabs.insert(api::Tab::All, all);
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
            return;
        }
        view.tab = tab;
        cx.notify();
        if view.tabs.contains_key(&tab) {
            return;
        }
        view.tab_loading = true;
        self.load_tab(tab, None, cx);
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
        cx.spawn(async move |this, cx| {
            let request = offset.clone();
            let (items, next) = cx
                .background_executor()
                .spawn(async move { session.user_tab_page(id, tab, request.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                let Some(view) = this.user_view.as_mut().filter(|view| view.id == id) else {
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
                let user = view.id;
                let list = view.tabs.entry(tab).or_default();
                let seen: HashSet<String> = list.iter().map(|item| item.id.clone()).collect();
                list.extend(items.into_iter().filter(|item| !seen.contains(&item.id)));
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
            (!view.more && !view.tab_loading)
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
        self.search_input.update(cx, |input, cx| input.clear(cx));
        if api::soundcloud_link(&query).is_some() {
            self.open_link(query, cx);
            return;
        }
        self.search_for(query, cx);
    }

    fn open_link(&mut self, url: String, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let request = url.clone();
        cx.spawn(async move |this, cx| {
            let resolved = cx
                .background_executor()
                .spawn(async move { session.resolve(&request) })
                .await;
            this.update(cx, |this, cx| {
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
        self.search_view = Some(SearchView {
            query: query.clone(),
            scope: Scope::All,
            found: api::Found::default(),
            loading: true,
        });
        if self.page == Page::Search {
            self.show(Page::Search, cx);
        } else {
            self.open(Page::Search, cx);
        }
        let session = self.session.clone();
        let request = query.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { session.search(&request) })
                .await;
            this.update(cx, |this, cx| {
                let Some(view) = this.search_view.as_mut().filter(|view| view.query == query)
                else {
                    return;
                };
                let items = found
                    .tracks
                    .iter()
                    .chain(&found.albums)
                    .chain(&found.playlists);
                let mut images: Vec<String> = found
                    .people
                    .iter()
                    .filter_map(|p| p.avatar.clone())
                    .collect();
                images.extend(items.clone().filter_map(|item| item.artwork.clone()));
                let waves = items.filter_map(|item| item.waveform.clone()).collect();
                let sets: Vec<Item> = found
                    .albums
                    .iter()
                    .chain(&found.playlists)
                    .cloned()
                    .collect();
                view.found = found;
                view.loading = false;
                this.request_sets(&sets, cx);
                this.request_images(images, cx);
                this.request_waves(waves, cx);
                cx.notify();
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

    fn play_list(&mut self, list: List, index: usize, cx: &mut Context<Self>) {
        let items = self.list_items(list);
        self.play_source = Some(list);
        self.play(&items, index, cx);
        self.play_source = None;
    }

    fn likes_source(list: Option<List>) -> bool {
        matches!(list, Some(List::Liked | List::MyLikes))
    }

    fn extend_queue(&mut self, source: List, items: &[Item]) {
        let Some(now) = self.now.as_mut().filter(|now| match source {
            List::Liked | List::MyLikes => Self::likes_source(now.source),
            other => now.source == Some(other),
        }) else {
            return;
        };
        let known: HashSet<String> = now.queue.iter().map(|item| item.id.clone()).collect();
        let fresh: Vec<Item> = items
            .iter()
            .filter(|item| item.track_id.is_some() && !known.contains(&item.id))
            .cloned()
            .collect();
        now.original.extend(fresh.iter().cloned());
        now.queue.extend(fresh);
    }

    fn top_up_queue(&mut self, cx: &mut Context<Self>) {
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
            let (user, next, request) = (more.user, more.next.clone(), now.request);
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

    fn continue_likes(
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
        cx.spawn(async move |this, cx| {
            let (items, next) = cx
                .background_executor()
                .spawn(async move { session.user_tab_page(user, api::Tab::Likes, next.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                let Some(now) = this.now.as_mut().filter(|now| now.request == request) else {
                    return;
                };
                let Some(more) = now.more.as_mut() else {
                    return;
                };
                more.loading = false;
                more.started = true;
                more.next = next.filter(|_| !items.is_empty());
                let resume = std::mem::take(&mut more.resume);
                let finished = more.next.is_none();
                let known: HashSet<u64> =
                    now.queue.iter().filter_map(|item| item.track_id).collect();
                let fresh: Vec<Item> = items
                    .into_iter()
                    .filter(|item| item.track_id.is_some_and(|id| !known.contains(&id)))
                    .collect();
                let images: Vec<String> = fresh
                    .iter()
                    .filter_map(|item| item.artwork.clone())
                    .collect();
                let added = !fresh.is_empty();
                now.original.extend(fresh.iter().cloned());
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

    fn autoplay_related(&mut self, cx: &mut Context<Self>) {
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
        cx.spawn(async move |this, cx| {
            let related = cx
                .background_executor()
                .spawn(async move { session.related(track_id) })
                .await;
            this.update(cx, |this, cx| {
                let Some(now) = this.now.as_mut().filter(|now| now.request == request) else {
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

    fn play_list_at(&mut self, list: List, index: usize, ratio: f32, cx: &mut Context<Self>) {
        self.start_ratio = Some(ratio);
        self.play_list(list, index, cx);
        self.start_ratio = None;
    }

    fn play(&mut self, items: &[Item], index: usize, cx: &mut Context<Self>) {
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
        let source = self.play_source;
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
            source,
            tab,
            more,
            autoplay: false,
        });
        self.start_current(cx);
        self.top_up_queue(cx);
    }

    fn shuffle_list(&mut self, list: List, cx: &mut Context<Self>) {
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
        self.play(&items, index, cx);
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
        let filter = self.likes_query.to_lowercase();
        let words: Vec<&str> = filter.split_whitespace().collect();
        view.items
            .iter()
            .filter(|item| {
                words.is_empty() || {
                    let haystack = format!("{} {}", item.title, item.subtitle).to_lowercase();
                    words.iter().all(|word| haystack.contains(word))
                }
            })
            .collect()
    }

    fn load_likes(&mut self, more: bool, cx: &mut Context<Self>) {
        let Some(user) = self.library.user_id else {
            return;
        };
        let offset = match (&self.likes_view, more) {
            (Some(view), true) if view.loading => return,
            (Some(view), true) => match view.next.clone() {
                Some(next) => Some(next),
                None => return,
            },
            _ => None,
        };
        let known = self.library.liked.len();
        match self.likes_view.as_mut().filter(|_| more) {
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
        let request = offset.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { session.track_likes(user, request.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                let Some(view) = this.likes_view.as_mut() else {
                    return;
                };
                view.loading = false;
                match result {
                    Ok((items, next)) => {
                        let images: Vec<String> = items
                            .iter()
                            .filter_map(|item| item.artwork.clone())
                            .collect();
                        let seen: HashSet<String> =
                            view.items.iter().map(|item| item.id.clone()).collect();
                        let fresh: Vec<Item> = items
                            .into_iter()
                            .filter(|item| !seen.contains(&item.id))
                            .collect();
                        view.items.extend(fresh.iter().cloned());
                        view.next = next;
                        view.failed = false;
                        let waves: Vec<String> = fresh
                            .iter()
                            .filter_map(|item| item.waveform.clone())
                            .collect();
                        this.extend_queue(List::Liked, &fresh);
                        this.request_images(images, cx);
                        this.request_waves(waves, cx);
                    }
                    Err(_) => {
                        if offset.is_none() {
                            view.failed = true;
                        }
                        view.next = None;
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
            .filter(|view| view.kind == kind && view.id == id && !view.loading && !view.more)
            .and_then(|view| view.next.clone())
        else {
            return;
        };
        let handle = &self.detail_scroll.handle;
        let left = f32::from(handle.max_offset().y) + f32::from(handle.offset().y);
        if left >= 1600. {
            return;
        }
        if let Some(view) = self.people_view.as_mut() {
            view.more = true;
        }
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let (people, next) = cx
                .background_executor()
                .spawn(async move { session.people_page(api_kind, id, Some(&next)) })
                .await;
            this.update(cx, |this, cx| {
                let Some(view) = this
                    .people_view
                    .as_mut()
                    .filter(|view| view.kind == kind && view.id == id)
                else {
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
                view.more = false;
                cx.notify();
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
                .is_none_or(|view| view.loading || view.next.is_none())
        {
            return;
        }
        let handle = &self.detail_scroll.handle;
        let left = f32::from(handle.max_offset().y) + f32::from(handle.offset().y);
        if left < 1200. {
            self.load_likes(true, cx);
        }
    }

    fn play_shelf(&mut self, shelf: usize, index: usize, cx: &mut Context<Self>) {
        if let Some(items) = self
            .library
            .shelves
            .get(shelf)
            .map(|shelf| shelf.items.clone())
        {
            self.play(&items, index, cx);
        }
    }

    fn start_current(&mut self, cx: &mut Context<Self>) {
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
            self.note_played(played, cx);
        }
        let Some(now) = self.now.as_mut() else {
            return;
        };
        let Some(track_id) = now.queue.get(now.index).and_then(|item| item.track_id) else {
            return;
        };
        now.request += 1;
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
        cx.spawn(async move |this, cx| {
            let stream = cx
                .background_executor()
                .spawn(async move { session.stream(track_id) })
                .await;
            this.update(cx, |this, cx| {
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

    fn prefetch_next(&mut self, cx: &mut Context<Self>) {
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
        if self.prefetched.contains_key(&track_id) {
            return;
        }
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { session.prefetch(track_id) })
                .await;
            if let Ok((hls, head)) = result {
                this.update(cx, |this, _| {
                    this.prefetched.insert(
                        track_id,
                        Prefetched {
                            at: Instant::now(),
                            hls: Arc::new(hls),
                            head,
                        },
                    );
                })
                .ok();
            }
        })
        .detach();
    }

    fn starting(&self) -> bool {
        self.now.as_ref().is_some_and(|now| {
            !now.failed && (now.loading || (!self.status.loaded && !self.status.failed))
        })
    }

    fn toggle(&mut self, cx: &mut Context<Self>) {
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

    fn next(&mut self, cx: &mut Context<Self>) {
        self.advance(self.repeat != Repeat::Off, cx);
    }

    fn advance(&mut self, wrap: bool, cx: &mut Context<Self>) {
        let Some(now) = self.now.as_mut() else {
            return;
        };
        if now.index + 1 < now.queue.len() {
            now.index += 1;
            self.start_current(cx);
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

    fn finished(&mut self, cx: &mut Context<Self>) {
        match self.repeat {
            Repeat::One => self.audio.seek(0),
            Repeat::All => self.advance(true, cx),
            Repeat::Off => self.advance(false, cx),
        }
    }

    fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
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

    fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
        cx.notify();
    }

    fn current_track(&self) -> Option<u64> {
        self.now
            .as_ref()
            .and_then(|now| now.queue.get(now.index))
            .and_then(|item| item.track_id)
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
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { session.liked_sets() })
                .await;
            if let Some(found) = found {
                this.update(cx, |this, cx| {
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
        let liked = !self.library.liked.contains(&track);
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
        if liked {
            self.library.liked.insert(track);
        } else {
            self.library.liked.remove(&track);
        }
        cx.notify();
        self.perform(
            move |session| session.like_action(user, track, liked),
            parent,
            cx,
            move |this, done, _| {
                if !done {
                    if liked {
                        this.library.liked.remove(&track);
                    } else {
                        this.library.liked.insert(track);
                    }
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
        cx.spawn(async move |this, cx| {
            let action = cx
                .background_executor()
                .spawn(async move { build(&session) })
                .await;
            this.update(cx, |this, cx| {
                let opened = action
                    .ok()
                    .and_then(|action| action::open(&action, parent, this.scale));
                match opened {
                    Some((_, events)) => Self::watch_web(events, cx, move |this, found, cx| {
                        let ok = found.as_deref() == Some("ok");
                        this.last_failure = if ok {
                            None
                        } else {
                            Some(
                                found
                                    .map(|text| {
                                        text.trim_start_matches("fail:").chars().take(160).collect()
                                    })
                                    .unwrap_or_else(|| "no response".to_owned()),
                            )
                        };
                        finish(this, ok, cx)
                    }),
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

    fn previous(&mut self, cx: &mut Context<Self>) {
        let Some(now) = self.now.as_mut() else {
            return;
        };
        if self.status.position_ms > RESTART_THRESHOLD_MS || now.index == 0 {
            self.audio.seek(0);
        } else {
            now.index -= 1;
            self.start_current(cx);
        }
    }

    fn seek(&mut self, ratio: f32, cx: &mut Context<Self>) {
        if self.status.duration_ms > 0 && !self.starting() {
            let target = (self.status.duration_ms as f32 * ratio) as u64;
            self.status.position_ms = target;
            self.audio.seek(target);
            cx.notify();
        }
    }

    fn watch_audio(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(STATUS_POLL).await;
                let alive = this.update(cx, |this, cx| {
                    this.poll_tray(cx);
                    this.poll_taskbar(cx);
                    this.sync_discord();
                    this.audio.tick();
                    let status = this.audio.status();
                    if status == this.status {
                        return;
                    }
                    this.polls = this.polls.wrapping_add(1);
                    let moved_only = Status {
                        position_ms: this.status.position_ms,
                        ..status
                    } == this.status;
                    if moved_only
                        && (!this.hwnd.is_some_and(crate::native::visible)
                            || (!this.active && this.polls % BACKGROUND_POLLS != 0))
                    {
                        this.status = status;
                        return;
                    }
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

    fn signed_in_now(&self) -> bool {
        self.session.signed_in()
    }

    fn sign_in(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(control) = &self.sign_in_window {
            control.activate();
            return;
        }
        let (control, events) = sign_in::open(window.bounds(), window.scale_factor());
        self.sign_in_window = Some(control);
        Self::watch_web(events, cx, |this, found, cx| {
            this.sign_in_window = None;
            if let Some(token) = found {
                this.signed_in(token, cx);
            }
        });
    }

    fn signed_in(&mut self, token: String, cx: &mut Context<Self>) {
        token::save(&token);
        self.session = Arc::new(Session::new(Some(token)));
        self.load(cx);
    }

    fn sign_out(&mut self, cx: &mut Context<Self>) {
        self.profile_menu = false;
        token::forget();
        self.session = Arc::new(Session::new(None));
        self.page = Page::Home;
        self.history.clear();
        self.likes_view = None;
        self.notifications.clear();
        self.load(cx);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.state = State::Loading;
        self.refreshing = None;
        cx.notify();
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let request_session = session.clone();
            let result = cx
                .background_executor()
                .spawn(async move { request_session.library() })
                .await;
            this.update(cx, |this, cx| {
                if !Arc::ptr_eq(&session, &this.session) {
                    return;
                }
                match result {
                    Ok(library) => {
                        this.library = library;
                        this.state = State::Ready;
                        this.fetch_images(cx);
                        this.fetch_waves(cx);
                        let feed = this.library.feed.clone();
                        this.request_sets(&feed, cx);
                        this.load_notifications(cx);
                        this.load_liked_sets(cx);
                        this.load_reposts(cx);
                        this.load_conversations(cx);
                        if this.settings.general.check_updates_on_startup
                            && this.requested.insert("update-check".to_owned())
                        {
                            this.check_update(true, cx);
                        }
                    }
                    Err(ApiError::Unauthorized) => this.state = State::SessionUnverified,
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
            .filter(|url| self.requested.insert(url.clone()))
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
                let Some(wave) = wave else {
                    continue;
                };
                let alive = this.update(cx, |this, cx| {
                    this.waves.insert(url, Arc::new(wave));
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
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(title));
        self.title_copied = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED_TIME).await;
            this.update(cx, |this, cx| {
                this.title_copied = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn load_notifications(&mut self, cx: &mut Context<Self>) {
        if self.notices_loading || self.library.user_id.is_none() {
            return;
        }
        self.notices_loading = true;
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let list = cx
                .background_executor()
                .spawn(async move { session.notifications(NOTICES) })
                .await;
            this.update(cx, |this, cx| {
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

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.clone();
        cx.background_spawn(async move { crate::settings::save_latest(settings) })
            .detach();
        let previous = std::mem::replace(&mut self.applied, self.settings.clone());
        crate::settings::apply(&self.settings);
        let now = &self.settings;
        if let Some(hwnd) = self.hwnd {
            if previous.app_icon != now.app_icon {
                crate::native::set_icon(hwnd, now.app_icon);
            }
            if previous.general.streamer_mode != now.general.streamer_mode {
                crate::native::protect(hwnd, now.general.streamer_mode);
            }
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

    fn apply_settings(&mut self) {
        crate::settings::apply(&self.settings);
        if let Some(hwnd) = self.hwnd {
            crate::native::set_icon(hwnd, self.settings.app_icon);
            crate::native::protect(hwnd, self.settings.general.streamer_mode);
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
            cx.background_spawn(async move { crate::settings::save_latest(settings) })
                .detach();
        }
        self.sync_permalink(cx);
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

    fn check_update(&mut self, quiet: bool, cx: &mut Context<Self>) {
        self.updating = Updating::Checking;
        self.checked_at = Some(std::time::Instant::now());
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::update::check() })
                .await;
            this.update(cx, |this, cx| {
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
        let mac = titlebar.window_buttons == crate::settings::Buttons::Macos;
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
        if self.field_hovered.get() {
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
        self.comment.sending = true;
        cx.notify();
        self.perform(
            move |session| session.comment_action(track, &body, at),
            parent,
            cx,
            move |this, done, cx| {
                this.comment.sending = false;
                if done {
                    if this.comment.track == Some(track) {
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
            (State::Loading, Page::Home) => home::placeholder().into_any_element(),
            (State::Loading, Page::Feed) => feed::placeholder().into_any_element(),
            (_, Page::Library(_)) if !self.signed_in_now() => {
                connect::sign_in_prompt(&self.fades, cx).into_any_element()
            }
            (_, Page::Library(tab)) => library::render(tab, self, cx).into_any_element(),
            (State::Ready, Page::Home) => home::render(self, cx).into_any_element(),
            (State::Ready, Page::Feed) => feed::render(self, cx).into_any_element(),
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
        self.more_likes_if_near_end(cx);
        self.more_user_if_near_end(cx);
        self.more_people_if_near_end(cx);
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
            .mt(px((1. - shown) * PAGE_SHIFT))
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
            .on_mouse_down(
                gpui::MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| this.back(cx)),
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
                        .when(self.state == State::Ready, |el| {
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
            .children(player::render(self, cx))
            .when(panel > 0.01, |el| {
                el.child(settings::overlay(self, panel, cx))
            })
            .children(profile::overlays(self, cx))
            .children(edit::render(self, cx))
            .child(top_bar::render(self, account, window, cx))
            .children(notices::popup(self, cx))
            .children(messages::popup(self, cx))
            .children(peek::render(self, cx))
            .children(menu::render(self, cx))
    }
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

fn shuffled(items: &[Item], keep: usize) -> (Vec<Item>, usize) {
    let mut rest: Vec<Item> = items
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != keep)
        .map(|(_, item)| item.clone())
        .collect();
    let seed = RandomState::new();
    for index in (1..rest.len()).rev() {
        let pick = (seed.hash_one(index) % (index as u64 + 1)) as usize;
        rest.swap(index, pick);
    }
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
