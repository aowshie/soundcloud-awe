use crate::settings::AppIcon;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod shortcuts;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(target_os = "windows")]
pub use windows::*;

pub fn rgba(icon: AppIcon, size: u32) -> Option<(Vec<u8>, u32, u32)> {
    let bytes: &[u8] = match icon {
        AppIcon::One => include_bytes!("../../assets/appicons/1.png"),
        AppIcon::Two => include_bytes!("../../assets/appicons/2.png"),
        AppIcon::Three => include_bytes!("../../assets/appicons/3.png"),
        AppIcon::Four => include_bytes!("../../assets/appicons/4.png"),
    };
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let image = image::imageops::resize(&image, size, size, image::imageops::FilterType::Lanczos3);
    let (width, height) = image.dimensions();
    Some((image.into_raw(), width, height))
}

#[cfg(any(target_os = "windows", test))]
pub fn change_streamer(
    current: &mut bool,
    previous: bool,
    apply: impl FnOnce(bool) -> bool,
) -> bool {
    if *current == previous || apply(*current) {
        true
    } else {
        *current = previous;
        false
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn failed_streamer_change_restores_confirmed_state() {
        for previous in [false, true] {
            let mut current = !previous;
            assert!(!super::change_streamer(&mut current, previous, |_| false));
            assert_eq!(current, previous);
            current = !previous;
            assert!(super::change_streamer(&mut current, previous, |_| true));
            assert_ne!(current, previous);
        }
    }
}
