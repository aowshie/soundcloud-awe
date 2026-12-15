//! Time-synced lyrics from LRCLIB (<https://lrclib.net>).
//!
//! SoundCloud metadata is messy: uploads are titled "Artist - Song (Official Video)", the uploader
//! is often not the artist, and remixes, sped-up edits and covers share the original's name. So
//! every candidate is scored on title, artist and duration, and a wrong match is treated as worse
//! than no lyrics at all.

use std::time::Duration;

use serde::Deserialize;

const API: &str = "https://lrclib.net/api";
const NETEASE: &str = "https://music.163.com/api";
const BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";
const USER_AGENT: &str = concat!(
    "SoundCloud-Awe/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/aowshie/soundcloud-awe)"
);
const LIMIT: u64 = 1024 * 1024;
/// LRCLIB asks clients to space sequential requests.
const PAUSE: Duration = Duration::from_millis(250);
/// A gap this long between lines shows the instrumental-break dots.
pub const BREAK_MS: u64 = 4500;
const ACCEPT: f32 = 0.62;
const SURE: f32 = 0.85;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub start_ms: u64,
    /// Empty for an instrumental break.
    pub text: String,
    /// When each word is sung, for karaoke fill; empty when only the line is timed.
    pub words: Vec<Word>,
}

/// A sung word: its bytes in [`Line::text`] and when it starts and ends.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub start_ms: u64,
    pub end_ms: u64,
    pub range: std::ops::Range<usize>,
}

impl Line {
    fn new(start_ms: u64, text: String) -> Self {
        Self {
            start_ms,
            text,
            words: Vec::new(),
        }
    }

