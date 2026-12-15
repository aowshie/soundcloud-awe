//! Keeps Start menu, desktop and pinned taskbar shortcuts on the chosen app icon.
//!
//! The window icon only covers the running window. A pinned taskbar button, the Start menu and
//! the desktop draw the shortcut's own icon, which is the one built into the executable unless the
//! shortcut names another file.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, FOLDERID_RoamingAppData, IShellLinkW, KF_FLAG_DEFAULT,
    SHCNE_ASSOCCHANGED, SHCNE_UPDATEITEM, SHCNF_IDLIST, SHCNF_PATHW, SHChangeNotify,
    SHGetKnownFolderPath, ShellLink,
};
use windows::core::{GUID, HSTRING, Interface};

use super::rgba;
use crate::settings::AppIcon;

/// The icon built into the executable; shortcuts for it point back at the executable.
const BUILT_IN: AppIcon = AppIcon::Three;
const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];
const MAX_PATH: usize = 32 * 1024;

static RUNNING: Mutex<()> = Mutex::new(());

/// Points every shortcut to this executable at `icon`, in the background.
pub fn sync(icon: AppIcon) {
    std::thread::spawn(move || {
        let Ok(_guard) = RUNNING.lock() else {
            return;
        };
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        let _ = update(icon);
        if com {
            unsafe { CoUninitialize() };
        }
    });
}

fn update(icon: AppIcon) -> Option<()> {
    let exe = std::env::current_exe().ok()?;
    let target = std::fs::canonicalize(&exe).ok()?;
    let location = if icon == BUILT_IN {
        exe.clone()
    } else {
        icon_file(icon)?
    };
    let mut changed = false;
    for link in links() {
        if relink(&link, &target, &location).unwrap_or(false) {
            changed = true;
            let wide = HSTRING::from(link.as_os_str());
            unsafe {
                SHChangeNotify(
                    SHCNE_UPDATEITEM,
                    SHCNF_PATHW,
                    Some(wide.as_ptr().cast()),
                    None,
                )
            };
        }
    }
    if changed {
        // Pinned taskbar buttons only redraw from the shell's icon cache after this.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }
    Some(())
}

/// Each variant has its own file: the shell caches icons by path, so rewriting one file in place
/// would keep showing the old picture.
fn icon_file(icon: AppIcon) -> Option<PathBuf> {
    let name = match icon {
        AppIcon::One => "appicon-1.ico",
        AppIcon::Two => "appicon-2.ico",
        AppIcon::Three => "appicon-3.ico",
        AppIcon::Four => "appicon-4.ico",
    };
    let path = crate::storage::path(name).ok()?;
    let ico = encode(icon)?;
    if std::fs::read(&path).ok().as_deref() != Some(ico.as_slice()) {
        std::fs::create_dir_all(path.parent()?).ok()?;
        let tmp = path.with_extension("ico.tmp");
        std::fs::write(&tmp, &ico).ok()?;
        std::fs::rename(&tmp, &path).ok()?;
    }
    Some(path)
}

/// An .ico with PNG frames, which Windows reads since Vista.
fn encode(icon: AppIcon) -> Option<Vec<u8>> {
    let mut frames = Vec::new();
    for size in SIZES {
        let (pixels, width, height) = rgba(icon, size)?;
        let image = image::RgbaImage::from_raw(width, height, pixels)?;
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).ok()?;
        frames.push((size, png.into_inner()));
    }
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(frames.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * frames.len();
    for (size, png) in &frames {
        let side = if *size >= 256 { 0 } else { *size as u8 };
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += png.len();
    }
    for (_, png) in frames {
        out.extend_from_slice(&png);
    }
    Some(out)
}

fn known(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = raw.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(raw.0 as *const _));
        path
    }
}

/// Shortcuts the installer, the user or the taskbar may have made.
fn links() -> Vec<PathBuf> {
    let mut dirs: Vec<(PathBuf, bool)> = Vec::new();
    if let Some(programs) = known(&FOLDERID_Programs) {
        dirs.push((programs, true));
    }
    if let Some(desktop) = known(&FOLDERID_Desktop) {
        dirs.push((desktop, false));
    }
    if let Some(roaming) = known(&FOLDERID_RoamingAppData) {
        let pinned = roaming.join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned");
        dirs.push((pinned.join("TaskBar"), false));
        dirs.push((pinned.join("StartMenu"), false));
    }
    let mut found = Vec::new();
    for (dir, nested) in dirs {
        collect(&dir, nested, &mut found);
    }
    found
}

