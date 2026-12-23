use futures_util::StreamExt;
use std::collections::HashMap;
type Error = Box<dyn std::error::Error + Send + Sync>;
pub async fn probe() -> Result<(), Error> {
    let mut failed = false;
    let sessions = async {
        let bus = zbus::Connection::system().await?;
        let proxy = zbus::Proxy::new(
            &bus,
            "net.openvpn.v3.sessions",
            "/net/openvpn/v3/sessions",
            "net.openvpn.v3.sessions",
        )
        .await?;
        let paths: Vec<zbus::OwnedObjectPath> = proxy.call("FetchAvailableSessions", &()).await?;
        Ok::<_, Error>(paths.len())
    }
    .await;
    match sessions {
        Ok(n) => println!("T-M0-DBUS-RO sessions={n}"),
        Err(e) => {
            failed = true;
            eprintln!("T-M0-DBUS-RO ERROR: {e}");
        }
    }
    let keyring = async {
        let bus = zbus::Connection::session().await?;
        let service = oo7::dbus::api::Service::new(&bus).await?;
        let (unlocked, locked) = service
            .search_items(&HashMap::from([("service", "openvpn3-gui")]))
            .await?;
        Ok::<_, Error>((unlocked.len(), locked.len()))
    }
    .await;
    match keyring {
        Ok((u, l)) => println!("T-M0-OO7-RO count={} unlocked={u} locked={l}", u + l),
        Err(e) => {
            failed = true;
            eprintln!("T-M0-OO7-RO ERROR: {e}");
        }
    }
    let watcher = async {
        let bus = zbus::Connection::session().await?;
        let proxy = zbus::fdo::DBusProxy::new(&bus).await?;
        Ok::<_, Error>(
            proxy
                .name_has_owner("org.kde.StatusNotifierWatcher".try_into()?)
                .await?,
        )
    }
    .await;
    match watcher {
        Ok(v) => println!("StatusNotifierWatcher owner={v}"),
        Err(e) => {
            failed = true;
            eprintln!("StatusNotifierWatcher ERROR: {e}");
        }
    }
    if failed {
        Err("PROBE_INCOMPLETE".into())
    } else {
        Ok(())
    }
}
pub async fn portal() -> Result<u32, Error> {
    let bus = zbus::Connection::session().await?;
    let token = format!("ovpn3_{}", uuid::Uuid::new_v4().simple());
    let sender = bus
        .unique_name()
        .ok_or("Không có bus name")?
        .as_str()
        .trim_start_matches(':')
        .replace('.', "_");
    let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
    let request = zbus::Proxy::new(
        &bus,
        "org.freedesktop.portal.Desktop",
        path.as_str(),
        "org.freedesktop.portal.Request",
    )
    .await?;
    let mut responses = request.receive_signal("Response").await?;
    let chooser = zbus::Proxy::new(
        &bus,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
    )
    .await?;
    let mut options: HashMap<&str, zbus::Variant<'_>> = HashMap::new();
    options.insert("handle_token", token.as_str().into());
    options.insert(
        "filters",
        zbus::Variant::new(vec![("OpenVPN", vec![(0u32, "*.ovpn"), (0u32, "*.conf")])]),
    );
    let actual: zbus::OwnedObjectPath = chooser
        .call("OpenFile", &("", "Chọn rồi hủy tệp OpenVPN", options))
        .await?;
    if actual.as_str() != path {
        return Err("Portal trả request path khác".into());
    }
    let message = responses.next().await.ok_or("Thiếu Response")?;
    let (code, _): (u32, HashMap<String, zbus::OwnedVariant>) = message.body().deserialize()?;
    Ok(code)
}
