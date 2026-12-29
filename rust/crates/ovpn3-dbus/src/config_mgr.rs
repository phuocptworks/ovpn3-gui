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

/// Toàn bộ thuộc tính cần giữ hoặc kiểm tra trước khi thay object.
#[derive(Debug, Clone, PartialEq)]
pub struct SiteConfigProperties {
    pub name: String,
    pub owner: u32,
    pub import_timestamp: u64,
    pub persistent: bool,
    pub single_use: bool,
    pub readonly: bool,
    pub locked_down: bool,
    pub public_access: bool,
    pub transfer_owner_session: bool,
    pub dco: bool,
    pub tags: Vec<String>,
    pub acl: Vec<u32>,
    pub overrides: std::collections::HashMap<String, zbus::OwnedVariant>,
}
impl SiteConfigProperties {
    pub fn editable_by(&self, uid: u32) -> bool {
        self.owner == uid
            && !self.readonly
            && !self.locked_down
            && !self.public_access
            && self.acl.is_empty()
    }
    pub fn copied_from(&self, old: &Self) -> bool {
        self.editable_by(old.owner)
            && self.persistent == old.persistent
            && self.single_use == old.single_use
            && self.transfer_owner_session == old.transfer_owner_session
            && self.dco == old.dco
            && self.overrides == old.overrides
            && {
                let mut a = self.tags.clone();
                let mut b = old.tags.clone();
                a.sort();
                b.sort();
                a == b
            }
    }
}
impl OpenVpnBus {
    pub async fn site_config_properties(&self, path: &str) -> Result<SiteConfigProperties> {
        verify_path(path, CONFIG_PATH)?;
        let p = self.proxy(CONFIG, path).await?;
        macro_rules! get {
            ($name:literal) => {
                discovery(|| p.get_property($name)).await?
            };
        }
        Ok(SiteConfigProperties {
            name: get!("name"),
            owner: get!("owner"),
            import_timestamp: get!("import_timestamp"),
            persistent: get!("persistent"),
            single_use: get!("single_use"),
            readonly: get!("readonly"),
            locked_down: get!("locked_down"),
            public_access: get!("public_access"),
            transfer_owner_session: get!("transfer_owner_session"),
            dco: get!("dco"),
            tags: get!("tags"),
            acl: get!("acl"),
            overrides: get!("overrides"),
        })
    }
    /// Chỉ dành cho swap DOMAIN; tên UUID đã được journal đặt trước.
    pub async fn import_sites_replacement(
        &self,
        name: &str,
        text: &str,
        single_use: bool,
        persistent: bool,
    ) -> Result<String> {
        if !self.lookup_config_name(name).await?.is_empty() {
            return Err(DbusError::DuplicateConfigName);
        }
        let p = self.proxy(CONFIG, CONFIG_PATH).await?;
        let path: OwnedObjectPath =
            sites_mutation(p.call("Import", &(name, text, single_use, persistent)))
                .await
                .map_err(root_error)?;
        verify_path(path.as_str(), CONFIG_PATH)?;
        Ok(path.to_string())
    }
    /// Chỉ chép các override đã đọc từ object cũ, không tạo hay sửa giá trị.
    pub async fn copy_sites_properties(
        &self,
        path: &str,
        old: &SiteConfigProperties,
    ) -> Result<()> {
        verify_path(path, CONFIG_PATH)?;
        let p = self.proxy(CONFIG, path).await?;
        let mut names: Vec<_> = old.overrides.keys().collect();
        names.sort();
        for name in names {
            sites_mutation::<()>(p.call("SetOverride", &(name, &old.overrides[name]))).await?;
        }
        for tag in &old.tags {
            sites_mutation::<()>(p.call("AddTag", &(tag,))).await?;
        }
        sites_mutation(async { p.set_property("dco", old.dco).await.map_err(Into::into) }).await?;
        sites_mutation(async {
            p.set_property("transfer_owner_session", old.transfer_owner_session)
                .await
                .map_err(Into::into)
        })
        .await?;
        Ok(())
    }
    pub async fn remove_sites_profile(&self, path: &str) -> Result<()> {
        verify_path(path, CONFIG_PATH)?;
        let p = self.proxy(CONFIG, path).await?;
        discovery(|| p.get_property::<u64>("import_timestamp")).await?;
        sites_mutation(p.call("Remove", &())).await
    }
    pub async fn rename_sites_replacement(&self, path: &str, name: &str) -> Result<()> {
        verify_path(path, CONFIG_PATH)?;
        let p = self.proxy(CONFIG, path).await?;
        sites_mutation(async { p.set_property("name", name).await.map_err(Into::into) }).await
    }
}

// limited dùng chung trả Unavailable khi hết hạn. Với mutation của swap,
// lỗi mất kết nối/hết hạn phải giữ nguyên trạng thái chưa rõ, không thử lại.
async fn sites_mutation<T>(
    operation: impl std::future::Future<Output = zbus::Result<T>>,
) -> Result<T> {
    limited(COMMAND_LIMIT, operation).await.map_err(|e| {
        if e == DbusError::Unavailable {
            DbusError::Unknown
        } else {
            e
        }
    })
}
