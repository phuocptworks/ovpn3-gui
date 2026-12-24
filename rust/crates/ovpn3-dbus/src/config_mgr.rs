use crate::{
    client::*,
    error::{DbusError, Result},
};
use ovpn3_core::model::{Access, ConfigRef, ProfileKey};
use zbus::OwnedObjectPath;
#[derive(Debug, Clone)]
pub struct ConfigSnapshot {
    pub reference: ConfigRef,
    pub last_used_timestamp: u64,
    pub persistent: bool,
    pub readonly: bool,
    pub valid: bool,
}
impl OpenVpnBus {
    pub async fn fetch_available_configs(&self) -> Result<Vec<ConfigSnapshot>> {
        let p = self.proxy(CONFIG, CONFIG_PATH).await?;
        let paths: Vec<OwnedObjectPath> = read_call(&p, "FetchAvailableConfigs", &()).await?;
        let mut snapshots = Vec::new();
        for path in paths {
            verify_path(path.as_str(), CONFIG_PATH)?;
            let p = self.proxy(CONFIG, path.as_str()).await?;
            let name = discovery(|| p.get_property::<String>("name")).await?;
            let owner_uid = discovery(|| p.get_property::<u32>("owner")).await?;
            let import_timestamp = discovery(|| p.get_property::<u64>("import_timestamp")).await?;
            let last_used_timestamp =
                discovery(|| p.get_property::<u64>("last_used_timestamp")).await?;
            let persistent = discovery(|| p.get_property::<bool>("persistent")).await?;
            let readonly = discovery(|| p.get_property::<bool>("readonly")).await?;
            let valid = discovery(|| p.get_property::<bool>("valid")).await?;
            snapshots.push(ConfigSnapshot {
                reference: ConfigRef {
                    key: ProfileKey {
                        owner_uid,
                        path: path.to_string(),
                        import_timestamp,
                    },
                    name,
                    usable: valid,
                    access: Access::Current,
                },
                last_used_timestamp,
                persistent,
                readonly,
                valid,
            });
        }
        Ok(snapshots)
    }
    pub async fn fetch_config_text(&self, path: &str) -> Result<Option<String>> {
        verify_path(path, CONFIG_PATH)?;
        let p = self.proxy(CONFIG, path).await?;
        match read_call(&p, "Fetch", &()).await {
            Ok(text) => Ok(Some(text)),
            Err(DbusError::Denied) => Ok(None),
            Err(e) => Err(e),
        }
    }
    pub async fn lookup_config_name(&self, name: &str) -> Result<Vec<String>> {
        let p = self.proxy(CONFIG, CONFIG_PATH).await?;
        let paths: Vec<OwnedObjectPath> = read_call(&p, "LookupConfigName", &(name,)).await?;
        Ok(paths.into_iter().map(|p| p.to_string()).collect())
    }
    pub async fn import_profile(&self, name: &str, config: &str) -> Result<String> {
        if !self.lookup_config_name(name).await?.is_empty() {
            return Err(DbusError::DuplicateConfigName);
        }
        let p = self.proxy(CONFIG, CONFIG_PATH).await?;
        let path: OwnedObjectPath = limited(
            COMMAND_LIMIT,
            p.call("Import", &(name, config, false, true)),
        )
        .await
        .map_err(root_error)?;
        verify_path(path.as_str(), CONFIG_PATH)?;
        Ok(path.to_string())
    }
    /// Đọc thuộc tính trực tiếp, không dùng snapshot cũ để quyết định ghi.
    pub async fn can_allow_server_compression(&self, path: &str, uid: u32) -> Result<bool> {
        verify_path(path, CONFIG_PATH)?;
        let p = self.proxy(CONFIG, path).await?;
        let overrides: std::collections::HashMap<String, zbus::OwnedVariant> =
            p.get_property("overrides").await?;
        let readonly: bool = p.get_property("readonly").await?;
        let owner: u32 = p.get_property("owner").await?;
        Ok(!overrides.contains_key("allow-compression") && !readonly && owner == uid)
    }
    pub async fn allow_server_compression(&self, path: &str) -> Result<()> {
        verify_path(path, CONFIG_PATH)?;
        let p = self.proxy(CONFIG, path).await?;
        discovery(|| p.get_property::<u64>("import_timestamp")).await?;
        limited(
            COMMAND_LIMIT,
            p.call(
                "SetOverride",
                &("allow-compression", zbus::Variant::from("asym")),
            ),
        )
        .await
    }
    pub async fn remove_profile(&self, path: &str) -> Result<()> {
        verify_path(path, CONFIG_PATH)?;
        let proxy = self.proxy(CONFIG, path).await?;
        // Chờ configmgr tải object sau activation; chỉ thử lại bước đọc, không gửi lại Remove.
        discovery(|| proxy.get_property::<u64>("import_timestamp")).await?;
        limited(COMMAND_LIMIT, proxy.call("Remove", &())).await
    }
}
