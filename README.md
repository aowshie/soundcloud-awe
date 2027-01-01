<div align="center">
  <img src="assets/appicons/1.png" width="200" alt="SoundCloud ℮">
  <h1>SoundCloud ℮</h1>
  <p><b>A native SoundCloud desktop client for Windows and macOS, written in Rust with GPUI.</b></p>
</div>

## ⚡ Quick start

Download the latest release from the [Releases](../../releases) page.

- **Windows**: run the installer.
- **macOS**: open the `.dmg` and drag SoundCloud into Applications. The app isn't notarized, so macOS blocks the first launch: open System Settings → Privacy & Security and choose **Open Anyway**. If that option doesn't appear, run `xattr -dr com.apple.quarantine /Applications/SoundCloud.app` once.

## ✨ Features

- **Native interface** drawn on the GPU, with no browser engine behind it: home, feed, likes, playlists, tracks with timed comments on the waveform, profiles, search with suggestions and notifications
- **Streaming playback** with queue, shuffle and repeat, volume boost up to 250% and a bass boost
- **Lyrics** in a full-window view: synced lines follow the song and fill word by word where real word timings exist, click a line to jump to it. Lyrics come from [LRCLIB](https://lrclib.net), Kugou and NetEase, and SoundCloud-style titles (`#`, `+`, `x`, `feat.`) are matched
- **Equalizer**: eight bands on a live response curve, presets after Apple Music's, and a few silly ones (radio, telephone, 8-bit and more)
- **Discord Rich Presence**: track, artist, artwork and progress, with editable lines and a live preview in settings. Optionally shows the line being sung in the member list
- **Playlists**: covers from the first track, as on SoundCloud, a lock on private ones, and an editor to reorder tracks by dragging, change the cover and check that a new link is free
- **Covers and text**: click a cover to see it larger, right-click to copy or save it at full size. Titles, descriptions, comments and names can be selected and copied
- **Streamer mode**: hides the window from screen capture on Windows. On macOS it hides track details in Now Playing and clears Discord activity. Exclude the window in your capture software before sharing.
- **Light or dark theme**, macOS-style or Windows window buttons, four app icons
- **Media keys** for play, pause, next and previous. See the track, cover and progress in macOS Now Playing or the Windows volume flyout and lock screen
- **Tray**: close to tray and start minimized
- **Automatic updates**: signed releases, announced by the update button in the title bar
- **English and Russian** interface

## ⚙ Building

You need [Rust](https://rustup.rs) (stable) and, on Windows, the MSVC build tools. On macOS the Xcode Command Line Tools are enough (`xcode-select --install`).

```sh
git clone https://github.com/aowshie/soundcloud-awe.git
cd soundcloud-awe
cargo run --release
```

`gpui/` holds the GPUI crates from [Zed](https://github.com/zed-industries/zed) with a few rendering changes, under their Apache-2.0 license.

On macOS, sign-in and captcha windows use the system WebKit, settings live in `~/Library/Application Support/dev.scawe.desktop`, and the session is kept in the Keychain. Updates download the new disk image, check its signature, replace the app and relaunch it. Taskbar thumbnail buttons are Windows-only.

On Windows, the app protects your SoundCloud session with per-user Windows DPAPI in `%LOCALAPPDATA%\dev.scawe.desktop\session.dat`. Existing Credential Manager sessions migrate automatically after a verified local write. New sign-ins are saved after SoundCloud confirms the account.

The app keeps a local snapshot of your profile, feed and library for startup and connection outages. Windows protects this file with DPAPI. On macOS it is a private file in `~/Library/Caches/dev.scawe.desktop`. The snapshot contains metadata, including listening history, but no session token or audio. Sign out to remove the session and snapshot.

To build the Windows installer locally, install [NSIS](https://nsis.sourceforge.io) and run `release/release.ps1`. It signs the installer with the Tauri signer, so set `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` first.

To build `SoundCloud.app` and a disk image on macOS, run `release/macos.sh`, or `release/macos.sh --universal` for one app that runs on Apple silicon and Intel. Both land in `release/out`. The app is signed ad hoc; set `MACOS_SIGNING_IDENTITY` to a Developer ID identity to sign it for sharing.

For a public update, raise the version in `Cargo.toml`, push the tag `v<version>` and publish the draft the release workflow creates. The workflow builds, signs and attaches the installer and `latest.json`, then attaches a universal macOS disk image, signed with the same key, and adds it to `latest.json`. Keep using the original signing key so existing installations can verify the update.

## 📖 Usage

- **Settings**: open the panel from the title bar. Press `Esc` to close it.
- **Trackpad on macOS**: swipe right with two fingers to go back, left to go forward, pinch to zoom. The swipe follows "Swipe between pages" in the system trackpad settings.
- **Dock**: hide the buttons you don't need in Settings → Dock.
- **Updates**: when a new version is out, a circled down arrow with a yellow dot appears in the title bar. Click it to install. You can turn off the startup check or check manually in Settings.
- **Lyrics**: the speech-bubble button in the player opens them. Scroll to look around; following resumes after a few seconds.
- **Equalizer**: the sliders button in the player. Drag a band, or double-click it to reset it.
- **Discord**: Discord must be running. The activity lines are set in Settings → Discord. Discord accepts about one update every 4 seconds, so with lyrics in the status, quick lines are skipped.

Lyrics are looked up only while the lyrics view is open, or for every track while lyrics in the Discord status are on. The lookup sends the track's title, artist and length to LRCLIB, Kugou and NetEase. Kugou's song search runs over plain HTTP when its encrypted search finds nothing.

## 🛠 Built With

- [GPUI](https://www.gpui.rs)
- [rodio](https://github.com/RustAudio/rodio) and [Symphonia](https://github.com/pdeljanov/Symphonia)
- [discord-rich-presence](https://github.com/vionya/discord-rich-presence)
- Lyrics from [LRCLIB](https://lrclib.net), Kugou and NetEase

## 🇷🇺 Zapret

If SoundCloud is blocked by your ISP, add the following domains to lists/list-general-user.txt in zapret-discord-youtube, one per line:

- soundcloud.com
- soundcloud.cloud
- sndcdn.com
- captcha-delivery.com
- datadome.co
- lrclib.net
- music.163.com
- kugou.com
- github.com
- githubusercontent.com

## 🤝 Contributing

Issues and pull requests are welcome. Please keep changes small and focused, and check that `cargo clippy` and `cargo test` pass.

## 📜 License

[MIT](LICENSE). The crates in `gpui/` are under [Apache-2.0](gpui/LICENSE-APACHE).

SoundCloud ℮ is an unofficial client and is not affiliated with, endorsed by, or connected to SoundCloud.
