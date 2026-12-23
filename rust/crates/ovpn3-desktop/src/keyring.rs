//! Backend bí mật; kiểm tra tồn tại không mở session hoặc đọc secret.
use ovpn3_core::auth::SecretString;
use std::collections::HashMap;
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SecretBackend {
    #[default]
    Real,
    Mock,
    Namespace(String),
}
impl std::str::FromStr for SecretBackend {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "real" => Ok(Self::Real),
            "mock" => Ok(Self::Mock),
            s if s.starts_with("namespace:")
                && s.len() > 10
                && s[10..]
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') =>
            {
                Ok(Self::Namespace(s[10..].into()))
            }
            _ => Err("Secret backend không hợp lệ".into()),
        }
    }
}
#[derive(Debug, PartialEq, Eq)]
pub struct ItemPresence {
    pub count: usize,
    pub unlocked: usize,
    pub locked: usize,
}
#[derive(Debug)]
pub enum KeyringRead {
    Found {
        secret: SecretString,
        modified: u64,
        duplicate_detected: bool,
    },
    NotFound,
    Locked,
    Unavailable,
}
#[derive(Debug, PartialEq, Eq)]
pub enum KeyringWrite {
    Saved { modified: u64 },
    Locked,
    Unavailable,
    Partial,
    ReadOnly,
}
#[derive(Debug, PartialEq, Eq)]
pub enum KeyringDelete {
    Deleted(usize),
    NotFound,
    Locked,
    Unavailable,
    Partial { deleted: usize, remaining: usize },
    ReadOnly,
}
#[derive(Default)]
pub struct MockCollection {
    pub items: HashMap<String, Vec<(u64, SecretString)>>,
    pub locked: bool,
}
#[derive(Default)]
pub struct MockBackend {
    pub items: HashMap<String, Vec<(u64, SecretString)>>,
    pub collections: Vec<MockCollection>,
    pub locked: bool,
    pub unavailable: bool,
    pub delete_limit: Option<usize>,
    pub secret_reads: usize,
    pub secret_writes: usize,
    pub partial_write: bool,
    pub presence_checks: usize,
}
pub struct Keyring {
    pub backend: SecretBackend,
    pub mock: MockBackend,
    readonly: bool,
}
impl Keyring {
    pub fn new(backend: SecretBackend, readonly: bool) -> Self {
        Self {
            backend,
            mock: MockBackend::default(),
            readonly,
        }
    }
    fn service(&self) -> String {
        match &self.backend {
            SecretBackend::Namespace(s) => format!("openvpn3-gui-{s}"),
            _ => "openvpn3-gui".into(),
        }
    }
    pub async fn has_saved_item(&mut self, name: &str) -> Result<ItemPresence, KeyringRead> {
        if self.backend == SecretBackend::Mock {
            self.mock.presence_checks += 1;
            if self.mock.unavailable {
                return Err(KeyringRead::Unavailable);
            }
            let n = self.mock.items.get(name).map_or(0, Vec::len);
            let mut unlocked = if self.mock.locked { 0 } else { n };
            let mut locked = if self.mock.locked { n } else { 0 };
            for c in &self.mock.collections {
                let count = c.items.get(name).map_or(0, Vec::len);
                if c.locked {
                    locked += count;
                } else {
                    unlocked += count;
                }
            }
            return Ok(ItemPresence {
                count: unlocked + locked,
                unlocked,
                locked,
            });
        }
        let query = async {
            let bus = zbus::Connection::session().await?;
            let api = oo7::dbus::api::Service::new(&bus).await?;
            let service = self.service();
            let (u, l) = api
                .search_items(&HashMap::from([
                    ("service", service.as_str()),
                    ("username", name),
                ]))
                .await?;
            Ok::<_, oo7::dbus::Error>(ItemPresence {
                count: u.len() + l.len(),
                unlocked: u.len(),
                locked: l.len(),
            })
        }
        .await;
        query.map_err(|_| KeyringRead::Unavailable)
    }
    async fn collection(&self) -> Option<oo7::dbus::Collection> {
        oo7::dbus::Service::new()
            .await
            .ok()?
            .with_alias("default")
            .await
            .ok()?
    }
    async fn matching_items(&self, name: &str) -> Result<Vec<oo7::dbus::Item>, oo7::dbus::Error> {
        let service = oo7::dbus::Service::new().await?;
        let app = self.service();
        let attrs = HashMap::from([("service", app.as_str()), ("username", name)]);
        let mut items = vec![];
        for collection in service.collections().await? {
            if !collection.is_locked().await? {
                items.extend(collection.search_items(&attrs).await?);
            }
        }
        Ok(items)
    }
    pub async fn get_secret(&mut self, name: &str) -> KeyringRead {
        let presence = match self.has_saved_item(name).await {
            Ok(p) => p,
            Err(e) => return e,
        };
        if presence.count == 0 {
            return KeyringRead::NotFound;
        }
        if presence.unlocked == 0 && presence.locked > 0 {
            return KeyringRead::Locked;
        }
        if self.backend == SecretBackend::Mock {
            self.mock.secret_reads += 1;
            let default = self
                .mock
                .items
                .get(name)
                .into_iter()
                .flatten()
                .filter(|_| !self.mock.locked);
            let extra = self
                .mock
                .collections
                .iter()
                .filter(|c| !c.locked)
                .flat_map(|c| c.items.get(name).into_iter().flatten());
            let (modified, s) = default.chain(extra).max_by_key(|(t, _)| t).unwrap();
            return KeyringRead::Found {
                secret: SecretString::new(s.expose().into()),
                modified: *modified,
                duplicate_detected: presence.count > 1,
            };
        }
        let Ok(items) = self.matching_items(name).await else {
            return KeyringRead::Unavailable;
        };
        let mut newest = None;
        for i in items {
            let Ok(t) = i.modified().await else {
                return KeyringRead::Unavailable;
            };
            if newest.as_ref().is_none_or(|(old, _)| t.as_secs() > *old) {
                newest = Some((t.as_secs(), i));
            }
        }
        let Some((modified, i)) = newest else {
            return KeyringRead::NotFound;
        };
        match i.secret().await {
            Ok(s) => match std::str::from_utf8(s.as_bytes()) {
                Ok(s) => KeyringRead::Found {
                    secret: SecretString::new(s.into()),
                    modified,
                    duplicate_detected: presence.count > 1,
                },
                Err(_) => KeyringRead::Unavailable,
            },
            Err(_) => KeyringRead::Unavailable,
        }
    }
    pub async fn delete_secret(&mut self, name: &str) -> KeyringDelete {
        if self.readonly {
            return KeyringDelete::ReadOnly;
        }
        let p = match self.has_saved_item(name).await {
            Ok(p) => p,
            Err(_) => return KeyringDelete::Unavailable,
        };
        if p.count == 0 {
            return KeyringDelete::NotFound;
        }
        if p.unlocked == 0 && p.locked > 0 {
            return KeyringDelete::Locked;
        }
        if self.backend == SecretBackend::Mock {
            let mut budget = self.mock.delete_limit.unwrap_or(usize::MAX);
            let mut deleted = 0;
            if !self.mock.locked {
                if let Some(v) = self.mock.items.get_mut(name) {
                    let n = budget.min(v.len());
                    v.drain(..n);
                    budget -= n;
                    deleted += n;
                }
            }
            for c in &mut self.mock.collections {
                if !c.locked {
                    if let Some(v) = c.items.get_mut(name) {
                        let n = budget.min(v.len());
                        v.drain(..n);
                        budget -= n;
                        deleted += n;
                    }
                }
            }
            return if deleted == p.count {
                KeyringDelete::Deleted(deleted)
            } else {
                KeyringDelete::Partial {
                    deleted,
                    remaining: p.count - deleted,
                }
            };
        }
        let Ok(items) = self.matching_items(name).await else {
            return KeyringDelete::Unavailable;
        };
        let mut deleted = 0;
        for i in &items {
            if i.delete(None).await.is_ok() {
                deleted += 1;
            }
        }
        if deleted == p.count {
            KeyringDelete::Deleted(deleted)
        } else {
            KeyringDelete::Partial {
                deleted,
                remaining: p.count.saturating_sub(deleted),
            }
        }
    }
    pub async fn save_secret(&mut self, name: &str, secret: SecretString) -> KeyringWrite {
        if self.readonly {
            return KeyringWrite::ReadOnly;
        }
        if self.backend == SecretBackend::Mock {
            self.mock.secret_writes += 1;
        }
        let p = match self.has_saved_item(name).await {
            Ok(p) => p,
            Err(_) => return KeyringWrite::Unavailable,
        };
        if p.locked > 0 {
            return KeyringWrite::Locked;
        }
        if self.backend == SecretBackend::Mock {
            let t = self
                .mock
                .items
                .get(name)
                .and_then(|v| v.iter().map(|(t, _)| t).max())
                .copied()
                .unwrap_or(0)
                + 1;
            for c in &mut self.mock.collections {
                c.items.remove(name);
            }
            self.mock.items.insert(name.into(), vec![(t, secret)]);
            return if self.mock.partial_write {
                KeyringWrite::Partial
            } else {
                KeyringWrite::Saved { modified: t }
            };
        }
        let Some(c) = self.collection().await else {
            return KeyringWrite::Unavailable;
        };
        if c.is_locked().await.unwrap_or(true) {
            return KeyringWrite::Locked;
        }
        let service = self.service();
        let attrs = HashMap::from([
            ("service", service.as_str()),
            ("username", name),
            ("application", "Python keyring library"),
        ]);
        let Ok(item) = c
            .create_item(name, &attrs, secret.expose(), true, None)
            .await
        else {
            return KeyringWrite::Unavailable;
        };
        let Ok(items) = self.matching_items(name).await else {
            return KeyringWrite::Partial;
        };
        for other in items {
            if other.path() != item.path() && other.delete(None).await.is_err() {
                return KeyringWrite::Partial;
            }
        }
        match item.modified().await {
            Ok(t) => KeyringWrite::Saved {
                modified: t.as_secs(),
            },
            Err(_) => KeyringWrite::Partial,
        }
    }
}