    pub fn is_break(&self) -> bool {
        self.text.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lyrics {
    pub lines: Vec<Line>,
    pub synced: bool,
    pub instrumental: bool,
    /// Who supplied them, for the credit line.
    pub source: &'static str,
}

impl Lyrics {
    /// The line sung at `position_ms`, if any has started.
    pub fn active(&self, position_ms: u64) -> Option<usize> {
        if !self.synced {
            return None;
        }
        self.lines
            .partition_point(|line| line.start_ms <= position_ms)
            .checked_sub(1)
    }

    /// When the line after `index` starts, for timing a break.
    pub fn next_start(&self, index: usize) -> Option<u64> {
        self.lines.get(index + 1).map(|line| line.start_ms)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Failure {
    /// No record matches the track well enough.
    Missing,
    /// Network or server trouble; worth retrying.
    Network,
    /// Rate limited; retry after this long.
    Limited(Duration),
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(default)]
    track_name: String,
    #[serde(default)]
    artist_name: String,
    #[serde(default)]
    duration: f64,
    #[serde(default)]
    id: u64,
    #[serde(default)]
    instrumental: bool,
    #[serde(default)]
    has_word_sync: bool,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
    lyricsfile: Option<String>,
}

impl Record {
    fn synced(&self) -> bool {
        self.synced_lyrics
            .as_deref()
            .is_some_and(|text| !text.trim().is_empty())
    }

    fn plain(&self) -> bool {
        self.plain_lyrics
            .as_deref()
            .is_some_and(|text| !text.trim().is_empty())
    }
}

/// What we know about the SoundCloud track, read the many ways uploaders write it.
#[derive(Clone, Debug)]
pub struct Query {
    /// The most likely song title, noise removed.
    song: String,
    /// Every title worth trying, most likely first.
    songs: Vec<String>,
    /// Every artist worth trying, most likely first.
    artists: Vec<String>,
    /// The title with only symbols removed, for a last free-text search.
    raw: String,
    versions: Vec<&'static str>,
    duration_s: Option<f64>,
}

impl Query {
    /// Reads titles like "#Song", "A + B - Song (feat. C) [prod. D]", "Song - Artist" or
    /// "A x B – Song 🔥". The uploader is often the artist, so it is a candidate too.
    pub fn new(title: &str, uploader: &str, duration_ms: u64) -> Self {
        let raw = tidy_title(title);
        let mut artists: Vec<String> = Vec::new();
        let mut songs: Vec<String> = Vec::new();
        let mut later: Vec<String> = Vec::new();
        let add = |list: &mut Vec<String>, value: String| {
            let value = value.trim().to_owned();
            if !value.is_empty() && !list.iter().any(|v| v.eq_ignore_ascii_case(&value)) {
                list.push(value);
            }
        };
        match split_dash(&raw) {
            Some((left, right)) => {
                for name in split_artists(&clean(left)) {
                    add(&mut artists, name);
                }
                add(&mut songs, clean(right));
                // Some put the song first: "Song - Artist".
                add(&mut songs, clean(left));
                for name in split_artists(&clean(right)) {
                    add(&mut later, name);
                }
            }
            None => add(&mut songs, clean(&raw)),
        }
        if songs.is_empty() {
            add(&mut songs, raw.clone());
        }
        for name in split_artists(&channel(uploader)) {
            add(&mut artists, name);
        }
        for name in featured(&raw) {
            add(&mut artists, name);
        }
        for name in later {
            add(&mut artists, name);
        }
        Self {
            song: songs[0].clone(),
            songs,
            artists,
            versions: versions(title),
            raw,
            duration_s: (duration_ms >= 1000).then(|| duration_ms as f64 / 1000.),
        }
    }

    /// 0 for no match, 1 for a certain one.
    fn score(&self, record: &Record) -> f32 {
        let theirs = normalize(&clean(&record.track_name));
        let title = self
            .songs
            .iter()
            .map(|song| similarity(&normalize(song), &theirs))
            .fold(0., f32::max);
        if title < 0.6 {
            return 0.;
        }
        let artist = self
            .artists
            .iter()
            .map(|a| artist_similarity(a, &record.artist_name))
            .fold(0., f32::max);
        let duration = match self.duration_s {
            Some(ours) if record.duration > 0. => {
                let diff = (ours - record.duration).abs();
                if diff > 15. {
                    // A sped-up, extended or preview cut: the timings would be wrong anyway.
                    return 0.;
                }
                match diff {
                    d if d <= 2. => 1.,
                    d if d <= 5. => 0.6,
                    d if d <= 10. => 0.25,
                    _ => 0.,
                }
            }
            _ => 0.5,
        };
        let theirs = versions(&record.track_name);
        let mismatch = self.versions.iter().any(|v| !theirs.contains(v))
            || theirs.iter().any(|v| !self.versions.contains(v));
        // A remix or cover shares the name but not the words or timing.
        let penalty = if mismatch { 0.45 } else { 0. };
        0.5 * title + 0.25 * artist + 0.25 * duration - penalty
    }

    /// Searches to try in order, as (artist, song) pairs; any of them failing is fine.
    fn pairs(&self, limit: usize) -> Vec<(Option<&str>, &str)> {
        let mut out = Vec::new();
        for song in &self.songs {
            for artist in self.artists.iter().take(3) {
                out.push((Some(artist.as_str()), song.as_str()));
            }
        }
        for song in &self.songs {
            out.push((None, song.as_str()));
        }
        out.truncate(limit);
        out
    }
}

/// Drops what uploaders decorate titles with: hashtags, emoji, quotes and ornaments.
fn tidy_title(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    for c in title.chars() {
        let keep = c.is_alphanumeric()
            || c.is_whitespace()
            || "-–—'’&,.!?()[]{}【】「」:+/|$*;、×~".contains(c);
        out.push(if keep { c } else { ' ' });
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "Artist - Song" with any dash, spaced, as uploaders write it.
fn split_dash(text: &str) -> Option<(&str, &str)> {
    for dash in [" - ", " – ", " — ", " -- ", " ~ "] {
        if let Some((left, right)) = text.split_once(dash)
            && !left.trim().is_empty()
            && !right.trim().is_empty()
        {
            return Some((left, right));
        }
    }
    None
}

/// "A, B & C", "A + B", "A x B", "A feat. B" and so on, as single names.
fn split_artists(text: &str) -> Vec<String> {
    const SEPARATORS: [&str; 16] = [
        ",",
        " & ",
        " + ",
        " x ",
        " × ",
        " feat. ",
        " feat ",
        " ft. ",
        " ft ",
        " featuring ",
        " w/ ",
        " vs. ",
        " vs ",
        "/",
        ";",
        "、",
    ];
    let mut text = format!(" {text} ");
    for separator in SEPARATORS {
        // ASCII lowering keeps byte offsets, so positions found in it apply to `text`.
        while let Some(at) = text.to_ascii_lowercase().find(separator) {
            text.replace_range(at..at + separator.len(), "\u{1}");
        }
    }
    text.split('\u{1}')
        .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|part| !part.is_empty())
        .collect()
}

/// Names credited inside a title: "(feat. A & B)", "ft. A", "w/ A".
fn featured(title: &str) -> Vec<String> {
    let lower = title.to_ascii_lowercase();
    let mut out = Vec::new();
    for tag in ["feat. ", "feat ", "ft. ", "ft ", "featuring ", "w/ "] {
        let Some(at) = lower.find(tag) else {
            continue;
        };
        if at > 0 && lower.as_bytes()[at - 1].is_ascii_alphanumeric() {
            continue;
        }
        let rest = &title[at + tag.len()..];
        let end = rest
            .find([')', ']', '}', '】', '|'])
            .or_else(|| rest.find(" - "))
            .unwrap_or(rest.len());
        out.extend(split_artists(&rest[..end]));
    }
    out
}

/// An uploader name without the channel words around the artist's name.
fn channel(name: &str) -> String {
    let mut name = tidy_title(name);
    for suffix in [
        " - Topic",
        " Official",
        " VEVO",
        "VEVO",
        " Music",
        " Records",
        " TV",
    ] {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(&suffix.to_ascii_lowercase()) && name.len() > suffix.len() {
            name.truncate(name.len() - suffix.len());
            name = name.trim().to_owned();
        }
    }
    clean(&name)
}

/// Tries the sources by what they offer. Word timings come first, from LRCLIB or Kugou; then
/// line timings from LRCLIB or NetEase; then untimed text. Every source tries several spellings
/// of the track, and one failing request never ends the search.
pub fn fetch(query: &Query) -> Result<Lyrics, Failure> {
    // Each source is a different server, so they are asked at once; within one, requests stay
    // sequential as their limits ask.
    let (lrclib, kugou) = std::thread::scope(|scope| {
        let a = scope.spawn(|| lrclib(query));
        let b = scope.spawn(|| kugou(query));
        let join = |handle: std::thread::ScopedJoinHandle<'_, Result<Lyrics, Failure>>| {
            handle.join().unwrap_or(Err(Failure::Network))
        };
        (join(a), join(b))
    });
    // NetEase only has line timings, so it is asked only when neither found any timings.
    let timed = |result: &Result<Lyrics, Failure>| result.as_ref().is_ok_and(|l| l.synced);
    let netease = if timed(&lrclib) || timed(&kugou) {
        Err(Failure::Missing)
    } else {
        netease(query)
    };
    choose(lrclib, kugou, netease)
}

/// Word timings first (LRCLIB's, then Kugou's), then line timings, then untimed text.
fn choose(
    lrclib: Result<Lyrics, Failure>,
    kugou: Result<Lyrics, Failure>,
    netease: Result<Lyrics, Failure>,
) -> Result<Lyrics, Failure> {
    let worded = |found: &Lyrics| found.lines.iter().any(|line| !line.words.is_empty());
    let found: Vec<&Lyrics> = [&lrclib, &kugou, &netease]
        .into_iter()
        .filter_map(|result| result.as_ref().ok())
        .collect();
    let pick = found
        .iter()
        .find(|l| worded(l))
        .or_else(|| found.iter().find(|l| l.synced))
        .or_else(|| found.iter().find(|l| !l.lines.is_empty()))
        .or_else(|| found.first());
    if let Some(lyrics) = pick {
        return Ok((*lyrics).clone());
    }
    let failures = [lrclib, kugou, netease].map(|r| r.err());
    if let Some(wait) = failures.iter().find_map(|f| match f {
        Some(Failure::Limited(wait)) => Some(*wait),
        _ => None,
    }) {
        return Err(Failure::Limited(wait));
    }
    if failures.contains(&Some(Failure::Network)) {
        return Err(Failure::Network);
    }
    Err(Failure::Missing)
}

/// Remembers why requests failed while the search goes on.
#[derive(Default)]
struct Trouble(Option<Failure>);

impl Trouble {
    fn note(&mut self, failure: Failure) {
        if !matches!(self.0, Some(Failure::Limited(_))) {
            self.0 = Some(failure);
        }
    }

    /// A rate limit stops the source; other failures just skip the attempt.
    fn limited(&self) -> bool {
        matches!(self.0, Some(Failure::Limited(_)))
    }

    fn or_missing(self) -> Failure {
        self.0.unwrap_or(Failure::Missing)
    }
}

fn lrclib(query: &Query) -> Result<Lyrics, Failure> {
    let mut best: Option<(f32, Record)> = None;
    let consider = |best: &mut Option<(f32, Record)>, records: Vec<Record>| {
        for record in records {
            if !record.synced() && !record.plain() && !record.instrumental {
                continue;
            }
            let score = query.score(&record);
            if score < ACCEPT {
                continue;
            }
            // Between close candidates, timed lyrics win, and word timings more so.
            let rank = score
                + if record.synced() { 0.08 } else { 0. }
                + if record.has_word_sync { 0.05 } else { 0. };
            if best.as_ref().is_none_or(|(old, _)| rank > *old) {
                *best = Some((rank, record));
            }
        }
    };
    let sure = |best: &Option<(f32, Record)>, words: bool| {
        best.as_ref().is_some_and(|(rank, record)| {
            *rank >= SURE && record.synced() && (!words || record.has_word_sync)
        })
    };
    let encode = crate::api::encode;
    let mut trouble = Trouble::default();
    if let Some(artist) = query.artists.first() {
        let mut url = format!(
            "{API}/get?track_name={}&artist_name={}",
            encode(&query.song),
            encode(artist)
        );
        if let Some(seconds) = query.duration_s {
            url.push_str(&format!("&duration={}", seconds.round().clamp(1., 3600.)));
        }
        match get::<Record>(&url, &[]) {
            Ok(found) => consider(&mut best, found.into_iter().collect()),
            Err(error) => trouble.note(error),
        }
    }
    // The exact lookup returns one record, often one without word timings; searches list every
    // upload of the song, and other spellings find what the first one missed.
    let mut searches: Vec<(String, bool)> = Vec::new();
    for (artist, song) in query.pairs(4) {
        let url = match artist {
            Some(artist) => format!(
                "{API}/search?track_name={}&artist_name={}",
                encode(song),
                encode(artist)
            ),
            None => format!("{API}/search?track_name={}", encode(song)),
        };
        searches.push((url, artist.is_some()));
    }
    // Free text matches across fields and spellings ("Кино" against "КИНО").
    if let Some(artist) = query.artists.first() {
        let text = format!("{artist} {}", query.song);
        searches.push((format!("{API}/search?q={}", encode(&text)), false));
    }
    searches.push((
        format!("{API}/search?track_name={}", encode(&query.song)),
        false,
    ));
    searches.push((format!("{API}/search?q={}", encode(&query.raw)), false));
    let mut seen = std::collections::HashSet::new();
    for (url, words) in searches {
        if !seen.insert(url.clone()) {
            continue;
        }
        if trouble.limited() || sure(&best, words) || (!words && sure(&best, false)) {
            break;
        }
        std::thread::sleep(PAUSE);
        match get::<Vec<Record>>(&url, &[]) {
            Ok(found) => consider(&mut best, found.unwrap_or_default()),
            Err(error) => trouble.note(error),
        }
    }
    let Some((_, mut record)) = best else {
        return Err(trouble.or_missing());
    };
    if record.has_word_sync
        && !record
            .lyricsfile
            .as_deref()
            .is_some_and(|f| f.contains("words:"))
        && record.id > 0
    {
        std::thread::sleep(PAUSE);
        // Word timings are a bonus; line timings still work if this fails.
        if let Ok(Some(full)) = get::<Record>(&format!("{API}/get/{}", record.id), &[]) {
            record.lyricsfile = full.lyricsfile;
        }
    }
    lyrics(record).ok_or(Failure::Missing)
}

#[derive(Deserialize)]
struct KgSearch {
    #[serde(default)]
    candidates: Vec<KgCandidate>,
}

#[derive(Deserialize, Clone)]
struct KgCandidate {
    id: serde_json::Value,
    accesskey: String,
    #[serde(default)]
    singer: String,
    #[serde(default)]
    song: String,
    /// Milliseconds.
    #[serde(default)]
    duration: u64,
}

#[derive(Deserialize)]
struct KgSongs {
    data: Option<KgSongData>,
}

#[derive(Deserialize)]
struct KgSongData {
    #[serde(default)]
    info: Vec<KgSong>,
}

#[derive(Deserialize)]
struct KgSong {
    #[serde(default)]
    hash: String,
    #[serde(default)]
    songname: String,
    #[serde(default)]
    singername: String,
    /// Seconds.
    #[serde(default)]
    duration: u64,
}

#[derive(Deserialize)]
struct KgDownload {
    #[serde(default)]
    content: String,
}

/// Kugou Music: a large catalogue, Western and Russian music included, with word timings in
/// its KRC format. It is found by "Artist - Song" over HTTPS, and failing that through its song
/// search, which only answers over plain HTTP.
fn kugou(query: &Query) -> Result<Lyrics, Failure> {
    const LYRICS: &str = "https://lyrics.kugou.com";
    let encode = crate::api::encode;
    let ms = query.duration_s.map_or(0, |s| (s * 1000.) as u64);
    let mut trouble = Trouble::default();
    let mut best: Option<(f32, KgCandidate)> = None;
    let consider = |best: &mut Option<(f32, KgCandidate)>, found: Vec<KgCandidate>| {
        for candidate in found {
            let record = loose_record(&candidate.song, &candidate.singer, candidate.duration);
            let score = query.score(&record);
            if score >= ACCEPT && best.as_ref().is_none_or(|(old, _)| score > *old) {
                *best = Some((score, candidate));
            }
        }
    };
    let sure = |best: &Option<(f32, KgCandidate)>| best.as_ref().is_some_and(|(s, _)| *s >= SURE);
    for (artist, song) in query.pairs(4) {
        if sure(&best) || trouble.limited() {
            break;
        }
        let keyword = match artist {
            Some(artist) => format!("{artist} - {song}"),
            None => song.to_owned(),
        };
        let url = format!(
            "{LYRICS}/search?ver=1&man=yes&client=pc&keyword={}&duration={ms}&hash=",
            encode(&keyword)
        );
        match get::<KgSearch>(&url, &[]) {
            Ok(found) => consider(&mut best, found.map(|f| f.candidates).unwrap_or_default()),
            Err(error) => trouble.note(error),
        }
        std::thread::sleep(PAUSE);
    }
    if !sure(&best) && !trouble.limited() {
        // The song search knows tracks the lyrics search does not; its hash then finds them.
        let keyword = match query.artists.first() {
            Some(artist) => format!("{artist} {}", query.song),
            None => query.song.clone(),
        };
        let url = format!(
            "http://mobilecdn.kugou.com/api/v3/search/song?format=json&page=1&pagesize=10&keyword={}",
            encode(&keyword)
        );
        let songs = match get::<KgSongs>(&url, &[]) {
            Ok(found) => found
                .and_then(|f| f.data)
                .map(|d| d.info)
                .unwrap_or_default(),
            Err(error) => {
                trouble.note(error);
                Vec::new()
            }
        };
        let mut picks: Vec<(f32, KgSong)> = songs
            .into_iter()
            .map(|song| {
                let record = loose_record(&song.songname, &song.singername, song.duration * 1000);
                (query.score(&record), song)
            })
            .filter(|(score, _)| *score >= ACCEPT)
            .collect();
        // Stable, so equal scores keep the search's own order, which puts the main release first.
        picks.sort_by(|a, b| b.0.total_cmp(&a.0));
        // Some recordings have no lyrics attached; the next match often does.
        for (score, song) in picks.into_iter().take(3) {
            if trouble.limited() {
                break;
            }
            std::thread::sleep(PAUSE);
            let url = format!(
                "{LYRICS}/search?ver=1&man=yes&client=pc&keyword={}&duration={}&hash={}",
                encode(&format!("{} - {}", song.singername, song.songname)),
                song.duration * 1000,
                encode(&song.hash)
            );
            match get::<KgSearch>(&url, &[]) {
                // The hash pins the recording, so its first candidate is the one.
                Ok(found) => {
                    if let Some(first) = found.and_then(|f| f.candidates.into_iter().next()) {
                        best = Some((score, first));
                        break;
                    }
                }
                Err(error) => trouble.note(error),
            }
        }
    }
    let (_, candidate) = best.ok_or_else(|| trouble.or_missing())?;
    let id = match &candidate.id {
        serde_json::Value::String(id) => id.clone(),
        other => other.to_string(),
    };
    std::thread::sleep(PAUSE);
    let url = format!(
        "{LYRICS}/download?ver=1&client=pc&fmt=krc&charset=utf8&id={}&accesskey={}",
        encode(&id),
        encode(&candidate.accesskey)
    );
    let content = get::<KgDownload>(&url, &[])?
        .map(|d| d.content)
        .unwrap_or_default();
    let text = decode_krc(&content).ok_or(Failure::Missing)?;
    let lines = parse_krc(&text).ok_or(Failure::Missing)?;
    Ok(Lyrics {
        lines,
        synced: true,
        instrumental: false,
        source: "Kugou",
    })
}

/// A search hit as a record, for scoring.
fn loose_record(song: &str, artist: &str, duration_ms: u64) -> Record {
    Record {
        track_name: song.to_owned(),
        artist_name: artist.replace('、', ", "),
        duration: duration_ms as f64 / 1000.,
        id: 0,
        instrumental: false,
        has_word_sync: false,
        synced_lyrics: None,
        plain_lyrics: None,
        lyricsfile: None,
    }
}

/// KRC files are base64 text of "krc1", then zlib data XORed with a fixed key.
fn decode_krc(content: &str) -> Option<String> {
    use base64::Engine;
    use std::io::Read;
    const KEY: [u8; 16] = [
        64, 71, 97, 119, 94, 50, 116, 71, 81, 54, 49, 45, 206, 210, 110, 105,
    ];
    let raw = base64::engine::general_purpose::STANDARD
        .decode(content.trim())
        .ok()?;
    let body = raw.strip_prefix(b"krc1")?;
    let plain: Vec<u8> = body
        .iter()
        .enumerate()
        .map(|(i, byte)| byte ^ KEY[i % KEY.len()])
        .collect();
    let mut text = String::new();
    flate2::read::ZlibDecoder::new(&plain[..])
        .take(4 * 1024 * 1024)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

/// KRC lines: `[start,duration]<offset,duration,0>word<offset,duration,0>word…`, offsets from
/// the line's start. Tag lines like `[ti:…]` and credit lines are skipped.
pub fn parse_krc(text: &str) -> Option<Vec<Line>> {
    let mut lines = Vec::new();
    let mut offset: i64 = 0;
    let (mut title, mut artist) = (String::new(), String::new());
    for raw in text.lines() {
        let raw = raw.trim();
        let Some(rest) = raw.strip_prefix('[') else {
            continue;
        };
        let Some((head, mut body)) = rest.split_once(']') else {
            continue;
        };
        if let Some((tag, value)) = head.split_once(':') {
            match tag {
                "offset" => offset = value.trim().parse().unwrap_or(0),
                "ti" => title = clean(value),
                "ar" => artist = clean(value),
                _ => {}
            }
            continue;
        }
        let Some((start, length)) = head.split_once(',') else {
            continue;
        };
        let (Ok(start), Ok(length)) = (start.trim().parse::<u64>(), length.trim().parse::<u64>())
        else {
            continue;
        };
        let mut text = String::new();
        let mut words = Vec::new();
        while let Some(open) = body.find('<') {
            let Some(close) = body[open..].find('>').map(|c| open + c) else {
                break;
            };
            let mut stamp = body[open + 1..close].split(',');
            let offset = stamp.next().and_then(|v| v.trim().parse::<u64>().ok());
            let span = stamp.next().and_then(|v| v.trim().parse::<u64>().ok());
            let after = &body[close + 1..];
            let word_end = after.find('<').unwrap_or(after.len());
            let word = &after[..word_end];
            if let (Some(offset), Some(span)) = (offset, span)
                && !word.is_empty()
            {
                let at = text.len();
                text.push_str(&unescape(word));
                words.push(Word {
                    start_ms: start + offset,
                    end_ms: start + offset + span,
                    range: at..text.len(),
                });
            }
            body = &after[word_end..];
        }
        let kept = text.trim_end().len();
        text.truncate(kept);
        // Kugou opens with a "Song - Artist" line and credits; neither is sung.
        let heading = lines.iter().filter(|l: &&Line| !l.is_break()).count() < 3
            && text.contains(" - ")
            && (start < 2000
                || (!title.is_empty() && normalize(&text).contains(&normalize(&title)))
                || (!artist.is_empty() && normalize(&text).contains(&normalize(&artist))));
        if text.trim().is_empty() || credit(&text) || heading {
            continue;
        }
        // Spaces may come as words of their own; they stay in the text but are not timed.
        words.retain(|word| {
            !text[word.range.start.min(kept)..word.range.end.min(kept)]
                .trim()
                .is_empty()
        });
        for word in &mut words {
            word.range.end = word.range.end.min(kept);
            word.range.start = word.range.start.min(word.range.end);
        }
        lines.push(Line {
            start_ms: start,
            text,
            words,
        });
        lines.push(Line::new(start + length, String::new()));
    }
    if !lines.iter().any(|line| !line.words.is_empty()) {
        return None;
    }
    // A positive offset shows lyrics sooner, as in LRC.
    for line in &mut lines {
        line.start_ms = (line.start_ms as i64 - offset).max(0) as u64;
        for word in &mut line.words {
            word.start_ms = (word.start_ms as i64 - offset).max(0) as u64;
            word.end_ms = (word.end_ms as i64 - offset).max(0) as u64;
        }
    }
    lines.sort_by_key(|line| line.start_ms);
    Some(tidy(lines))
}

#[derive(Deserialize)]
struct NeSearch {
    result: Option<NeResult>,
}

#[derive(Deserialize)]
struct NeResult {
    #[serde(default)]
    songs: Vec<NeSong>,
}

#[derive(Deserialize)]
struct NeSong {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    artists: Vec<NeArtist>,
    /// Milliseconds.
    #[serde(default)]
    duration: u64,
}

#[derive(Deserialize)]
struct NeArtist {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct NeLyrics {
    lrc: Option<NeText>,
}

#[derive(Deserialize)]
struct NeText {
    #[serde(default)]
    lyric: String,
}

/// NetEase's public endpoints give line timings only; its word timings need the app's
/// encrypted API, which is not worth imitating.
fn netease(query: &Query) -> Result<Lyrics, Failure> {
    const HEADERS: &[(&str, &str)] = &[
        ("Referer", "https://music.163.com/"),
        ("User-Agent", BROWSER),
    ];
    let encode = crate::api::encode;
    let mut terms: Vec<String> = query
        .pairs(4)
        .into_iter()
        .map(|(artist, song)| match artist {
            Some(artist) => format!("{artist} {song}"),
            None => song.to_owned(),
        })
        .collect();
    terms.dedup();
    let mut trouble = Trouble::default();
    let mut best: Option<(f32, u64)> = None;
    for term in terms {
        if trouble.limited() || best.is_some_and(|(score, _)| score >= SURE) {
            break;
        }
        let url = format!("{NETEASE}/search/get?s={}&type=1&limit=10", encode(&term));
        let found: Option<NeSearch> = match get(&url, HEADERS) {
            Ok(found) => found,
            Err(error) => {
                trouble.note(error);
                continue;
            }
        };
        for song in found
            .and_then(|f| f.result)
            .map(|r| r.songs)
            .unwrap_or_default()
        {
            let artists = song
                .artists
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            let record = loose_record(&song.name, &artists, song.duration);
            let score = query.score(&record);
            if score >= ACCEPT && best.is_none_or(|(old, _)| score > old) {
                best = Some((score, song.id));
            }
        }
        std::thread::sleep(PAUSE);
    }
    let (_, id) = best.ok_or_else(|| trouble.or_missing())?;
    let url = format!("{NETEASE}/song/lyric?id={id}&lv=-1");
    let text = get::<NeLyrics>(&url, HEADERS)?
        .and_then(|l| l.lrc)
        .map(|t| t.lyric)
        .unwrap_or_default();
    let mut lines = parse_lrc(&text);
    lines.retain(|line| !credit(&line.text));
    let lines = tidy(lines);
    if !lines.iter().any(|line| !line.is_break()) {
        return Err(Failure::Missing);
    }
    // Text without real timings comes with every stamp at zero.
    let synced = lines.iter().any(|line| line.start_ms > 0);
    Ok(Lyrics {
        lines,
        synced,
        instrumental: false,
        source: "NetEase",
    })
}

/// Credits that Chinese services put at the top: "作词 : Someone", "Producer: Someone".
fn credit(text: &str) -> bool {
    const WORDS: [&str; 14] = [
        "producer",
        "produced by",
        "prod",
        "lyrics",
        "lyricist",
        "lyrics by",
        "composer",
        "composed by",
        "written by",
        "mixed by",
        "mastered by",
        "arranged by",
        "op",
        "sp",
    ];
    let Some((head, _)) = text.split_once([':', '：']) else {
        return false;
    };
    let head = head.trim().to_lowercase();
    head.chars().count() <= 16
        && (head.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
            || WORDS.contains(&head.as_str()))
}

fn lyrics(record: Record) -> Option<Lyrics> {
    if let Some(lines) = record.lyricsfile.as_deref().and_then(parse_words) {
        return Some(Lyrics {
            lines,
            synced: true,
            instrumental: false,
            source: "LRCLIB",
        });
    }
    if let Some(text) = record
        .synced_lyrics
        .as_deref()
        .filter(|t| !t.trim().is_empty())
    {
        let lines = parse_lrc(text);
        if lines.iter().any(|line| !line.is_break()) {
            return Some(Lyrics {
                lines,
                synced: true,
                instrumental: false,
                source: "LRCLIB",
            });
        }
    }
    if let Some(text) = record
        .plain_lyrics
        .as_deref()
        .filter(|t| !t.trim().is_empty())
    {
        return Some(Lyrics {
            lines: text
                .lines()
                .map(|line| Line::new(0, line.trim().to_owned()))
                .collect(),
            synced: false,
            instrumental: false,
            source: "LRCLIB",
        });
    }
    record.instrumental.then(|| Lyrics {
        lines: Vec::new(),
        synced: false,
        instrumental: true,
        source: "LRCLIB",
    })
}

/// LRCLIB's chain ends at a root that Windows trusts but the bundled Mozilla list may not, so
/// this agent verifies against the system store, like a browser would.
fn agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .timeout_global(Some(Duration::from_secs(15)))
            .user_agent(USER_AGENT)
            .build()
            .into()
    })
}

/// `Ok(None)` for "not found".
fn get<T: serde::de::DeserializeOwned>(
    url: &str,
    headers: &[(&str, &str)],
) -> Result<Option<T>, Failure> {
    let mut request = agent()
        .get(url)
        .config()
        .http_status_as_error(false)
        .build()
        .header("Accept", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut response = request.call().map_err(|_| Failure::Network)?;
    let status = response.status().as_u16();
    match status {
        200..300 => response
            .body_mut()
            .with_config()
            .limit(LIMIT)
            .read_json()
            .map(Some)
            .map_err(|_| Failure::Network),
        404 => Ok(None),
        429 | 503 => {
            let wait = response
                .headers()
                .get("Retry-After")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.trim().parse::<u64>().ok())
                .unwrap_or(30)
                .clamp(1, 600);
            Err(Failure::Limited(Duration::from_secs(wait)))
        }
        _ => Err(Failure::Network),
    }
}

/// Parses LRC: `[mm:ss.xx]` stamps (several per line allowed), `[offset:±ms]`, and empty timed
/// lines as instrumental breaks. A long silence before the first line also gets a break.
pub fn parse_lrc(text: &str) -> Vec<Line> {
    let mut offset: i64 = 0;
    let mut lines = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(body) = rest.strip_prefix('[') {
            let Some(end) = body.find(']') else {
                break;
            };
            let tag = &body[..end];
            if let Some(ms) = stamp(tag) {
                stamps.push(ms);
            } else if stamps.is_empty() {
                if let Some(value) = tag.strip_prefix("offset:") {
                    offset = value.trim().parse().unwrap_or(0);
                }
            } else {
                break;
            }
            rest = body[end + 1..].trim_start();
        }
        let line = rest.trim();
        for ms in stamps {
            lines.push(Line::new(ms, unescape(line)));
        }
    }
    // A positive offset shows lyrics sooner.
    for line in &mut lines {
        line.start_ms = (line.start_ms as i64 - offset).max(0) as u64;
    }
    lines.sort_by_key(|line| line.start_ms);
    tidy(lines)
}

/// Reads word timings from LRCLIB's `lyricsfile`, a small YAML document:
///
/// ```yaml
/// lines:
/// - text: "We're no strangers to love "
///   start_ms: 18834
///   end_ms: 22088
///   words:
///   - text: "We're "
///     start_ms: 18834
///     end_ms: 19086
/// ```
///
/// Only that shape is understood. Anything else, or a file with no word timings, gives `None`
/// and the LRC lyrics are used instead.
pub fn parse_words(text: &str) -> Option<Vec<Line>> {
    #[derive(Default)]
    struct Raw {
        text: String,
        start: Option<u64>,
        end: Option<u64>,
    }
    #[derive(Default)]
    struct Entry {
        line: Raw,
        words: Vec<Raw>,
    }
    let mut entries: Vec<Entry> = Vec::new();
    let mut inside = false;
    // Indent of the `- ` that opens a line entry, and of one that opens a word.
    let mut line_dash: Option<usize> = None;
    let mut in_words = false;
    for raw in text.lines() {
        if raw.trim().is_empty() || raw.trim_start().starts_with('#') {
            continue;
        }
        let indent = raw.len() - raw.trim_start().len();
        let body = raw.trim_start();
        if indent == 0 && !body.starts_with('-') {
            inside = body.starts_with("lines:");
            continue;
        }
        if !inside {
            continue;
        }
        let (dash, pair) = match body.strip_prefix("- ") {
            Some(rest) => (true, rest.trim_start()),
            None => (false, body),
        };
        if dash {
            let level = *line_dash.get_or_insert(indent);
            if indent == level {
                entries.push(Entry::default());
                in_words = false;
            } else if in_words {
                entries.last_mut()?.words.push(Raw::default());
            } else {
                return None;
            }
        }
        let entry = entries.last_mut()?;
        let (key, value) = pair.split_once(':')?;
        let value = value.trim();
        let target = if in_words && (dash || indent > line_dash? + 2) {
            entry.words.last_mut()?
        } else {
            &mut entry.line
        };
        match key.trim() {
            "text" => target.text = unescape(&scalar(value)?),
            "start_ms" => target.start = value.parse().ok(),
            "end_ms" => target.end = value.parse().ok(),
            "words" => in_words = true,
            _ => {}
        }
    }
    let mut lines = Vec::with_capacity(entries.len() * 2);
    let mut timed = false;
    for entry in entries {
        let start = entry.line.start?;
        let mut text = String::new();
        let mut words = Vec::with_capacity(entry.words.len());
        for word in &entry.words {
            let (Some(from), Some(to)) = (word.start, word.end) else {
                continue;
            };
            let at = text.len();
            text.push_str(&word.text);
            words.push(Word {
                start_ms: from,
                end_ms: to.max(from),
                range: at..text.len(),
            });
        }
        if words.is_empty() {
            text = entry.line.text.clone();
        } else {
            timed = true;
        }
        let kept = text.trim_end().len();
        text.truncate(kept);
        for word in &mut words {
            word.range.end = word.range.end.min(kept);
            word.range.start = word.range.start.min(word.range.end);
        }
        let end = entry.line.end.or_else(|| words.last().map(|w| w.end_ms));
        lines.push(Line {
            start_ms: start,
            text,
            words,
        });
        // The gap after a line is a break if it is long enough; `tidy` decides.
        if let Some(end) = end {
            lines.push(Line::new(end, String::new()));
        }
    }
    if !timed {
        return None;
    }
    lines.sort_by_key(|line| line.start_ms);
    Some(tidy(lines))
}

/// Some sources store lyrics HTML-escaped: "ain&apos;t", "R&amp;B", "&#39;".
fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest[1..]
            .find(';')
            .filter(|end| *end <= 10)
            .map(|end| &rest[1..1 + end]);
        let decoded = entity.and_then(|name| match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => {
                let number = name.strip_prefix('#')?;
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => number.parse().ok()?,
                };
                char::from_u32(code)
            }
        });
        match (entity, decoded) {
            (Some(name), Some(c)) => {
                out.push(c);
                rest = &rest[name.len() + 2..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A YAML scalar on one line: double-quoted with escapes, single-quoted, or plain.
fn scalar(value: &str) -> Option<String> {
    if let Some(body) = value.strip_prefix('"') {
        let mut out = String::with_capacity(body.len());
        let mut chars = body.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return Some(out),
                '\\' => match chars.next()? {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    '0' => {}
                    'u' => {
                        let code: String = chars.by_ref().take(4).collect();
                        out.push(char::from_u32(u32::from_str_radix(&code, 16).ok()?)?);
                    }
                    other => out.push(other),
                },
                c => out.push(c),
            }
        }
        return None;
    }
    if let Some(body) = value.strip_prefix('\'') {
        let body = body.strip_suffix('\'')?;
        return Some(body.replace("''", "'"));
    }
    let plain = match value.find(" #") {
        Some(at) => &value[..at],
        None => value,
    };
    Some(plain.trim().to_owned())
}

fn stamp(tag: &str) -> Option<u64> {
    let (minutes, seconds) = tag.split_once(':')?;
    let minutes: u64 = minutes.trim().parse().ok()?;
    // Some files use `mm:ss:xx` for hundredths.
    let seconds = match seconds.split_once(':') {
        Some((s, f)) => format!("{s}.{f}"),
        None => seconds.to_owned(),
    };
    let seconds: f64 = seconds.trim().parse().ok()?;
    (seconds.is_finite() && (0. ..60.).contains(&seconds))
        .then(|| minutes * 60_000 + (seconds * 1000.).round() as u64)
}

/// Keeps only breaks long enough to show, never two in a row, and adds one for a long intro.
fn tidy(lines: Vec<Line>) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::with_capacity(lines.len() + 1);
    if lines
        .iter()
        .find(|line| !line.is_break())
        .is_some_and(|first| first.start_ms >= BREAK_MS)
    {
        out.push(Line::new(0, String::new()));
    }
    for (i, line) in lines.iter().enumerate() {
        if line.is_break() {
            let next = lines[i + 1..].iter().find(|l| !l.is_break());
            let long =
                next.is_none_or(|next| next.start_ms.saturating_sub(line.start_ms) >= BREAK_MS);
            if !long || out.last().is_none_or(Line::is_break) || next.is_none() {
                continue;
            }
        }
        out.push(line.clone());
    }
    out
}

