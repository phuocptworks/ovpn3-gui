//! Báo cho người dùng khi app phải dừng trước lúc có cửa sổ, thay vì chỉ ghi stderr.
use std::{path::Path, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupNotice {
    /// Bản Python 1.x còn chạy và giữ socket kích hoạt.
    LegacyRunning,
    /// Không mở được bus hệ thống hoặc dịch vụ OpenVPN 3.
    ServiceUnavailable,
    /// Không đọc hoặc không ghi được tệp config.json của ứng dụng.
    ConfigUnavailable,
}

impl StartupNotice {
    pub fn text(self, english: bool) -> (&'static str, &'static str) {
        match (self, english) {
            (Self::LegacyRunning, false) => (
                "Bản ovpn3-gui cũ vẫn đang chạy",
                "Cửa sổ vừa hiện là bản cũ. Hãy chọn Thoát trong bản cũ rồi mở lại ovpn3-gui để dùng bản mới. Lưu ý: Thoát bản cũ sẽ ngắt VPN do chính nó kết nối.",
            ),
            (Self::LegacyRunning, true) => (
                "The old ovpn3-gui is still running",
                "The window that just opened is the old version. Quit it, then open ovpn3-gui again to use the new one. Note: quitting the old version disconnects the VPN it started.",
            ),
            (Self::ServiceUnavailable, false) => (
                "Không kết nối được OpenVPN 3",
                "ovpn3-gui không mở được dịch vụ OpenVPN 3 trên máy này. Kiểm tra gói openvpn3-client rồi mở lại ứng dụng.",
            ),
            (Self::ServiceUnavailable, true) => (
                "Cannot reach OpenVPN 3",
                "ovpn3-gui could not open the OpenVPN 3 service on this computer. Check the openvpn3-client package, then open the app again.",
            ),
            (Self::ConfigUnavailable, false) => (
                "Không đọc được cấu hình ovpn3-gui",
                "ovpn3-gui không đọc hoặc ghi được tệp config.json. Hãy kiểm tra quyền truy cập tệp cấu hình rồi mở lại ứng dụng.",
            ),
            (Self::ConfigUnavailable, true) => (
                "Cannot read the ovpn3-gui settings",
                "ovpn3-gui could not read or write config.json. Check the permissions on the configuration file, then open the app again.",
            ),
        }
    }

    /// Ghi stderr và gửi thông báo desktop; không bao giờ chờ quá 3 giây.
    pub async fn show(self, root: Option<&Path>) {
        let english = crate::config_store::ConfigStore::new(root, true)
            .load()
            .is_ok_and(|c| c.settings.language == "en");
        let (title, body) = self.text(english);
        eprintln!("ovpn3-gui: {title}. {body}");
        let sent = tokio::time::timeout(Duration::from_secs(3), async {
            let bus = zbus::Connection::session().await.ok()?;
            ovpn3_dbus::notify::notify_critical(&bus, title, body)
                .await
                .ok()
        })
        .await;
        if !matches!(sent, Ok(Some(_))) {
            eprintln!("ovpn3-gui: không gửi được thông báo desktop");
        }
    }
}