/// Bootstrap một lần: lần sau chỉ đọc metadata, không truy vấn Keyring khi poll.
pub async fn bootstrap_saved(config: &mut crate::config_store::Config, keyring: &mut Keyring) {
    for (name, p) in &mut config.profiles {
        if p.remember && p.saved.is_none() {
            if let Ok(presence) = keyring.has_saved_item(name).await {
                p.saved = Some(presence.count > 0);
            }
        }
    }
}
/// Caller cung cấp PendingSave duy nhất lấy từ AuthFlow::on_session_connected.
pub async fn save_connected(
    store: &crate::config_store::ConfigStore,
    keyring: &mut Keyring,
    name: &str,
    bound: crate::config_store::BoundConfig,
    pending: ovpn3_core::auth::PendingSave,
) -> Result<KeyringWrite, crate::config_store::ConfigError> {
    if !pending.remember {
        return Ok(KeyringWrite::Unavailable);
    }
    store.guard_write()?;
    let result = keyring.save_secret(name, pending.secret).await;
    if matches!(result, KeyringWrite::Saved { .. } | KeyringWrite::Partial) {
        store.update(|c| {
            let p = c.profiles.entry(name.into()).or_default();
            p.saved = Some(true);
            p.remember = true;
            p.auto_fill_revoked = false;
            p.saved_suspect = Some(false);
            p.credential_version = Some(p.credential_version.unwrap_or(0).saturating_add(1));
            p.bound_config = Some(bound);
            p.password = None;
        })?;
    }
    Ok(result)
}
pub async fn forget_password(
    store: &crate::config_store::ConfigStore,
    keyring: &mut Keyring,
    name: &str,
) -> Result<KeyringDelete, crate::config_store::ConfigError> {
    forget_inner(store, keyring, name, false).await
}
pub async fn forget(
    store: &crate::config_store::ConfigStore,
    keyring: &mut Keyring,
    name: &str,
) -> Result<KeyringDelete, crate::config_store::ConfigError> {
    forget_inner(store, keyring, name, true).await
}
async fn forget_inner(
    store: &crate::config_store::ConfigStore,
    keyring: &mut Keyring,
    name: &str,
    clear_username: bool,
) -> Result<KeyringDelete, crate::config_store::ConfigError> {
    store.guard_write()?;
    store.update(|c| {
        let p = c.profiles.entry(name.into()).or_default();
        p.auto_fill_revoked = true;
        p.remember = false;
        p.bound_config = None;
    })?;
    let result = keyring.delete_secret(name).await;
    if matches!(result, KeyringDelete::Deleted(_) | KeyringDelete::NotFound) {
        store.update(|c| {
            if let Some(p) = c.profiles.get_mut(name) {
                p.saved = Some(false);
                p.saved_suspect = Some(false);
                if clear_username {
                    p.username.clear();
                }
            }
        })?;
    }
    Ok(result)
}

