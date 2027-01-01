use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, Entity, FontWeight, MouseButton, MouseDownEvent,
    MouseMoveEvent, PathPromptOptions, Pixels, RenderImage, SharedString, Window, canvas, div,
    prelude::*, px, svg,
};
use serde_json::Value;

use super::input::TextInput;
use super::{Page, Root, artwork, glass};
use crate::theme;
use crate::thumb;

const PANEL_W: f32 = 680.;
const IMAGE: f32 = 180.;
const UPLOAD_MAX: u64 = 16 * 1024 * 1024;
const BREAK: char = '\u{21b5}';
const TRACKS_MAX: usize = 500;
const ROW: f32 = 44.;
const ROW_GAP: f32 = 6.;
const PITCH: f32 = ROW + ROW_GAP;
const ART: f32 = 28.;
/// How far the mouse moves before a press on a row becomes a drag.
const DRAG_START: f32 = 4.;
const SHIFT: Duration = Duration::from_millis(200);
const CHECK_DELAY: Duration = Duration::from_millis(450);

#[derive(Clone, Copy, PartialEq)]
enum UrlCheck {
    Same,
    Checking,
    Free,
    Taken,
    Invalid,
    Unknown,
}

#[derive(Clone)]
struct EditTrack {
    id: u64,
    /// Unknown until looked up, for tracks the playlist lists by id alone.
    name: Option<String>,
    art: Option<String>,
}

struct TrackDrag {
    from: usize,
    /// Where in the row it was taken, so the row does not jump to the mouse.
    grab: f32,
    start: f32,
    y: f32,
    active: bool,
}

#[derive(Clone, Copy)]
enum Kind {
    Text(usize),
    Long(usize),
    Date,
    Choice(&'static [(&'static str, &'static str)]),
    Radio(&'static [(&'static str, &'static str, &'static str)]),
    Check,
    YesNo,
    Offline,
    Snippet,
}

struct Spec {
    tab: usize,
    row: u8,
    id: &'static str,
    key: &'static str,
    label: &'static str,
    kind: Kind,
    hint: &'static str,
}

const fn f(
    tab: usize,
    row: u8,
    id: &'static str,
    key: &'static str,
    label: &'static str,
    kind: Kind,
) -> Spec {
    Spec {
        tab,
        row,
        id,
        key,
        label,
        kind,
        hint: "",
    }
}

const fn fh(
    tab: usize,
    row: u8,
    id: &'static str,
    key: &'static str,
    label: &'static str,
    kind: Kind,
    hint: &'static str,
) -> Spec {
    Spec {
        tab,
        row,
        id,
        key,
        label,
        kind,
        hint,
    }
}

const PRIVACY_TRACK: &[(&str, &str, &str)] = &[
    (
        "public",
        "Public",
        "Anyone will be able to listen to this track.",
    ),
    (
        "private",
        "Private",
        "Only you and people you share a secret link with can listen.",
    ),
];
const PRIVACY_SET: &[(&str, &str, &str)] = &[
    (
        "public",
        "Public",
        "Anyone will be able to listen to this playlist.",
    ),
    (
        "private",
        "Private",
        "Only you and people you share a secret link with can listen.",
    ),
];
const SET_TYPE: &[(&str, &str)] = &[
    ("", "Playlist"),
    ("album", "Album"),
    ("ep", "EP"),
    ("single", "Single"),
    ("compilation", "Compilation"),
];
const LICENSE: &[(&str, &str, &str)] = &[
    ("all-rights-reserved", "All Rights Reserved", ""),
    ("cc-by", "Creative Commons", ""),
];
const SNIPPET: u32 = 20;

const PLAYLIST_TABS: &[&str] = &["Basic info", "Tracks", "Metadata"];
const TRACK_TABS: &[&str] = &["Basic info", "Metadata", "Permissions", "Advanced"];

const PLAYLIST: &[Spec] = &[
    f(0, 0, "ed-p-title", "title", "Title", Kind::Text(100)),
    f(
        0,
        1,
        "ed-p-permalink",
        "permalink",
        "Permalink",
        Kind::Text(255),
    ),
    f(
        0,
        2,
        "ed-p-type",
        "set_type",
        "Playlist type",
        Kind::Choice(SET_TYPE),
    ),
    f(
        0,
        3,
        "ed-p-date",
        "release_date",
        "Release date",
        Kind::Date,
    ),
    f(0, 3, "ed-p-genre", "genre", "Genre", Kind::Text(50)),
    f(
        0,
        4,
        "ed-p-tags",
        "tag_list",
        "Additional tags",
        Kind::Text(500),
    ),
    f(
        0,
        5,
        "ed-p-desc",
        "description",
        "Description",
        Kind::Long(4000),
    ),
    f(
        0,
        6,
        "ed-p-sharing",
        "sharing",
        "Privacy",
        Kind::Radio(PRIVACY_SET),
    ),
    f(
        2,
        0,
        "ed-p-buy",
        "purchase_url",
        "Buy-link",
        Kind::Text(255),
    ),
    f(
        2,
        1,
        "ed-p-buy-title",
        "purchase_title",
        "Buy-link title",
        Kind::Text(30),
    ),
    f(
        2,
        1,
        "ed-p-label",
        "label_name",
        "Record label",
        Kind::Text(100),
    ),
    f(
        2,
        2,
        "ed-p-license",
        "license",
        "License",
        Kind::Radio(LICENSE),
    ),
];

