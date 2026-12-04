use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use url::Url;

const MAX_TEXT: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayState {
    Playing,
    Paused,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTrack {
    state: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    artwork: Option<String>,
    waveform: Option<String>,
    url: Option<String>,
    artist_url: Option<String>,
    position: Option<f64>,
    duration: Option<f64>,
    liked: Option<bool>,
    likes: Option<u64>,
    plays: Option<u64>,
    reposts: Option<u64>,
    comments: Option<u64>,
    genre: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub state: PlayState,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub artwork: Option<String>,
    pub waveform: Option<String>,
    pub url: Option<String>,
    pub artist_url: Option<String>,
    pub position: Option<f64>,
    pub duration: Option<f64>,
    pub liked: Option<bool>,
    pub likes: Option<u64>,
    pub plays: Option<u64>,
    pub reposts: Option<u64>,
    pub comments: Option<u64>,
    pub at_ms: i64,
}

pub fn clean_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(MAX_TEXT));
    let mut last_space = false;
    for c in s.chars() {
        let c = if c.is_control() || c.is_whitespace() { ' ' } else { c };
        if c == ' ' {
            if last_space || out.is_empty() {
                continue;
            }
            last_space = true;
        } else {
            last_space = false;
        }
        if out.len() + c.len_utf8() > MAX_TEXT {
            break;
        }
        out.push(c);
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn https_url(s: &str, hosts: &[&str]) -> Option<String> {
    if s.len() > 1024 {
        return None;
    }
    let u = Url::parse(s).ok()?;
    if u.scheme() != "https" || !u.username().is_empty() || u.password().is_some() {
        return None;
    }
    let host = u.host_str()?;
    hosts
        .iter()
        .any(|h| host == *h || host.strip_suffix(*h).is_some_and(|prefix| prefix.ends_with('.')))
        .then(|| u.to_string())
}

pub(crate) fn is_waveform_origin(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("wave.sndcdn.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

fn waveform_url(input: &str) -> Option<String> {
    if input.len() > 1024 {
        return None;
    }
    let mut url = Url::parse(input).ok()?;
    if !is_waveform_origin(&url) || !url.path().ends_with(".json") {
        return None;
    }
    url.set_fragment(None);
    Some(url.into())
}

fn seconds(v: Option<f64>) -> Option<f64> {
    v.filter(|x| x.is_finite() && *x >= 0.0 && *x < 60.0 * 60.0 * 24.0)
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

impl Track {
    pub fn parse(json: &str) -> Result<Option<Track>, String> {
        let raw: RawTrack = serde_json::from_str(json).map_err(|_| "bad track json")?;
        let state = match raw.state.as_deref() {
            Some("playing") => PlayState::Playing,
            Some("paused") => PlayState::Paused,
            _ => return Ok(None),
        };
        let title = clean_text(raw.title.as_deref().unwrap_or_default());
        if title.is_empty() {
            return Ok(None);
        }
        let sc = ["soundcloud.com"];
        Ok(Some(Track {
            state,
            title,
            artist: clean_text(raw.artist.as_deref().unwrap_or_default()),
            album: clean_text(raw.album.as_deref().unwrap_or_default()),
            genre: clean_text(raw.genre.as_deref().unwrap_or_default()),
            artwork: raw.artwork.as_deref().and_then(|s| https_url(s, &["sndcdn.com"])),
            waveform: raw.waveform.as_deref().and_then(waveform_url),
            url: raw.url.as_deref().and_then(|s| https_url(s, &sc)),
            artist_url: raw.artist_url.as_deref().and_then(|s| https_url(s, &sc)),
            position: seconds(raw.position),
            duration: seconds(raw.duration).filter(|d| *d > 0.0),
            liked: raw.liked,
            likes: raw.likes,
            plays: raw.plays,
            reposts: raw.reposts,
            comments: raw.comments,
            at_ms: now_ms(),
        }))
    }

    pub fn position_now(&self) -> f64 {
        let base = self.position.unwrap_or(0.0);
        let pos = if self.state == PlayState::Playing {
            base + (now_ms() - self.at_ms).max(0) as f64 / 1000.0
        } else {
            base
        };
        match self.duration {
            Some(d) => pos.min(d),
            None => pos,
        }
    }
}

pub fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn fmt_count(n: Option<u64>) -> String {
    match n {
        None => String::new(),
        Some(n) if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1_000_000.0),
        Some(n) if n >= 10_000 => format!("{}K", n / 1000),
        Some(n) if n >= 1_000 => format!("{:.1}K", n as f64 / 1000.0),
        Some(n) => n.to_string(),
    }
}

pub fn render_template(tpl: &str, t: &Track) -> String {
    let mut out = String::with_capacity(tpl.len() + 64);
    let mut rest = tpl;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let key = &after[..end];
        let value = match key {
            "title" => t.title.clone(),
            "artist" => t.artist.clone(),
            "album" => t.album.clone(),
            "genre" => t.genre.clone(),
            "duration" => t.duration.map(fmt_time).unwrap_or_default(),
            "position" => fmt_time(t.position_now()),
            "likes" => fmt_count(t.likes),
            "plays" => fmt_count(t.plays),
            "reposts" => fmt_count(t.reposts),
            "comments" => fmt_count(t.comments),
            "status" => match t.state {
                PlayState::Playing => "Playing".into(),
                _ => "Paused".into(),
            },
            _ => {
                out.push('{');
                out.push_str(key);
                out.push('}');
                rest = &after[end + 1..];
                continue;
            }
        };
        out.push_str(&value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    clean_text(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Track {
        Track::parse(r#"{"state":"playing","title":"  <img src=x onerror=alert(1)>\n Song ","artist":"A","artwork":"https://i1.sndcdn.com/a-t500x500.jpg","url":"javascript:alert(1)","likes":12345,"duration":200}"#)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn parses_and_sanitizes() {
        let t = sample();
        assert_eq!(t.title, "<img src=x onerror=alert(1)> Song");
        assert_eq!(t.url, None);
        assert!(t.artwork.is_some());
        assert!(Track::parse(r#"{"state":"playing","artwork":"https://evil.com/x.jpg","title":"x"}"#).unwrap().unwrap().artwork.is_none());
        assert!(Track::parse(r#"{"state":"none","title":"Old track"}"#).unwrap().is_none());
    }

    #[test]
    fn templates() {
        let t = sample();
        assert_eq!(render_template("{artist} · {likes} ♥ {nope}", &t), "A · 12K ♥ {nope}");
        assert_eq!(render_template("{duration}", &t), "3:20");
    }

    #[test]
    fn clips_long_text() {
        let long = "я".repeat(1000);
        assert!(clean_text(&long).len() <= MAX_TEXT);
    }

    #[test]
    fn waveform_urls_use_the_cdn_origin_and_json_path() {
        assert_eq!(
            waveform_url("https://wave.sndcdn.com/song.json?x=1#fragment").as_deref(),
            Some("https://wave.sndcdn.com/song.json?x=1")
        );
        for url in [
            "http://wave.sndcdn.com/song.json",
            "https://wave.sndcdn.com:444/song.json",
            "https://user@wave.sndcdn.com/song.json",
            "https://other.wave.sndcdn.com/song.json",
            "https://wave.sndcdn.com/song?x=.json",
        ] {
            assert_eq!(waveform_url(url), None);
        }
    }
}
