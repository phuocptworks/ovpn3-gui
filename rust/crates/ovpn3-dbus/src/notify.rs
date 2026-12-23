//! Thông báo desktop qua `org.freedesktop.Notifications`, dùng khi app chưa có cửa sổ.
use crate::error::Result;
use std::collections::HashMap;
use zbus::{Connection, Proxy, Variant as Value};

/// Gửi thông báo mức critical để GNOME giữ lại tới khi người dùng đóng.
pub async fn notify_critical(bus: &Connection, summary: &str, body: &str) -> Result<u32> {
    let p = Proxy::new(
        bus,
        "org.freedesktop.Notifications",
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
    )
    .await?;
    let hints: HashMap<&str, Value<'_>> = HashMap::from([
        ("urgency", Value::from(2u8)),
        ("desktop-entry", Value::from("openvpn3-gui")),
    ]);
    Ok(p.call(
        "Notify",
        &(
            "ovpn3-gui",
            0u32,
            "openvpn3-gui",
            summary,
            body,
            Vec::<&str>::new(),
            hints,
            0i32,
        ),
    )
    .await?)
}