const TRACK: &[Spec] = &[
    f(0, 0, "ed-t-title", "title", "Title", Kind::Text(100)),
    f(
        0,
        1,
        "ed-t-permalink",
        "permalink",
        "Permalink",
        Kind::Text(255),
    ),
    f(0, 2, "ed-t-genre", "genre", "Genre", Kind::Text(50)),
    f(
        0,
        3,
        "ed-t-tags",
        "tag_list",
        "Additional tags",
        Kind::Text(500),
    ),
    f(
        0,
        4,
        "ed-t-desc",
        "description",
        "Description",
        Kind::Long(4000),
    ),
    fh(
        0,
        5,
        "ed-t-caption",
        "caption",
        "Caption",
        Kind::Long(140),
        "Editing the caption doesn't post the track again.",
    ),
    f(
        0,
        6,
        "ed-t-sharing",
        "sharing",
        "Privacy",
        Kind::Radio(PRIVACY_TRACK),
    ),
    f(
        1,
        0,
        "ed-t-music",
        "publisher_metadata.contains_music",
        "Contains music",
        Kind::YesNo,
    ),
    f(
        1,
        0,
        "ed-t-artist",
        "publisher_metadata.artist",
        "Artist",
        Kind::Text(255),
    ),
    f(
        1,
        0,
        "ed-t-publisher",
        "publisher_metadata.publisher",
        "Publisher",
        Kind::Text(255),
    ),
    f(
        1,
        1,
        "ed-t-isrc",
        "publisher_metadata.isrc",
        "ISRC",
        Kind::Text(15),
    ),
    f(
        1,
        1,
        "ed-t-writer",
        "publisher_metadata.writer_composer",
        "Composer",
        Kind::Text(255),
    ),
    f(
        1,
        1,
        "ed-t-release",
        "publisher_metadata.release_title",
        "Release title",
        Kind::Text(255),
    ),
    f(
        1,
        2,
        "ed-t-buy",
        "purchase_url",
        "Buy-link",
        Kind::Text(255),
    ),
    f(
        1,
        3,
        "ed-t-album",
        "publisher_metadata.album_title",
        "Album title",
        Kind::Text(255),
    ),
    f(
        1,
        3,
        "ed-t-label",
        "label_name",
        "Record label",
        Kind::Text(100),
    ),
    f(
        1,
        3,
        "ed-t-date",
        "release_date",
        "Release date",
        Kind::Date,
    ),
    f(
        1,
        4,
        "ed-t-upc",
        "publisher_metadata.upc_or_ean",
        "Barcode",
        Kind::Text(14),
    ),
    f(
        1,
        4,
        "ed-t-iswc",
        "publisher_metadata.iswc",
        "ISWC",
        Kind::Text(15),
    ),
    f(
        1,
        5,
        "ed-t-pline",
        "publisher_metadata.p_line",
        "P line",
        Kind::Text(255),
    ),
    f(
        1,
        5,
        "ed-t-explicit",
        "publisher_metadata.explicit",
        "Contains explicit content",
        Kind::YesNo,
    ),
    f(
        1,
        6,
        "ed-t-license",
        "license",
        "License",
        Kind::Radio(LICENSE),
    ),
    fh(
        2,
        0,
        "ed-t-download",
        "downloadable",
        "Enable direct downloads",
        Kind::Check,
        "This track will be available for direct download in the original format it was uploaded.",
    ),
    fh(
        2,
        0,
        "ed-t-offline",
        "restrictions",
        "Offline listening",
        Kind::Offline,
        "This track can be played on devices without an internet connection.",
    ),
    fh(
        2,
        0,
        "ed-t-feeds",
        "feedable",
        "Include in RSS feed",
        Kind::Check,
        "This track will be included in your RSS feed if it is public.",
    ),
    fh(
        2,
        1,
        "ed-t-embed",
        "embeddable",
        "Display embed code",
        Kind::Check,
        "This track's embedded-player code will be displayed publicly.",
    ),
    fh(
        2,
        1,
        "ed-t-apps",
        "api_streamable",
        "Enable app playback",
        Kind::Check,
        "This track will be playable outside of SoundCloud and its apps.",
    ),
    fh(
        3,
        0,
        "ed-t-snippet",
        "snippet_presets",
        "Track preview",
        Kind::Snippet,
        "Select the 20 second excerpt of your track that you'd like to use as your track preview for artist shortcuts.",
    ),
];

enum Slot {
    Text(Entity<TextInput>),
    Choice(String),
    Toggle(bool),
    Snippet(u32),
}

pub struct Editor {
    playlist: bool,
    id: u64,
    tab: usize,
    slots: Vec<Slot>,
    original: Vec<Value>,
    present: Vec<bool>,
    tracks: Vec<EditTrack>,
    original_tracks: Vec<u64>,
    names_ready: bool,
    track_drag: Option<TrackDrag>,
    list_top: Rc<Cell<f32>>,
    artwork: Option<String>,
    image: Option<(String, Arc<RenderImage>)>,
    loading: bool,
    saving: bool,
    failed: bool,
    error: Option<String>,
    publisher: serde_json::Map<String, Value>,
    restrictions: Vec<Value>,
    duration_ms: u64,
    waveform: Option<String>,
    prefix: String,
    /// The owner's permalink, for checking a new one is free.
    owner: String,
    url_check: UrlCheck,
    url_checked: String,
    url_original: String,
    wave_bounds: Rc<Cell<Bounds<Pixels>>>,
    dragging: bool,
}

impl Editor {
    fn specs(&self) -> &'static [Spec] {
        if self.playlist { PLAYLIST } else { TRACK }
    }

    fn tabs(&self) -> &'static [&'static str] {
        if self.playlist {
            PLAYLIST_TABS
        } else {
            TRACK_TABS
        }
    }
}

fn lookup<'a>(raw: &'a Value, key: &str) -> Option<&'a Value> {
    key.split('.').try_fold(raw, |value, part| value.get(part))
}

fn as_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn valid_permalink(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 255
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn valid_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    text.is_empty()
        || (bytes.len() == 10
            && bytes[4] == b'-'
            && bytes[7] == b'-'
            && bytes
                .iter()
                .enumerate()
                .all(|(index, b)| index == 4 || index == 7 || b.is_ascii_digit()))
}