const VERSIONS: [(&str, &[&str]); 8] = [
    ("remix", &["remix", "rmx", "bootleg", "flip"]),
    ("sped", &["sped up", "speed up", "nightcore"]),
    ("slowed", &["slowed", "reverb"]),
    ("live", &["live"]),
    ("acoustic", &["acoustic", "unplugged"]),
    ("cover", &["cover"]),
    ("instrumental", &["instrumental", "karaoke"]),
    ("mashup", &["mashup", "mash up", "mash-up"]),
];

/// Versions named in a title that change the words or their timing.
fn versions(title: &str) -> Vec<&'static str> {
    let text = format!(" {} ", normalize(title));
    VERSIONS
        .iter()
        .filter(|(_, words)| words.iter().any(|w| text.contains(&format!(" {w} "))))
        .map(|(name, _)| *name)
        .collect()
}

/// Drops brackets, "feat." credits and producer tags, which LRCLIB titles rarely carry.
fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '(' | '[' | '{' | '【' | '「' => depth += 1,
            ')' | ']' | '}' | '】' | '」' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let lower = out.to_lowercase();
    let cut = [
        " feat. ",
        " feat ",
        " ft. ",
        " ft ",
        " prod. ",
        " prod by ",
        " w/ ",
        " | ",
    ]
    .iter()
    .filter_map(|tag| lower.find(tag))
    .min();
    if let Some(at) = cut
        && out.is_char_boundary(at)
    {
        out.truncate(at);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.to_lowercase().replace('&', " and ").chars() {
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim().to_owned()
}

/// Dice similarity of character pairs, which copes with any script and small spelling changes.
fn similarity(a: &str, b: &str) -> f32 {
    let pairs = |s: &str| -> Vec<(char, char)> {
        let chars: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).collect();
        chars.windows(2).map(|w| (w[0], w[1])).collect()
    };
    if a == b {
        return 1.;
    }
    let (left, mut right) = (pairs(a), pairs(b));
    if left.is_empty() || right.is_empty() {
        return 0.;
    }
    let total = left.len() + right.len();
    let mut shared = 0;
    for pair in left {
        if let Some(at) = right.iter().position(|p| *p == pair) {
            right.swap_remove(at);
            shared += 1;
        }
    }
    2. * shared as f32 / total as f32
}

