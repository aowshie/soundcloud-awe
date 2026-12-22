#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "windows")]
pub use windows::Media;

/// What the system's media keys and media card ask for.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Play,
    Pause,
    Next,
    Previous,
    Seek(u64),
}

/// What the media card shows.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Clone, Default, PartialEq)]
pub struct Playing {
    pub title: String,
    pub artist: String,
    pub artwork: Option<String>,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
}

/// Only Windows has its media controls connected so far.
#[cfg(not(target_os = "windows"))]
pub struct Media;

#[cfg(not(target_os = "windows"))]
impl Media {
    pub fn new(_window: isize) -> Option<Self> {
        None
    }

    pub fn sync(&mut self, _now: Option<Playing>) {}

    pub fn commands(&self) -> Vec<Command> {
        Vec::new()
    }
}