fn track_titles(raw: &Value) -> Vec<EditTrack> {
    raw["tracks"]
        .as_array()
        .map(|list| {
            list.iter()
                .take(TRACKS_MAX)
                .filter_map(|track| {
                    let id = track["id"].as_u64()?;
                    let name = match (track["user"]["username"].as_str(), track["title"].as_str()) {
                        (Some(user), Some(title)) => Some(format!("{user} — {title}")),
                        (None, Some(title)) => Some(title.to_owned()),
                        _ => None,
                    };
                    Some(EditTrack {
                        id,
                        name: name.map(|name| name.chars().take(200).collect()),
                        art: track["artwork_url"]
                            .as_str()
                            .filter(|url| url.starts_with("https://"))
                            .map(str::to_owned),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Row keys that stay with a track as it moves, the same track twice included.
fn row_keys(tracks: &[EditTrack]) -> Vec<SharedString> {
    let mut seen: std::collections::HashMap<u64, usize> = Default::default();
    tracks
        .iter()
        .map(|track| {
            let nth = seen.entry(track.id).or_default();
            *nth += 1;
            SharedString::from(format!("ed-row-{}-{}", track.id, nth))
        })
        .collect()
}

/// Where a row taken at `from` would land with the mouse at `y`.
fn drop_index(drag: &TrackDrag, top: f32, count: usize) -> usize {
    let at = (drag.y - drag.grab - top) / PITCH;
    (at.round().max(0.) as usize).min(count.saturating_sub(1))
}

/// How far row `index` moves aside while the row at `from` is held over `to`.
fn make_room(index: usize, from: usize, to: usize) -> f32 {
    if from < to && index > from && index <= to {
        -PITCH
    } else if to < from && index >= to && index < from {
        PITCH
    } else {
        0.
    }
}

impl Root {
    pub(super) fn edit_playlist(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.open_entity_editor(true, id, window, cx);
    }

    pub(super) fn edit_track(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.open_entity_editor(false, id, window, cx);
    }

    fn open_entity_editor(
        &mut self,
        playlist: bool,
        id: u64,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.library.user_id.is_none() {
            return;
        }
        self.entity_editor = Some(Editor {
            playlist,
            id,
            tab: 0,
            slots: Vec::new(),
            original: Vec::new(),
            present: Vec::new(),
            tracks: Vec::new(),
            original_tracks: Vec::new(),
            names_ready: false,
            track_drag: None,
            list_top: Rc::new(Cell::new(0.)),
            artwork: None,
            image: None,
            loading: true,
            saving: false,
            failed: false,
            error: None,
            publisher: serde_json::Map::new(),
            restrictions: Vec::new(),
            duration_ms: 0,
            waveform: None,
            prefix: String::new(),
            owner: String::new(),
            url_check: UrlCheck::Same,
            url_checked: String::new(),
            url_original: String::new(),
            wave_bounds: Rc::new(Cell::new(Bounds::default())),
            dragging: false,
        });
        self.fades.jump("entity-editor", 0.);
        self.fades
            .glide("entity-editor", 1., Duration::from_millis(240), 0.);
        cx.notify();
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let raw = cx
                .background_executor()
                .spawn(async move { session.raw_entity(playlist, id) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                this.fill_editor(playlist, id, raw.ok(), cx)
            })
            .ok();
        })
        .detach();
    }

    fn fill_editor(&mut self, playlist: bool, id: u64, raw: Option<Value>, cx: &mut Context<Self>) {
        let me = self.library.user_id;
        let Some(raw) = raw else {
            if let Some(editor) = self.entity_editor.as_mut() {
                editor.loading = false;
                editor.failed = true;
            }
            cx.notify();
            return;
        };
        if raw["user_id"].as_u64().or(raw["user"]["id"].as_u64()) != me {
            self.entity_editor = None;
            cx.notify();
            return;
        }
        let specs = if playlist { PLAYLIST } else { TRACK };
        let mut slots = Vec::with_capacity(specs.len());
        let mut original = Vec::with_capacity(specs.len());
        let mut present = Vec::with_capacity(specs.len());
        for spec in specs {
            let value = lookup(&raw, spec.key);
            present.push(value.is_some());
            let slot = match spec.kind {
                Kind::Text(limit) | Kind::Long(limit) => {
                    let text: String = as_text(value)
                        .chars()
                        .filter(|&c| c != '\r')
                        .map(|c| if c == '\n' { BREAK } else { c })
                        .take(limit)
                        .collect();
                    original.push(Value::String(text.clone()));
                    Slot::Text(text_input(spec.label, &text, limit, cx))
                }
                Kind::Date => {
                    let text: String = as_text(value).chars().take(10).collect();
                    original.push(Value::String(text.clone()));
                    Slot::Text(text_input("YYYY-MM-DD", &text, 10, cx))
                }
                Kind::Choice(options) => {
                    let text = as_text(value);
                    let text = if options.iter().any(|(key, _)| *key == text) {
                        text
                    } else {
                        options[0].0.to_owned()
                    };
                    original.push(Value::String(text.clone()));
                    Slot::Choice(text)
                }
                Kind::Radio(options) => {
                    let text = as_text(value);
                    let text = if text.is_empty() {
                        options[0].0.to_owned()
                    } else {
                        text
                    };
                    original.push(Value::String(text.clone()));
                    Slot::Choice(text)
                }
                Kind::Check => {
                    let on = value.and_then(Value::as_bool).unwrap_or(false);
                    original.push(Value::Bool(on));
                    Slot::Toggle(on)
                }
                Kind::YesNo => {
                    let on = value.and_then(Value::as_bool).unwrap_or(false);
                    original.push(Value::Bool(on));
                    Slot::Choice(if on { "yes" } else { "no" }.to_owned())
                }
                Kind::Offline => {
                    let on = !value.and_then(Value::as_array).is_some_and(|list| {
                        list.iter()
                            .any(|item| item.as_str() == Some("no_offline_sync"))
                    });
                    original.push(Value::Bool(on));
                    Slot::Toggle(on)
                }
                Kind::Snippet => {
                    let duration = raw["duration"].as_u64().unwrap_or(0);
                    let start = value
                        .and_then(|preset| preset["start_seconds"].as_u64())
                        .unwrap_or(if duration < 90_000 { 0 } else { 50 })
                        as u32;
                    original.push(Value::from(start));
                    Slot::Snippet(start)
                }
            };
            slots.push(slot);
        }
        let tracks = if playlist {
            track_titles(&raw)
        } else {
            Vec::new()
        };
        // Without artwork of its own, a playlist shows its first track's, so the editor does too.
        let first = &raw["tracks"][0];
        let artwork = raw["artwork_url"]
            .as_str()
            .or_else(|| {
                playlist.then(|| {
                    first["artwork_url"]
                        .as_str()
                        .or(first["user"]["avatar_url"].as_str())
                })?
            })
            .filter(|url| url.starts_with("https://"))
            .map(|url| url.replace("-large.", "-t500x500."));
        if let Some(url) = artwork.clone() {
            self.request_images(vec![url], cx);
        }
        if let Some(url) = raw["waveform_url"]
            .as_str()
            .filter(|url| url.starts_with("https://"))
        {
            self.request_waves(vec![url.to_owned()], cx);
        }
        let Some(editor) = self.entity_editor.as_mut().filter(|e| e.id == id) else {
            return;
        };
        editor.original_tracks = tracks.iter().map(|track| track.id).collect();
        let missing: Vec<u64> = tracks
            .iter()
            .filter(|track| track.name.is_none())
            .map(|track| track.id)
            .collect();
        editor.names_ready = missing.is_empty();
        editor.tracks = tracks;
        editor.slots = slots;
        editor.original = original;
        editor.present = present;
        editor.artwork = artwork;
        editor.publisher = raw["publisher_metadata"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        editor.restrictions = raw["restrictions"].as_array().cloned().unwrap_or_default();
        editor.duration_ms = raw["duration"].as_u64().unwrap_or(0);
        editor.owner = raw["user"]["permalink"]
            .as_str()
            .map(|name| name.chars().take(60).collect())
            .unwrap_or_default();
        editor.url_original = raw["permalink"].as_str().unwrap_or_default().to_lowercase();
        editor.url_checked = editor.url_original.clone();
        editor.url_check = UrlCheck::Same;
        editor.prefix = raw["user"]["permalink"]
            .as_str()
            .map(|name| {
                format!(
                    "soundcloud.com/{}/{}",
                    name.chars().take(60).collect::<String>(),
                    if playlist { "sets/" } else { "" }
                )
            })
            .unwrap_or_default();
        editor.waveform = raw["waveform_url"]
            .as_str()
            .filter(|url| url.starts_with("https://"))
            .map(str::to_owned);
        editor.loading = false;
        if !missing.is_empty() {
            self.look_up_track_names(id, missing, cx);
        }
        cx.notify();
    }

    fn preview_snippet(&mut self, id: u64, ratio: f32, cx: &mut Context<Self>) {
        if self.current_track() == Some(id) {
            self.seek(ratio.clamp(0., 1.), cx);
            if !self.status.playing {
                self.toggle(cx);
            }
            return;
        }
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { session.track(id) })
                .await;
            if let Ok(detail) = found {
                this.update(cx, |this, cx| {
                    if !this.same_session(&origin) {
                        return;
                    }
                    this.start_ratio = Some(ratio.clamp(0., 1.));
                    this.play(&[detail.item], 0, cx);
                    this.start_ratio = None;
                })
                .ok();
            }
        })
        .detach();
    }

    fn close_entity_editor(&mut self, cx: &mut Context<Self>) {
        if self.entity_editor.as_ref().is_some_and(|e| e.saving) {
            return;
        }
        self.entity_editor = None;
        cx.notify();
    }

    fn pick_entity_image(&mut self, cx: &mut Context<Self>) {
        let origin = self.session.clone();
        let target = self
            .entity_editor
            .as_ref()
            .map(|editor| (editor.id, editor.playlist));
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let prepared = cx
                .background_executor()
                .spawn(async move { prepare_image(path) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                if let Some(editor) = this
                    .entity_editor
                    .as_mut()
                    .filter(|editor| Some((editor.id, editor.playlist)) == target)
                {
                    match prepared {
                        Some(image) => editor.image = Some(image),
                        None => editor.failed = true,
                    }
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Checks, a moment after typing stops, that a new permalink is not taken; called on every
    /// render.
    pub(super) fn sync_entity_permalink(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.entity_editor.as_mut() else {
            return;
        };
        if editor.loading || editor.owner.is_empty() {
            return;
        }
        let Some(Slot::Text(input)) = editor
            .specs()
            .iter()
            .position(|spec| spec.key == "permalink")
            .and_then(|index| editor.slots.get(index))
        else {
            return;
        };
        let text = input.read(cx).text().trim().to_lowercase();
        if text == editor.url_checked {
            return;
        }
        editor.url_checked = text.clone();
        editor.url_check = if text == editor.url_original {
            UrlCheck::Same
        } else if valid_permalink(&text) {
            UrlCheck::Checking
        } else {
            UrlCheck::Invalid
        };
        if editor.url_check != UrlCheck::Checking {
            return;
        }
        let (owner, playlist, id) = (editor.owner.clone(), editor.playlist, editor.id);
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CHECK_DELAY).await;
            let current = |this: &Root| {
                this.entity_editor
                    .as_ref()
                    .is_some_and(|editor| editor.id == id && editor.url_checked == text)
            };
            if !this.update(cx, |this, _| current(this)).unwrap_or(false) {
                return;
            }
            let probe = text.clone();
            let free = cx
                .background_executor()
                .spawn(async move { session.entity_permalink_free(&owner, playlist, &probe, id) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) || !current(this) {
                    return;
                }
                if let Some(editor) = this.entity_editor.as_mut() {
                    editor.url_check = match free {
                        Some(true) => UrlCheck::Free,
                        Some(false) => UrlCheck::Taken,
                        None => UrlCheck::Unknown,
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn look_up_track_names(&mut self, playlist: u64, ids: Vec<u64>, cx: &mut Context<Self>) {
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { session.track_names(&ids) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let Some(editor) = this.entity_editor.as_mut().filter(|e| e.id == playlist) else {
                    return;
                };
                let mut art = Vec::new();
                for track in editor.tracks.iter_mut().filter(|t| t.name.is_none()) {
                    if let Some((name, cover)) = found.get(&track.id) {
                        track.name = Some(name.chars().take(200).collect());
                        track.art = cover.clone();
                        art.extend(cover.clone());
                    }
                }
                editor.names_ready = true;
                this.request_images(art, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn take_track(&mut self, index: usize, y: f32, cx: &mut Context<Self>) {
        let Some(editor) = self.entity_editor.as_mut() else {
            return;
        };
        let top = editor.list_top.get() + index as f32 * PITCH;
        editor.track_drag = Some(TrackDrag {
            from: index,
            grab: y - top,
            start: y,
            y,
            active: false,
        });
        cx.notify();
    }

    fn drag_track(&mut self, y: f32, cx: &mut Context<Self>) {
        let Some(drag) = self
            .entity_editor
            .as_mut()
            .and_then(|editor| editor.track_drag.as_mut())
        else {
            return;
        };
        drag.y = y;
        drag.active |= (y - drag.start).abs() > DRAG_START;
        if drag.active {
            cx.notify();
        }
    }

    fn drop_track(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.entity_editor.as_mut() else {
            return;
        };
        let Some(drag) = editor.track_drag.take() else {
            return;
        };
        cx.notify();
        if !drag.active {
            return;
        }
        let top = editor.list_top.get();
        let count = editor.tracks.len();
        let to = drop_index(&drag, top, count);
        let keys = row_keys(&editor.tracks);
        // Each row moves on from where it is now to its new place, so nothing jumps.
        for (index, key) in keys.iter().enumerate() {
            let now = if index == drag.from {
                drag.y - drag.grab - top - index as f32 * PITCH
            } else {
                self.fades.value(key)
            };
            let new_index = if index == drag.from {
                to
            } else if drag.from < to && index > drag.from && index <= to {
                index - 1
            } else if to < drag.from && index >= to && index < drag.from {
                index + 1
            } else {
                index
            };
            let shift = now + (index as f32 - new_index as f32) * PITCH;
            self.fades.jump(key.clone(), shift);
            self.fades.glide(key.clone(), 0., SHIFT, shift);
        }
        if to != drag.from && drag.from < count {
            let track = editor.tracks.remove(drag.from);
            editor.tracks.insert(to, track);
        }
    }

    fn remove_entity_track(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(editor) = self.entity_editor.as_mut()
            && index < editor.tracks.len()
        {
            editor.tracks.remove(index);
            cx.notify();
        }
    }

    fn save_entity(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.entity_editor.as_ref() else {
            return;
        };
        if editor.saving || editor.loading {
            return;
        }
        let specs = editor.specs();
        let mut fields = serde_json::Map::new();
        let mut valid = true;
        let mut invalid: Option<&'static str> = None;
        for (index, spec) in specs.iter().enumerate() {
            let value = match &editor.slots[index] {
                Slot::Text(input) => {
                    let text = input.read(cx).text().trim().replace(BREAK, "\n");
                    Value::String(text)
                }
                Slot::Choice(text) if matches!(spec.kind, Kind::YesNo) => {
                    Value::Bool(text == "yes")
                }
                Slot::Choice(text) => Value::String(text.clone()),
                Slot::Toggle(on) => Value::Bool(*on),
                Slot::Snippet(start) => Value::from(*start),
            };
            let before = match &editor.original[index] {
                Value::String(text) => Value::String(text.replace(BREAK, "\n")),
                other => other.clone(),
            };
            if value == before {
                continue;
            }
            if let Value::String(text) = &value {
                let ok = match spec.kind {
                    Kind::Date => valid_date(text),
                    _ if spec.key == "permalink" => {
                        valid_permalink(text) && editor.url_check != UrlCheck::Taken
                    }
                    _ if spec.key == "title" => !text.is_empty(),
                    _ if spec.key == "purchase_url" => {
                        text.is_empty()
                            || text.starts_with("https://")
                            || text.starts_with("http://")
                    }
                    _ => true,
                };
                if !ok && invalid.is_none() {
                    invalid = Some(spec.label);
                }
                valid &= ok;
            }
            let value = match (spec.kind, &value) {
                (Kind::Offline, Value::Bool(on)) => {
                    let mut list: Vec<Value> = editor
                        .restrictions
                        .iter()
                        .filter(|item| item.as_str() != Some("no_offline_sync"))
                        .cloned()
                        .collect();
                    if !on {
                        list.push(Value::from("no_offline_sync"));
                    }
                    Value::Array(list)
                }
                (Kind::Snippet, Value::Number(start)) => {
                    let start = start.as_u64().unwrap_or(0);
                    serde_json::json!({ "start_seconds": start, "end_seconds": start + SNIPPET as u64 })
                }
                (Kind::Date, Value::String(text)) if text.is_empty() => Value::Null,
                (Kind::Date, Value::String(text)) => Value::String(format!("{text}T00:00:00Z")),
                _ => value,
            };
            match spec.key.split_once('.') {
                Some((parent, child)) => {
                    let entry = fields
                        .entry(parent.to_owned())
                        .or_insert_with(|| Value::Object(editor.publisher.clone()));
                    if let Value::Object(map) = entry {
                        map.insert(child.to_owned(), value);
                    }
                }
                None => {
                    fields.insert(spec.key.to_owned(), value);
                }
            }
        }
        let ids: Vec<u64> = editor.tracks.iter().map(|track| track.id).collect();
        if editor.playlist && ids != editor.original_tracks {
            fields.insert("tracks".into(), serde_json::json!(ids));
        }
        let expected = fields
            .contains_key("tracks")
            .then(|| editor.original_tracks.clone());
        let playlist = editor.playlist;
        let id = editor.id;
        let image = editor.image.as_ref().map(|(encoded, _)| encoded.clone());
        let Some(editor) = self.entity_editor.as_mut() else {
            return;
        };
        if !valid {
            editor.failed = true;
            editor.error = invalid.map(|label| {
                format!(
                    "{}: {}",
                    crate::i18n::tr("Check the field"),
                    crate::i18n::tr(label)
                )
            });
            cx.notify();
            return;
        }
        if fields.is_empty() && image.is_none() {
            self.entity_editor = None;
            cx.notify();
            return;
        }
        if playlist && !self.playlist_writes.insert(id) {
            editor.failed = true;
            cx.notify();
            return;
        }
        editor.saving = true;
        editor.failed = false;
        editor.error = None;
        cx.notify();
        let parent = window.bounds();
        let finish = move |this: &mut Root, ok: bool, cx: &mut Context<Root>| {
            if playlist {
                this.playlist_writes.remove(&id);
            }
            if ok {
                this.entity_editor = None;
                this.after_entity_saved(playlist, id, cx);
            } else {
                let reason = this.last_failure.clone();
                if let Some(editor) = this.entity_editor.as_mut() {
                    editor.saving = false;
                    editor.failed = true;
                    editor.error = reason.map(|reason| {
                        format!("{} ({reason})", crate::i18n::tr("Couldn't save changes."))
                    });
                }
            }
            cx.notify();
        };
        let upload = move |this: &mut Root, ok: bool, cx: &mut Context<Root>| match image {
            Some(encoded) if ok => this.perform(
                move |session| session.artwork_action(playlist, id, encoded),
                parent,
                cx,
                finish,
            ),
            _ => finish(this, ok, cx),
        };
        if fields.is_empty() {
            upload(self, true, cx);
        } else {
            let body = Value::Object(fields);
            self.perform(
                move |session| {
                    if let Some(expected) = expected
                        && session.playlist_track_ids(id)? != expected
                    {
                        return Err(crate::api::ApiError::Format);
                    }
                    session.update_action(playlist, id, body)
                },
                parent,
                cx,
                upload,
            );
        }
    }

    fn after_entity_saved(&mut self, playlist: bool, id: u64, cx: &mut Context<Self>) {
        self.own_playlists = None;
        if playlist {
            self.refresh_tab(crate::api::Tab::Playlists, false, cx);
            self.fetched
                .retain(|page, _| !matches!(page, Page::Playlist(_)));
            let key = self.playlist_page(&format!("soundcloud:playlists:{id}"));
            if self.page == key
                && let Page::Playlist(key) = key
            {
                self.load_playlist(key, true, cx);
            }
        } else {
            self.fetched.remove(&Page::Track(id));
            if self.page == Page::Track(id) {
                self.load_track(id, true, cx);
            }
        }
    }
}

fn prepare_image(path: PathBuf) -> Option<(String, Arc<RenderImage>)> {
    if std::fs::metadata(&path).ok()?.len() > UPLOAD_MAX {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    let png = thumb::avatar_png(&bytes)?;
    let shown = thumb::decode(&png)?;
    let preview = thumb::preview(&shown, IMAGE as u32 * 2);
    Some((
        base64::engine::general_purpose::STANDARD.encode(png),
        preview,
    ))
}

fn text_input(
    label: &'static str,
    text: &str,
    limit: usize,
    cx: &mut Context<Root>,
) -> Entity<TextInput> {
    let text = text.to_owned();
    cx.new(|cx| {
        let mut input = TextInput::new(crate::i18n::tr(label), limit, cx);
        input.set_text(&text, cx);
        input
    })
}

/// The playlist's tracks, put in order by dragging them.
fn track_list(editor: &Editor, root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let count = editor.tracks.len();
    let top = editor.list_top.clone();
    let drag = editor.track_drag.as_ref().filter(|drag| drag.active);
    let to = drag.map(|drag| drop_index(drag, top.get(), count));
    let keys = row_keys(&editor.tracks);
    let mut rows: Vec<AnyElement> = Vec::with_capacity(count);
    let mut held = None;
    for (index, track) in editor.tracks.iter().enumerate() {
        let key = keys[index].clone();
        if let Some(drag) = drag
            && drag.from == index
        {
            // Its place stays open; the row itself floats over the list.
            rows.push(div().flex_none().h(px(ROW)).into_any_element());
            let y = drag.y - drag.grab - top.get();
            held = Some(
                track_row(index, track, editor, true, root, cx)
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(y.clamp(-ROW / 2., (count as f32 - 0.5) * PITCH)))
                    .into_any_element(),
            );
            continue;
        }
        let room = match (drag, to) {
            (Some(drag), Some(to)) => make_room(index, drag.from, to),
            _ => 0.,
        };
        root.fades.glide(key.clone(), room, SHIFT, 0.);
        let shift = root.fades.value(&key);
        rows.push(
            track_row(index, track, editor, false, root, cx)
                .relative()
                .top(px(shift))
                .into_any_element(),
        );
    }
    let entity = cx.entity().downgrade();
    div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(ROW_GAP))
        .child(
            canvas(
                move |bounds, _, _| top.set(f32::from(bounds.origin.y)),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .children(rows)
        .children(held)
        .when(editor.track_drag.is_some(), |el| {
            // Follows the mouse anywhere until the button is let go.
            el.child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let moving = entity.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                            moving
                                .update(cx, |this, cx| {
                                    this.drag_track(f32::from(event.position.y), cx)
                                })
                                .ok();
                        });
                        window.on_mouse_event(move |event: &gpui::MouseUpEvent, _, _, cx| {
                            if event.button == MouseButton::Left {
                                entity.update(cx, |this, cx| this.drop_track(cx)).ok();
                            }
                        });
                    },
                )
                .absolute()
                .inset_0(),
            )
        })
}

fn track_row(
    index: usize,
    track: &EditTrack,
    editor: &Editor,
    held: bool,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::Stateful<gpui::Div> {
    let name = match &track.name {
        Some(name) => name.clone(),
        None if editor.names_ready => crate::i18n::tr("Unavailable track").into(),
        None => crate::i18n::tr("Loading...").into(),
    };
    let known = track.name.is_some();
    div()
        .id(SharedString::from(format!("ed-track-{index}")))
        .flex_none()
        .h(px(ROW))
        .pl(px(6.))
        .pr(px(6.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(px(12.))
        .bg(if held {
            theme::popover()
        } else {
            theme::glass()
        })
        .when(held, |el| el.shadow_lg())
        .cursor(if held {
            gpui::CursorStyle::ClosedHand
        } else {
            gpui::CursorStyle::OpenHand
        })
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.take_track(index, f32::from(event.position.y), cx)
            }),
        )
        .child(
            svg()
                .path("icons/grip.svg")
                .flex_none()
                .size(px(14.))
                .text_color(theme::fg_3()),
        )
        .child(
            div()
                .flex_none()
                .size(px(ART))
                .rounded(px(6.))
                .overflow_hidden()
                .bg(theme::card())
                .child(artwork(root.image(track.art.as_ref(), ART), ART, 6.)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(13.))
                .text_color(if known { theme::fg() } else { theme::fg_3() })
                .child(name),
        )
        .child(
            div()
                .flex_none()
                .text_size(px(12.))
                .text_color(theme::fg_3())
                .child((index + 1).to_string()),
        )
        .child(
            small_button(
                format!("ed-remove-{index}").into(),
                "icons/trash.svg",
                0.,
                root,
            )
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.remove_entity_track(index, cx)),
            ),
        )
}

/// Says whether a new permalink is free, as the profile editor does.
fn url_note(check: UrlCheck) -> Option<impl IntoElement> {
    let (text, color) = match check {
        UrlCheck::Checking => ("Checking...", theme::fg_3()),
        UrlCheck::Free => ("This URL is available", gpui::rgb(0x34c759)),
        UrlCheck::Taken => ("This URL is already taken", gpui::rgb(0xff453a)),
        UrlCheck::Invalid => ("Use only letters, numbers, - and _", gpui::rgb(0xff453a)),
        UrlCheck::Same | UrlCheck::Unknown => return None,
    };
    Some(
        div()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(color)
            .child(crate::i18n::tr(text)),
    )
}

fn small_button(
    id: SharedString,
    icon: &'static str,
    rotate: f32,
    root: &Root,
) -> gpui::Stateful<gpui::Div> {
    let hover = root.fades.value(&id);
    root.fades
        .pressable(div().id(id.clone()), &id)
        .flex_none()
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .bg(theme::mix(theme::clear(), theme::glass_hover(), hover))
        .on_hover(root.fades.hover(id))
        .child(
            svg()
                .path(icon)
                .size(px(14.))
                .text_color(theme::mix(theme::fg_3(), theme::fg(), hover))
                .with_transformation(gpui::Transformation::rotate(gpui::radians(rotate))),
        )
}

fn caption(spec: &'static Spec) -> impl IntoElement {
    div()
        .text_size(px(13.))
        .line_height(px(18.))
        .font_weight(FontWeight::BOLD)
        .text_color(theme::fg())
        .child(crate::i18n::tr(spec.label))
}

fn hint(text: &'static str) -> impl IntoElement {
    div()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(theme::fg_3())
        .child(crate::i18n::tr(text))
}

fn set_choice(this: &mut Root, index: usize, value: &str, cx: &mut Context<Root>) {
    if let Some(editor) = this.entity_editor.as_mut()
        && let Some(Slot::Choice(slot)) = editor.slots.get_mut(index)
    {
        *slot = value.to_owned();
        cx.notify();
    }
}

fn flip(this: &mut Root, index: usize, cx: &mut Context<Root>) {
    if let Some(editor) = this.entity_editor.as_mut()
        && let Some(Slot::Toggle(slot)) = editor.slots.get_mut(index)
    {
        *slot = !*slot;
        cx.notify();
    }
}

fn segmented(
    index: usize,
    spec: &'static Spec,
    options: &[(&'static str, &'static str)],
    active: &str,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .gap(px(6.))
        .children(options.iter().map(|(key, name)| {
            let chosen = *key == active;
            let id = SharedString::from(format!("{}-{key}", spec.id));
            let hover = root.fades.value(&id);
            let value = *key;
            root.fades
                .pressable(div().id(id.clone()), &id)
                .h(px(32.))
                .px(px(14.))
                .flex()
                .items_center()
                .rounded_full()
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .bg(if chosen {
                    theme::fg()
                } else {
                    theme::mix(theme::glass(), theme::glass_hover(), hover)
                })
                .text_color(if chosen { theme::bg() } else { theme::fg_2() })
                .on_hover(root.fades.hover(id))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    set_choice(this, index, value, cx)
                }))
                .child(crate::i18n::tr(name))
        }))
        .into_any_element()
}

fn mark(round: bool, on: bool, hover: f32) -> impl IntoElement {
    div()
        .flex_none()
        .mt(px(1.))
        .size(px(18.))
        .flex()
        .items_center()
        .justify_center()
        .when(round, |el| el.rounded_full())
        .when(!round, |el| el.rounded(px(4.)))
        .border_2()
        .border_color(if on {
            theme::fg()
        } else {
            theme::mix(theme::fg_3(), theme::fg_2(), hover)
        })
        .bg(if on && !round {
            theme::fg()
        } else {
            theme::clear()
        })
        .when(on && round, |el| {
            el.child(div().size(px(8.)).rounded_full().bg(theme::fg()))
        })
        .when(on && !round, |el| {
            el.child(
                div()
                    .w(px(8.))
                    .h(px(4.))
                    .border_l_2()
                    .border_b_2()
                    .border_color(theme::bg())
                    .mb(px(2.)),
            )
        })
}

fn snippet(
    index: usize,
    start: u32,
    editor: &Editor,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    const HEIGHT: f32 = 72.;
    let total = (editor.duration_ms / 1000).max(1) as f32;
    let width = (SNIPPET as f32 / total).min(1.);
    let left = (start as f32 / total).clamp(0., 1. - width);
    let samples = root.wave(editor.waveform.as_ref());
    let bounds = editor.wave_bounds.clone();
    let measured = bounds.clone();
    let id = editor.id;
    let ratio = start as f32 * 1000. / editor.duration_ms.max(1) as f32;
    let place = move |this: &mut Root, x: Pixels| {
        let area = bounds.get();
        let span = f32::from(area.size.width).max(1.);
        let at = (f32::from(x - area.origin.x) / span).clamp(0., 1.);
        if let Some(editor) = this.entity_editor.as_mut() {
            let total = (editor.duration_ms / 1000).max(1) as f32;
            let centre = at * total - SNIPPET as f32 / 2.;
            let start = centre.clamp(0., (total - SNIPPET as f32).max(0.)).round() as u32;
            if let Some(Slot::Snippet(slot)) = editor.slots.get_mut(index) {
                *slot = start;
            }
        }
    };
    let press = place.clone();
    let drag = place;
    let current = root.current_track() == Some(id);
    let playing = current && root.status.playing;
    let bars = canvas(
        move |area, _, _| measured.set(area),
        move |area, _, window, _| {
            let Some(samples) = samples.as_ref() else {
                return;
            };
            let count = 160usize;
            let step = f32::from(area.size.width) / count as f32;
            let height = f32::from(area.size.height);
            for bar in 0..count {
                let sample = samples
                    .get(bar * samples.len() / count)
                    .copied()
                    .unwrap_or(0.)
                    .clamp(0.05, 1.);
                let position = bar as f32 / count as f32;
                let inside = position >= left && position <= left + width;
                let tall = sample * height;
                window.paint_quad(gpui::fill(
                    Bounds::new(
                        gpui::point(
                            area.origin.x + px(bar as f32 * step),
                            area.origin.y + px(height - tall),
                        ),
                        gpui::size(px((step - 1.).max(1.)), px(tall)),
                    ),
                    if inside { theme::fg() } else { theme::fg_3() },
                ));
            }
        },
    )
    .size_full();
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(18.))
                .child(
                    root.fades
                        .pressable(div().id("ed-snippet-play"), "ed-snippet-play")
                        .flex_none()
                        .size(px(56.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .bg(theme::fg())
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.preview_snippet(id, ratio, cx)
                        }))
                        .child(super::cover::glyph(
                            playing,
                            current && root.buffering(),
                            22.,
                            theme::bg(),
                            root.fades.pressed("ed-snippet-play"),
                        )),
                )
                .child(
                    div()
                        .id("ed-snippet-wave")
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h(px(HEIGHT))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                press(this, event.position.x);
                                if let Some(editor) = this.entity_editor.as_mut() {
                                    editor.dragging = true;
                                }
                                cx.notify();
                            }),
                        )
                        .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                            if this.entity_editor.as_ref().is_some_and(|e| e.dragging) {
                                if event.pressed_button == Some(MouseButton::Left) {
                                    drag(this, event.position.x);
                                } else if let Some(editor) = this.entity_editor.as_mut() {
                                    editor.dragging = false;
                                }
                                cx.notify();
                            }
                        }))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                if let Some(editor) = this.entity_editor.as_mut() {
                                    editor.dragging = false;
                                }
                                cx.notify();
                            }),
                        )
                        .child(bars)
                        .child(
                            div()
                                .absolute()
                                .top(px(-4.))
                                .bottom(px(-4.))
                                .left(gpui::relative(left))
                                .w(gpui::relative(width))
                                .rounded(px(6.))
                                .border_2()
                                .border_color(theme::accent()),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(px(12.))
                .text_color(theme::fg_3())
                .child(format!(
                    "{} — {}",
                    super::duration(start as u64 * 1000),
                    super::duration((start + SNIPPET) as u64 * 1000)
                ))
                .child(crate::i18n::tr("Current Preview")),
        )
        .into_any_element()
}

