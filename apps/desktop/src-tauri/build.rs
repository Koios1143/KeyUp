/// Listing every command makes Tauri generate an `allow-…` permission for each one; a page that was
/// not granted them cannot call them.
const COMMANDS: &[&str] = &[
    "desktop_state",
    "desktop_set",
    "open_stage",
    "close_stage",
    "show_join",
    "show_options",
    "route_changed",
    "set_fullscreen",
    "toggle_fullscreen",
    "restart_app",
    "pick_folder",
    "pick_files",
    "open_folder",
    "choose_data_dir",
    "import_failed",
    "open_firewall_settings",
    "no_decoder",
    "update_state",
    "update_check",
    "update_install",
    "update_page",
    "boot_state",
    "retry_start",
    "join_info",
    "open_settings",
];
fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("tauri build script");
}