/// Credits list several artists ("A, B & C"); one of them matching is enough.
fn artist_similarity(ours: &str, theirs: &str) -> f32 {
    let ours = normalize(ours);
    let whole = similarity(&ours, &normalize(theirs));
    theirs
        .split([',', '&', '/', ';'])
        .chain(theirs.split(" x "))
        .map(|part| similarity(&ours, &normalize(part)))
        .fold(whole, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(track: &str, artist: &str, duration: f64) -> Record {
        Record {
            track_name: track.into(),
            artist_name: artist.into(),
            duration,
            id: 0,
            instrumental: false,
            has_word_sync: false,
            synced_lyrics: Some("[00:01.00]x".into()),
            plain_lyrics: None,
            lyricsfile: None,
        }
    }

    #[test]
    fn parses_stamps_offsets_and_breaks() {
        let lines = parse_lrc(
            "[ar:Someone]\n[offset:+500]\n[00:12.50][01:00.00]Chorus\n[00:20.00]Verse\n[00:24.00]\n[00:40.00]Back",
        );
        let shown: Vec<_> = lines
            .iter()
            .map(|l| (l.start_ms, l.text.as_str()))
            .collect();
        assert_eq!(
            shown,
            vec![
                (0, ""),
                (12_000, "Chorus"),
                (19_500, "Verse"),
                (23_500, ""),
                (39_500, "Back"),
                (59_500, "Chorus"),
            ]
        );
        assert_eq!(stamp("01:02:50"), Some(62_500));
        assert_eq!(stamp("ti:Song"), None);
    }

    #[test]
    fn short_breaks_and_trailing_breaks_are_dropped() {
        let lines = parse_lrc("[00:01.00]A\n[00:02.00]\n[00:03.00]B\n[00:09.00]");
        assert!(lines.iter().all(|l| !l.is_break()));
    }

    #[test]
    fn active_line_follows_position() {
        let lyrics = Lyrics {
            lines: parse_lrc("[00:01.00]A\n[00:03.00]B"),
            synced: true,
            instrumental: false,
            source: "LRCLIB",
        };
        assert_eq!(lyrics.active(500), None);
        assert_eq!(lyrics.active(1000), Some(0));
        assert_eq!(lyrics.active(5000), Some(1));
    }

    #[test]
    fn uploader_prefixes_and_noise_are_removed() {
        let q = Query::new(
            "Kendrick Lamar - Not Like Us (Official Audio) [Free DL]",
            "rapuploads",
            274_000,
        );
        assert_eq!(q.song, "Not Like Us");
        assert_eq!(q.artists[..2], ["Kendrick Lamar", "rapuploads"]);
        assert!(q.versions.is_empty());
        assert_eq!(clean("Song feat. Someone"), "Song");
    }

    #[test]
    fn scores_reward_true_matches_and_reject_versions() {
        let q = Query::new("Kendrick Lamar - Not Like Us", "some uploader", 274_000);
        assert!(q.score(&record("Not Like Us", "Kendrick Lamar", 274.)) >= SURE);
        // A reupload by someone else still matches on title and length.
        let q2 = Query::new("Not Like Us", "random", 275_000);
        assert!(q2.score(&record("Not Like Us", "Kendrick Lamar", 274.)) >= ACCEPT);
        // Different song with a shared word.
        assert!(q.score(&record("Like That", "Future", 267.)) < ACCEPT);
        // Sped-up upload against the original.
        let sped = Query::new("Not Like Us (sped up)", "Kendrick Lamar", 230_000);
        assert!(sped.score(&record("Not Like Us", "Kendrick Lamar", 274.)) < ACCEPT);
        // A remix is not the original, even at the same length.
        let remix = Query::new("Not Like Us (Remix)", "Kendrick Lamar", 274_000);
        assert!(remix.score(&record("Not Like Us", "Kendrick Lamar", 274.)) < ACCEPT);
    }

    #[test]
    fn artist_lists_and_scripts_compare() {
        assert!(artist_similarity("Drake", "Future, Drake & Metro Boomin") > 0.9);
        assert!(similarity(&normalize("Кино"), &normalize("кино")) > 0.99);
        assert!(similarity("abc", "xyz") < 0.1);
    }

    #[test]
    fn soundcloud_titles_become_search_variants() {
        let q = Query::new("#Kosandra", "Miyagi & Andy Panda", 0);
        assert_eq!(q.song, "Kosandra");
        assert_eq!(q.artists, vec!["Miyagi", "Andy Panda"]);

        let q = Query::new(
            "Travis Scott + Playboi Carti - FE!N 🔥🔥",
            "rapleaks",
            191_000,
        );
        assert_eq!(q.song, "FE!N");
        assert_eq!(q.artists[..2], ["Travis Scott", "Playboi Carti"]);

        let q = Query::new("A x B – Song (feat. C & D) [prod. E]", "A Official", 0);
        assert_eq!(q.song, "Song");
        assert_eq!(q.artists[..4], ["A", "B", "C", "D"]);

        // "Song - Artist" is tried as well.
        let q = Query::new("Blinding Lights - The Weeknd", "someone", 200_000);
        assert!(q.songs.contains(&"Blinding Lights".to_owned()));
        assert!(q.artists.contains(&"The Weeknd".to_owned()));
        let hit = Record {
            track_name: "Blinding Lights".into(),
            artist_name: "The Weeknd".into(),
            duration: 200.,
            id: 0,
            instrumental: false,
            has_word_sync: false,
            synced_lyrics: None,
            plain_lyrics: None,
            lyricsfile: None,
        };
        assert!(q.score(&hit) >= ACCEPT);
    }

    #[test]
    fn reads_krc() {
        let text = "[ti:X]\n[0,500]<0,500,0>作词：Someone\n[16012,3524]<0,725,0>Hello <725,848,0>world\n[30000,1000]<0,1000,0>Again\n";
        let lines = parse_krc(text).unwrap();
        let shown: Vec<_> = lines
            .iter()
            .map(|l| (l.start_ms, l.text.as_str()))
            .collect();
        assert_eq!(
            shown,
            vec![
                (0, ""),
                (16_012, "Hello world"),
                (19_536, ""),
                (30_000, "Again")
            ]
        );
        let line = &lines[1];
        assert_eq!(&line.text[line.words[1].range.clone()], "world");
        // Title lines go, and spaces given as separate words are kept as text only.
        let text = "[ti:Yale]\n[ar:Ken Carson]\n[0,810]<0,190,0>Yale<190,48,0> <238,47,0>-<285,48,0> <333,143,0>Ken<476,48,0> <524,286,0>Carson\n[13292,2394]<0,224,0>Uh<224,10,0> <704,208,0>I\n";
        let lines = parse_krc(text).unwrap();
        let sung: Vec<_> = lines.iter().filter(|l| !l.is_break()).collect();
        assert_eq!(sung.len(), 1);
        assert_eq!(sung[0].text, "Uh I");
        assert_eq!(sung[0].words.len(), 2);
        assert_eq!(line.words[1].start_ms, 16_737);
        assert_eq!(line.words[1].end_ms, 17_585);
    }

    #[test]
    fn html_entities_are_decoded() {
        assert_eq!(unescape("ain&apos;t playin&apos;"), "ain't playin'");
        assert_eq!(
            unescape("R&amp;B &#39;n&#x27; &lt;3 & co"),
            "R&B 'n' <3 & co"
        );
        assert_eq!(unescape("&bogus; &"), "&bogus; &");
        let lines = parse_krc("[1000,500]<0,250,0>ain&apos;t <250,250,0>it\n").unwrap();
        let line = lines.iter().find(|l| !l.is_break()).unwrap();
        assert_eq!(line.text, "ain't it");
        assert_eq!(&line.text[line.words[0].range.clone()], "ain't ");
    }

    #[test]
    fn credits_are_not_lyrics() {
        assert!(credit("作词 : Kendrick Lamar"));
        assert!(credit("Producer: Mustard"));
        assert!(!credit("Psst, I see dead people"));
        assert!(!credit("Me: this is a whole long sung line with a colon"));
    }

    #[test]
    fn reads_word_timings() {
        let file = "version: \"1.0\"\nmetadata:\n  title: X\nlines:\n- text: \"We're no \"\n  start_ms: 18834\n  end_ms: 20000\n  words:\n  - text: \"We're \"\n    start_ms: 18834\n    end_ms: 19086\n  - text: no\n    start_ms: 19086\n    end_ms: 20000\n- text: 'it''s'\n  start_ms: 30000\n  end_ms: 31000\n  words:\n  - text: \"it\\u2019s \"\n    start_ms: 30000\n    end_ms: 31000\n";
        let lines = parse_words(file).unwrap();
        let shown: Vec<_> = lines
            .iter()
            .map(|l| (l.start_ms, l.text.as_str()))
            .collect();
        assert_eq!(
            shown,
            vec![
                (0, ""),
                (18_834, "We're no"),
                (20_000, ""),
                (30_000, "it\u{2019}s")
            ]
        );
        let first = &lines[1];
        assert_eq!(&first.text[first.words[0].range.clone()], "We're ");
        assert_eq!(&first.text[first.words[1].range.clone()], "no");
        assert_eq!(first.words[1].end_ms, 20_000);
        // Line timings alone are left to the LRC parser.
        assert!(parse_words("lines:\n- text: a\n  start_ms: 1\n  end_ms: 2\n").is_none());
    }

    /// Run with `--ignored --nocapture` to see what each source finds.
    #[test]
    #[ignore]
    fn sources_on_real_titles() {
        for (title, uploader, ms) in [
            ("The Weeknd - Blinding Lights", "The Weeknd", 200_000u64),
            ("#Kosandra", "Miyagi & Andy Panda", 0),
            ("Travis Scott + Playboi Carti - FE!N", "leaks", 191_000),
            ("Eminem - Lose Yourself", "Eminem", 322_000),
            ("Kendrick Lamar - Not Like Us", "Kendrick Lamar", 274_000),
            ("Группа крови", "КИНО", 286_000),
            ("Ken Carson - Yale", "Ken Carson", 0),
            ("Imagine Dragons - Believer", "Imagine Dragons", 204_000),
        ] {
            let q = Query::new(title, uploader, ms);
            match fetch(&q) {
                Ok(l) => eprintln!(
                    "{title}: {} synced={} words={}/{}",
                    l.source,
                    l.synced,
                    l.lines.iter().filter(|x| !x.words.is_empty()).count(),
                    l.lines.iter().filter(|x| !x.is_break()).count()
                ),
                Err(e) => eprintln!("{title}: {e:?}"),
            }
        }
    }

    #[test]
    #[ignore]
    fn finds_a_real_song() {
        let lyrics = fetch(&Query::new(
            "Rick Astley - Never Gonna Give You Up",
            "Rick Astley",
            213_000,
        ))
        .unwrap();
        assert!(lyrics.synced && lyrics.lines.len() > 20);
        assert!(lyrics.lines.iter().any(|l| l.words.len() > 3));
    }
}