fn collect(dir: &Path, nested: bool, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() && nested {
            collect(&path, false, found);
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        {
            found.push(path);
        }
    }
}

/// Returns whether the shortcut was changed.
fn relink(link: &Path, target: &Path, icon: &Path) -> Option<bool> {
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = shell.cast().ok()?;
        let name = HSTRING::from(link.as_os_str());
        file.Load(&name, STGM_READ).ok()?;
        let mut buffer = vec![0u16; MAX_PATH];
        shell.GetPath(&mut buffer, std::ptr::null_mut(), 0).ok()?;
        let path = PathBuf::from(String::from_utf16_lossy(until_nul(&buffer)));
        if std::fs::canonicalize(&path).ok().as_deref() != Some(target) {
            return Some(false);
        }
        let mut current = vec![0u16; MAX_PATH];
        let mut index = 0;
        let _ = shell.GetIconLocation(&mut current, &mut index);
        let current = String::from_utf16_lossy(until_nul(&current));
        let wanted = icon.to_string_lossy();
        if index == 0 && current.eq_ignore_ascii_case(&wanted) {
            return Some(false);
        }
        shell
            .SetIconLocation(&HSTRING::from(icon.as_os_str()), 0)
            .ok()?;
        file.Save(&name, true).ok()?;
        Some(true)
    }
}

fn until_nul(buffer: &[u16]) -> &[u16] {
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    &buffer[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ico_lists_every_size_as_png() {
        let ico = encode(AppIcon::One).unwrap();
        assert_eq!(&ico[..4], &[0, 0, 1, 0]);
        assert_eq!(u16::from_le_bytes([ico[4], ico[5]]) as usize, SIZES.len());
        for (i, size) in SIZES.iter().enumerate() {
            let entry = &ico[6 + 16 * i..22 + 16 * i];
            let side = if *size >= 256 { 0 } else { *size as u8 };
            assert_eq!((entry[0], entry[1]), (side, side));
            let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
            let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
            assert_eq!(&ico[offset..offset + 8], b"\x89PNG\r\n\x1a\n");
            assert!(offset + len <= ico.len());
        }
    }

    #[test]
    fn only_shortcuts_to_this_app_get_the_icon() {
        let dir = tempfile::tempdir().unwrap();
        let exe = std::env::current_exe().unwrap();
        let target = std::fs::canonicalize(&exe).unwrap();
        let other = dir.path().join("other.exe");
        std::fs::write(&other, b"").unwrap();
        let ico = dir.path().join("icon.ico");
        std::fs::write(&ico, encode(AppIcon::Two).unwrap()).unwrap();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let make = |name: &str, to: &Path| {
                let shell: IShellLinkW =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                shell.SetPath(&HSTRING::from(to.as_os_str())).unwrap();
                let path = dir.path().join(name);
                let file: IPersistFile = shell.cast().unwrap();
                file.Save(&HSTRING::from(path.as_os_str()), true).unwrap();
                path
            };
            let ours = make("ours.lnk", &exe);
            let theirs = make("theirs.lnk", &other);
            assert_eq!(relink(&ours, &target, &ico), Some(true));
            assert_eq!(
                relink(&ours, &target, &ico),
                Some(false),
                "already up to date"
            );
            assert_eq!(relink(&theirs, &target, &ico), Some(false));
            let mut found = Vec::new();
            collect(dir.path(), false, &mut found);
            assert_eq!(found.len(), 2);
            let shell: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            let file: IPersistFile = shell.cast().unwrap();
            file.Load(&HSTRING::from(ours.as_os_str()), STGM_READ)
                .unwrap();
            let mut icon = vec![0u16; MAX_PATH];
            let mut index = -1;
            shell.GetIconLocation(&mut icon, &mut index).unwrap();
            assert_eq!(
                PathBuf::from(String::from_utf16_lossy(until_nul(&icon))),
                ico
            );
            assert_eq!(index, 0);
            CoUninitialize();
        }
    }
}
