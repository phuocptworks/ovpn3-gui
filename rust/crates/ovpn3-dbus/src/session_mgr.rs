use crate::{
    client::*,
    error::{DbusError, Result},
};
use ovpn3_core::{
    enums::{StatusMajor, StatusMinor},
    model::{Access, SessionRef},
};
use std::collections::HashMap;
use zbus::{MessageStream, OwnedObjectPath};
#[derive(Debug, Clone)]
pub struct SessionSnapshot {
    pub path: String,
    /// Giữ liên kết profile nếu các thuộc tính còn lại bị ACL từ chối.
    pub config_path: Option<String>,
    pub access: Access,
    pub details: Option<SessionDetails>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureReason {
    CompressionBlocked,
}

fn classify_failure(message: &str) -> Option<FailureReason> {
    match message {
        "Compression is not available" => Some(FailureReason::CompressionBlocked),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub struct SessionDetails {
    pub reference: SessionRef,
    pub config_name: String,
    pub config_path: String,
    pub connected_to: (String, String, u32),
    pub device_name: String,
    pub owner: u32,
    pub statistics: HashMap<String, i64>,
    pub status: (StatusMajor, StatusMinor),
    pub backend_pid: u32,
    pub failure_reason: Option<FailureReason>,
}
impl OpenVpnBus {
    pub async fn session_metrics(
        &self,
        path: &str,
    ) -> Result<((StatusMajor, StatusMinor), HashMap<String, i64>)> {
        let p = self.proxy(SESSIONS, path).await?;
        let (major, minor, _): (u32, u32, String) = read_property(&p, "status").await?;
        Ok((
            (major.into(), minor.into()),
            read_property(&p, "statistics").await?,
        ))
    }
    pub async fn session_details(&self, path: &str) -> Result<SessionDetails> {
        let p = self.proxy(SESSIONS, path).await?;
        let config_name = read_property(&p, "config_name").await?;
        let config: OwnedObjectPath = read_property(&p, "config_path").await?;
        let connected_to = read_property(&p, "connected_to").await?;
        let device_name = read_property(&p, "device_name").await?;
        let owner = read_property(&p, "owner").await?;
        let session_created = read_property(&p, "session_created").await?;
        let statistics = read_property(&p, "statistics").await?;
        let (major, minor, message): (u32, u32, String) = read_property(&p, "status").await?;
        let backend_pid = read_property(&p, "backend_pid").await?;
        Ok(SessionDetails {
            reference: SessionRef {
                path: path.into(),
                session_created,
            },
            config_name,
            config_path: config.to_string(),
            connected_to,
            device_name,
            owner,
            statistics,
            status: (major.into(), minor.into()),
            backend_pid,
            failure_reason: classify_failure(&message),
        })
    }
    pub async fn fetch_available_sessions(&self) -> Result<Vec<SessionSnapshot>> {
        let p = self.proxy(SESSIONS, SESSION_PATH).await?;
        let paths: Vec<OwnedObjectPath> = read_call(&p, "FetchAvailableSessions", &()).await?;
        let mut snapshots = Vec::new();
        for path in paths {
            verify_path(path.as_str(), SESSION_PATH)?;
            let proxy = self.proxy(SESSIONS, path.as_str()).await?;
            let config_path = match read_property::<OwnedObjectPath>(&proxy, "config_path").await {
                Ok(config) => Some(config.to_string()),
                Err(DbusError::Denied) => None,
                Err(DbusError::NotFound) => continue,
                Err(e) => return Err(e),
            };
            let (access, details) = match self.session_details(path.as_str()).await {
                Ok(d) => (Access::Current, Some(d)),
                Err(DbusError::NotFound) => continue,
                Err(DbusError::Denied) => (Access::Denied, None),
                Err(e) => return Err(e),
            };
            snapshots.push(SessionSnapshot {
                path: path.to_string(),
                config_path,
                access,
                details,
            });
        }
        Ok(snapshots)
    }
    pub async fn session_created(&self, path: &str) -> Result<u64> {
        verify_path(path, SESSION_PATH)?;
        let p = self.proxy(SESSIONS, path).await?;
        read_property(&p, "session_created").await
    }
    /// `NotFound` chỉ có một nghĩa: `NewTunnel` đã tạo phiên nhưng phiên mất ngay sau đó.
    pub async fn new_tunnel(&self, config_path: &str) -> Result<SessionRef> {
        let config = verify_path(config_path, CONFIG_PATH)?;
        let proxy = self.proxy(SESSIONS, SESSION_PATH).await?;
        let path: OwnedObjectPath = limited(COMMAND_LIMIT, proxy.call("NewTunnel", &(config,)))
            .await
            .map_err(root_error)?;
        verify_path(path.as_str(), SESSION_PATH)?;
        let session_created = self.session_created(path.as_str()).await?;
        Ok(SessionRef {
            path: path.to_string(),
            session_created,
        })
    }
    pub async fn ready_and_connect(&self, path: &str) -> Result<()> {
        self.ready_and_connect_checked(path, || async { true })
            .await
    }
    pub async fn ready_and_connect_checked<F, Fut>(&self, path: &str, active: F) -> Result<()>
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = bool>,
    {
        verify_path(path, SESSION_PATH)?;
        let p = self.proxy(SESSIONS, path).await?;
        let groups: Vec<(u32, u32)> =
            match limited(COMMAND_LIMIT, p.call("UserInputQueueGetTypeGroup", &())).await {
                Err(DbusError::Unavailable) => {
                    if !active().await {
                        return Err(DbusError::HandleRevoked);
                    }
                    limited(COMMAND_LIMIT, p.call("UserInputQueueGetTypeGroup", &())).await?
                }
                other => other?,
            };
        if !groups.is_empty() {
            return Err(DbusError::ReadyMissingCredentials);
        }
        if !active().await {
            return Err(DbusError::HandleRevoked);
        }
        limited(COMMAND_LIMIT, p.call::<_, _, ()>("Ready", &())).await?;
        if !active().await {
            return Err(DbusError::HandleRevoked);
        }
        limited(COMMAND_LIMIT, p.call("Connect", &())).await
    }
    /// Cả Cancel và Disconnect đều dùng thao tác này.
    pub async fn disconnect(&self, path: &str) -> Result<()> {
        verify_path(path, SESSION_PATH)?;
        let p = self.proxy(SESSIONS, path).await?;
        limited(COMMAND_LIMIT, p.call("Disconnect", &())).await
    }
    pub async fn watch_session_signal(&self, path: &str, attention: bool) -> Result<MessageStream> {
        verify_path(path, SESSION_PATH)?;
        signal_stream(
            self.connection(),
            SESSIONS,
            SESSIONS,
            if attention {
                "AttentionRequired"
            } else {
                "StatusChange"
            },
            Some(path),
        )
        .await
    }
    pub async fn watch_manager_events(&self, config: bool) -> Result<MessageStream> {
        let (service, path, member) = if config {
            (CONFIG, CONFIG_PATH, "ConfigurationManagerEvent")
        } else {
            (SESSIONS, SESSION_PATH, "SessionManagerEvent")
        };
        signal_stream(self.connection(), service, service, member, Some(path)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_reason_requires_exact_message() {
        assert_eq!(
            classify_failure("Compression is not available"),
            Some(FailureReason::CompressionBlocked)
        );
        for message in [
            "",
            "Connection failed",
            "compression is not available",
            "Compression is not available ",
        ] {
            assert_eq!(classify_failure(message), None);
        }
    }
}
