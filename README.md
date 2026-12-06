<div align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="200" alt="SoundCloud ℮">
  <h1>SoundCloud ℮</h1>
  <p><b>A lightweight SoundCloud desktop client for Windows, built with Rust and Tauri.</b></p>
</div>

## ⚡ Quick start

Download the latest installer from the [Releases](../../releases) page and run it.

WebView2 is required. It ships with Windows 11; on Windows 10 the installer downloads it if it is missing.

## ✨ Features

- **The real soundcloud.com** in a native window, with no Electron and a small memory footprint
- **Discord Rich Presence**: shows the track and artist with artwork and a progress bar, with editable lines and a live preview in settings
- **Streamer mode**: hides the window from screen sharing and recordings (Discord, OBS, Zoom and others); toggle it in settings or from the tray
- **Ad blocking**: one switch, blocks ads and trackers at the network level
- **Custom title bar** in a Safari-like layout: macOS-style or classic Windows window buttons, back and forward buttons, the current track, and a small equalizer driven by the track's waveform
- **Light, dark or automatic theme**, switched from settings without a reload; the title bar and settings follow the site
- **Tray**: minimize to tray on close, start minimized, show or hide the window with a click
- **Automatic updates**: signed releases
- **English and Russian** interface
- Near-zero CPU and GPU use while idle

## 🖼 Preview

![Light theme with macOS-style window buttons](docs/light.png)

![Dark theme with Windows window buttons](docs/dark.png)

## ⚙ Building

You need:

- [Rust](https://rustup.rs) (stable)
- [Node.js](https://nodejs.org) 22+ and [pnpm](https://pnpm.io)
- The Tauri [prerequisites for Windows](https://tauri.app/start/prerequisites/)

```sh
git clone https://github.com/aowshie/soundcloud-awe.git
cd soundcloud-awe
pnpm install
```

Run in development mode:

```sh
pnpm tauri dev
```

Stop any running dev instance, then preview the update button in the Windows title bar without starting an installation:

```sh
pnpm preview:update
```

Build the installer:

```sh
pnpm tauri build
```

The installer is written to `src-tauri/target/release/bundle/nsis/`.

Release builds also produce updater artifacts, which have to be signed. Set `TAURI_SIGNING_PRIVATE_KEY` (and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, if the key has one) before building, or set `bundle.createUpdaterArtifacts` to `false` in `src-tauri/tauri.conf.json` for a local build. See the [Tauri updater guide](https://tauri.app/plugin/updater/) for generating your own key.

For a public update, tag the new version as `v<version>` and publish the draft as the latest stable GitHub release. The release workflow attaches `latest.json` and the signed NSIS installer. Keep using the original updater signing key so existing installations can verify the update.

## 📖 Usage

- **Settings**: open the settings panel from the title bar. Press `Esc` to close it.
- **Updates**: click the circled down arrow next to Settings to install an available update. You can turn off the startup check or check manually in Settings.
- **Tray**: left-click to show or hide the window; right-click for Settings, Streamer mode and Quit.
- **Discord**: Discord must be running. The first and second lines accept `{title}`, `{artist}`, `{album}`, `{genre}`, `{duration}`, `{position}`, `{likes}`, `{plays}`, `{reposts}`, `{comments}` and `{status}`.

## 🔒 Security

The SoundCloud page runs in an isolated webview that can call exactly one command, which sends a small, validated report about the current track. It has no access to the file system, the shell or any other plugin, and nothing it sends is ever rendered as HTML.

## 🛠 Built With

- [Tauri 2](https://tauri.app)
- [Svelte 5](https://svelte.dev) and [Vite](https://vite.dev)
- [adblock-rust](https://github.com/brave/adblock-rust)
- [discord-rich-presence](https://github.com/vionya/discord-rich-presence)

## 🤝 Contributing

Issues and pull requests are welcome. Please keep changes small and focused, and check that `cargo clippy` and `cargo test` pass in `src-tauri`.

## Credits

The app icon and the Discord application used for Rich Presence come from [soundcloud-rpc](https://github.com/richardhbtz/soundcloud-rpc) by Richard Habitzreuter (MIT).

## 📜 License

[MIT](LICENSE)

SoundCloud ℮ is an unofficial client and is not affiliated with, endorsed by, or connected to SoundCloud.
