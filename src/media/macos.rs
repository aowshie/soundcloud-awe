//! macOS media keys and the Now Playing card in Control Center.
use std::ptr::NonNull;
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::NSImage;
use objc2_core_foundation::{CFData, CGSize};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo,
};
use objc2_foundation::{NSMutableDictionary, NSNumber, NSString};
use objc2_media_player::{
    MPChangePlaybackPositionCommandEvent, MPMediaItemArtwork, MPMediaItemPropertyArtist,
    MPMediaItemPropertyArtwork, MPMediaItemPropertyPlaybackDuration, MPMediaItemPropertyTitle,
    MPNowPlayingInfoCenter, MPNowPlayingInfoPropertyElapsedPlaybackTime,
    MPNowPlayingInfoPropertyPlaybackRate, MPNowPlayingPlaybackState, MPRemoteCommand,
    MPRemoteCommandCenter, MPRemoteCommandEvent, MPRemoteCommandHandlerStatus,
};

use super::{Command, Playing};

pub struct Media {
    session: Option<Session>,
}

struct Session {
    targets: Vec<(Retained<MPRemoteCommand>, Retained<AnyObject>)>,
    commands: Receiver<Command>,
    center: Retained<MPNowPlayingInfoCenter>,
    shown: Option<Playing>,
    artwork: Option<Retained<MPMediaItemArtwork>>,
    at: Instant,
}

impl Media {
    pub fn new(_window: isize) -> Option<Self> {
        MainThreadMarker::new()?;
        Some(Self { session: None })
    }

    pub fn commands(&self) -> Vec<Command> {
        self.session
            .as_ref()
            .map(|session| session.commands.try_iter().collect())
            .unwrap_or_default()
    }

    pub fn sync(&mut self, now: Option<Playing>, cover: Option<&gpui::RenderImage>) {
        let Some(now) = now else {
            self.session = None;
            return;
        };
        // Don't take media keys from another player just by opening the app.
        if self.session.is_none() && !now.playing {
            return;
        }
        self.session
            .get_or_insert_with(Session::connect)
            .sync(now, cover);
    }
}

impl Playing {
    pub fn hide_track(&mut self) {
        self.title = "SoundCloud".into();
        self.artist.clear();
        self.artwork = None;
    }

    fn info(
        &self,
        artwork: Option<&MPMediaItemArtwork>,
    ) -> Retained<NSMutableDictionary<NSString, AnyObject>> {
        let info = NSMutableDictionary::<NSString, AnyObject>::new();
        let seconds = |ms: u64| NSNumber::new_f64(ms as f64 / 1000.);
        unsafe {
            info.insert(MPMediaItemPropertyTitle, &NSString::from_str(&self.title));
            info.insert(MPMediaItemPropertyArtist, &NSString::from_str(&self.artist));
            if let Some(artwork) = artwork {
                info.insert(MPMediaItemPropertyArtwork, artwork);
            }
            if self.duration_ms > 0 {
                info.insert(
                    MPMediaItemPropertyPlaybackDuration,
                    &seconds(self.duration_ms),
                );
            }
            info.insert(
                MPNowPlayingInfoPropertyElapsedPlaybackTime,
                &seconds(self.position_ms),
            );
            info.insert(
                MPNowPlayingInfoPropertyPlaybackRate,
                &NSNumber::new_f64(if self.playing { 1. } else { 0. }),
            );
        }
        info
    }

    // macOS advances the clock between updates. Correct jumps and drift, including
    // small seeks while paused, without republishing artwork on every audio poll.
    fn needs_update(&self, now: &Self, elapsed: Duration) -> bool {
        if self.title != now.title
            || self.artist != now.artist
            || self.artwork != now.artwork
            || self.playing != now.playing
            || self.duration_ms != now.duration_ms
        {
            return true;
        }
        if !self.playing {
            return self.position_ms != now.position_ms;
        }
        let expected = self.position_ms.saturating_add(elapsed.as_millis() as u64);
        expected.abs_diff(now.position_ms) > 750
    }
}

fn seek(seconds: f64) -> Option<Command> {
    (seconds.is_finite() && seconds >= 0.).then(|| Command::Seek((seconds * 1000.).round() as u64))
}

impl Session {
    fn connect() -> Self {
        let (tx, commands) = sync_channel(16);
        let mut targets = Vec::new();
        // MediaPlayer may call handlers off the main thread. Only the UI poll
        // acts on the player and each session has its own bounded command queue.
        let mut bind =
            |remote: Retained<MPRemoteCommand>,
             action: fn(&MPRemoteCommandEvent) -> Option<Command>| {
                let tx = tx.clone();
                let handler = RcBlock::new(move |event: NonNull<MPRemoteCommandEvent>| {
                    // MediaPlayer guarantees a live event for the duration of this call.
                    match action(unsafe { event.as_ref() }) {
                        Some(command) if tx.try_send(command).is_ok() => {
                            MPRemoteCommandHandlerStatus::Success
                        }
                        _ => MPRemoteCommandHandlerStatus::CommandFailed,
                    }
                });
                let target = unsafe {
                    remote.setEnabled(true);
                    remote.addTargetWithHandler(&handler)
                };
                targets.push((remote, target));
            };
        unsafe {
            let center = MPRemoteCommandCenter::sharedCommandCenter();
            bind(center.playCommand(), |_| Some(Command::Play));
            bind(center.pauseCommand(), |_| Some(Command::Pause));
            bind(center.togglePlayPauseCommand(), |_| Some(Command::Toggle));
            bind(center.nextTrackCommand(), |_| Some(Command::Next));
            bind(center.previousTrackCommand(), |_| Some(Command::Previous));
            bind(
                center.changePlaybackPositionCommand().into_super(),
                |event| {
                    let event = event.downcast_ref::<MPChangePlaybackPositionCommandEvent>()?;
                    seek(event.positionTime())
                },
            );
        }
        Self {
            targets,
            commands,
            center: unsafe { MPNowPlayingInfoCenter::defaultCenter() },
            shown: None,
            artwork: None,
            at: Instant::now(),
        }
    }

