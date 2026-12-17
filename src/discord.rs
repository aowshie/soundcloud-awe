use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use discord_rich_presence::activity::{
    Activity, ActivityType, Assets, StatusDisplayType, Timestamps,
};

use crate::settings::StatusText;
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};

const APP_ID: &str = "1090770350251458592";
/// Discord takes about five activity updates per 20 seconds from a client and drops the rest;
/// spacing them evenly keeps every update landing, each with the newest state.
const SPACING: Duration = Duration::from_millis(4200);
const RETRY: Duration = Duration::from_secs(15);

#[derive(Clone, PartialEq)]
pub struct Presence {
    pub app_id: String,
    pub details: String,
    pub state: String,
    pub status: StatusText,
    pub artwork: Option<String>,
    /// Shown when hovering the artwork.
    pub hover: Option<String>,
    pub url: Option<String>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
}

pub struct Discord {
    sender: Sender<Option<Presence>>,
    last: Option<Option<Presence>>,
}

fn text(value: &str) -> String {
    let mut text: String = value
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect();
    while text.chars().count() < 2 {
        text.push(' ');
    }
    text
}

fn send(client: &mut DiscordIpcClient, presence: &Option<Presence>) -> bool {
    let Some(presence) = presence else {
        return client.clear_activity().is_ok();
    };
    let title = text(&presence.details);
    let artist = text(&presence.state);
    let image = presence
        .artwork
        .clone()
        .unwrap_or_else(|| "soundcloud-logo".to_owned());
    let hover = presence.hover.as_deref().map(text);
    let mut assets = Assets::new().large_image(image.as_str());
    if let Some(hover) = &hover {
        assets = assets.large_text(hover.as_str());
    }
    if let Some(url) = &presence.url {
        assets = assets.large_url(url.as_str());
    }
    let mut activity = Activity::new()
        .name("SoundCloud")
        .activity_type(ActivityType::Listening)
        .status_display_type(match presence.status {
            StatusText::Name => StatusDisplayType::Name,
            StatusText::State => StatusDisplayType::State,
            StatusText::Details => StatusDisplayType::Details,
        })
        .details(title.as_str())
        .state(artist.as_str())
        .assets(assets);
    if let Some(url) = &presence.url {
        activity = activity.details_url(url.as_str());
    }
    if let Some(start) = presence.start_ms {
        let mut stamps = Timestamps::new().start(start);
        if let Some(end) = presence.end_ms {
            stamps = stamps.end(end);
        }
        activity = activity.timestamps(stamps);
    }
    client.set_activity(activity).is_ok()
}

fn worker(receiver: Receiver<Option<Presence>>) {
    let mut client: Option<(String, DiscordIpcClient)> = None;
    let mut wanted: Option<Presence> = None;
    let mut dirty = false;
    // Nothing goes out before this: the next free slot, or the next retry after a failure.
    let mut next = Instant::now();
    loop {
        let wait = if dirty {
            next.saturating_duration_since(Instant::now())
        } else {
            RETRY
        };
        match receiver.recv_timeout(wait) {
            Ok(next) => {
                wanted = next;
                dirty = true;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => {
                if let Some((_, mut client)) = client.take() {
                    let _ = client.clear_activity();
                    let _ = client.close();
                }
                return;
            }
        }
        if !dirty || Instant::now() < next {
            continue;
        }
        let id = wanted
            .as_ref()
            .map(|presence| presence.app_id.clone())
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| APP_ID.to_owned());
        if client.as_ref().is_some_and(|(current, _)| *current != id)
            && let Some((_, mut old)) = client.take()
        {
            {
                let _ = old.clear_activity();
                let _ = old.close();
            }
        }
        if client.is_none() {
            let mut fresh = DiscordIpcClient::new(&id);
            if fresh.connect().is_ok() {
                client = Some((id, fresh));
            }
        }
        next = Instant::now() + RETRY;
        if let Some((_, active)) = client.as_mut() {
            if send(active, &wanted) {
                dirty = false;
                next = Instant::now() + SPACING;
            } else {
                client = None;
            }
        }
    }
}

impl Discord {
    pub fn new() -> Self {
        let (sender, receiver) = channel();
        std::thread::spawn(move || worker(receiver));
        Self { sender, last: None }
    }

