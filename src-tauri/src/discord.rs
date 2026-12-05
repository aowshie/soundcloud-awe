use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use discord_rich_presence::activity::{
    Activity, ActivityType, Assets, StatusDisplayType, Timestamps,
};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use serde::Serialize;

use crate::settings::{Discord, PauseMode, StatusText, TimerMode};
use crate::track::{PlayState, Track, now_ms, render_template};

const DEFAULT_APP_ID: &str = "1090770350251458592";
const MIN_INTERVAL: Duration = Duration::from_millis(1500);
const RETRY_INTERVAL: Duration = Duration::from_secs(15);

#[allow(clippy::large_enum_variant)]
pub enum Msg {
    Track(Option<Track>),
    Settings(Discord),
}

pub struct DiscordHandle(Sender<Msg>);

impl DiscordHandle {
    pub fn send(&self, msg: Msg) {
        let _ = self.0.send(msg);
    }
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub visible: bool,
    pub paused: bool,
    pub name: String,
    pub status_line: String,
    pub details: String,
    pub details_url: Option<String>,
    pub state: String,
    pub state_url: Option<String>,
    pub large_image: String,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
}

impl Preview {
    fn matches_activity(&self, other: &Self) -> bool {
        fn close(a: Option<i64>, b: Option<i64>) -> bool {
            match (a, b) {
                (Some(a), Some(b)) => a.abs_diff(b) < 2500,
                (None, None) => true,
                _ => false,
            }
        }

        self.visible == other.visible
            && self.name == other.name
            && self.details == other.details
            && self.details_url == other.details_url
            && self.state == other.state
            && self.state_url == other.state_url
            && self.large_image == other.large_image
            && close(self.start_ms, other.start_ms)
            && close(self.end_ms, other.end_ms)
    }
}

fn discord_text(s: String) -> String {
    let mut s: String = s.chars().take(128).collect();
    if !s.is_empty() && s.chars().count() < 2 {
        s.push('\u{2800}');
    }
    s
}

fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

pub fn build_preview(cfg: &Discord, track: Option<&Track>) -> Preview {
    let Some(t) = track else { return Preview::default() };
    if !cfg.enabled {
        return Preview::default();
    }
    let paused = t.state == PlayState::Paused;
    if paused && cfg.on_pause == PauseMode::Hide {
        return Preview::default();
    }

    let mut details = discord_text(render_template(&cfg.details, t));
    let mut state = discord_text(render_template(&cfg.state, t));
    let mut state_url = t.artist_url.clone();
    let large_image = t.artwork.clone().unwrap_or_else(|| "soundcloud-logo".to_string());

    let (mut start_ms, mut end_ms) = (None, None);
    if !paused && cfg.timer != TimerMode::Off {
        let start = now_ms() - (t.position_now() * 1000.0) as i64;
        start_ms = Some(start);
        if cfg.timer == TimerMode::Remaining {
            end_ms = t.duration.map(|d| start + (d * 1000.0) as i64);
        }
    }

    let name = "SoundCloud".to_string();
    if paused && cfg.on_pause == PauseMode::Show {
        details = discord_text([details, state].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "));
        state = format!("⏸ {}", clock(t.position_now()));
        state_url = None;
    }
    let status_line = match cfg.status_text {
        StatusText::Name => name.clone(),
        StatusText::State => state.clone(),
        StatusText::Details => details.clone(),
    };

    Preview {
        visible: true,
        paused,
        name,
        status_line,
        details,
        details_url: t.url.clone(),
        state,
        state_url,
        large_image,
        start_ms,
        end_ms,
    }
}

fn to_activity<'a>(p: &'a Preview, cfg: &Discord) -> Activity<'a> {
    let mut a = Activity::new().name(p.name.as_str()).activity_type(ActivityType::Listening);
    a = a.status_display_type(match cfg.status_text {
        StatusText::Name => StatusDisplayType::Name,
        StatusText::State => StatusDisplayType::State,
        StatusText::Details => StatusDisplayType::Details,
    });
    if !p.details.is_empty() {
        a = a.details(p.details.as_str());
        if let Some(u) = &p.details_url {
            a = a.details_url(u.as_str());
        }
    }
    if !p.state.is_empty() {
        a = a.state(p.state.as_str());
        if let Some(u) = &p.state_url {
            a = a.state_url(u.as_str());
        }
    }
    let mut assets = Assets::new().large_image(p.large_image.as_str());
    if let Some(u) = &p.details_url {
        assets = assets.large_url(u.as_str());
    }
    a = a.assets(assets);
    if let Some(start) = p.start_ms {
        let mut ts = Timestamps::new().start(start);
        if let Some(end) = p.end_ms {
            ts = ts.end(end);
        }
        a = a.timestamps(ts);
    }
    a
}

