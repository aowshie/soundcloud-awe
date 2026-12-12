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
    let path = std::env::temp_dir().join(format!("SoundCloud-{safe}-setup.exe"));
    std::fs::write(&path, bytes).map_err(|err| err.to_string())?;
    Ok(path)
}

pub fn run(path: &PathBuf) -> Result<(), String> {
    std::process::Command::new(path)
        .arg("/UPDATE")
        .spawn()
        .map(|_| ())
        .map_err(|err| err.to_string())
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