fn field_row(
    index: usize,
    spec: &'static Spec,
    slot: &Slot,
    editor: &Editor,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    match (slot, spec.kind) {
        (Slot::Text(input), _) => {
            let prefix = (spec.key == "permalink" && !editor.prefix.is_empty())
                .then(|| editor.prefix.clone());
            let long = matches!(spec.kind, Kind::Long(_));
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(caption(spec))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .children(prefix.map(|prefix| {
                            div()
                                .flex_none()
                                .text_size(px(13.))
                                .text_color(theme::fg_3())
                                .child(prefix)
                        }))
                        .child(
                            div().flex_1().min_w_0().child(
                                super::field::field(spec.id, input, None, root, cx)
                                    .when(long, |el| el.h(px(64.))),
                            ),
                        ),
                )
                .when(!spec.hint.is_empty(), |el| el.child(hint(spec.hint)))
                .children(
                    (spec.key == "permalink")
                        .then(|| url_note(editor.url_check))
                        .flatten(),
                )
                .into_any_element()
        }
        (Slot::Choice(active), Kind::Choice(options)) => div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(caption(spec))
            .child(segmented(index, spec, options, active, root, cx))
            .into_any_element(),
        (Slot::Choice(active), Kind::YesNo) => div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(caption(spec))
            .child(segmented(
                index,
                spec,
                &[("yes", "Yes"), ("no", "No")],
                active,
                root,
                cx,
            ))
            .into_any_element(),
        (Slot::Choice(active), Kind::Radio(options)) => div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(caption(spec))
            .children(options.iter().map(|(key, name, note)| {
                let chosen = *key == active.as_str()
                    || (*key == "cc-by" && active != "all-rights-reserved" && !active.is_empty());
                let id = SharedString::from(format!("{}-{key}", spec.id));
                let hover = root.fades.value(&id);
                let value = *key;
                let keep = chosen;
                root.fades
                    .pressable(div().id(id.clone()), &id)
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .cursor_pointer()
                    .on_hover(root.fades.hover(id))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if !keep {
                            set_choice(this, index, value, cx)
                        }
                    }))
                    .child(mark(true, chosen, hover))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(crate::i18n::tr(name)),
                            )
                            .when(chosen && !note.is_empty(), |el| el.child(hint(note))),
                    )
            }))
            .into_any_element(),
        (Slot::Toggle(on), Kind::Check | Kind::Offline) => {
            let on = *on;
            let hover = root.fades.value(spec.id);
            root.fades
                .pressable(div().id(spec.id), spec.id)
                .flex()
                .items_start()
                .gap(px(10.))
                .cursor_pointer()
                .on_hover(root.fades.hover(spec.id))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| flip(this, index, cx)))
                .child(mark(false, on, hover))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(caption(spec))
                        .when(!spec.hint.is_empty(), |el| el.child(hint(spec.hint))),
                )
                .into_any_element()
        }
        (Slot::Snippet(start), _) => div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(snippet(index, *start, editor, root, cx))
            .child(hint(spec.hint))
            .into_any_element(),
        _ => div().into_any_element(),
    }
}

