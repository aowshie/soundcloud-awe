use std::path::PathBuf;

use base64::Engine;
use serde::Deserialize;

use crate::http;

const FEED: &str = "https://github.com/aowshie/soundcloud-awe/releases/latest/download/latest.json";
const PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDEyODIyOUI2QTZBMDZDMjcKUldRbmJLQ210aW1DRW1SanhHZmNkOWVsMXdxdTZOZGZoTlBQTmgwZm9vOTVOdFEyajhDMmpHRkQK";
const FEED_LIMIT: u64 = 64 * 1024;
const INSTALLER_LIMIT: u64 = 200 * 1024 * 1024;

#[cfg(target_os = "windows")]
const PLATFORM: &str = "windows-x86_64";
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const PLATFORM: &str = "darwin-aarch64";
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const PLATFORM: &str = "darwin-x86_64";

#[cfg(target_os = "windows")]
const INSTALLER: &str = "-setup.exe";
#[cfg(target_os = "macos")]
const INSTALLER: &str = ".dmg";

#[derive(Clone)]
pub struct Update {
    pub version: String,
    url: String,
    signature: String,
}

#[derive(Deserialize)]
struct Feed {
    version: String,
    platforms: std::collections::HashMap<String, Platform>,
}

#[derive(Deserialize)]
struct Platform {
    url: String,
    signature: String,
}

pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn parse(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.trim_start_matches('v').split(['.', '-']);
    Some((
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ))
}

fn trusted(url: &str) -> bool {
    url.starts_with("https://github.com/aowshie/soundcloud-awe/releases/download/")
        && url.len() < 512
}

pub fn check() -> Result<Option<Update>, String> {
    let (version, update) = latest()?;
    let newer = match (parse(&version), parse(current())) {
        (Some(remote), Some(local)) => remote > local,
        _ => false,
    };
    Ok(newer.then_some(update))
}

fn latest() -> Result<(String, Update), String> {
    let feed: Feed = http::agent()
        .get(FEED)
        .call()
        .map_err(|err| err.to_string())?
        .body_mut()
        .with_config()
        .limit(FEED_LIMIT)
        .read_json()
        .map_err(|err| err.to_string())?;
    let platform = feed
        .platforms
        .get(PLATFORM)
        .ok_or("No build for this platform")?;
    if !trusted(&platform.url) {
        return Err("Untrusted update source".into());
    }
    let update = Update {
        version: feed.version.chars().take(32).collect(),
        url: platform.url.clone(),
        signature: platform.signature.clone(),
    };
    Ok((feed.version, update))
}

fn decode(text: &str) -> Result<String, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .map_err(|err| err.to_string())?;
    String::from_utf8(bytes).map_err(|err| err.to_string())
}

pub fn download(update: &Update) -> Result<PathBuf, String> {
    let bytes = http::agent()
        .get(&update.url)
        .config()
        .timeout_global(Some(std::time::Duration::from_secs(900)))
        .build()
        .call()
        .map_err(|err| err.to_string())?
        .body_mut()
        .with_config()
        .limit(INSTALLER_LIMIT)
        .read_to_vec()
        .map_err(|err| err.to_string())?;
    let key =
        minisign_verify::PublicKey::decode(&decode(PUBKEY)?).map_err(|err| err.to_string())?;
    let signature = minisign_verify::Signature::decode(&decode(&update.signature)?)
        .map_err(|err| err.to_string())?;
    key.verify(&bytes, &signature, true)
        .map_err(|_| "Signature check failed".to_string())?;
    let signed = format!("version:{}", update.version);
    if !signature
        .trusted_comment()
        .split_whitespace()
        .any(|part| part == signed)
    {
        return Err("Signature does not cover this version".into());
    }
    let safe: String = update
        .version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    let path = std::env::temp_dir().join(format!("SoundCloud-{safe}{INSTALLER}"));
    std::fs::write(&path, bytes).map_err(|err| err.to_string())?;
    Ok(path)
}

