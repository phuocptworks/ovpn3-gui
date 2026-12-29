//! Lưu cấu hình tương thích Python; không tự di chuyển mật khẩu.
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("Chế độ chỉ đọc")]
    ReadOnly,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

#[cfg(test)]
mod regression_tests {
    use super::*;

    #[test]
    fn legacy_secret_debug_is_redacted_and_old_config_defaults_to_not_revoked() {
        let config: Config = serde_json::from_str(
            r#"{"profiles":{"vpn":{"password":"legacy-private-value","remember":true}}}"#,
        )
        .unwrap();
        assert!(!format!("{config:?}").contains("legacy-private-value"));
        assert!(!config.profiles["vpn"].auto_fill_revoked);
        assert!(config.profiles["vpn"].password.is_some());
    }

    #[test]
    fn corrupt_config_is_backed_up_before_default_fallback() {
        let root = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(Some(root.path()), false);
        fs::create_dir_all(store.path.parent().unwrap()).unwrap();
        fs::write(&store.path, b"{broken").unwrap();
        assert!(store.load().unwrap().profiles.is_empty());
        let backups: Vec<_> = fs::read_dir(store.path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("config.json.bad-")
            })
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(&backups[0]).unwrap(), b"{broken");
        assert!(serde_json::from_slice::<Config>(&fs::read(&store.path).unwrap()).is_ok());
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub last_selected_profile: String,
    pub settings: Settings,
    pub profiles: BTreeMap<String, Profile>,
    pub vpn_sites: BTreeMap<String, SitesProfile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sites_swap: Option<SitesSwap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sites_import: Option<SitesImport>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SitesProfile {
    pub name: String,
    pub import_timestamp: u64,
    pub domains: Vec<String>,
}
/// Journal chỉ giữ identity và metadata, không giữ text profile hoặc mật khẩu.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SitesSwap {
    pub old: ovpn3_core::model::ProfileKey,
    pub name: String,
    pub temporary_name: String,
    pub new: Option<ovpn3_core::model::ProfileKey>,
    pub ready: bool,
    pub removal_started: bool,
    #[serde(default)]
    pub cleanup_started: bool,
    #[serde(default)]
    pub mutation_sent_at: Option<u64>,
    pub migrated: bool,
    pub bound_migrated: bool,
    pub favorite_migrated: bool,
    pub selected_migrated: bool,
    pub sites: Vec<String>,
}
/// Import có sites giữ journal trước Import để không mất danh sách khi ghi metadata lỗi.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SitesImport {
    pub owner_uid: u32,
    pub name: String,
    pub temporary_name: String,
    pub new: Option<ovpn3_core::model::ProfileKey>,
    pub cleanup_started: bool,
    #[serde(default)]
    pub mutation_sent_at: Option<u64>,
    pub sites: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub language: String,
    pub minimize_to_tray: bool,
    pub favorites: Vec<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            language: "vi".into(),
            minimize_to_tray: true,
            favorites: vec![],
            extra: BTreeMap::new(),
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub username: String,
    pub remember: bool,
    pub auto_fill_revoked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_suspect: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential_version: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bound_config: Option<BoundConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<LegacySecret>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}
#[derive(Clone, Default)]
pub struct LegacySecret(zeroize::Zeroizing<String>);
impl Serialize for LegacySecret {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}
impl<'de> Deserialize<'de> for LegacySecret {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(|s| Self(zeroize::Zeroizing::new(s)))
    }
}
impl From<&str> for LegacySecret {
    fn from(value: &str) -> Self {
        Self(zeroize::Zeroizing::new(value.into()))
    }
}
impl std::fmt::Debug for LegacySecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BoundConfig {
    pub path: String,
    pub import_timestamp: u64,
}
pub struct ConfigStore {
    pub path: PathBuf,
    readonly: bool,
}
pub fn config_home(root: Option<&Path>) -> PathBuf {
    root.map(|r| r.join("config"))
        .unwrap_or_else(|| dirs::config_dir().expect("Thiếu HOME/XDG_CONFIG_HOME"))
}
impl ConfigStore {
    pub fn new(root: Option<&Path>, readonly: bool) -> Self {
        Self {
            path: config_home(root).join("openvpn3-gui/config.json"),
            readonly,
        }
    }
    pub fn guard_write(&self) -> Result<(), ConfigError> {
        if self.readonly {
            Err(ConfigError::ReadOnly)
        } else {
            Ok(())
        }
    }
    pub fn notices(&self) -> Result<Vec<ovpn3_core::event_log::AppNoticeCode>, ConfigError> {
        Ok(if self.plaintext_profiles()?.is_empty() {
            vec![]
        } else {
            vec![ovpn3_core::event_log::AppNoticeCode::PlaintextLeft]
        })
    }
    pub fn load(&self) -> Result<Config, ConfigError> {
        match fs::read(&self.path) {
            Ok(b) => match serde_json::from_slice(&b) {
                Ok(config) => Ok(config),
                Err(_) if !self.readonly => {
                    let ts = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos();
                    fs::copy(
                        &self.path,
                        self.path.with_file_name(format!("config.json.bad-{ts}")),
                    )?;
                    eprintln!("ovpn3-gui: cấu hình hỏng, đã sao lưu và dùng mặc định");
                    let config = Config::default();
                    fs::write(&self.path, serde_json::to_vec_pretty(&config)?)?;
                    Ok(config)
                }
                Err(_) => Ok(Config::default()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e.into()),
        }
    }
    pub fn update(&self, edit: impl FnOnce(&mut Config)) -> Result<(), ConfigError> {
        if self.readonly {
            return Err(ConfigError::ReadOnly);
        }
        let mut target = self.path.clone();
        for _ in 0..40 {
            match fs::symlink_metadata(&target) {
                Ok(m) if m.file_type().is_symlink() => {
                    let link = fs::read_link(&target)?;
                    target = if link.is_absolute() {
                        link
                    } else {
                        target.parent().unwrap().join(link)
                    };
                }
                _ => break,
            }
        }
        let parent = target.parent().unwrap();
        fs::create_dir_all(parent)?;
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(parent.join(".config.lock"))?;
        lock.lock()?;
        let mut data = match fs::read(&target) {
            Ok(b) => serde_json::from_slice(&b)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Config::default(),
            Err(e) => return Err(e.into()),
        };
        edit(&mut data);
        if !["system", "dark", "light"].contains(&data.settings.theme.as_str()) {
            data.settings.theme = "system".into();
        }
        if !["vi", "en"].contains(&data.settings.language.as_str()) {
            data.settings.language = "vi".into();
        }
        data.settings.favorites.sort();
        data.settings.favorites.dedup();
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o600))?;
        tmp.write_all(&serde_json::to_vec_pretty(&data)?)?;
        tmp.as_file().sync_all()?;
        tmp.persist(&target).map_err(|e| e.error)?;
        File::open(parent)?.sync_all()?;
        Ok(())
    }
    pub fn has_plaintext_password(&self, name: &str) -> Result<bool, ConfigError> {
        Ok(self
            .load()?
            .profiles
            .get(name)
            .is_some_and(|p| p.password.is_some()))
    }
    pub fn plaintext_profiles(&self) -> Result<Vec<String>, ConfigError> {
        Ok(self
            .load()?
            .profiles
            .into_iter()
            .filter(|(_, p)| p.password.is_some())
            .map(|(n, _)| n)
            .collect())
    }
    pub fn strip_plaintext_password(&self, name: &str) -> Result<(), ConfigError> {
        self.update(|c| {
            if let Some(p) = c.profiles.get_mut(name) {
                p.password = None;
            }
        })
    }
}
