use ovpn3_desktop::{dto::*, service::AppService};
use tauri::Manager;
#[tauri::command]
pub async fn get_snapshot(
    service: tauri::State<'_, AppService>,
) -> Result<AppSnapshotDto, ApiError> {
    service.get_snapshot().await
}
#[tauri::command]
pub async fn refresh_snapshot(
    service: tauri::State<'_, AppService>,
) -> Result<AppSnapshotDto, ApiError> {
    service.refresh_snapshot().await
}
#[tauri::command]
pub async fn get_telemetry_windows(
    service: tauri::State<'_, AppService>,
) -> Result<TelemetryTickDto, ApiError> {
    service.get_telemetry_windows().await
}
#[tauri::command]
pub async fn connect_profile(
    service: tauri::State<'_, AppService>,
    config_path: String,
) -> Result<(), ApiError> {
    service.connect_profile(&config_path).await
}
#[tauri::command]
pub async fn disconnect_session(
    service: tauri::State<'_, AppService>,
    session_id: String,
) -> Result<(), ApiError> {
    service.disconnect_session(&session_id).await
}
#[tauri::command]
pub async fn cancel_attempt(
    service: tauri::State<'_, AppService>,
    config_path: String,
) -> Result<(), ApiError> {
    service.cancel_attempt(&config_path).await
}
#[tauri::command]
pub async fn submit_auth(
    service: tauri::State<'_, AppService>,
    session_id: String,
    round: u64,
    fields: std::collections::BTreeMap<String, String>,
    remember: bool,
) -> Result<(), ApiError> {
    service
        .submit_auth(&session_id, round, fields, remember)
        .await
}
#[tauri::command]
pub async fn retry_keyring_save(
    service: tauri::State<'_, AppService>,
    profile_name: String,
) -> Result<(), ApiError> {
    service.retry_keyring_save(&profile_name).await
}
#[tauri::command]
pub async fn use_credentials_once(
    service: tauri::State<'_, AppService>,
    profile_name: String,
) -> Result<(), ApiError> {
    service.use_credentials_once(&profile_name).await
}
#[tauri::command]
pub async fn save_credentials(
    service: tauri::State<'_, AppService>,
    config_path: String,
    username: String,
    password: Option<String>,
) -> Result<(), ApiError> {
    let password = password.map(ovpn3_core::auth::SecretString::new);
    service
        .save_credentials(&config_path, &username, password)
        .await
}
#[tauri::command]
pub async fn forget_credentials(
    service: tauri::State<'_, AppService>,
    profile_name: String,
) -> Result<(), ApiError> {
    service.forget_credentials(&profile_name).await
}
#[tauri::command]
pub async fn preview_ovpn_file(
    service: tauri::State<'_, AppService>,
    path: String,
) -> Result<OvpnPreviewDto, ApiError> {
    service.preview_ovpn_file(&path).await
}
#[tauri::command]
pub async fn import_profile(
    service: tauri::State<'_, AppService>,
    name: String,
    path: String,
    sites: Option<Vec<String>>,
) -> Result<String, ApiError> {
    service
        .import_profile_with_sites(&name, &path, sites.unwrap_or_default())
        .await
}
#[tauri::command]
pub async fn delete_profile(
    service: tauri::State<'_, AppService>,
    config_path: String,
) -> Result<(), ApiError> {
    service.delete_profile(&config_path).await
}
#[tauri::command]
pub async fn toggle_favorite(
    service: tauri::State<'_, AppService>,
    profile_name: String,
) -> Result<(), ApiError> {
    service.toggle_favorite(&profile_name).await
}
#[tauri::command]
pub async fn save_settings(
    service: tauri::State<'_, AppService>,
    settings: SettingsDto,
) -> Result<(), ApiError> {
    service.save_settings(settings).await
}
#[tauri::command]
pub async fn set_autostart(
    service: tauri::State<'_, AppService>,
    enabled: bool,
) -> Result<(), ApiError> {
    service.set_autostart(enabled).await
}
#[tauri::command]
pub async fn open_external_https(
    service: tauri::State<'_, AppService>,
    url: String,
) -> Result<(), ApiError> {
    service.open_external_https(&url).await
}
#[tauri::command]
pub async fn set_list_browse_mode(
    service: tauri::State<'_, AppService>,
    enabled: bool,
) -> Result<(), ApiError> {
    service.set_list_browse_mode(enabled).await
}
#[tauri::command]
pub async fn get_logs(
    service: tauri::State<'_, AppService>,
    session_id: Option<String>,
    redacted: bool,
) -> Result<LogsResponseDto, ApiError> {
    service.get_logs(session_id.as_deref(), redacted).await
}
#[tauri::command]
pub async fn export_logs_text(
    service: tauri::State<'_, AppService>,
    session_id: Option<String>,
    sequences: Vec<u64>,
    redacted: bool,
) -> Result<String, ApiError> {
    service
        .export_logs_text(session_id.as_deref(), sequences, redacted)
        .await
}
#[tauri::command]
pub async fn clear_logs(
    service: tauri::State<'_, AppService>,
    session_id: Option<String>,
) -> Result<(), ApiError> {
    service.clear_logs(session_id.as_deref()).await
}

