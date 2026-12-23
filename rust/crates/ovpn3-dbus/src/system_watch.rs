use crate::{
    client::{get_name_owner, signal_stream},
    error::{DbusError, Result},
};
use futures_util::{Stream, StreamExt};
use zbus::{Connection, OwnedObjectPath, Proxy};
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemEvent {
    Wake,
    Lock,
}
pub async fn has_status_notifier_watcher(bus: &Connection) -> Result<bool> {
    Ok(get_name_owner(bus, WATCHER).await?.is_some())
}
pub async fn watch_status_notifier_watcher(
    bus: &Connection,
) -> Result<impl Stream<Item = Result<bool>> + use<>> {
    let stream = signal_stream(
        bus,
        "org.freedesktop.DBus",
        "org.freedesktop.DBus",
        "NameOwnerChanged",
        Some("/org/freedesktop/DBus"),
    )
    .await?;
    Ok(stream.filter_map(|msg| async move {
        match msg {
            Err(e) => Some(Err(e.into())),
            Ok(msg) => match msg.body().deserialize::<(String, String, String)>() {
                Ok((name, _, new)) if name == WATCHER => Some(Ok(!new.is_empty())),
                Ok(_) => None,
                Err(_) => Some(Err(DbusError::InvalidInput)),
            },
        }
    }))
}
pub async fn watch_sleep_events(
    bus: &Connection,
) -> Result<impl Stream<Item = Result<SystemEvent>> + use<>> {
    let sleep = signal_stream(
        bus,
        "org.freedesktop.login1",
        "org.freedesktop.login1.Manager",
        "PrepareForSleep",
        Some("/org/freedesktop/login1"),
    )
    .await?;
    Ok(sleep.filter_map(|msg| async move {
        match msg {
            Err(e) => Some(Err(e.into())),
            Ok(msg) => match msg.body().deserialize::<bool>() {
                Ok(false) => Some(Ok(SystemEvent::Wake)),
                Ok(true) => None,
                Err(_) => Some(Err(DbusError::InvalidInput)),
            },
        }
    }))
}
/// API tương thích; shell dùng hai watcher độc lập để cô lập lỗi khởi tạo.
pub async fn watch_login1_events(
    bus: &Connection,
) -> Result<impl Stream<Item = Result<SystemEvent>> + use<>> {
    let sleep = watch_sleep_events(bus).await?;
    let lock = watch_lock_events(bus).await?;
    Ok(futures_util::stream::select(
        Box::pin(sleep),
        Box::pin(lock),
    ))
}
pub async fn watch_lock_events(
    bus: &Connection,
) -> Result<impl Stream<Item = Result<SystemEvent>> + use<>> {
    let p = Proxy::new(
        bus,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await?;
    let id = std::env::var("XDG_SESSION_ID").unwrap_or_else(|_| "auto".into());
    let path: OwnedObjectPath = match p.call("GetSession", &(id,)).await {
        Ok(path) => path,
        Err(_) => p.call("GetSessionByPID", &(std::process::id(),)).await?,
    };
    let lock = signal_stream(
        bus,
        "org.freedesktop.login1",
        "org.freedesktop.login1.Session",
        "Lock",
        Some(path.as_str()),
    )
    .await?;
    let props = signal_stream(
        bus,
        "org.freedesktop.login1",
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
        Some(path.as_str()),
    )
    .await?;
    Ok(
        futures_util::stream::select(lock, props).filter_map(|msg| async move {
            match msg {
                Err(e) => Some(Err(e.into())),
                Ok(msg) => {
                    if msg.header().member().is_some_and(|m| m.as_str() == "Lock") {
                        return Some(Ok(SystemEvent::Lock));
                    }
                    match msg.body().deserialize::<(
                        String,
                        std::collections::HashMap<String, zbus::OwnedVariant>,
                        Vec<String>,
                    )>() {
                        Ok((interface, values, _))
                            if interface == "org.freedesktop.login1.Session" =>
                        {
                            values
                                .get("LockedHint")
                                .and_then(|v| bool::try_from(v).ok())
                                .filter(|v| *v)
                                .map(|_| Ok(SystemEvent::Lock))
                        }
                        Ok(_) => None,
                        Err(_) => Some(Err(DbusError::InvalidInput)),
                    }
                }
            }
        }),
    )
}
pub async fn watch_gnome_lock(
    bus: &Connection,
) -> Result<impl Stream<Item = Result<SystemEvent>> + use<>> {
    let stream = signal_stream(
        bus,
        "org.gnome.ScreenSaver",
        "org.gnome.ScreenSaver",
        "ActiveChanged",
        Some("/org/gnome/ScreenSaver"),
    )
    .await?;
    Ok(stream.filter_map(|msg| async move {
        match msg {
            Err(e) => Some(Err(e.into())),
            Ok(msg) => match msg.body().deserialize::<bool>() {
                Ok(true) => Some(Ok(SystemEvent::Lock)),
                Ok(false) => None,
                Err(_) => Some(Err(DbusError::InvalidInput)),
            },
        }
    }))
}
