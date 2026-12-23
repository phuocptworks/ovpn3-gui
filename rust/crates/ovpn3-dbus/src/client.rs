use crate::error::{cold_start, DbusError, Result};
use futures_util::StreamExt;
use ovpn3_core::model::Epoch;
use serde::{de::DeserializeOwned, Serialize};
use std::{future::Future, sync::Arc, time::Duration};
use tokio::sync::RwLock;
use zbus::{zvariant::DynamicType, Connection, MatchRule, MessageStream, Proxy};
pub const CONFIG: &str = "net.openvpn.v3.configuration";
pub const CONFIG_PATH: &str = "/net/openvpn/v3/configuration";
pub const SESSIONS: &str = "net.openvpn.v3.sessions";
pub const SESSION_PATH: &str = "/net/openvpn/v3/sessions";
#[derive(Clone)]
pub struct OpenVpnBus {
    connection: Connection,
}
impl OpenVpnBus {
    pub async fn system() -> Result<Self> {
        Ok(Self::from_connection(Connection::system().await?))
    }
    pub fn from_connection(connection: Connection) -> Self {
        Self { connection }
    }
    pub fn connection(&self) -> &Connection {
        &self.connection
    }
    pub(crate) async fn proxy<'a>(&self, service: &'a str, path: &'a str) -> Result<Proxy<'a>> {
        Ok(zbus::proxy::Builder::new(&self.connection)
            .destination(service)
            .path(path)
            .interface(service)
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await?)
    }
    pub async fn get_name_owner(&self, name: &str) -> Result<Option<String>> {
        get_name_owner(&self.connection, name).await
    }
    /// Đăng ký trước khi đọc owner để không mất sự kiện trong lúc khởi tạo.
    pub async fn watch_epochs(&self, bus: u64) -> Result<EpochWatch> {
        let mut stream = signal_stream(
            &self.connection,
            "org.freedesktop.DBus",
            "org.freedesktop.DBus",
            "NameOwnerChanged",
            Some("/org/freedesktop/DBus"),
        )
        .await?;
        let state = Arc::new(RwLock::new(Epoch {
            bus,
            config_owner: self.get_name_owner(CONFIG).await?,
            session_owner: self.get_name_owner(SESSIONS).await?,
        }));
        let output = state.clone();
        let task = tokio::spawn(async move {
            while let Some(Ok(msg)) = stream.next().await {
                if let Ok((name, _, new)) = msg.body().deserialize::<(String, String, String)>() {
                    let mut epoch = output.write().await;
                    let owner = (!new.is_empty()).then_some(new);
                    match name.as_str() {
                        CONFIG => epoch.config_owner = owner,
                        SESSIONS => epoch.session_owner = owner,
                        _ => {}
                    }
                }
            }
            // Stream lỗi hoặc đóng: mọi snapshot của connection này đều chưa xác minh.
            let mut epoch = output.write().await;
            epoch.config_owner = None;
            epoch.session_owner = None;
        });
        Ok(EpochWatch { state, task })
    }
}
pub struct EpochWatch {
    pub state: Arc<RwLock<Epoch>>,
    task: tokio::task::JoinHandle<()>,
}
impl EpochWatch {
    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }
}
impl Drop for EpochWatch {
    fn drop(&mut self) {
        self.task.abort();
    }
}
pub async fn get_name_owner(connection: &Connection, name: &str) -> Result<Option<String>> {
    let p = Proxy::new(
        connection,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )
    .await?;
    match tokio::time::timeout(COMMAND_LIMIT, p.call("GetNameOwner", &(name,)))
        .await
        .map_err(|_| DbusError::Unavailable)?
    {
        Ok(owner) => Ok(Some(owner)),
        Err(zbus::Error::MethodError(n, _, _))
            if n.as_str() == "org.freedesktop.DBus.Error.NameHasNoOwner" =>
        {
            Ok(None)
        }
        Err(zbus::Error::FDO(e)) if matches!(*e, zbus::fdo::Error::NameHasNoOwner(_)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}
/// Lời gọi đầu có thể phải chờ D-Bus khởi động dịch vụ, nên rộng hơn hẳn giới hạn đọc phiên.
const ACTIVATION_LIMIT: Duration = Duration::from_secs(10);
const SESSION_READ_LIMIT: Duration = Duration::from_secs(2);
/// Lệnh đổi trạng thái phiên: hết giờ nghĩa là chưa rõ kết quả, không gửi lại.
pub(crate) const COMMAND_LIMIT: Duration = Duration::from_secs(10);
/// Gửi ô đăng nhập có hạn ngắn; hết giờ thì chỉ đọc lại ô chờ để biết kết quả.
pub(crate) const PROVIDE_LIMIT: Duration = Duration::from_secs(2);
pub(crate) async fn limited<T>(
    limit: Duration,
    operation: impl Future<Output = zbus::Result<T>>,
) -> Result<T> {
    tokio::time::timeout(limit, operation)
        .await
        .map_err(|_| DbusError::Unavailable)?
        .map_err(Into::into)
}
/// Đường dẫn gốc luôn có khi dịch vụ đã sẵn sàng, nên "không có" ở đây là dịch vụ chưa sẵn sàng.
pub(crate) fn root_error(error: DbusError) -> DbusError {
    if error == DbusError::NotFound {
        DbusError::Unavailable
    } else {
        error
    }
}
pub(crate) async fn discovery<T, F, Fut>(mut operation: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = zbus::Result<T>>,
{
    for attempt in 0..5 {
        match tokio::time::timeout(ACTIVATION_LIMIT, operation()).await {
            Ok(Ok(value)) => return Ok(value),
            Ok(Err(e)) if attempt < 4 && cold_start(&e) => {
                tokio::time::sleep(Duration::from_millis(100 + attempt * 50)).await
            }
            Ok(Err(e)) => return Err(e.into()),
            Err(_) => return Err(DbusError::Unavailable),
        }
    }
    Err(DbusError::Unavailable)
}
pub(crate) async fn read_property<T>(proxy: &Proxy<'_>, name: &str) -> Result<T>
where
    T: DeserializeOwned + zbus::zvariant::Type,
{
    limited(SESSION_READ_LIMIT, proxy.get_property(name)).await
}
pub(crate) async fn read_call<B, R>(proxy: &Proxy<'_>, method: &str, body: &B) -> Result<R>
where
    B: Serialize + DynamicType,
    R: DeserializeOwned + zbus::zvariant::Type,
{
    // Phiên không sống qua lần khởi động lại dịch vụ, nên object phiên vắng mặt là đã mất: không thử lại.
    let path = proxy.path().as_str();
    if path != SESSION_PATH && path.starts_with(SESSION_PATH) {
        return limited(SESSION_READ_LIMIT, proxy.call(method, body)).await;
    }
    discovery(|| proxy.call(method, body)).await.map_err(|e| {
        if matches!(path, CONFIG_PATH | SESSION_PATH) {
            root_error(e)
        } else {
            e
        }
    })
}
pub async fn signal_stream(
    connection: &Connection,
    sender: &str,
    interface: &str,
    member: &str,
    path: Option<&str>,
) -> Result<MessageStream> {
    let mut rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(sender)
        .interface(interface)
        .member(member);
    if let Some(path) = path {
        rule = rule.path(path);
    }
    Ok(
        MessageStream::for_match_rule(rule.build()?, connection, std::num::NonZeroUsize::new(64))
            .await?,
    )
}
pub(crate) fn verify_path<'a>(path: &'a str, prefix: &str) -> Result<zbus::ObjectPath<'a>> {
    if !path.starts_with(&format!("{prefix}/")) || path.len() <= prefix.len() + 1 {
        return Err(DbusError::InvalidInput);
    }
    zbus::ObjectPath::try_from(path).map_err(|_| DbusError::InvalidInput)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn discovery_retries_cold_fdo_but_never_denied_or_ambiguous() {
        use std::cell::Cell;
        let calls = Cell::new(0);
        let result = discovery(|| {
            calls.set(calls.get() + 1);
            let response = if calls.get() < 3 {
                Err(zbus::fdo::Error::UnknownMethod("sensitive detail".into()).into())
            } else {
                Ok(42)
            };
            std::future::ready(response)
        })
        .await;
        assert_eq!(result, Ok(42));
        assert_eq!(calls.get(), 3);
        for error in [
            zbus::fdo::Error::AccessDenied("secret".into()),
            zbus::fdo::Error::NoReply("secret".into()),
        ] {
            let calls = Cell::new(0);
            let result: Result<()> = discovery(|| {
                calls.set(calls.get() + 1);
                std::future::ready(Err(error.clone().into()))
            })
            .await;
            assert!(result.is_err());
            assert_eq!(calls.get(), 1);
        }
    }
    #[tokio::test]
    async fn discovery_waits_for_slow_service_activation() {
        let result = discovery(|| async {
            tokio::time::sleep(Duration::from_millis(3500)).await;
            Ok(42)
        })
        .await;
        assert_eq!(result, Ok(42));
    }
    #[test]
    fn fdo_mapping_is_sanitized() {
        for (raw, expected) in [
            (
                zbus::fdo::Error::AccessDenied("secret".into()),
                DbusError::Denied,
            ),
            (
                zbus::fdo::Error::UnknownObject("secret".into()),
                DbusError::NotFound,
            ),
            (
                zbus::fdo::Error::ServiceUnknown("secret".into()),
                DbusError::Unavailable,
            ),
        ] {
            let error = DbusError::from(zbus::Error::from(raw));
            assert_eq!(error, expected);
            assert!(!format!("{error:?} {error}").contains("secret"));
        }
    }
}