#[tauri::command]
pub async fn confirm_quit_decision(
    app: tauri::AppHandle,
    service: tauri::State<'_, AppService>,
    confirmed: bool,
) -> Result<(), ApiError> {
    if confirmed {
        service.request_quit(false).await;
        app.exit(0);
    }
    Ok(())
}
#[tauri::command]
pub async fn window_set_visible_state(
    service: tauri::State<'_, AppService>,
    visible: bool,
) -> Result<(), ApiError> {
    service.set_main_visible(visible).await
}
#[tauri::command]
pub fn resize_main_height(app: tauri::AppHandle, height: f64) -> Result<(), ApiError> {
    if !height.is_finite() {
        return Err(ApiError::new(ErrorCode::InvalidInput));
    }
    let w = app
        .get_webview_window("main")
        .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?;
    let (min, max) = w
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.size().to_logical::<f64>(m.scale_factor()).height)
        .map(ovpn3_desktop::main_height_bounds)
        .unwrap_or((ovpn3_desktop::MAIN_MIN_HEIGHT, 1080.));
    w.set_size(tauri::LogicalSize::new(
        ovpn3_desktop::MAIN_WIDTH,
        height.clamp(min, max),
    ))
    .map_err(|_| ApiError::new(ErrorCode::Unavailable))
}
#[tauri::command]
pub fn open_log_window(app: tauri::AppHandle) -> Result<(), ApiError> {
    crate::shell::open_logs(&app).map_err(|_| ApiError::new(ErrorCode::Unavailable))
}
#[tauri::command]
pub async fn pick_ovpn_file() -> Result<Option<String>, ApiError> {
    let session_bus = zbus::Connection::session()
        .await
        .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
    ovpn3_dbus::portal::open_ovpn_file_chooser(&session_bus, "")
        .await
        .map_err(ApiError::from)?
        .map(|path| {
            path.into_os_string()
                .into_string()
                .map_err(|_| ApiError::new(ErrorCode::InvalidInput))
        })
        .transpose()
}

#[tauri::command]
pub async fn use_saved_credential(
    service: tauri::State<'_, AppService>,
    session_path: String,
    round: u64,
    remember: bool,
) -> Result<(), ApiError> {
    service
        .use_saved_credential(&session_path, round, remember)
        .await
}
#[tauri::command]
pub async fn open_web_auth(
    service: tauri::State<'_, AppService>,
    handle: String,
) -> Result<(), ApiError> {
    service.open_web_auth(&handle).await
}

#[tauri::command]
pub async fn get_profile_sites(
    service: tauri::State<'_, AppService>,
    config_path: String,
) -> Result<ovpn3_core::sites::SiteList, ApiError> {
    service.get_profile_sites(&config_path).await
}
#[tauri::command]
pub async fn evaluate_sites(
    service: tauri::State<'_, AppService>,
    managed: Vec<String>,
    fixed: Vec<String>,
    paste: String,
    merge: Option<String>,
    exclude: Option<String>,
) -> Result<ovpn3_core::sites::SiteList, ApiError> {
    service
        .evaluate_sites(managed, fixed, paste, merge, exclude)
        .await
}
#[tauri::command]
pub async fn save_profile_sites(
    service: tauri::State<'_, AppService>,
    config_path: String,
    sites: Vec<String>,
) -> Result<String, ApiError> {
    service.save_profile_sites(&config_path, sites).await
}
#[tauri::command]
pub async fn reconnect_profile(
    service: tauri::State<'_, AppService>,
    config_path: String,
) -> Result<(), ApiError> {
    service.reconnect_profile(&config_path).await
}
