use ovpn3_desktop::{
    lifecycle::{self, CloseDecision},
    service::{AppService, EventSink, LiveState},
    startup_notice::StartupNotice,
    MAIN_FLOOR_HEIGHT, MAIN_MIN_HEIGHT, MAIN_WIDTH,
};
use tauri::{Emitter, Manager};
struct WebviewPath(std::path::PathBuf);
#[derive(Default)]
pub struct LogSize(std::sync::Mutex<Option<(f64, f64)>>);
struct TauriEventSink(tauri::AppHandle);
impl EventSink for TauriEventSink {
    fn emit(&self, window: &str, event: &str, payload: serde_json::Value) {
        if event == "state_changed" {
            if let Ok(snapshot) = serde_json::from_value(payload.clone()) {
                crate::tray::update_tray(&self.0, &snapshot);
            }
        }
        if event == "theme_or_lang_changed" {
            for target in ["main", "logs"] {
                if self.0.get_webview_window(target).is_some() {
                    let _ = self.0.emit_to(target, event, payload.clone());
                }
            }
        } else {
            let _ = self.0.emit_to(window, event, payload);
        }
    }
}
pub fn open_logs(app: &tauri::AppHandle) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window("logs") {
        w.show()?;
        return w.set_focus();
    }
    let (mut width, mut height) = app
        .state::<LogSize>()
        .0
        .lock()
        .expect("Kích thước")
        .unwrap_or((900., 600.));
    let main = app.get_webview_window("main").expect("Cửa sổ chính");
    if let Some(m) = main.current_monitor()? {
        let size = m.size().to_logical::<f64>(m.scale_factor());
        width = width.min(size.width);
        height = height.min((size.height - 80.).max(1.));
    }
    tauri::WebviewWindowBuilder::new(app, "logs", tauri::WebviewUrl::App("logs.html".into()))
        .title("Nhật ký ovpn3-gui")
        .inner_size(width, height)
        .min_inner_size(640f64.min(width), 420f64.min(height))
        .data_directory(app.state::<WebviewPath>().0.clone())
        .build()?;
    Ok(())
}
pub fn run(options: ovpn3_desktop::Options, instance: Option<ovpn3_desktop::instance::Instance>) {
    let cache_root = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(dirs::cache_dir)
        .or_else(|| std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from))
        .unwrap_or_else(std::env::temp_dir);
    let path = options.webview_path(&cache_root.join("openvpn3-gui"));
    std::fs::create_dir_all(&path).expect("Thư mục WebView");
    let hidden = options.hidden;
    let service = match tauri::async_runtime::block_on(async {
        if let Some(source) = &options.fixture {
            return AppService::fixture(source, options.readonly)
                .map_err(|e| (StartupNotice::ConfigUnavailable, e));
        }
        let bus = ovpn3_dbus::client::OpenVpnBus::system()
            .await
            .map_err(|e| (StartupNotice::ServiceUnavailable, e.into()))?;
        AppService::live(
            LiveState {
                bus,
                config: ovpn3_desktop::config_store::ConfigStore::new(
                    options.data_root.as_deref(),
                    options.readonly,
                ),
                keyring: ovpn3_desktop::keyring::Keyring::new(
                    options.secret_backend.clone(),
                    options.readonly,
                ),
                coordinator: ovpn3_core::coordinator::Coordinator::new(ovpn3_core::model::Epoch {
                    bus: 0,
                    config_owner: None,
                    session_owner: None,
                }),
            },
            options.readonly,
        )
        .await
        .map_err(|e| (StartupNotice::ConfigUnavailable, e))
    }) {
        Ok(service) => service,
        Err((notice, e)) => {
            eprintln!("ovpn3-gui: khởi tạo service lỗi: {e:?}");
            tauri::async_runtime::block_on(notice.show(options.data_root.as_deref()));
            std::process::exit(1);
        }
    };
    tauri::Builder::default()
        .manage(options)
        .manage(service)
        .manage(LogSize::default())
        .manage(WebviewPath(path.clone()))
        .invoke_handler(tauri::generate_handler![
            crate::commands::get_snapshot,
            crate::commands::refresh_snapshot,
            crate::commands::get_telemetry_windows,
            crate::commands::connect_profile,
            crate::commands::disconnect_session,
            crate::commands::cancel_attempt,
            crate::commands::submit_auth,
            crate::commands::use_saved_credential,
            crate::commands::open_web_auth,
            crate::commands::retry_keyring_save,
            crate::commands::use_credentials_once,
            crate::commands::save_credentials,
            crate::commands::forget_credentials,
            crate::commands::preview_ovpn_file,
            crate::commands::import_profile,
            crate::commands::get_profile_sites,
            crate::commands::evaluate_sites,
            crate::commands::save_profile_sites,
            crate::commands::reconnect_profile,
            crate::commands::delete_profile,
            crate::commands::toggle_favorite,
            crate::commands::save_settings,
            crate::commands::set_autostart,
            crate::commands::open_external_https,
            crate::commands::set_list_browse_mode,
            crate::commands::get_logs,
            crate::commands::export_logs_text,
            crate::commands::clear_logs,
            crate::commands::confirm_quit_decision,
            crate::commands::window_set_visible_state,
            crate::commands::resize_main_height,
            crate::commands::open_log_window,
            crate::commands::pick_ovpn_file
        ])
        .on_window_event(|window, event| match (window.label(), event) {
            ("main", tauri::WindowEvent::CloseRequested { api, .. }) => {
                api.prevent_close();
                let app = window.app_handle().clone();
                let _ = app.emit_to("main", "clear_secret_inputs", serde_json::json!({}));
                let service = app.state::<AppService>().inner().clone();
                tauri::async_runtime::spawn(async move {
                    let snapshot = service.get_snapshot().await.ok();
                    let decision = lifecycle::close_decision(
                        snapshot
                            .as_ref()
                            .is_some_and(|s| s.settings.minimize_to_tray),
                        snapshot.as_ref().is_some_and(|s| s.tray_available),
                        false,
                    );
                    if let Some(w) = app.get_webview_window("main") {
                        match decision {
                            CloseDecision::HideToTray => {
                                let _ = w.hide();
                            }
                            _ => {
                                let _ = w.minimize();
                            }
                        }
                    }
                    let _ = service.set_main_visible(false).await;
                });
            }
            ("logs", tauri::WindowEvent::Resized(size)) => {
                let scale = window.scale_factor().unwrap_or(1.);
                let size = size.to_logical::<f64>(scale);
                *window.state::<LogSize>().0.lock().expect("Kích thước") =
                    Some((size.width, size.height));
            }
            _ => (),
        })
        .setup(move |app| {
            if let Some(instance) = instance {
                if let Some(listener) = instance.legacy.as_ref() {
                    let listener = listener.try_clone()?;
                    let legacy_app = app.handle().clone();
                    std::thread::spawn(move || loop {
                        if ovpn3_desktop::instance::Instance::accept_legacy_activation(&listener)
                            .is_ok()
                        {
                            if let Some(window) = legacy_app.get_webview_window("main") {
                                let _ = window.show();
                                let _ = window.set_focus();
                            }
                        }
                    });
                }
                let activation_app = app.handle().clone();
                std::thread::spawn(move || loop {
                    if instance.accept_activation().is_ok() {
                        if let Some(w) = activation_app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                });
            }
            let window = tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .title("ovpn3-gui")
            .inner_size(MAIN_WIDTH, 664.)
            .min_inner_size(MAIN_WIDTH, MAIN_FLOOR_HEIGHT)
            .maximizable(false)
            .resizable(true)
            .visible(!hidden)
            .data_directory(path.clone())
            .build()?;
            let monitor_height = window
                .current_monitor()?
                .map(|m| m.size().to_logical::<f64>(m.scale_factor()).height);
            let (min_height, max_height) = monitor_height
                .map(ovpn3_desktop::main_height_bounds)
                .unwrap_or((MAIN_MIN_HEIGHT, f64::MAX));
            window.set_size_constraints(tauri::WindowSizeConstraints {
                min_width: Some(tauri::LogicalUnit(MAIN_WIDTH).into()),
                max_width: Some(tauri::LogicalUnit(MAIN_WIDTH).into()),
                min_height: Some(tauri::LogicalUnit(min_height).into()),
                max_height: None,
            })?;
            if monitor_height.is_some() {
                window.set_size(tauri::LogicalSize::new(MAIN_WIDTH, 664f64.min(max_height)))?;
            }

            let service = app.state::<AppService>().inner().clone();
            let tray_built = crate::tray::build(app.handle()).is_ok();
            tauri::async_runtime::block_on(async {
                let is_fixture = {
                    let mut state = service.state.lock().await;
                    if let ovpn3_desktop::service::Backend::Fixture(f) = &mut state.backend {
                        f.snapshot.tray_available = tray_built;
                        true
                    } else {
                        false
                    }
                };
                if !is_fixture {
                    match zbus::Connection::session().await {
                        Ok(session_bus) => {
                            match ovpn3_dbus::system_watch::has_status_notifier_watcher(
                                &session_bus,
                            )
                            .await
                            {
                                Ok(available) => {
                                    service.set_tray_available(tray_built && available).await;
                                }
                                Err(e) => {
                                    eprintln!(
                                        "ovpn3-gui: StatusNotifierWatcher check failed: {e:?}"
                                    );
                                }
                            }
                            match ovpn3_dbus::portal::read_color_scheme(&session_bus).await {
                                Ok(scheme) => {
                                    service.set_system_theme(scheme).await;
                                }
                                Err(e) => {
                                    eprintln!("ovpn3-gui: portal color-scheme read failed: {e:?}");
                                }
                            }
                        }
                        Err(e) => {
                            eprintln!("ovpn3-gui: session D-Bus unavailable at startup: {e:?}");
                        }
                    }
                }
                service
                    .set_event_sink(std::sync::Arc::new(TauriEventSink(app.handle().clone())))
                    .await;
                if let Err(e) = service.refresh_live().await {
                    eprintln!("ovpn3-gui: startup refresh_live failed: {e:?}");
                }
                if let Err(e) = service.spawn_live_watchers().await {
                    eprintln!("ovpn3-gui: spawn_live_watchers failed: {e:?}");
                }
                let _ = service.set_main_visible(!hidden).await;
                if let Ok(snapshot) = service.get_snapshot().await {
                    crate::tray::update_tray(app.handle(), &snapshot);
                    if hidden && !snapshot.tray_available {
                        let _ = window.show();
                        let _ = window.minimize();
                    }
                }
            });
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if service.wait_for_sigterm().await.is_ok() {
                    handle.exit(0);
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Tauri");
}