    pub fn set(&mut self, presence: Option<Presence>) {
        let same = match (self.last.as_ref(), &presence) {
            (Some(Some(old)), Some(new)) => {
                let near = |a: Option<i64>, b: Option<i64>| match (a, b) {
                    (Some(a), Some(b)) => (a - b).abs() < 2_000,
                    (a, b) => a == b,
                };
                near(old.start_ms, new.start_ms)
                    && near(old.end_ms, new.end_ms)
                    && Presence {
                        start_ms: None,
                        end_ms: None,
                        ..old.clone()
                    } == Presence {
                        start_ms: None,
                        end_ms: None,
                        ..new.clone()
                    }
            }
            (Some(None), None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.last = Some(presence.clone());
        let _ = self.sender.send(presence);
    }
}

pub fn render(template: &str, title: &str, artist: &str) -> String {
    template
        .replace("{title}", title)
        .replace("{artist}", artist)
        .replace("{album}", "")
        .replace("{genre}", "")
        .trim()
        .to_owned()
}

pub fn clock(ms: u64) -> String {
    let total = ms / 1000;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn build(
    cfg: &crate::settings::Discord,
    track: &crate::api::Item,
    playing: bool,
    position_ms: u64,
    duration_ms: u64,
    lyric: Option<&str>,
) -> Option<Presence> {
    use crate::settings::{OnPause, Timer};
    if !cfg.enabled || (!playing && cfg.on_pause == OnPause::Hide) {
        return None;
    }
    let mut details = render(&cfg.details, &track.title, &track.subtitle);
    let mut state = render(&cfg.state, &track.title, &track.subtitle);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64);
    let (mut start_ms, mut end_ms) = (None, None);
    if playing && cfg.timer != Timer::Off {
        let start = now - position_ms as i64;
        start_ms = Some(start);
        if cfg.timer == Timer::Remaining && duration_ms > 0 {
            end_ms = Some(start + duration_ms as i64);
        }
    }
    if !playing && cfg.on_pause == OnPause::Show {
        details = [details, state]
            .into_iter()
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join(" \u{b7} ");
        state = format!("\u{275a}\u{275a} {}", clock(position_ms));
    }
    // The sung line takes the member list; what it replaces moves to the artwork's tooltip.
    let mut status = cfg.status_text;
    let mut hover = None;
    if let Some(line) = lyric
        .filter(|_| cfg.lyrics && playing)
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        hover = Some(std::mem::replace(&mut state, line.to_owned())).filter(|s| !s.is_empty());
        status = StatusText::State;
    }
    let mut app_id: String = cfg.app_id.chars().filter(char::is_ascii_digit).collect();
    app_id.truncate(32);
    Some(Presence {
        app_id,
        details,
        state,
        status,
        hover,
        artwork: track
            .artwork
            .clone()
            .map(|url| url.replace("-t300x300.", "-t500x500.")),
        url: track.permalink.clone(),
        start_ms,
        end_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> crate::api::Item {
        crate::api::Item {
            id: "track:1".into(),
            track_id: Some(1),
            title: "Song".into(),
            subtitle: "Artist".into(),
            artwork: None,
            duration_ms: 200_000,
            waveform: None,
            permalink: None,
            plays: None,
            likes: None,
            reposts: None,
            comments: None,
            user_id: None,
            created: String::new(),
            genre: String::new(),
            private: false,
        }
    }

    #[test]
    fn sung_line_takes_the_member_list_only_when_asked() {
        let mut cfg = crate::settings::Discord {
            state: "{artist}".into(),
            ..Default::default()
        };
        let plain = build(&cfg, &track(), true, 0, 200_000, Some("hello there")).unwrap();
        assert_eq!(plain.state, "Artist");
        assert!(plain.hover.is_none());
        cfg.lyrics = true;
        let sung = build(&cfg, &track(), true, 0, 200_000, Some("hello there")).unwrap();
        assert_eq!(sung.state, "hello there");
        assert!(sung.status == StatusText::State);
        assert_eq!(sung.hover.as_deref(), Some("Artist"));
        // No line, or paused: the user's own choice.
        let none = build(&cfg, &track(), true, 0, 200_000, None).unwrap();
        assert!(none.status == cfg.status_text && none.state == "Artist");
        cfg.on_pause = crate::settings::OnPause::Show;
        let paused = build(&cfg, &track(), false, 0, 200_000, Some("hello")).unwrap();
        assert!(!paused.state.contains("hello"));
        // Discord's length limit holds for long lines.
        assert!(text(&"a".repeat(500)).chars().count() <= 128);
    }
}
