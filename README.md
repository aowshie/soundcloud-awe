<div align="center">
  <img src="assets/appicons/1.png" width="200" alt="SoundCloud ℮">
  <h1>SoundCloud ℮</h1>
  <p><b>A native SoundCloud desktop client for Windows and macOS, written in Rust with GPUI.</b></p>
</div>

## ⚡ Quick start

Download the latest installer from the [Releases](../../releases) page and run it.

## ✨ Features

- **Native interface** drawn on the GPU, with no browser engine behind it: home, feed, likes, playlists, tracks with timed comments on the waveform, profiles, search and notifications
- **Streaming playback** with queue, shuffle and repeat
- **Discord Rich Presence**: track, artist, artwork and progress, with editable lines and a live preview in settings
- **Streamer mode**: hides the window from screen sharing and recordings
- **Light or dark theme**, macOS-style or Windows window buttons, four app icons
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

On macOS, sign-in and captcha windows use the system WebKit, settings live in `~/Library/Application Support/dev.scawe.desktop`, and the session is kept in the Keychain. Taskbar thumbnail buttons are Windows-only.

To build the installer locally, install [NSIS](https://nsis.sourceforge.io) and run `release/release.ps1`. It signs the installer with the Tauri signer, so set `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` first.

For a public update, raise the version in `Cargo.toml`, push the tag `v<version>` and publish the draft the release workflow creates. The workflow builds, signs and attaches the installer and `latest.json`. Keep using the original signing key so existing installations can verify the update.

## 📖 Usage

- **Settings**: open the panel from the title bar. Press `Esc` to close it.
- **Updates**: when a new version is out, a circled down arrow with a yellow dot appears in the title bar. Click it to install. You can turn off the startup check or check manually in Settings.
- **Discord**: Discord must be running. The activity lines are set in Settings → Integrations.

## 🛠 Built With

- [GPUI](https://www.gpui.rs)
- [rodio](https://github.com/RustAudio/rodio) and [Symphonia](https://github.com/pdeljanov/Symphonia)
- [discord-rich-presence](https://github.com/vionya/discord-rich-presence)

## 🤝 Contributing

Issues and pull requests are welcome. Please keep changes small and focused, and check that `cargo clippy` and `cargo test` pass.

## 📜 License

[MIT](LICENSE). The crates in `gpui/` are under [Apache-2.0](gpui/LICENSE-APACHE).

SoundCloud ℮ is an unofficial client and is not affiliated with, endorsed by, or connected to SoundCloud.