#[cfg(test)]
mod regression_tests {
    use super::*;
    #[tokio::test]
    async fn multi_collection_newest_delete_and_dedup() {
        let mut keyring = Keyring::new(SecretBackend::Mock, false);
        keyring
            .mock
            .items
            .insert("vpn".into(), vec![(1, SecretString::new("old".into()))]);
        keyring.mock.collections.push(MockCollection {
            items: HashMap::from([("vpn".into(), vec![(9, SecretString::new("new".into()))])]),
            locked: false,
        });
        let KeyringRead::Found {
            secret,
            duplicate_detected,
            ..
        } = keyring.get_secret("vpn").await
        else {
            panic!()
        };
        assert_eq!(secret.expose(), "new");
        assert!(duplicate_detected);
        keyring.mock.collections[0].locked = true;
        assert_eq!(
            keyring.delete_secret("vpn").await,
            KeyringDelete::Partial {
                deleted: 1,
                remaining: 1
            }
        );
        keyring.mock.collections[0].locked = false;
        assert!(matches!(
            keyring
                .save_secret("vpn", SecretString::new("replacement".into()))
                .await,
            KeyringWrite::Saved { .. }
        ));
        assert_eq!(keyring.has_saved_item("vpn").await.unwrap().count, 1);
        assert_eq!(
            keyring.delete_secret("vpn").await,
            KeyringDelete::Deleted(1)
        );
        assert_eq!(keyring.has_saved_item("vpn").await.unwrap().count, 0);
    }
    #[tokio::test]
    async fn locked_forget_persists_revocation_before_delete() {
        let root = tempfile::tempdir().unwrap();
        let store = crate::config_store::ConfigStore::new(Some(root.path()), false);
        store
            .update(|c| {
                let p = c.profiles.entry("vpn".into()).or_default();
                p.saved = Some(true);
                p.remember = true;
                p.bound_config = Some(crate::config_store::BoundConfig {
                    path: "/config/one".into(),
                    import_timestamp: 1,
                });
            })
            .unwrap();
        let mut keyring = Keyring::new(SecretBackend::Mock, false);
        keyring
            .mock
            .items
            .insert("vpn".into(), vec![(1, SecretString::new("secret".into()))]);
        keyring.mock.locked = true;
        assert_eq!(
            forget(&store, &mut keyring, "vpn").await.unwrap(),
            KeyringDelete::Locked
        );
        let p = store.load().unwrap().profiles.remove("vpn").unwrap();
        assert!(p.auto_fill_revoked);
        assert!(!p.remember);
        assert!(p.bound_config.is_none());
        assert_eq!(p.saved, Some(true));
        assert_eq!(keyring.mock.secret_reads, 0);
    }
    #[tokio::test]
    async fn successful_forget_clears_saved_suspect() {
        let root = tempfile::tempdir().unwrap();
        let store = crate::config_store::ConfigStore::new(Some(root.path()), false);
        store
            .update(|c| {
                let p = c.profiles.entry("vpn".into()).or_default();
                p.username = "alice".into();
                p.saved = Some(true);
                p.saved_suspect = Some(true);
            })
            .unwrap();
        let mut keyring = Keyring::new(SecretBackend::Mock, false);
        keyring
            .mock
            .items
            .insert("vpn".into(), vec![(1, SecretString::new("secret".into()))]);
        keyring.mock.locked = true;
        assert_eq!(
            forget(&store, &mut keyring, "vpn").await.unwrap(),
            KeyringDelete::Locked
        );
        let locked_profile = store.load().unwrap().profiles.remove("vpn").unwrap();
        assert_eq!(locked_profile.saved_suspect, Some(true));
        assert_eq!(locked_profile.username, "alice");
        keyring.mock.locked = false;
        assert_eq!(
            forget(&store, &mut keyring, "vpn").await.unwrap(),
            KeyringDelete::Deleted(1)
        );
        let cleared_profile = store.load().unwrap().profiles.remove("vpn").unwrap();
        assert_eq!(cleared_profile.saved_suspect, Some(false));
        assert!(cleared_profile.username.is_empty());
    }
}