pub fn render(root: &Root, cx: &mut Context<Root>) -> Option<AnyElement> {
    let editor = root.entity_editor.as_ref()?;
    let amount = root.fades.value_or("entity-editor", 1.).clamp(0., 1.);
    let tabs = editor.tabs();
    let specs = editor.specs();
    let title = if editor.playlist {
        "Edit playlist"
    } else {
        "Edit track"
    };
    let tab_row = div()
        .flex()
        .gap(px(20.))
        .border_b_1()
        .border_color(theme::stroke())
        .children(tabs.iter().enumerate().map(|(index, name)| {
            let id = SharedString::from(format!("ed-tab-{index}"));
            let hover = root.fades.value(&id);
            let active = index == editor.tab;
            root.fades
                .pressable(div().id(id.clone()), &id)
                .pb(px(10.))
                .cursor_pointer()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if active {
                    theme::fg()
                } else {
                    theme::mix(theme::fg_3(), theme::fg_2(), hover)
                })
                .border_b_2()
                .border_color(if active { theme::fg() } else { theme::clear() })
                .on_hover(root.fades.hover(id))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    if let Some(editor) = this.entity_editor.as_mut() {
                        editor.tab = index;
                        cx.notify();
                    }
                }))
                .child(crate::i18n::tr(name))
        }));
    let mut content = div().flex().flex_col().gap(px(14.));
    if editor.loading {
        content = content.child(
            div()
                .h(px(120.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme::fg_3())
                .child(crate::i18n::tr("Loading...")),
        );
    } else if editor.playlist && editor.tab == 1 {
        if editor.tracks.is_empty() {
            content = content.child(
                div()
                    .text_color(theme::fg_3())
                    .child(crate::i18n::tr("No tracks")),
            );
        }
        content = content.child(track_list(editor, root, cx));
    } else {
        let mut groups: Vec<(u8, Vec<AnyElement>)> = Vec::new();
        for (index, spec) in specs.iter().enumerate() {
            if spec.tab != editor.tab {
                continue;
            }
            let Some(slot) = editor.slots.get(index) else {
                continue;
            };
            let cell = field_row(index, spec, slot, editor, root, cx);
            match groups.last_mut() {
                Some((row, cells)) if *row == spec.row => cells.push(cell),
                _ => groups.push((spec.row, vec![cell])),
            }
        }
        let rows = groups.into_iter().map(|(_, cells)| {
            div().flex().items_start().gap(px(12.)).children(
                cells
                    .into_iter()
                    .map(|cell| div().flex_1().min_w_0().child(cell)),
            )
        });
        let fields = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(16.))
            .children(rows);
        if editor.tab == 0 {
            let shown = editor
                .image
                .as_ref()
                .map(|(_, image)| image.clone())
                .or_else(|| root.image(editor.artwork.as_ref(), IMAGE));
            let hover = root.fades.value("ed-image");
            content =
                content.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(20.))
                        .child(
                            // Like the avatar on a profile: hovering shows "Edit", a click picks a
                            // new picture.
                            div()
                                .id("ed-image")
                                .relative()
                                .flex_none()
                                .size(px(IMAGE))
                                .rounded(px(12.))
                                .overflow_hidden()
                                .bg(theme::card())
                                .cursor_pointer()
                                .on_hover(root.fades.hover("ed-image"))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.pick_entity_image(cx)
                                }))
                                .child(artwork(shown, IMAGE, 12.))
                                .child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .bg(gpui::Rgba {
                                            r: 0.,
                                            g: 0.,
                                            b: 0.,
                                            a: 0.42 * hover,
                                        })
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .opacity(hover)
                                        .child(
                                            super::profile::chip(
                                                "ed-image-edit",
                                                "icons/edit.svg",
                                                "Edit",
                                                root,
                                            )
                                            .on_click(
                                                cx.listener(|this, _: &ClickEvent, _, cx| {
                                                    cx.stop_propagation();
                                                    this.pick_entity_image(cx)
                                                }),
                                            ),
                                        ),
                                ),
                        )
                        .child(fields),
                );
        } else {
            content = content.child(fields);
        }
    }
    let saving = editor.saving;
    let save_hover = root.fades.value("ed-save");
    let panel = div()
        .id("entity-editor-panel")
        .w(px(PANEL_W))
        .max_h(px((root.viewport_h - 80.).max(320.)))
        .p(px(28.))
        .flex()
        .flex_col()
        .gap(px(18.))
        .rounded(px(24.))
        .bg(theme::bg())
        .border_1()
        .border_color(theme::stroke())
        .shadow_lg()
        .overflow_y_scroll()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(20.))
                        .line_height(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .child(crate::i18n::tr(title)),
                )
                .child(
                    small_button("ed-close".into(), "icons/close.svg", 0., root).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.close_entity_editor(cx)),
                    ),
                ),
        )
        .child(tab_row)
        .child(content)
        .child(
            div()
                .pt(px(6.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.5))
                        .text_color(theme::fg_3())
                        .when(editor.failed, |el| {
                            el.child(editor.error.clone().unwrap_or_else(|| {
                                crate::i18n::tr("Couldn't save changes.").to_owned()
                            }))
                        })
                        .when(saving, |el| el.child(crate::i18n::tr("Saving..."))),
                )
                .child(
                    root.fades
                        .pressable(div().id("ed-cancel"), "ed-cancel")
                        .h(px(36.))
                        .px(px(16.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .cursor_pointer()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.))
                        .child(glass(18., root.fades.value("ed-cancel")))
                        .on_hover(root.fades.hover("ed-cancel"))
                        .on_click(
                            cx.listener(|this, _: &ClickEvent, _, cx| this.close_entity_editor(cx)),
                        )
                        .child(crate::i18n::tr("Cancel")),
                )
                .child(
                    root.fades
                        .pressable(div().id("ed-save"), "ed-save")
                        .h(px(36.))
                        .px(px(18.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .cursor_pointer()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.))
                        .bg(theme::accent())
                        .text_color(theme::on_accent())
                        .opacity(if saving || editor.loading {
                            0.5
                        } else {
                            0.9 + 0.1 * save_hover
                        })
                        .on_hover(root.fades.hover("ed-save"))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.save_entity(window, cx)
                        }))
                        .child(crate::i18n::tr("Save changes")),
                ),
        );
    Some(
        div()
            .id("entity-editor")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::Rgba {
                r: 0.,
                g: 0.,
                b: 0.,
                a: 0.62 * amount,
            })
            .opacity(amount)
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| this.close_entity_editor(cx)),
            )
            .child(panel)
            .into_any_element(),
    )
}

