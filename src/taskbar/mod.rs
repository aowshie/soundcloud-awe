#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "windows")]
pub use windows::Taskbar;

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Previous,
    Toggle,
    Next,
}

/// Thumbnail toolbar buttons exist only on Windows; elsewhere there is no taskbar to add them to.
#[cfg(not(target_os = "windows"))]
pub struct Taskbar;

#[cfg(not(target_os = "windows"))]
impl Taskbar {
    pub fn new(_window: isize) -> Option<Self> {
        None
    }

    pub fn sync(&mut self, _playing: bool, _active: bool) {}

    pub fn clicks(&self) -> Vec<Button> {
        Vec::new()
    }
}
