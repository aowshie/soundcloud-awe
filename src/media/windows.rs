//! The Windows media controls: media keys, the card by the volume slider and the lock screen.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Foundation::{TimeSpan, TypedEventHandler, Uri};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
    SystemMediaTransportControls, SystemMediaTransportControlsButton,
    SystemMediaTransportControlsButtonPressedEventArgs,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::core::{HSTRING, factory};

use super::{Command, Playing};

/// Windows advances the position itself; it is told again this often, or after a jump.
const TIMELINE: Duration = Duration::from_secs(5);
const JUMP_MS: u64 = 1500;
/// Windows counts time in 100 ns steps.
const TICKS_PER_MS: i64 = 10_000;

/// The events come on threads of Windows' own, so they wait here for the next poll.
static COMMANDS: Mutex<Vec<Command>> = Mutex::new(Vec::new());

pub struct Media {
    controls: SystemMediaTransportControls,
    button: i64,
    seek: i64,
    shown: Option<Playing>,
    at: Instant,
}

fn push(command: Command) {
    if let Ok(mut commands) = COMMANDS.lock()
        && commands.len() < 16
    {
        commands.push(command);
    }
}

fn span(ms: u64) -> TimeSpan {
    TimeSpan {
        Duration: (ms.min(i64::MAX as u64 / TICKS_PER_MS as u64) as i64) * TICKS_PER_MS,
    }
}

/// Whether Windows, counting on from what it was last told, is now off or due a refresh.
fn timeline_due(shown: &Playing, now: &Playing, since: Duration) -> bool {
    let expected = if shown.playing {
        shown.position_ms + since.as_millis() as u64
    } else {
        shown.position_ms
    };
    shown.playing != now.playing
        || shown.duration_ms != now.duration_ms
        || expected.abs_diff(now.position_ms) > JUMP_MS
        || (now.playing && since >= TIMELINE)
}

impl Media {
    pub fn new(hwnd: isize) -> Option<Self> {
        Self::connect(hwnd).ok()
    }

    fn connect(hwnd: isize) -> windows::core::Result<Self> {
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        let controls: SystemMediaTransportControls =
            unsafe { interop.GetForWindow(HWND(hwnd as *mut _))? };
        controls.SetIsEnabled(false)?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        let button = controls.ButtonPressed(&TypedEventHandler::<
            SystemMediaTransportControls,
            SystemMediaTransportControlsButtonPressedEventArgs,
        >::new(|_, event| {
            if let Some(event) = event.as_ref() {
                match event.Button()? {
                    SystemMediaTransportControlsButton::Play => push(Command::Play),
                    SystemMediaTransportControlsButton::Pause => push(Command::Pause),
                    SystemMediaTransportControlsButton::Next => push(Command::Next),
                    SystemMediaTransportControlsButton::Previous => push(Command::Previous),
                    _ => {}
                }
            }
            Ok(())
        }))?;
        let seek = controls.PlaybackPositionChangeRequested(&TypedEventHandler::<
            SystemMediaTransportControls,
            PlaybackPositionChangeRequestedEventArgs,
        >::new(|_, event| {
            if let Some(event) = event.as_ref() {
                let ticks = event.RequestedPlaybackPosition()?.Duration.max(0);
                push(Command::Seek((ticks / TICKS_PER_MS) as u64));
            }
            Ok(())
        }))?;
        Ok(Self {
            controls,
            button,
            seek,
            shown: None,
            at: Instant::now(),
        })
    }

    /// Shows what plays now, sending Windows only what changed.
    pub fn sync(&mut self, now: Option<Playing>) {
        let Some(now) = now else {
            if self.shown.take().is_some() {
                let _ = self.clear();
            }
            return;
        };
        let same_track = self.shown.as_ref().is_some_and(|shown| {
            (&shown.title, &shown.artist, &shown.artwork) == (&now.title, &now.artist, &now.artwork)
        });
        let timeline = !same_track
            || self
                .shown
                .as_ref()
                .is_none_or(|shown| timeline_due(shown, &now, self.at.elapsed()));
        if !timeline {
            return;
        }
        if !same_track {
            let _ = self.show_track(&now);
        }
        let _ = self.show_progress(&now);
        self.shown = Some(now);
        self.at = Instant::now();
    }

    fn clear(&self) -> windows::core::Result<()> {
        self.controls
            .SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
        self.controls.DisplayUpdater()?.ClearAll()?;
        self.controls.SetIsEnabled(false)
    }

    fn show_track(&self, now: &Playing) -> windows::core::Result<()> {
        self.controls.SetIsEnabled(true)?;
        let display = self.controls.DisplayUpdater()?;
        display.ClearAll()?;
        display.SetType(MediaPlaybackType::Music)?;
        let music = display.MusicProperties()?;
        music.SetTitle(&HSTRING::from(now.title.as_str()))?;
        music.SetArtist(&HSTRING::from(now.artist.as_str()))?;
        // A bad cover address must not cost the card its title.
        if let Some(cover) = now.artwork.as_ref().and_then(|url| {
            let uri = Uri::CreateUri(&HSTRING::from(url.as_str())).ok()?;
            RandomAccessStreamReference::CreateFromUri(&uri).ok()
        }) {
            display.SetThumbnail(&cover)?;
        }
        display.Update()
    }

    fn show_progress(&self, now: &Playing) -> windows::core::Result<()> {
        self.controls.SetPlaybackStatus(if now.playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        })?;
        let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
        timeline.SetStartTime(span(0))?;
        timeline.SetMinSeekTime(span(0))?;
        timeline.SetEndTime(span(now.duration_ms))?;
        timeline.SetMaxSeekTime(span(now.duration_ms))?;
        timeline.SetPosition(span(now.position_ms.min(now.duration_ms)))?;
        self.controls.UpdateTimelineProperties(&timeline)
    }

    pub fn commands(&self) -> Vec<Command> {
        COMMANDS
            .lock()
            .map(|mut commands| std::mem::take(&mut *commands))
            .unwrap_or_default()
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.button);
        let _ = self
            .controls
            .RemovePlaybackPositionChangeRequested(self.seek);
        let _ = self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(playing: bool, position_ms: u64) -> Playing {
        Playing {
            playing,
            position_ms,
            duration_ms: 200_000,
            ..Default::default()
        }
    }

    #[test]
    fn timeline_is_sent_only_when_needed() {
        let second = Duration::from_secs(1);
        assert!(!timeline_due(&at(true, 1000), &at(true, 2000), second));
        assert!(!timeline_due(
            &at(false, 1000),
            &at(false, 1000),
            TIMELINE * 9
        ));
        assert!(timeline_due(&at(true, 1000), &at(false, 2000), second));
        assert!(timeline_due(&at(true, 1000), &at(true, 90_000), second));
        assert!(timeline_due(&at(true, 90_000), &at(true, 0), second));
        assert!(timeline_due(&at(true, 0), &at(true, 5000), TIMELINE));
    }
}