    fn sync(&mut self, now: Playing, cover: Option<&gpui::RenderImage>) {
        if self
            .shown
            .as_ref()
            .is_some_and(|last| last.artwork != now.artwork)
        {
            self.artwork = None;
        }
        let new_cover = if self.artwork.is_none() && now.artwork.is_some() {
            cover.and_then(artwork)
        } else {
            None
        };
        if let Some(image) = new_cover {
            self.artwork = Some(image);
        } else if self
            .shown
            .as_ref()
            .is_some_and(|last| !last.needs_update(&now, self.at.elapsed()))
        {
            return;
        }
        // A late cover replaces the entire dictionary, including elapsed time.
        let info = now.info(self.artwork.as_deref());
        unsafe {
            self.center.setNowPlayingInfo(Some(&info));
            if self
                .shown
                .as_ref()
                .is_none_or(|last| last.playing != now.playing)
            {
                self.center.setPlaybackState(if now.playing {
                    MPNowPlayingPlaybackState::Playing
                } else {
                    MPNowPlayingPlaybackState::Paused
                });
            }
        }
        self.shown = Some(now);
        self.at = Instant::now();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            for (remote, target) in &self.targets {
                remote.removeTarget(Some(target));
            }
            self.center
                .setPlaybackState(MPNowPlayingPlaybackState::Stopped);
            self.center.setNowPlayingInfo(None);
        }
    }
}

/// Reuse the player's decoded cover. GPUI stores tightly packed BGRA pixels.
fn artwork(cover: &gpui::RenderImage) -> Option<Retained<MPMediaItemArtwork>> {
    let size = cover.size(0);
    let (width, height) = (usize::from(size.width), usize::from(size.height));
    let data = CFData::from_bytes(cover.as_bytes(0)?);
    let provider = CGDataProvider::with_cf_data(Some(&data))?;
    let rgb = CGColorSpace::new_device_rgb()?;
    // Core Graphics retains the provider and uses the default component mapping.
    let pixels = unsafe {
        CGImage::new(
            width,
            height,
            8,
            32,
            4 * width,
            Some(&rgb),
            CGBitmapInfo(CGImageByteOrderInfo::Order32Little.0 | CGImageAlphaInfo::First.0),
            Some(&provider),
            std::ptr::null(),
            true,
            CGColorRenderingIntent::RenderingIntentDefault,
        )?
    };
    let bounds = CGSize::new(width as f64, height as f64);
    let image = NSImage::initWithCGImage_size(NSImage::alloc(), &pixels, bounds);
    // The copied request block keeps its image alive for the lifetime of the artwork.
    let handler = RcBlock::new(move |_: CGSize| NonNull::from(&*image));
    Some(unsafe {
        MPMediaItemArtwork::initWithBoundsSize_requestHandler(
            MPMediaItemArtwork::alloc(),
            bounds,
            &handler,
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track() -> Playing {
        Playing {
            title: "A track".into(),
            artist: "An artist".into(),
            artwork: Some("cover".into()),
            playing: true,
            position_ms: 2_500,
            duration_ms: 120_000,
        }
    }

    #[test]
    fn progress_follows_seeks_pauses_and_drift() {
        let old = track();
        let second = Duration::from_secs(1);
        let mut now = old.clone();
        now.position_ms += 1_000;
        assert!(!old.needs_update(&now, second));
        assert!(old.needs_update(&now, second * 3));
        now.position_ms = 50_000;
        assert!(old.needs_update(&now, second));
        now.playing = false;
        assert!(old.needs_update(&now, second));
        assert!(!now.needs_update(&now, second));
        let mut paused = now.clone();
        paused.position_ms += 50;
        assert!(now.needs_update(&paused, second));
    }

    #[test]
    fn streamer_mode_removes_track_details_but_keeps_timing() {
        let old = track();
        let mut hidden = old.clone();
        hidden.hide_track();
        assert!(old.needs_update(&hidden, Duration::ZERO));
        assert_eq!(hidden.title, "SoundCloud");
        assert!(hidden.artist.is_empty() && hidden.artwork.is_none());
        assert_eq!(hidden.duration_ms, old.duration_ms);
        assert_eq!(hidden.position_ms, old.position_ms);
    }

    #[test]
    fn now_playing_uses_seconds_and_stops_the_clock_when_paused() {
        let mut now = track();
        for playing in [true, false] {
            now.playing = playing;
            let info = now.info(None);
            let number = |key| {
                info.objectForKey(key)
                    .unwrap()
                    .downcast::<NSNumber>()
                    .unwrap()
                    .as_f64()
            };
            unsafe {
                assert_eq!(number(MPMediaItemPropertyPlaybackDuration), 120.);
                assert_eq!(number(MPNowPlayingInfoPropertyElapsedPlaybackTime), 2.5);
                assert_eq!(
                    number(MPNowPlayingInfoPropertyPlaybackRate),
                    if playing { 1. } else { 0. }
                );
                assert!(info.objectForKey(MPMediaItemPropertyArtwork).is_none());
            }
        }
    }

    #[test]
    fn seek_converts_valid_seconds_to_milliseconds() {
        assert_eq!(seek(5.123), Some(Command::Seek(5_123)));
        assert_eq!(seek(0.), Some(Command::Seek(0)));
        for invalid in [f64::NAN, f64::INFINITY, -1.] {
            assert_eq!(seek(invalid), None);
        }
    }
}
