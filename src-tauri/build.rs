fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "page_report",
            "get_settings",
            "save_settings",
            "get_track",
            "titlebar_state",
            "settings_panel",
            "discord_preview",
            "app_info",
            "titlebar_action",
            "check_update",
            "install_update",
            "site_theme",
        ]),
    ))
    .expect("failed to run tauri-build");
}
