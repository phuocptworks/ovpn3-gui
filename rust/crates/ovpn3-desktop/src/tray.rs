use ovpn3_desktop::{dto::AppSnapshotDto, lifecycle::QuitOutcome, service::AppService};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    Manager,
};
pub struct TrayItems {
    status: MenuItem<tauri::Wry>,
    open: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
    slots: Vec<MenuItem<tauri::Wry>>,
    menu: Menu<tauri::Wry>,
    /// Số ô phiên đang nằm trong menu; chỉ đọc/ghi trên main thread.
    shown: std::sync::atomic::AtomicUsize,
    state: std::sync::Mutex<ovpn3_desktop::tray_state::TrayState>,
}
/// Vị trí ô phiên đầu tiên: sau mục Mở và dòng trạng thái.
const FIRST_SLOT: usize = 2;
pub fn build(app: &tauri::AppHandle) -> tauri::Result<()> {
    let menu = Menu::new(app)?;
    let open = MenuItem::with_id(app, "open", "Mở ovpn3-gui", true, None::<&str>)?;
    menu.append(&open)?;
    let status = MenuItem::with_id(app, "status", "ovpn3-gui", false, None::<&str>)?;
    menu.append(&status)?;
    let mut slots = Vec::new();
    for i in 0..5 {
        let slot = MenuItem::with_id(app, format!("session-{i}"), "—", false, None::<&str>)?;
        slots.push(slot);
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let quit = MenuItem::with_id(app, "quit", "Thoát", true, None::<&str>)?;
    menu.append(&quit)?;
    TrayIconBuilder::with_id("vpn")
        .icon(vpn_icon(false))
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
            "quit" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
                let app = app.clone();
                let service = app.state::<AppService>().inner().clone();
                tauri::async_runtime::spawn(async move {
                    if matches!(
                        service.request_quit(true).await,
                        QuitOutcome::Finished { .. }
                    ) {
                        app.exit(0);
                    }
                });
            }
            _ => (),
        })
        .build(app)?;
    app.manage(TrayItems {
        status,
        slots,
        open,
        quit,
        menu,
        shown: std::sync::atomic::AtomicUsize::new(0),
        state: std::sync::Mutex::default(),
    });
    Ok(())
}
/// Gom mọi thay đổi menu vào một lượt trên main thread để hai snapshot không xen nhau.
pub fn update_tray(app: &tauri::AppHandle, snapshot: &AppSnapshotDto) {
    let handle = app.clone();
    let snapshot = snapshot.clone();
    let _ = app.run_on_main_thread(move || apply_tray(&handle, &snapshot));
}
fn apply_tray(app: &tauri::AppHandle, snapshot: &AppSnapshotDto) {
    if let Some(items) = app.try_state::<TrayItems>() {
        let en = snapshot.settings.language == "en";
        let _ = set_menu_text(
            &items,
            &items.open,
            if en {
                "Open ovpn3-gui"
            } else {
                "Mở ovpn3-gui"
            },
        );
        let _ = set_menu_text(&items, &items.quit, if en { "Quit" } else { "Thoát" });
        if let Some(tray) = app.tray_by_id("vpn") {
            let connected = snapshot.sessions.iter().any(|s| s.phase == "connected");
            if items
                .state
                .lock()
                .expect("Tray state")
                .icon_changed(connected)
            {
                let _ = tray.set_icon(Some(vpn_icon(connected)));
            }
        }
        let _ = set_menu_text(
            &items,
            &items.status,
            session_count_label(snapshot.sessions.len(), en),
        );
        for (i, item) in items.slots.iter().enumerate() {
            let session = snapshot.sessions.get(i);
            let _ = set_menu_text(
                &items,
                item,
                session
                    .map(|s| {
                        format!(
                            "{}: {}",
                            s.config_name.as_deref().unwrap_or("VPN"),
                            phase_label(&s.phase, en)
                        )
                    })
                    .unwrap_or_else(|| "—".into()),
            );
        }
        let wanted = snapshot.sessions.len().min(items.slots.len());
        let shown = items.shown.load(std::sync::atomic::Ordering::Relaxed);
        let mut now = shown;
        while now < wanted
            && items
                .menu
                .insert(&items.slots[now], FIRST_SLOT + now)
                .is_ok()
        {
            now += 1;
        }
        while now > wanted && items.menu.remove(&items.slots[now - 1]).is_ok() {
            now -= 1;
        }
        items.shown.store(now, std::sync::atomic::Ordering::Relaxed);
    }
}
fn phase_label(phase: &str, en: bool) -> &str {
    match (phase, en) {
        ("connected", true) => "Connected",
        ("connected", false) => "Đã kết nối",
        ("reconnecting", true) => "Reconnecting",
        ("reconnecting", false) => "Đang kết nối lại",
        ("connecting" | "resuming", true) => "Connecting",
        ("connecting" | "resuming", false) => "Đang kết nối",
        ("waiting", true) => "Waiting for authentication",
        ("waiting", false) => "Chờ xác thực",
        ("ready", true) => "Ready",
        ("ready", false) => "Sẵn sàng",
        ("paused", true) => "Paused",
        ("paused", false) => "Tạm dừng",
        ("disconnecting", true) => "Disconnecting",
        ("disconnecting", false) => "Đang ngắt kết nối",
        ("done", true) => "Disconnected",
        ("done", false) => "Đã ngắt kết nối",
        ("auth_failed", true) => "Authentication rejected",
        ("auth_failed", false) => "Xác thực bị từ chối",
        (_, true) => "Unavailable",
        (_, false) => "Không khả dụng",
    }
}
fn vpn_icon(connected: bool) -> tauri::image::Image<'static> {
    let mut bytes = vec![0u8; 32 * 32 * 4];
    let tint = if connected {
        [0, 180, 145, 255]
    } else {
        [128, 143, 160, 255]
    };
    for y in 3i32..29 {
        for x in 4i32..28 {
            let dx = (x - 16).abs();
            let shield = if y < 8 {
                dx <= 12 && y >= 3 + dx / 4
            } else if y < 18 {
                dx <= 12
            } else {
                dx <= 28 - y
            };
            if shield {
                let i = (y as usize * 32 + x as usize) * 4;
                let check = ((9..=14).contains(&x) && y - x == 5)
                    || ((14..=23).contains(&x) && x + y == 33);
                bytes[i..i + 4].copy_from_slice(if check { &[255, 255, 255, 255] } else { &tint });
            }
        }
    }
    tauri::image::Image::new_owned(bytes, 32, 32)
}

fn set_menu_text(
    items: &TrayItems,
    item: &MenuItem<tauri::Wry>,
    value: impl AsRef<str>,
) -> tauri::Result<()> {
    let value = value.as_ref();
    if items
        .state
        .lock()
        .expect("Tray state")
        .text_changed(item.id().as_ref(), value)
    {
        item.set_text(value)?;
    }
    Ok(())
}

fn session_count_label(count: usize, en: bool) -> String {
    let label = match (en, count) {
        (true, 1) => "VPN session",
        (true, _) => "VPN sessions",
        (false, _) => "phiên VPN",
    };
    format!("{count} {label}")
}

#[cfg(test)]
mod tests {
    use super::session_count_label;

    #[test]
    fn session_counts_en() {
        assert_eq!(session_count_label(0, true), "0 VPN sessions");
        assert_eq!(session_count_label(1, true), "1 VPN session");
        assert_eq!(session_count_label(2, true), "2 VPN sessions");
    }

    #[test]
    fn session_counts_vi() {
        for count in [0, 1, 2] {
            assert_eq!(
                session_count_label(count, false),
                format!("{count} phiên VPN")
            );
        }
    }
}