struct Worker {
    cfg: Discord,
    track: Option<Track>,
    client: Option<(String, DiscordIpcClient)>,
    last_sent: Option<(StatusText, Preview)>,
    last_push: Instant,
    dirty: bool,
    retry_at: Option<Instant>,
}

impl Worker {
    fn app_id(&self) -> &str {
        if self.cfg.app_id.is_empty() { DEFAULT_APP_ID } else { &self.cfg.app_id }
    }

    fn disconnect(&mut self) {
        if let Some((_, mut c)) = self.client.take() {
            let _ = c.clear_activity();
            let _ = c.close();
        }
        self.last_sent = None;
    }

    fn ensure_client(&mut self) -> bool {
        if self.client.is_some() {
            return true;
        }
        let id = self.app_id().to_owned();
        let mut c = DiscordIpcClient::new(&id);
        match c.connect() {
            Ok(()) => {
                log::info!("discord: connected (app {id})");
                self.client = Some((id, c));
                true
            }
            Err(e) => {
                log::debug!("discord: not reachable: {e}");
                false
            }
        }
    }

    fn push(&mut self) {
        self.dirty = false;
        self.retry_at = None;
        self.last_push = Instant::now();

        if matches!(&self.client, Some((id, _)) if id != self.app_id()) {
            self.disconnect();
        }
        let preview = build_preview(&self.cfg, self.track.as_ref());
        if !preview.visible {
            if !self.cfg.enabled {
                self.disconnect();
            } else if let Some((_, c)) = &mut self.client {
                if self.last_sent.is_some() && c.clear_activity().is_err() {
                    self.client = None;
                }
                self.last_sent = None;
            }
            return;
        }
        if self.last_sent.as_ref().is_some_and(|(status_text, prev)| {
            *status_text == self.cfg.status_text && prev.matches_activity(&preview)
        }) {
            return;
        }
        if !self.ensure_client() {
            self.dirty = true;
            self.retry_at = Some(Instant::now() + RETRY_INTERVAL);
            return;
        }
        let activity = to_activity(&preview, &self.cfg);
        let (_, c) = self.client.as_mut().expect("connected");
        match c.set_activity(activity) {
            Ok(()) => self.last_sent = Some((self.cfg.status_text, preview)),
            Err(e) => {
                log::info!("discord: lost connection: {e}");
                self.client = None;
                self.last_sent = None;
                self.dirty = true;
                self.retry_at = Some(Instant::now() + Duration::from_secs(3));
            }
        }
    }

    fn run(mut self, rx: Receiver<Msg>) {
        loop {
            let now = Instant::now();
            let wait = if let Some(at) = self.retry_at {
                Some(at.saturating_duration_since(now))
            } else if self.dirty {
                Some((self.last_push + MIN_INTERVAL).saturating_duration_since(now))
            } else {
                None
            };
            let msg = match wait {
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(d) => rx.recv_timeout(d),
            };
            match msg {
                Ok(Msg::Track(t)) => {
                    self.track = t;
                    self.dirty = true;
                }
                Ok(Msg::Settings(cfg)) => {
                    self.cfg = cfg;
                    self.dirty = true;
                    self.retry_at = None;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            let ready = self.retry_at.is_none_or(|at| Instant::now() >= at)
                && Instant::now() >= self.last_push + MIN_INTERVAL;
            if self.dirty && ready {
                self.push();
            }
        }
        self.disconnect();
    }
}

pub fn spawn(cfg: Discord) -> DiscordHandle {
    let (tx, rx) = mpsc::channel();
    let worker = Worker {
        cfg,
        track: None,
        client: None,
        last_sent: None,
        last_push: Instant::now() - MIN_INTERVAL,
        dirty: false,
        retry_at: None,
    };
    std::thread::Builder::new()
        .name("discord-rpc".into())
        .spawn(move || worker.run(rx))
        .expect("spawn discord thread");
    DiscordHandle(tx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabling_activity_clears_it_in_legacy_pause_mode() {
        let mut track = Track::parse(r#"{"state":"playing","title":"Track","duration":100}"#)
            .unwrap()
            .unwrap();
        let mut cfg = Discord { on_pause: PauseMode::Keep, ..Discord::default() };
        let playing = build_preview(&cfg, Some(&track));

        track.state = PlayState::Paused;
        let paused = build_preview(&cfg, Some(&track));
        assert!(paused.visible);
        assert_eq!(paused.start_ms, None);
        assert!(!playing.matches_activity(&paused));

        let status_text = cfg.status_text;
        cfg.enabled = false;
        let mut worker = Worker {
            cfg,
            track: Some(track),
            client: None,
            last_sent: Some((status_text, playing)),
            last_push: Instant::now(),
            dirty: true,
            retry_at: None,
        };
        worker.push();
        assert!(worker.last_sent.is_none());
    }
}
