fn main() {
    if std::env::var_os("CARGO_FEATURE_DESKTOP").is_some() {
        tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
            tauri_build::AppManifest::new().commands(&[
                "get_snapshot",
                "refresh_snapshot",
                "get_telemetry_windows",
                "connect_profile",
                "disconnect_session",
                "cancel_attempt",
                "submit_auth",
                "use_saved_credential",
                "open_web_auth",
                "retry_keyring_save",
                "use_credentials_once",
                "save_credentials",
                "forget_credentials",
                "preview_ovpn_file",
                "import_profile",
                "delete_profile",
                "toggle_favorite",
                "save_settings",
                "set_autostart",
                "open_external_https",
                "set_list_browse_mode",
                "get_logs",
                "export_logs_text",
                "clear_logs",
                "confirm_quit_decision",
                "window_set_visible_state",
                "resize_main_height",
                "open_log_window",
                "pick_ovpn_file",
            ]),
        ))
        .expect("Tauri ACL");
    }
}