#[cfg(test)]
mod drag_tests {
    use super::*;

    fn held(from: usize, y: f32) -> TrackDrag {
        TrackDrag {
            from,
            grab: 10.,
            start: 0.,
            y,
            active: true,
        }
    }

    #[test]
    fn a_held_row_lands_where_it_is_dropped() {
        let top = 100.;
        // Row 0 carried down two and a bit rows lands at 2.
        assert_eq!(drop_index(&held(0, top + 10. + 2.2 * PITCH), top, 5), 2);
        // Past either end it stays in the list.
        assert_eq!(drop_index(&held(3, -500.), top, 5), 0);
        assert_eq!(drop_index(&held(0, 5000.), top, 5), 4);
        assert_eq!(drop_index(&held(0, 5000.), top, 0), 0);
    }

    #[test]
    fn rows_between_make_room() {
        // Down from 1 to 3: rows 2 and 3 move up.
        assert_eq!(make_room(2, 1, 3), -PITCH);
        assert_eq!(make_room(3, 1, 3), -PITCH);
        assert_eq!(make_room(4, 1, 3), 0.);
        assert_eq!(make_room(0, 1, 3), 0.);
        // Up from 3 to 1: rows 1 and 2 move down.
        assert_eq!(make_room(1, 3, 1), PITCH);
        assert_eq!(make_room(2, 3, 1), PITCH);
        assert_eq!(make_room(0, 3, 1), 0.);
    }

    #[test]
    fn the_same_track_twice_keeps_two_keys() {
        let track = |id| EditTrack {
            id,
            name: None,
            art: None,
        };
        let keys = row_keys(&[track(7), track(8), track(7)]);
        assert_ne!(keys[0], keys[2]);
        assert_eq!(keys.len(), 3);
    }
}
