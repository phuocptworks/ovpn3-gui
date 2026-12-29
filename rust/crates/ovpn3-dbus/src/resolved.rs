//! Chỉ đọc resolve1; không gọi phương thức sửa DNS hoặc domains.
use crate::{
    client::{limited, OpenVpnBus},
    error::Result,
};
impl OpenVpnBus {
    pub async fn link_has_dns(&self, ifindex: i32) -> Result<bool> {
        let manager = zbus::Proxy::new(
            self.connection(),
            "org.freedesktop.resolve1",
            "/org/freedesktop/resolve1",
            "org.freedesktop.resolve1.Manager",
        )
        .await?;
        let path: zbus::OwnedObjectPath = limited(
            std::time::Duration::from_secs(2),
            manager.call("GetLink", &(ifindex,)),
        )
        .await?;
        let link = zbus::Proxy::new(
            self.connection(),
            "org.freedesktop.resolve1",
            path,
            "org.freedesktop.resolve1.Link",
        )
        .await?;
        let servers: Vec<(i32, Vec<u8>)> =
            limited(std::time::Duration::from_secs(2), link.get_property("DNS")).await?;
        Ok(!servers.is_empty())
    }
}