/// Replaces the running app with the one in the verified disk image and relaunches it once this
/// process quits. When the app can't be replaced in place, for example when it runs from the
/// disk image or from a folder the user can't write to, it opens the disk image instead so the
/// app can be dragged over by hand.
#[cfg(target_os = "macos")]
pub fn run(path: &PathBuf) -> Result<(), String> {
    if let Some(app) = macos::bundle()
        && let Ok(old) = macos::install(path, &app)
    {
        // The new app has been copied out, so the disk image is no longer needed.
        let _ = std::fs::remove_file(path);
        return macos::relaunch(&app, &old);
    }
    std::process::Command::new("/usr/bin/open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|err| err.to_string())
}

#[cfg(target_os = "windows")]
pub fn run(path: &PathBuf) -> Result<(), String> {
    std::process::Command::new(path)
        .arg("/UPDATE")
        .spawn()
        .map(|_| ())
        .map_err(|err| err.to_string())
}

#[cfg(target_os = "macos")]
mod macos {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// The `.app` this process runs from, if any.
    pub fn bundle() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let app = exe.parent()?.parent()?.parent()?;
        (app.extension()? == "app").then(|| app.to_path_buf())
    }

    /// Copies the app out of the disk image next to the current one, then swaps the two, so a
    /// failure at any step leaves the current app in place. Returns where the old app went.
    pub fn install(dmg: &Path, app: &Path) -> Result<PathBuf, String> {
        let folder = app.parent().ok_or("The app has no folder")?;
        let staged = folder.join(".SoundCloud-update.app");
        let old = folder.join(".SoundCloud-old.app");
        let _ = std::fs::remove_dir_all(&staged);
        let _ = std::fs::remove_dir_all(&old);
        let mount = std::env::temp_dir().join(format!("SoundCloud-update-{}", std::process::id()));
        std::fs::create_dir_all(&mount).map_err(|err| err.to_string())?;
        quiet(
            Command::new("/usr/bin/hdiutil")
                .args([
                    "attach",
                    "-nobrowse",
                    "-readonly",
                    "-noautoopen",
                    "-mountpoint",
                ])
                .arg(&mount)
                .arg(dmg),
        )?;
        let copied = quiet(
            Command::new("/usr/bin/ditto")
                .arg(mount.join("SoundCloud.app"))
                .arg(&staged),
        );
        let _ = quiet(
            Command::new("/usr/bin/hdiutil")
                .args(["detach", "-quiet"])
                .arg(&mount),
        );
        let _ = std::fs::remove_dir(&mount);
        let swapped = copied
            .and_then(|()| std::fs::rename(app, &old).map_err(|err| err.to_string()))
            .and_then(|()| {
                std::fs::rename(&staged, app).map_err(|err| {
                    let _ = std::fs::rename(&old, app);
                    err.to_string()
                })
            });
        if swapped.is_err() {
            let _ = std::fs::remove_dir_all(&staged);
        }
        swapped.map(|()| old)
    }

    /// Waits for this process to quit, then removes the old app and opens the new one.
    pub fn relaunch(app: &Path, old: &Path) -> Result<(), String> {
        const SCRIPT: &str = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done; rm -rf "$3"; /usr/bin/open "$2""#;
        Command::new("/bin/sh")
            .args(["-c", SCRIPT, "sh", &std::process::id().to_string()])
            .arg(app)
            .arg(old)
            .spawn()
            .map(|_| ())
            .map_err(|err| err.to_string())
    }

    fn quiet(command: &mut Command) -> Result<(), String> {
        let output = command.output().map_err(|err| err.to_string())?;
        if output.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore]
    fn published_update_verifies() {
        let (version, update) = super::latest().unwrap();
        let path = super::download(&update).unwrap();
        assert!(super::parse(&version).is_some());
        assert!(std::fs::metadata(&path).unwrap().len() > 1024 * 1024);
        std::fs::remove_file(path).ok();
    }
}
