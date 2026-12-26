#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::Media;
#[cfg(target_os = "windows")]
pub use windows::Media;

/// What the system's media keys and media card ask for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Play,
    Pause,
    #[cfg(target_os = "macos")]
    Toggle,
    Next,
    Previous,
    Seek(u64),
}

/// What the media card shows.
#[derive(Clone, Default, PartialEq)]
pub struct Playing {
    pub title: String,
    pub artist: String,
    pub artwork: Option<String>,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
}
