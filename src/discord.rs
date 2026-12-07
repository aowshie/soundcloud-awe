use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use discord_rich_presence::activity::{
    Activity, ActivityType, Assets, StatusDisplayType, Timestamps,
};

use crate::settings::StatusText;
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};

const APP_ID: &str = "1090770350251458592";

#[derive(Clone, PartialEq)]
pub struct Presence {
    pub app_id: String,
    pub details: String,
    pub state: String,
    pub status: StatusText,
    pub artwork: Option<String>,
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
    let mut assets = Assets::new().large_image(image.as_str());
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
    loop {
        match receiver.recv_timeout(Duration::from_secs(15)) {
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
        if !dirty {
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
        if let Some((_, active)) = client.as_mut() {
            if send(active, &wanted) {
                dirty = false;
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
    let mut app_id: String = cfg.app_id.chars().filter(char::is_ascii_digit).collect();
    app_id.truncate(32);
    Some(Presence {
        app_id,
        details,
        state,
        status: cfg.status_text,
        artwork: track
            .artwork
            .clone()
            .map(|url| url.replace("-t300x300.", "-t500x500.")),
        url: track.permalink.clone(),
        start_ms,
        end_ms,
    })
}
