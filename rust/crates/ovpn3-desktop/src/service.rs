#[path = "sites_service.rs"]
mod sites_service;
// Biên điều phối headless. Chỉ xóa metadata sau khi daemon xác nhận Remove.
use crate::dto::*;
use crate::{
    config_store::ConfigStore,
    dto::{ApiError, ErrorCode},
    fixture::Fixture,
    keyring::{Keyring, KeyringDelete},
    lifecycle::{self, QuitOutcome},
};
use ovpn3_core::model::*;
use ovpn3_core::{coordinator::Coordinator, model::Effect};
use ovpn3_dbus::{client::OpenVpnBus, error::DbusError};
use std::collections::HashMap;
use std::{future::Future, sync::Arc};
use tokio::sync::Mutex;

type SystemStream = std::pin::Pin<
    Box<
        dyn futures_util::Stream<Item = Result<ovpn3_dbus::system_watch::SystemEvent, DbusError>>
            + Send,
    >,
>;
struct LiveAuth {
    busy: bool,
    flow: ovpn3_core::auth::AuthFlow,
    profile: ConfigRef,
    session: SessionRef,
    round: u64,
    slots: Vec<ovpn3_dbus::auth_queue::PendingSlot>,
    auto_submitted: bool,
    otp_submitted: bool,
    keyring_locked_read: bool,
    can_use_saved_unbound: bool,
    username: Option<String>,
    error_code: Option<String>,
    rejection_observed: bool,
    stale_auth_failed: bool,
    failure_observed: bool,
    ever_connected: bool,
    password_written: bool,
    user_stopped: bool,
    cleanup_attempted: bool,
    web_handle: Option<(String, ovpn3_core::auth::ValidatedWebUrl)>,
    remember: Option<bool>,
    retry: Option<ovpn3_core::auth::PendingSave>,
}
impl LiveAuth {
    fn marker(&self) -> Self {
        Self {
            busy: true,
            flow: ovpn3_core::auth::AuthFlow::new(self.session.clone(), String::new(), 0, true),
            profile: self.profile.clone(),
            session: self.session.clone(),
            round: self.round,
            slots: self.slots.clone(),
            auto_submitted: self.auto_submitted,
            otp_submitted: self.otp_submitted,
            keyring_locked_read: self.keyring_locked_read,
            can_use_saved_unbound: self.can_use_saved_unbound,
            username: self.username.clone(),
            error_code: self.error_code.clone(),
            rejection_observed: self.rejection_observed,
            stale_auth_failed: self.stale_auth_failed,
            failure_observed: self.failure_observed,
            ever_connected: self.ever_connected,
            password_written: self.password_written,
            user_stopped: self.user_stopped,
            cleanup_attempted: self.cleanup_attempted,
            web_handle: None,
            remember: self.remember,
            retry: None,
        }
    }
}
struct LiveCache {
    auth: HashMap<String, LiveAuth>,
    epoch: Option<Epoch>,
    last_config_owner: Option<String>,
    config_refresh_failed: bool,
    config_retry_after: Option<std::time::Instant>,
    sites_recovery_error: Option<ApiError>,
    disconnected_paths: HashMap<String, std::time::Instant>,
    seq: u64,
    last_emitted_log_seq: u64,
    last_emitted_snapshot: Option<serde_json::Value>,
    last_auth_error: HashMap<ProfileKey, String>,
    last_profile_error: HashMap<ProfileKey, String>,
    unsaved_password: std::collections::HashSet<ProfileKey>,
    compression_failed: std::collections::HashSet<ProfileKey>,
    compression_fixable: HashMap<ProfileKey, bool>,
    otp_reject_streak: HashMap<ProfileKey, u8>,
    start: std::time::Instant,
    metadata: HashMap<ProfileKey, Option<ovpn3_core::ovpn_meta::OvpnMeta>>,
    site_domains: HashMap<ProfileKey, Vec<String>>,
    dns_checked: HashMap<SessionRef, bool>,
    snapshot: AppSnapshotDto,
    telemetry: TelemetryTickDto,
    logs: ovpn3_core::event_log::EventLog,
}
impl Default for LiveCache {
    fn default() -> Self {
        let mut snapshot = Fixture::preset("idle").expect("Fixture tích hợp").snapshot;
        snapshot.profiles.clear();
        snapshot.sessions.clear();
        snapshot.auth_prompts.clear();
        snapshot.attempts.clear();
        snapshot.app_notices.clear();
        snapshot.layout_count = 0;
        snapshot.tray_available = false;
        snapshot.freshness = "unverified".into();
        Self {
            auth: HashMap::new(),
            epoch: None,
            last_config_owner: None,
            config_refresh_failed: false,
            config_retry_after: None,
            sites_recovery_error: None,
            disconnected_paths: HashMap::new(),
            seq: 0,
            last_emitted_log_seq: 0,
            last_emitted_snapshot: None,
            last_auth_error: HashMap::new(),
            last_profile_error: HashMap::new(),
            unsaved_password: Default::default(),
            compression_failed: Default::default(),
            compression_fixable: Default::default(),
            otp_reject_streak: HashMap::new(),
            start: std::time::Instant::now(),
            metadata: HashMap::new(),
            site_domains: HashMap::new(),
            dns_checked: HashMap::new(),
            snapshot,
            telemetry: TelemetryTickDto { sessions: vec![] },
            logs: Default::default(),
        }
    }
}

/// Sink đồng bộ chỉ nhận metadata; gọi sau khi đã nhả khóa service.
pub trait EventSink: Send + Sync {
    fn emit(&self, window: &str, event: &str, payload: serde_json::Value);
}

#[derive(Default)]
struct Presentation {
    hidden: bool,
    sink: Option<Arc<dyn EventSink>>,
}

pub struct LiveState {
    pub bus: OpenVpnBus,
    pub config: ConfigStore,
    pub keyring: Keyring,
    pub coordinator: Coordinator,
}

pub enum Backend {
    Live(Box<LiveState>),
    Fixture(Box<Fixture>),
}
pub struct ServiceState {
    pub backend: Backend,
    pub readonly: bool,
}
#[derive(Clone)]
pub struct AppService {
    pub state: Arc<Mutex<ServiceState>>,
    presentation: Arc<Mutex<Presentation>>,
    cache: Arc<Mutex<LiveCache>>,
    inflight: Arc<std::sync::atomic::AtomicUsize>,
    refresh_lock: Arc<Mutex<()>>,
    sites_reconnecting: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    sites_clock: Arc<dyn Fn() -> u64 + Send + Sync>,
}

impl From<DbusError> for ApiError {
    fn from(value: DbusError) -> Self {
        Self::new(match value {
            DbusError::Denied => ErrorCode::Denied,
            DbusError::NotFound => ErrorCode::NotFound,
            DbusError::Unavailable => ErrorCode::Unavailable,
            DbusError::InvalidInput | DbusError::ReadyMissingCredentials => ErrorCode::InvalidInput,
            DbusError::DuplicateConfigName => ErrorCode::DuplicateConfigName,
            DbusError::HandleRevoked => ErrorCode::HandleRevoked,
            DbusError::Unknown => ErrorCode::Unknown,
        })
    }
}

/// Tiêm kết quả Remove để kiểm thử thứ tự mà không mở D-Bus.
pub async fn remove_then_cleanup<F: Future<Output = Result<(), DbusError>>>(
    readonly: bool,
    remove: F,
    store: &ConfigStore,
    keyring: &mut Keyring,
    name: &str,
    config_path: &str,
) -> Result<(), ApiError> {
    if readonly {
        return Err(ApiError::new(ErrorCode::ReadOnly));
    }
    remove.await?;
    let result = crate::keyring::forget(store, keyring, name)
        .await
        .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
    if !matches!(result, KeyringDelete::Deleted(_) | KeyringDelete::NotFound) {
        return Err(ApiError::new(match result {
            KeyringDelete::Locked => ErrorCode::KeyringLocked,
            KeyringDelete::ReadOnly => ErrorCode::ReadOnly,
            _ => ErrorCode::KeyringUnavailable,
        }));
    }
    store
        .update(|c| {
            c.profiles.remove(name);
            c.settings.favorites.retain(|p| p != config_path);
        })
        .map_err(|_| ApiError::new(ErrorCode::Unavailable))
}

impl AppService {
    pub fn fixture(source: &str, readonly: bool) -> Result<Self, ApiError> {
        let mut fixture = Fixture::load(source)?;
        fixture.snapshot.readonly = readonly;
        Ok(Self {
            refresh_lock: Arc::default(),
            sites_reconnecting: Arc::default(),
            sites_clock: sites_service::clock(),
            inflight: Arc::default(),
            cache: Arc::default(),
            presentation: Arc::default(),
            state: Arc::new(Mutex::new(ServiceState {
                backend: Backend::Fixture(Box::new(fixture)),
                readonly,
            })),
        })
    }

    pub async fn live(state: LiveState, readonly: bool) -> Result<Self, ApiError> {
        Self::live_with_sites_clock(state, readonly, sites_service::clock()).await
    }

    /// Tiêm đồng hồ giây để kiểm thử recovery mà không chờ thời gian thực.
    pub async fn live_with_sites_clock(
        mut state: LiveState,
        readonly: bool,
        sites_clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    ) -> Result<Self, ApiError> {
        let recovery_error = if !readonly {
            sites_service::recover(&state, &*sites_clock).await.err()
        } else {
            None
        };
        let mut config = state
            .config
            .load()
            .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
        crate::keyring::bootstrap_saved(&mut config, &mut state.keyring).await;
        if !readonly {
            state
                .config
                .update(|current| {
                    for (name, old) in &config.profiles {
                        if let Some(profile) = current.profiles.get_mut(name) {
                            if profile.remember && profile.saved.is_none() {
                                profile.saved = old.saved;
                            }
                        }
                    }
                })
                .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
        }
        let mut cache = LiveCache::default();
        cache.snapshot.readonly = readonly;
        cache.sites_recovery_error = recovery_error.clone();
        if let Some(error) = recovery_error {
            cache.snapshot.errors.push(error);
        }
        Ok(Self {
            refresh_lock: Arc::default(),
            sites_reconnecting: Arc::default(),
            sites_clock,
            inflight: Arc::default(),
            cache: Arc::new(Mutex::new(cache)),
            presentation: Arc::default(),
            state: Arc::new(Mutex::new(ServiceState {
                backend: Backend::Live(Box::new(state)),
                readonly,
            })),
        })
    }

    pub async fn delete_profile(&self, config_path: &str) -> Result<(), ApiError> {
        self.delete_profile_inner(config_path).await?;
        self.publish_after_action().await
    }

    async fn delete_profile_inner(&self, config_path: &str) -> Result<(), ApiError> {
        let mut state = self.state.lock().await;
        if state.readonly {
            return Err(ApiError::new(ErrorCode::ReadOnly));
        }
        match &mut state.backend {
            Backend::Fixture(f) => f.delete_profile(config_path),
            Backend::Live(live) => {
                let name = live
                    .coordinator
                    .view()
                    .profiles
                    .iter()
                    .find(|p| p.key.path == config_path)
                    .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?
                    .name
                    .clone();
                remove_then_cleanup(
                    false,
                    live.bus.remove_profile(config_path),
                    &live.config,
                    &mut live.keyring,
                    &name,
                    config_path,
                )
                .await?;
                let mut cache = self.cache.lock().await;
                cache.otp_reject_streak.retain(|k, _| k.path != config_path);
                cache.last_auth_error.retain(|k, _| k.path != config_path);
                cache
                    .last_profile_error
                    .retain(|k, _| k.path != config_path);
                Ok(())
            }
        }
    }

    async fn fixture_mut<T>(
        &self,
        action: impl FnOnce(&mut Fixture) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let result = {
            let mut state = self.state.lock().await;
            if state.readonly {
                return Err(ApiError::new(ErrorCode::ReadOnly));
            }
            match &mut state.backend {
                Backend::Fixture(f) => action(f)?,
                Backend::Live(_) => return Err(ApiError::new(ErrorCode::Unavailable)),
            }
        };
        self.emit(
            "state_changed",
            serde_json::to_value(self.get_snapshot().await?).expect("DTO JSON"),
        )
        .await;
        Ok(result)
    }
    pub async fn connect_profile(&self, config_path: &str) -> Result<(), ApiError> {
        self.connect_profile_inner(config_path, false).await
    }
    async fn connect_profile_inner(
        &self,
        config_path: &str,
        reconnect: bool,
    ) -> Result<(), ApiError> {
        if !reconnect
            && self
                .sites_reconnecting
                .lock()
                .expect("reconnect lock")
                .contains(config_path)
        {
            return Err(ApiError::new(ErrorCode::SitesBusy));
        }
        self.guard_mutation().await?;
        let mut state = self.state.lock().await;
        if !reconnect
            && self
                .sites_reconnecting
                .lock()
                .expect("reconnect lock")
                .contains(config_path)
        {
            return Err(ApiError::new(ErrorCode::SitesBusy));
        }
        if let Backend::Live(live) = &mut state.backend {
            let profile = live
                .coordinator
                .view()
                .profiles
                .iter()
                .find(|p| p.key.path == config_path)
                .cloned()
                .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?;
            sites_service::guard_connect(live, &profile).await?;
            if self.cache.lock().await.snapshot.sessions.iter().any(|s| {
                s.config_path.is_none()
                    && s.config_name.as_deref() == Some(&profile.name)
                    && s.phase != "done"
                    && s.phase != "ended"
            }) {
                return Err(ApiError::new(ErrorCode::SitesAmbiguousName));
            }
            let effect = live
                .coordinator
                .connect(&profile.key)
                .ok_or_else(|| ApiError::new(ErrorCode::Denied))?;
            // Xóa lỗi hiển thị trên dòng profile ngay khi lượt kết nối mới bắt đầu.
            self.cache
                .lock()
                .await
                .last_profile_error
                .remove(&profile.key);
            let auto_compat = live.config.load().ok().is_some_and(|c| {
                c.settings.extra.get("auto_compat") != Some(&serde_json::Value::Bool(false))
            });
            let bus = live.bus.clone();
            let inflight = Inflight::new(self.inflight.clone());
            drop(state);
            let previous_failure = self
                .cache
                .lock()
                .await
                .compression_failed
                .remove(&profile.key);
            let preflight = async {
                let text = bus
                    .fetch_config_text(config_path)
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                let directives = ovpn3_core::compression::scan(&text);
                if !auto_compat || directives.forbidden {
                    return (false, false);
                }
                if !bus
                    .can_allow_server_compression(config_path, rustix::process::getuid().as_raw())
                    .await
                    .unwrap_or(false)
                {
                    return (false, false);
                }
                if !directives.legacy && !previous_failure {
                    return (true, false);
                }
                (
                    false,
                    bus.allow_server_compression(config_path).await.is_ok(),
                )
            };
            let (fixable, written) =
                tokio::time::timeout(std::time::Duration::from_secs(5), preflight)
                    .await
                    .unwrap_or((false, false));
            {
                let mut cache = self.cache.lock().await;
                cache
                    .compression_fixable
                    .insert(profile.key.clone(), fixable);
                if written
                    && !cache
                        .snapshot
                        .compression_notices
                        .iter()
                        .any(|n| n.profile_path == config_path)
                {
                    cache
                        .snapshot
                        .compression_notices
                        .push(CompressionNoticeDto {
                            profile_path: config_path.into(),
                            profile_name: profile.name.clone(),
                        });
                }
            }
            let result = bus.new_tunnel(config_path).await;
            let mut state = self.state.lock().await;
            let Backend::Live(live) = &mut state.backend else {
                return Err(ApiError::new(ErrorCode::Unavailable));
            };
            let outcome = match &result {
                Ok(_) => Outcome::Ok,
                Err(DbusError::Denied) => Outcome::Denied,
                Err(DbusError::NotFound) => Outcome::Failed,
                Err(_) => Outcome::Unknown,
            };
            let effects =
                live.coordinator
                    .created(&effect.fence, outcome, result.as_ref().ok().cloned());
            let session = match result {
                Ok(s) => s,
                Err(e) => {
                    {
                        let mut cache = self.cache.lock().await;
                        if e == DbusError::NotFound {
                            cache
                                .last_profile_error
                                .insert(profile.key.clone(), "connect_failed".into());
                            if let Some(p) = cache
                                .snapshot
                                .profiles
                                .iter_mut()
                                .find(|p| p.path == config_path)
                            {
                                p.last_error_code = Some("connect_failed".into());
                            }
                        }
                        cache.snapshot.attempts = live
                            .coordinator
                            .pending_attempts()
                            .map(|a| AttemptDto {
                                attempt_id: a.id,
                                config_path: a.profile.path.clone(),
                                session_id: a.session.as_ref().map(|s| s.path.clone()),
                                phase: "unknown".into(),
                            })
                            .collect();
                        if e != DbusError::NotFound {
                            cache
                                .snapshot
                                .errors
                                .push(ApiError::new(ErrorCode::Unknown));
                        }
                    }
                    drop(state);
                    if e == DbusError::NotFound {
                        return self.publish_after_action().await;
                    }
                    self.mark_unverified().await;
                    return Err(e.into());
                }
            };
            if !effects.is_empty() {
                drop(state);
                let disconnected = bus.disconnect(&session.path).await;
                let mut state = self.state.lock().await;
                let Backend::Live(live) = &mut state.backend else {
                    return Err(ApiError::new(ErrorCode::Unavailable));
                };
                match disconnected {
                    Ok(()) | Err(DbusError::NotFound) => {
                        let mut cache = self.cache.lock().await;
                        cache
                            .disconnected_paths
                            .insert(session.path.clone(), std::time::Instant::now());
                        cache.logs.append(
                            session.clone(),
                            Some(wall_ms()),
                            ovpn3_core::event_log::SessionEventCode::Ended,
                        );
                        if let Some(epoch) = cache.epoch.clone() {
                            live.coordinator.ended(&epoch, &session);
                        }
                    }
                    Err(e) => {
                        live.coordinator
                            .cancel_failed(&profile.key, &session, Phase::Connecting);
                        drop(state);
                        let _ = self.publish_live().await;
                        return Err(e.into());
                    }
                }
                drop(state);
                return self.publish_after_action().await;
            }
            let mut cache = self.cache.lock().await;
            cache.disconnected_paths.remove(&session.path);
            cache.unsaved_password.remove(&profile.key);
            let last_error = cache.last_auth_error.get(&profile.key).cloned();
            cache.auth.remove(&session.path);
            let LiveCache { auth, .. } = &mut *cache;
            let auth = auth
                .entry(session.path.clone())
                .or_insert_with(|| LiveAuth {
                    busy: false,
                    flow: ovpn3_core::auth::AuthFlow::new(
                        session.clone(),
                        effect.fence.epoch.session_owner.clone().unwrap_or_default(),
                        effect.fence.op_id,
                        true,
                    ),
                    profile,
                    session: session.clone(),
                    round: 0,
                    slots: vec![],
                    auto_submitted: false,
                    otp_submitted: false,
                    keyring_locked_read: false,
                    can_use_saved_unbound: false,
                    username: None,
                    error_code: last_error,
                    rejection_observed: false,
                    stale_auth_failed: false,
                    failure_observed: false,
                    ever_connected: false,
                    password_written: false,
                    user_stopped: false,
                    cleanup_attempted: false,
                    web_handle: None,
                    remember: None,
                    retry: None,
                });
            let config = live
                .config
                .load()
                .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
            let _ = auth;
            let mut auth = cache.auth.remove(&session.path).expect("auth vừa tạo");
            cache.auth.insert(session.path.clone(), auth.marker());
            drop(cache);
            drop(state);
            let result = Box::pin(async {
                auth.slots = self.read_auth_slots(&bus, &auth).await?;
                let mut fields = std::collections::BTreeMap::new();
                if let Some(meta) = config.profiles.get(&auth.profile.name) {
                    let saved = SavedCredentialMeta {
                        saved: meta.saved.unwrap_or(false),
                        saved_suspect: meta.saved_suspect.unwrap_or(false),
                        auto_fill_revoked: meta.auto_fill_revoked,
                        credential_version: meta.credential_version.unwrap_or(0),
                        bound_config: meta.bound_config.as_ref().map(|b| BoundConfig {
                            path: b.path.clone(),
                            import_timestamp: b.import_timestamp,
                        }),
                    };
                    auth.username = Some(meta.username.clone());
                    auth.can_use_saved_unbound =
                        can_offer_saved(meta, &auth.profile.key, auth.error_code.as_deref());
                    let eligible: Vec<_> = auth
                        .slots
                        .iter()
                        .filter(|slot| {
                            !meta.auto_fill_revoked
                                && auth.flow.can_auto_fill(slot.purpose, &saved, &auth.profile)
                        })
                        .cloned()
                        .collect();
                    if !eligible.is_empty() {
                        let mut state = self.state.lock().await;
                        let Backend::Live(live) = &mut state.backend else {
                            return Err(ApiError::new(ErrorCode::Unavailable));
                        };
                        let secret = live.keyring.get_secret(&auth.profile.name).await;
                        match secret {
                            crate::keyring::KeyringRead::Found {
                                secret,
                                duplicate_detected,
                                ..
                            } => {
                                for slot in eligible {
                                    fields.insert(
                                        slot.name,
                                        ovpn3_core::auth::SecretString::new(
                                            if slot.hidden_input {
                                                secret.expose()
                                            } else {
                                                &meta.username
                                            }
                                            .into(),
                                        ),
                                    );
                                }
                                auth.auto_submitted = true;
                                if duplicate_detected {
                                    notice_keyring_duplicate(&mut self.cache.lock().await.snapshot);
                                }
                            }
                            crate::keyring::KeyringRead::Locked => auth.keyring_locked_read = true,
                            crate::keyring::KeyringRead::NotFound => {
                                live.config
                                    .update(|c| {
                                        if let Some(p) = c.profiles.get_mut(&auth.profile.name) {
                                            p.saved = Some(false);
                                        }
                                    })
                                    .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
                            }
                            _ => {}
                        }
                    }
                }
                self.drive_auth(&bus, &mut auth, fields, false, false).await
            })
            .await;
            self.restore_auth(auth).await;
            if let Err(e) = result {
                if e.code != ErrorCode::Canceled {
                    return Err(e);
                }
            }
            drop(inflight);
            return self.publish_after_action().await;
        }
        drop(state);
        self.fixture_mut(|f| f.connect_profile(config_path)).await
    }
    pub async fn disconnect_session(&self, session_id: &str) -> Result<(), ApiError> {
        if self.live_action("disconnect", session_id).await? {
            return self.publish_after_action().await;
        }

        self.fixture_mut(|f| f.disconnect_session(session_id)).await
    }
    pub async fn cancel_attempt(&self, config_path: &str) -> Result<(), ApiError> {
        if self.live_action("cancel", config_path).await? {
            return self.publish_after_action().await;
        }

        self.fixture_mut(|f| {
            let id = f
                .snapshot
                .attempts
                .iter()
                .find(|a| a.config_path == config_path)
                .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?
                .attempt_id;
            f.cancel_attempt(id)
        })
        .await
    }
    pub async fn submit_auth(
        &self,
        session_id: &str,
        round: u64,
        fields: std::collections::BTreeMap<String, String>,
        remember: bool,
    ) -> Result<(), ApiError> {
        self.guard_mutation().await?;
        if fields.values().any(|v| v.is_empty()) {
            return Err(ApiError::new(ErrorCode::InvalidInput));
        }
        let mut state = self.state.lock().await;
        if let Backend::Live(live) = &mut state.backend {
            let bus = live.bus.clone();
            let mut cache = self.cache.lock().await;
            let auth = cache
                .auth
                .get(session_id)
                .ok_or_else(|| ApiError::new(ErrorCode::HandleRevoked))?;
            if !auth.flow.is_active() || auth.user_stopped {
                return Err(ApiError::new(ErrorCode::Canceled));
            }
            if auth.busy || auth.round != round || auth.slots.is_empty() {
                return Err(ApiError::new(ErrorCode::HandleRevoked));
            }
            if fields.is_empty()
                || fields
                    .keys()
                    .any(|name| !auth.slots.iter().any(|s| &s.name == name))
            {
                return Err(ApiError::new(ErrorCode::InvalidInput));
            }
            let mut auth = cache.auth.remove(session_id).expect("auth đã kiểm tra");
            cache.auth.insert(session_id.into(), auth.marker());
            drop(cache);
            drop(state);
            let fields = fields
                .into_iter()
                .map(|(k, v)| (k, ovpn3_core::auth::SecretString::new(v)))
                .collect();
            let result = Box::pin(self.drive_auth(&bus, &mut auth, fields, remember, true)).await;
            self.restore_auth(auth).await;
            if let Err(e) = result {
                if e.code != ErrorCode::Canceled {
                    return Err(e);
                }
            }
            self.emit("clear_secret_inputs", serde_json::json!({}))
                .await;
            return self.publish_after_action().await;
        }
        drop(state);
        let fields: Vec<_> = fields.into_values().map(zeroize::Zeroizing::new).collect();
        self.fixture_mut(|f| {
            let secret = ovpn3_core::auth::SecretString::new(
                fields
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            f.submit_auth(session_id, round, secret)?;
            if remember {
                if let Some(path) = f
                    .snapshot
                    .sessions
                    .iter()
                    .find(|s| s.session_id == session_id)
                    .and_then(|s| s.config_path.clone())
                {
                    if let Some(p) = f.snapshot.profiles.iter_mut().find(|p| p.path == path) {
                        p.saved = true;
                    }
                }
            }
            Ok(())
        })
        .await?;
        self.emit("clear_secret_inputs", serde_json::json!({}))
            .await;
        Ok(())
    }
    async fn auth_alive(&self, auth: &LiveAuth) -> Result<(), ApiError> {
        let cache = self.cache.lock().await;
        if cache
            .auth
            .get(&auth.session.path)
            .is_some_and(|a| a.session == auth.session && a.flow.is_active() && !a.user_stopped)
        {
            Ok(())
        } else {
            Err(ApiError::new(ErrorCode::Canceled))
        }
    }
    async fn read_auth_slots(
        &self,
        bus: &OpenVpnBus,
        auth: &LiveAuth,
    ) -> Result<Vec<ovpn3_dbus::auth_queue::PendingSlot>, ApiError> {
        for attempt in 0..3 {
            self.auth_alive(auth).await?;
            let result = bus.fetch_pending_slots(&auth.session.path).await;
            self.auth_alive(auth).await?;
            match result {
                Ok(slots) => return Ok(slots),
                Err(DbusError::Unavailable) if attempt < 2 => {}
                Err(e) => return Err(e.into()),
            }
        }
        Err(ApiError::new(ErrorCode::Unavailable))
    }
    async fn restore_auth(&self, mut auth: LiveAuth) {
        let mut cache = self.cache.lock().await;
        if cache
            .auth
            .get(&auth.session.path)
            .is_some_and(|a| a.session == auth.session && a.flow.is_active() && !a.user_stopped)
        {
            auth.busy = false;
            update_web_handle(&mut auth);
            cache.auth.insert(auth.session.path.clone(), auth);
        } else if let Some(marker) = cache.auth.get_mut(&auth.session.path) {
            marker.busy = false;
        }
    }
    async fn drive_auth(
        &self,
        bus: &OpenVpnBus,
        auth: &mut LiveAuth,
        fields: std::collections::BTreeMap<String, ovpn3_core::auth::SecretString>,
        remember: bool,
        clear_error: bool,
    ) -> Result<(), ApiError> {
        let mut auth_errors = HashMap::new();
        let mut profile_errors = HashMap::new();
        for slot in auth
            .slots
            .clone()
            .into_iter()
            .filter(|s| fields.contains_key(&s.name))
        {
            self.auth_alive(auth).await?;
            let value = &fields[&slot.name];
            let result = provide_live_slot(
                bus,
                &mut auth_errors,
                &mut profile_errors,
                auth,
                &slot,
                ovpn3_core::auth::SecretString::new(value.expose().into()),
                clear_error,
            )
            .await;
            self.auth_alive(auth).await?;
            if let Err(e) = result {
                if e.code != ErrorCode::Unavailable {
                    return Err(e);
                }
                let slots = self.read_auth_slots(bus, auth).await?;
                if slots
                    .iter()
                    .any(|s| s.group == slot.group && s.id == slot.id)
                {
                    auth.slots = slots;
                    auth.flow.advance_round();
                    auth.round += 1;
                    return Ok(());
                }
            }
            if clear_error {
                auth.error_code = None;
                let mut cache = self.cache.lock().await;
                cache.last_auth_error.remove(&auth.profile.key);
                cache.last_profile_error.remove(&auth.profile.key);
            }
            if matches!(
                slot.purpose,
                ovpn3_core::enums::SlotPurpose::ChallengeStatic
                    | ovpn3_core::enums::SlotPurpose::ChallengeDynamic
            ) {
                auth.otp_submitted = true;
            }
            if clear_error && slot.purpose == ovpn3_core::enums::SlotPurpose::VpnCredentials {
                auth.remember = Some(remember);
                if slot.hidden_input {
                    auth.flow.pending_save(
                        remember,
                        ovpn3_core::auth::SecretString::new(value.expose().into()),
                    );
                } else {
                    auth.username = Some(value.expose().into());
                    let mut state = self.state.lock().await;
                    if let Backend::Live(live) = &mut state.backend {
                        live.config
                            .update(|c| {
                                c.profiles
                                    .entry(auth.profile.name.clone())
                                    .or_default()
                                    .username = value.expose().into();
                            })
                            .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
                    }
                }
            }
        }
        auth.slots = self.read_auth_slots(bus, auth).await?;
        if auth.slots.is_empty() {
            let mut state = self.state.lock().await;
            let Backend::Live(live) = &mut state.backend else {
                return Err(ApiError::new(ErrorCode::Unavailable));
            };
            let start = !live
                .coordinator
                .start_round(&auth.session, auth.round)
                .is_empty();
            drop(state);
            self.auth_alive(auth).await?;
            if start {
                let result = bus
                    .ready_and_connect_checked(&auth.session.path, || async {
                        self.auth_alive(auth).await.is_ok()
                    })
                    .await;
                self.auth_alive(auth).await?;
                match result {
                    Err(DbusError::ReadyMissingCredentials) => {
                        auth.slots = self.read_auth_slots(bus, auth).await?
                    }
                    Err(DbusError::Unavailable) => {
                        auth.slots = self.read_auth_slots(bus, auth).await?;
                        return Err(DbusError::Unavailable.into());
                    }
                    other => other?,
                }
            }
        }
        auth.flow.advance_round();
        auth.round += 1;
        Ok(())
    }
    async fn credentials(&self, name: &str, saved: bool) -> Result<(), ApiError> {
        self.fixture_mut(|f| {
            let p = f
                .snapshot
                .profiles
                .iter_mut()
                .find(|p| p.name == name)
                .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?;
            p.saved = saved;
            p.saved_suspect = false;
            Ok(())
        })
        .await
    }
    pub async fn retry_keyring_save(&self, profile_name: &str) -> Result<(), ApiError> {
        self.guard_mutation().await?;
        let mut state = self.state.lock().await;
        if let Backend::Live(live) = &mut state.backend {
            let mut cache = self.cache.lock().await;
            let auth = cache
                .auth
                .values_mut()
                .find(|a| a.profile.name == profile_name && a.retry.is_some())
                .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?;
            let pending = auth.retry.take().expect("Vừa kiểm tra");
            let backup = ovpn3_core::auth::PendingSave {
                session: pending.session.clone(),
                remember: pending.remember,
                secret: ovpn3_core::auth::SecretString::new(pending.secret.expose().into()),
            };
            let bound = crate::config_store::BoundConfig {
                path: auth.profile.key.path.clone(),
                import_timestamp: auth.profile.key.import_timestamp,
            };
            let result = crate::keyring::save_connected(
                &live.config,
                &mut live.keyring,
                profile_name,
                bound,
                pending,
            )
            .await
            .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
            if !matches!(
                result,
                crate::keyring::KeyringWrite::Saved { .. } | crate::keyring::KeyringWrite::Partial
            ) {
                auth.retry = Some(backup);
                let error = ApiError::new(if result == crate::keyring::KeyringWrite::Locked {
                    ErrorCode::KeyringLocked
                } else {
                    ErrorCode::KeyringUnavailable
                });
                drop(cache);
                drop(state);
                self.publish_after_action().await?;
                return Err(error);
            }
            auth.password_written = true;
            if result == crate::keyring::KeyringWrite::Partial {
                notice_keyring_duplicate(&mut cache.snapshot);
            }
            drop(cache);
            drop(state);
            return self.publish_after_action().await;
        }
        drop(state);
        self.credentials(profile_name, true).await
    }
    pub async fn use_credentials_once(&self, profile_name: &str) -> Result<(), ApiError> {
        self.guard_mutation().await?;
        let state = self.state.lock().await;
        if matches!(state.backend, Backend::Live(_)) {
            for auth in self
                .cache
                .lock()
                .await
                .auth
                .values_mut()
                .filter(|a| a.profile.name == profile_name)
            {
                auth.retry = None;
                // Người dùng đã chọn không lưu, nên không nhắc "chưa được lưu" khi VPN ngắt sau này.
                auth.remember = None;
                auth.keyring_locked_read = false;
            }
            drop(state);
            return self.publish_after_action().await;
        }
        drop(state);
        self.credentials(profile_name, false).await
    }
    pub async fn save_credentials(
        &self,
        config_path: &str,
        username: &str,
        password: Option<ovpn3_core::auth::SecretString>,
    ) -> Result<(), ApiError> {
        self.guard_mutation().await?;
        if username.trim().is_empty()
            || username.contains(['\0', '\r', '\n'])
            || password
                .as_ref()
                .is_some_and(|p| p.expose().contains(['\0', '\r', '\n']))
        {
            return Err(ApiError::new(ErrorCode::InvalidInput));
        }
        let username = username.trim();
        let password = password.filter(|p| !p.expose().is_empty());
        let mut state = self.state.lock().await;
        if let Backend::Live(live) = &mut state.backend {
            let profile = live
                .coordinator
                .view()
                .profiles
                .iter()
                .find(|p| p.key.path == config_path)
                .cloned()
                .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?;
            let cache = self.cache.lock().await;
            if live
                .coordinator
                .pending_attempts()
                .any(|a| a.profile.path == config_path)
                || cache.snapshot.sessions.iter().any(|s| {
                    s.config_path.as_deref() == Some(config_path)
                        && matches!(s.phase.as_str(), "connecting" | "waiting" | "reconnecting")
                })
                || cache
                    .auth
                    .values()
                    .any(|a| a.profile.key.path == config_path && a.retry.is_some())
            {
                return Err(ApiError::new(ErrorCode::InvalidInput));
            }
            drop(cache);
            let config = live
                .config
                .load()
                .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
            if password.is_none()
                && !config
                    .profiles
                    .get(&profile.name)
                    .is_some_and(|p| p.saved == Some(true))
            {
                return Err(ApiError::new(ErrorCode::InvalidInput));
            }
            live.config
                .guard_write()
                .map_err(|_| ApiError::new(ErrorCode::ReadOnly))?;
            // P2-1: kiểm tra ghi config.json bằng đúng đường update nguyên tử trước khi đụng Keyring.
            live.config
                .update(|_| {})
                .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
            let replacing = password.is_some();
            if let Some(secret) = password {
                match live.keyring.save_secret(&profile.name, secret).await {
                    crate::keyring::KeyringWrite::Saved { .. } => {}
                    crate::keyring::KeyringWrite::Partial => {
                        notice_keyring_duplicate(&mut self.cache.lock().await.snapshot);
                    }
                    crate::keyring::KeyringWrite::Locked => {
                        return Err(ApiError::new(ErrorCode::KeyringLocked))
                    }
                    _ => return Err(ApiError::new(ErrorCode::KeyringUnavailable)),
                }
            }
            live.config
                .update(|c| {
                    let p = c.profiles.entry(profile.name.clone()).or_default();
                    p.username = username.into();
                    if replacing {
                        p.saved = Some(true);
                        p.remember = true;
                        p.auto_fill_revoked = false;
                        p.saved_suspect = Some(false);
                        p.credential_version =
                            Some(p.credential_version.unwrap_or(0).saturating_add(1));
                        p.bound_config = Some(crate::config_store::BoundConfig {
                            path: profile.key.path.clone(),
                            import_timestamp: profile.key.import_timestamp,
                        });
                        p.password = None;
                    }
                })
                .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
            if replacing {
                let mut cache = self.cache.lock().await;
                cache.otp_reject_streak.remove(&profile.key);
                cache.last_auth_error.remove(&profile.key);
                cache.last_profile_error.remove(&profile.key);
                cache.auth.retain(|_, auth| {
                    auth.profile.key != profile.key
                        || !matches!(
                            auth.error_code.as_deref(),
                            Some("auth_rejected" | "auth_rejected_otp" | "auth_rejected_otp_twice")
                        )
                });
            }
            drop(state);
            let _ = self.publish_after_action().await;
            return Ok(());
        }
        drop(state);
        self.fixture_mut(|f| {
            if f.snapshot
                .attempts
                .iter()
                .any(|a| a.config_path == config_path)
                || f.snapshot.sessions.iter().any(|s| {
                    s.config_path.as_deref() == Some(config_path)
                        && matches!(s.phase.as_str(), "connecting" | "waiting" | "reconnecting")
                })
            {
                return Err(ApiError::new(ErrorCode::InvalidInput));
            }
            if password.is_some()
                && f.snapshot
                    .auth_prompts
                    .iter()
                    .any(|p| p.keyring_locked_profile.as_deref() == Some(config_path))
            {
                return Err(ApiError::new(ErrorCode::KeyringLocked));
            }
            let p = f
                .snapshot
                .profiles
                .iter_mut()
                .find(|p| p.path == config_path)
                .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?;
            if password.is_none() && !p.saved {
                return Err(ApiError::new(ErrorCode::InvalidInput));
            }
            p.username = Some(username.into());
            if password.is_some() {
                p.saved = true;
                p.saved_suspect = false;
                p.can_auto_fill = true;
            }
            Ok(())
        })
        .await
    }
    pub async fn forget_credentials(&self, profile_name: &str) -> Result<(), ApiError> {
        match self.live_action("forget", profile_name).await {
            Ok(true) => return self.publish_after_action().await,
            Err(error) => {
                // Forget đã thu hồi metadata trước thao tác Keyring, kể cả khi xóa thất bại.
                let _ = self.publish_after_action().await;
                return Err(error);
            }
            Ok(false) => {}
        }

        self.credentials(profile_name, false).await
    }
    pub async fn preview_ovpn_file(
        &self,
        path: &str,
    ) -> Result<crate::dto::OvpnPreviewDto, ApiError> {
        use std::io::Read;
        let file = std::fs::File::open(path).map_err(|_| ApiError::new(ErrorCode::NotFound))?;
        let mut bytes = zeroize::Zeroizing::new(Vec::new());
        file.take(ovpn3_core::ovpn_meta::MAX_IMPORT_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| ApiError::new(ErrorCode::InvalidInput))?;
        let meta = ovpn3_core::ovpn_meta::parse(&bytes).map_err(|e| match e {
            ovpn3_core::ovpn_meta::ImportError::ExternalFileRefs(names) => {
                ApiError::external_file_refs(&names)
            }
            _ => ApiError::new(ErrorCode::InvalidInput),
        })?;
        let path = std::path::Path::new(path);
        let sites = ovpn3_core::sites::domains(
            std::str::from_utf8(&bytes).map_err(|_| ApiError::new(ErrorCode::InvalidInput))?,
        );
        Ok(crate::dto::OvpnPreviewDto {
            sites,
            filename: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            suggested_name: path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            remotes: meta
                .remotes
                .iter()
                .map(|r| format!("{}:{} ({})", r.host, r.port, r.proto))
                .collect(),
            auth_user_pass: meta.auth_user_pass,
            static_challenge: meta.static_challenge,
        })
    }
    pub async fn import_profile(&self, name: &str, path: &str) -> Result<String, ApiError> {
        self.import_profile_with_sites(name, path, vec![]).await
    }
    pub async fn import_profile_with_sites(
        &self,
        name: &str,
        path: &str,
        sites: Vec<String>,
    ) -> Result<String, ApiError> {
        let sites = ovpn3_core::sites::validated(&sites)
            .map_err(|_| ApiError::new(ErrorCode::InvalidInput))?;
        self.guard_mutation().await?;
        self.preview_ovpn_file(path).await?;
        let state = self.state.lock().await;
        if let Backend::Live(live) = &state.backend {
            use std::io::Read;
            let mut bytes = zeroize::Zeroizing::new(Vec::new());
            std::fs::File::open(path)
                .map_err(|_| ApiError::new(ErrorCode::NotFound))?
                .take(ovpn3_core::ovpn_meta::MAX_IMPORT_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| ApiError::new(ErrorCode::InvalidInput))?;
            ovpn3_core::ovpn_meta::parse(&bytes).map_err(|e| match e {
                ovpn3_core::ovpn_meta::ImportError::ExternalFileRefs(names) => {
                    ApiError::external_file_refs(&names)
                }
                _ => ApiError::new(ErrorCode::InvalidInput),
            })?;
            let text =
                std::str::from_utf8(&bytes).map_err(|_| ApiError::new(ErrorCode::InvalidInput))?;
            let existing = ovpn3_core::sites::domains(text);
            let managed: Vec<_> = sites
                .into_iter()
                .filter(|h| !existing.contains(h))
                .collect();
            if existing.len() + managed.len() > ovpn3_core::sites::MAX_SITES {
                return Err(ApiError::new(ErrorCode::InvalidInput));
            }
            let updated = zeroize::Zeroizing::new(ovpn3_core::sites::rewrite(text, &[], &managed));
            ovpn3_core::ovpn_meta::parse(updated.as_bytes())
                .map_err(|_| ApiError::new(ErrorCode::InvalidInput))?;
            let result = if managed.is_empty() {
                sites_service::recover(live, &*self.sites_clock).await?;
                live.bus
                    .import_profile(name, &updated)
                    .await
                    .map_err(ApiError::from)
            } else {
                sites_service::import_with_sites(live, name, &updated, managed, &*self.sites_clock)
                    .await
            };
            drop(state);
            self.publish_after_action().await?;
            return result;
        }
        drop(state);
        self.fixture_mut(|f| f.import_profile(name)).await
    }
    pub async fn toggle_favorite(&self, profile_name: &str) -> Result<(), ApiError> {
        if self.live_action("favorite", profile_name).await? {
            return self.publish_after_action().await;
        }

        self.fixture_mut(|f| {
            let path = f
                .snapshot
                .profiles
                .iter()
                .find(|p| p.name == profile_name)
                .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?
                .path
                .clone();
            f.toggle_favorite(&path)
        })
        .await
    }
    pub async fn save_settings(&self, settings: crate::dto::SettingsDto) -> Result<(), ApiError> {
        self.guard_mutation().await?;
        let mut state = self.state.lock().await;
        if let Backend::Live(live) = &mut state.backend {
            live.config
                .update(|c| {
                    c.settings.theme = settings.theme.clone();
                    c.settings.language = settings.language.clone();
                    c.settings.minimize_to_tray = settings.minimize_to_tray;
                    c.settings.favorites = settings.favorites.clone();
                })
                .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
            drop(state);
            self.publish_after_action().await?;
        } else {
            drop(state);
            self.fixture_mut(|f| f.save_settings(settings)).await?;
        }
        self.emit(
            "theme_or_lang_changed",
            serde_json::to_value(self.get_snapshot().await?.settings).expect("DTO JSON"),
        )
        .await;
        Ok(())
    }
    pub async fn set_autostart(&self, enabled: bool) -> Result<(), ApiError> {
        self.guard_mutation().await?;
        let state = self.state.lock().await;
        if let Backend::Live(live) = &state.backend {
            let path = live
                .config
                .path
                .parent()
                .and_then(|p| p.parent())
                .ok_or_else(|| ApiError::new(ErrorCode::Unavailable))?
                .join("autostart/openvpn3-gui.desktop");
            if enabled {
                std::fs::create_dir_all(path.parent().expect("Thư mục autostart"))
                    .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
                std::fs::write(path, "[Desktop Entry]\nType=Application\nName=ovpn3-gui\nExec=/usr/bin/openvpn3-gui --minimized\n").map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
            } else if let Err(e) = std::fs::remove_file(path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    return Err(ApiError::new(ErrorCode::Unavailable));
                }
            }
            drop(state);
            return self.publish_after_action().await;
        }
        drop(state);
        self.fixture_mut(|f| f.set_autostart(enabled)).await
    }
    pub async fn set_list_browse_mode(&self, enabled: bool) -> Result<(), ApiError> {
        let snapshot = {
            let mut state = self.state.lock().await;
            match &mut state.backend {
                Backend::Live(_) => {
                    let mut cache = self.cache.lock().await;
                    cache.snapshot.list_browse_mode = enabled;
                    cache.snapshot.recommended_layout =
                        if !enabled && cache.snapshot.layout_count == 1 {
                            "hero"
                        } else {
                            "list"
                        }
                        .into();
                    cache.snapshot.clone()
                }
                Backend::Fixture(f) => {
                    f.set_list_browse_mode(enabled);
                    f.snapshot.clone()
                }
            }
        };
        self.emit(
            "state_changed",
            serde_json::to_value(snapshot).expect("DTO JSON"),
        )
        .await;
        Ok(())
    }
    pub async fn open_external_https(&self, url: &str) -> Result<(), ApiError> {
        self.guard_mutation().await?;
        let validated = ovpn3_core::auth::validate_open_url(url)
            .map_err(|_| ApiError::new(ErrorCode::InvalidInput))?;
        match &self.state.lock().await.backend {
            Backend::Fixture(_) => Ok(()),
            Backend::Live(_) => {
                let bus = zbus::Connection::session()
                    .await
                    .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
                ovpn3_dbus::portal::open_https_uri(&bus, "", &validated)
                    .await
                    .map_err(Into::into)
            }
        }
    }
    pub async fn get_logs(
        &self,
        session_id: Option<&str>,
        redacted: bool,
    ) -> Result<crate::dto::LogsResponseDto, ApiError> {
        match &self.state.lock().await.backend {
            Backend::Fixture(f) => Ok(crate::dto::LogsResponseDto {
                entries: f
                    .logs
                    .entries
                    .iter()
                    .filter(|e| session_id.is_none() || e.session_id.as_deref() == session_id)
                    .cloned()
                    .collect(),
                redacted,
            }),
            Backend::Live(_) => Ok(LogsResponseDto {
                entries: self
                    .cache
                    .lock()
                    .await
                    .logs
                    .events()
                    .iter()
                    .filter(|e| session_id.is_none_or(|id| id == e.session.path))
                    .map(|e| LogEntryDto {
                        sequence: e.sequence,
                        timestamp_ms: e.timestamp,
                        alias: e.alias.clone(),
                        code: format!("{:?}", e.code).to_lowercase(),
                        session_id: Some(e.session.path.clone()),
                    })
                    .collect(),
                redacted,
            }),
        }
    }
    pub async fn export_logs_text(
        &self,
        session_id: Option<&str>,
        sequences: Vec<u64>,
        redacted: bool,
    ) -> Result<String, ApiError> {
        Ok(self
            .get_logs(session_id, redacted)
            .await?
            .entries
            .iter()
            .filter(|e| sequences.contains(&e.sequence))
            .map(|e| format!("{} {} {}", e.sequence, e.alias, e.code))
            .collect::<Vec<_>>()
            .join("\n"))
    }
    pub async fn clear_logs(&self, session_id: Option<&str>) -> Result<(), ApiError> {
        self.guard_mutation().await?;
        let state = self.state.lock().await;
        if matches!(state.backend, Backend::Live(_)) {
            let mut cache = self.cache.lock().await;
            if let Some(id) = session_id {
                let sessions: Vec<_> = cache
                    .logs
                    .events()
                    .iter()
                    .filter(|e| e.session.path == id)
                    .map(|e| e.session.clone())
                    .collect();
                for session in sessions {
                    cache.logs.remove(&session);
                }
            } else {
                cache.logs.clear();
            }
        } else {
            drop(state);
            self.fixture_mut(|f| f.clear_logs(session_id)).await?;
        }
        let sink = self.presentation.lock().await.sink.clone();
        if let Some(sink) = sink {
            sink.emit(
                "logs",
                "log_cleared",
                serde_json::json!({"session_id": session_id}),
            );
        }
        Ok(())
    }

    pub async fn set_event_sink(&self, sink: Arc<dyn EventSink>) {
        self.presentation.lock().await.sink = Some(sink);
    }

    pub async fn get_telemetry_windows(&self) -> Result<crate::dto::TelemetryTickDto, ApiError> {
        match &self.state.lock().await.backend {
            Backend::Fixture(f) => Ok(f.telemetry.clone()),
            Backend::Live(_) => Ok(self.cache.lock().await.telemetry.clone()),
        }
    }

    pub async fn get_snapshot(&self) -> Result<crate::dto::AppSnapshotDto, ApiError> {
        match &self.state.lock().await.backend {
            Backend::Fixture(f) => Ok(f.snapshot.clone()),
            Backend::Live(_) => Ok(self.cache.lock().await.snapshot.clone()),
        }
    }

    /// Đọc lại trực tiếp từ daemon (dùng cho nút Tải lại và Ctrl+R) rồi trả snapshot mới nhất.
    pub async fn refresh_snapshot(&self) -> Result<crate::dto::AppSnapshotDto, ApiError> {
        let is_live = matches!(self.state.lock().await.backend, Backend::Live(_));
        if is_live {
            self.refresh_live().await?;
            self.emit_snapshot().await?;
        }
        self.get_snapshot().await
    }

    async fn emit(&self, event: &str, payload: serde_json::Value) {
        if event == "state_changed" {
            let mut comparable = payload.clone();
            if self.presentation.lock().await.hidden {
                strip_snapshot_metrics(&mut comparable);
            }
            if let Some(object) = comparable.as_object_mut() {
                object.remove("seq");
                object.remove("verified_at_ms");
            }
            let mut cache = self.cache.lock().await;
            if cache.last_emitted_snapshot.as_ref() == Some(&comparable) {
                return;
            }
            cache.last_emitted_snapshot = Some(comparable);
        }
        let sink = self.presentation.lock().await.sink.clone();
        if let Some(sink) = sink {
            sink.emit("main", event, payload);
        }
    }

    pub async fn cancel_attempt_by_id(&self, id: u64) -> Result<(), ApiError> {
        self.guard_mutation().await?;
        let path = {
            let state = self.state.lock().await;
            if let Backend::Live(live) = &state.backend {
                Some(
                    live.coordinator
                        .pending_attempts()
                        .find(|a| a.id == id)
                        .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?
                        .profile
                        .path
                        .clone(),
                )
            } else {
                None
            }
        };
        if let Some(path) = path {
            return self.cancel_attempt(&path).await;
        }
        {
            let mut state = self.state.lock().await;
            if state.readonly {
                return Err(ApiError::new(ErrorCode::ReadOnly));
            }
            match &mut state.backend {
                Backend::Fixture(f) => f.cancel_attempt(id)?,
                Backend::Live(_) => return Err(ApiError::new(ErrorCode::Unavailable)),
            }
        }
        self.emit(
            "state_changed",
            serde_json::to_value(self.get_snapshot().await?).expect("DTO JSON"),
        )
        .await;
        Ok(())
    }

    pub async fn set_main_visible(&self, visible: bool) -> Result<(), ApiError> {
        self.presentation.lock().await.hidden = !visible;
        if !visible {
            let mut cache = self.cache.lock().await;
            if let Some(previous) = cache.last_emitted_snapshot.as_mut() {
                strip_snapshot_metrics(previous);
            }
        }
        if visible {
            self.cache.lock().await.last_emitted_snapshot = None;
            self.emit_snapshot().await?;
            let windows = self.get_telemetry_windows().await?;
            self.emit(
                "telemetry_tick",
                serde_json::to_value(windows).expect("DTO JSON"),
            )
            .await;
        }
        Ok(())
    }

    /// Đồng hồ được tiêm để test không cần đợi 60 giây hoặc mở socket.
    pub async fn sample_fixture_telemetry(&self, ts_ms: u64) -> Result<(), ApiError> {
        let tick = {
            let mut state = self.state.lock().await;
            let Backend::Fixture(f) = &mut state.backend else {
                return Err(ApiError::new(ErrorCode::InvalidInput));
            };
            for session in &mut f.telemetry.sessions {
                session.points.push(crate::dto::TelemetryPointDto {
                    ts_ms,
                    down_bps: session.down_bps,
                    up_bps: session.up_bps,
                });
                if session.points.len() > 60 {
                    session.points.drain(..session.points.len() - 60);
                }
            }
            f.telemetry.clone()
        };
        let hidden = self.presentation.lock().await.hidden;
        if !hidden {
            self.emit(
                "telemetry_tick",
                serde_json::to_value(tick).expect("DTO JSON"),
            )
            .await;
        }
        Ok(())
    }

    pub async fn request_quit(&self, interactive: bool) -> QuitOutcome {
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            self.request_quit_inner(interactive),
        )
        .await
        .unwrap_or(QuitOutcome::Finished {
            quitted: true,
            cancelled: vec![],
            inflight_ok: false,
        })
    }
    async fn request_quit_inner(&self, interactive: bool) -> QuitOutcome {
        let mut state = self.state.lock().await;
        match &mut state.backend {
            Backend::Fixture(f) => {
                if interactive && !f.snapshot.attempts.is_empty() {
                    let ids: Vec<_> = f.snapshot.attempts.iter().map(|a| a.attempt_id).collect();
                    drop(state);
                    self.emit(
                        "quit_confirm_requested",
                        serde_json::json!({"attempt_ids": ids}),
                    )
                    .await;
                    return QuitOutcome::Aborted;
                }
                let attempts = std::mem::take(&mut f.snapshot.attempts);
                let mut cancelled = vec![];
                for attempt in attempts {
                    if let Some(id) = attempt.session_id {
                        if !f
                            .snapshot
                            .sessions
                            .iter()
                            .any(|s| s.session_id == id && s.phase == "connected")
                        {
                            f.snapshot.sessions.retain(|s| s.session_id != id);
                            f.snapshot.auth_prompts.retain(|p| p.session_id != id);
                            f.telemetry.sessions.retain(|s| s.session_id != id);
                            cancelled.push(id);
                        }
                    }
                }
                f.set_list_browse_mode(f.snapshot.list_browse_mode);
                QuitOutcome::Finished {
                    quitted: true,
                    cancelled,
                    inflight_ok: true,
                }
            }
            Backend::Live(live) => {
                let mut ids: Vec<_> = live.coordinator.pending_attempts().map(|a| a.id).collect();
                ids.sort_unstable();
                if interactive && !ids.is_empty() {
                    drop(state);
                    self.emit(
                        "quit_confirm_requested",
                        serde_json::json!({"attempt_ids": ids}),
                    )
                    .await;
                    return QuitOutcome::Aborted;
                }
                let bus = live.bus.clone();
                let effects = live.coordinator.request_quit();
                let paths: Vec<_> = effects
                    .into_iter()
                    .filter_map(|e| e.session.map(|s| s.path))
                    .collect();
                {
                    let mut cache = self.cache.lock().await;
                    for auth in cache
                        .auth
                        .values_mut()
                        .filter(|a| paths.contains(&a.session.path))
                    {
                        auth.user_stopped = true;
                        auth.flow.cancel();
                        auth.slots.clear();
                        auth.retry = None;
                        auth.web_handle = None;
                    }
                }
                drop(state);
                lifecycle::request_quit(
                    false,
                    paths,
                    |_| true,
                    |path| {
                        let bus = bus.clone();
                        async move {
                            let _ = bus.disconnect(&path).await;
                        }
                    },
                    || async {
                        while self.inflight.load(std::sync::atomic::Ordering::SeqCst) != 0 {
                            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                        }
                        true
                    },
                )
                .await
            }
        }
    }

    #[cfg(unix)]
    pub async fn wait_for_sigterm(&self) -> std::io::Result<QuitOutcome> {
        use tokio::signal::unix::{signal, SignalKind};
        let mut signal = signal(SignalKind::terminate())?;
        signal.recv().await;
        Ok(self.request_quit(false).await)
    }
}

/// Coordinator loại các attempt đã từng kết nối trước khi trả effect hủy.
pub async fn terminate_coordinator<C, CF>(
    coordinator: &mut Coordinator,
    mut execute: C,
) -> QuitOutcome
where
    C: FnMut(Effect) -> CF,
    CF: Future<Output = ()>,
{
    let effects = coordinator.request_quit();
    let names = effects
        .iter()
        .filter_map(|e| e.session.as_ref().map(|s| s.path.clone()))
        .collect();
    let mut effects = effects.into_iter();
    lifecycle::request_quit(
        false,
        names,
        |_| true,
        move |_| execute(effects.next().expect("Mỗi tên tương ứng một effect")),
        || async { true },
    )
    .await
}

impl AppService {
    async fn guard_mutation(&self) -> Result<(), ApiError> {
        if self.state.lock().await.readonly {
            Err(ApiError::new(ErrorCode::ReadOnly))
        } else {
            Ok(())
        }
    }
    async fn live_action(&self, action: &str, target: &str) -> Result<bool, ApiError> {
        self.guard_mutation().await?;
        let mut state = self.state.lock().await;
        let Backend::Live(live) = &mut state.backend else {
            return Ok(false);
        };
        match action {
            "disconnect" => {
                let (session, prev_phase) = live
                    .coordinator
                    .view()
                    .sessions
                    .iter()
                    .find(|s| s.reference.path == target)
                    .map(|s| (s.reference.clone(), s.phase))
                    .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?;
                if let Some(auth) = self.cache.lock().await.auth.get_mut(target) {
                    auth.user_stopped = true;
                }
                if live.coordinator.disconnect(&session).is_some() {
                    match live.bus.disconnect(target).await {
                        Ok(()) | Err(DbusError::NotFound) => {
                            let mut cache = self.cache.lock().await;
                            if let Some(auth) = cache.auth.get_mut(target) {
                                auth.flow.cancel();
                                auth.slots.clear();
                                auth.web_handle = None;
                                auth.retry = None;
                            }
                            cache
                                .disconnected_paths
                                .insert(target.into(), std::time::Instant::now());
                            if let Some(epoch) = cache.epoch.clone() {
                                cache.logs.append(
                                    session.clone(),
                                    Some(wall_ms()),
                                    ovpn3_core::event_log::SessionEventCode::Ended,
                                );
                                live.coordinator.ended(&epoch, &session);
                            }
                        }
                        Err(e) => {
                            live.coordinator.disconnect_failed(&session, prev_phase);
                            return Err(e.into());
                        }
                    }
                }
            }
            "cancel" => {
                let (key, attempt_session) = live
                    .coordinator
                    .pending_attempts()
                    .find(|a| a.profile.path == target)
                    .map(|a| (a.profile.clone(), a.session.clone()))
                    .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?;
                let prev_phase = attempt_session
                    .as_ref()
                    .and_then(|s| {
                        live.coordinator
                            .view()
                            .sessions
                            .iter()
                            .find(|x| &x.reference == s)
                            .map(|x| x.phase)
                    })
                    .unwrap_or(Phase::Connecting);
                for auth in self
                    .cache
                    .lock()
                    .await
                    .auth
                    .values_mut()
                    .filter(|a| a.profile.key == key)
                {
                    auth.user_stopped = true;
                }
                if let Some(effect) = live.coordinator.cancel(&key) {
                    if let Some(s) = effect.session {
                        match live.bus.disconnect(&s.path).await {
                            Ok(()) | Err(DbusError::NotFound) => {
                                let mut cache = self.cache.lock().await;
                                cache
                                    .disconnected_paths
                                    .insert(s.path.clone(), std::time::Instant::now());
                                if let Some(epoch) = cache.epoch.clone() {
                                    cache.logs.append(
                                        s.clone(),
                                        Some(wall_ms()),
                                        ovpn3_core::event_log::SessionEventCode::Ended,
                                    );
                                    live.coordinator.ended(&epoch, &s);
                                }
                            }
                            Err(e) => {
                                live.coordinator.cancel_failed(&key, &s, prev_phase);
                                return Err(e.into());
                            }
                        }
                    }
                }
                let mut cache = self.cache.lock().await;
                cache.last_auth_error.remove(&key);
                cache.last_profile_error.remove(&key);
                for auth in cache.auth.values_mut().filter(|a| a.profile.key == key) {
                    auth.flow.cancel();
                    auth.slots.clear();
                    auth.retry = None;
                    auth.web_handle = None;
                    auth.error_code = None;
                }
            }
            "favorite" => {
                let path = live
                    .coordinator
                    .view()
                    .profiles
                    .iter()
                    .find(|p| p.name == target)
                    .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?
                    .key
                    .path
                    .clone();
                live.config
                    .update(|c| {
                        if c.settings.favorites.contains(&path) {
                            c.settings.favorites.retain(|p| p != &path);
                        } else {
                            c.settings.favorites.push(path);
                        }
                    })
                    .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
            }
            "forget" => {
                let keys: Vec<_> = live
                    .coordinator
                    .view()
                    .profiles
                    .iter()
                    .filter(|p| p.name == target)
                    .map(|p| p.key.clone())
                    .collect();
                for auth in self
                    .cache
                    .lock()
                    .await
                    .auth
                    .values_mut()
                    .filter(|a| a.profile.name == target)
                {
                    auth.flow.forget();
                    auth.retry = None;
                    auth.error_code = None;
                }
                let result = crate::keyring::forget(&live.config, &mut live.keyring, target)
                    .await
                    .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
                if !matches!(result, KeyringDelete::Deleted(_) | KeyringDelete::NotFound) {
                    return Err(ApiError::new(if result == KeyringDelete::Locked {
                        ErrorCode::KeyringLocked
                    } else {
                        ErrorCode::KeyringUnavailable
                    }));
                }
                let mut cache = self.cache.lock().await;
                for key in &keys {
                    cache.otp_reject_streak.remove(key);
                    cache.last_auth_error.remove(key);
                    cache.last_profile_error.remove(key);
                }
            }
            _ => return Err(ApiError::new(ErrorCode::InvalidInput)),
        }
        Ok(true)
    }
    async fn publish_after_action(&self) -> Result<(), ApiError> {
        let _ = self.publish_live().await;
        Ok(())
    }
    async fn publish_live(&self) -> Result<(), ApiError> {
        self.refresh_live().await?;
        self.emit(
            "state_changed",
            serde_json::to_value(self.get_snapshot().await?).expect("DTO JSON"),
        )
        .await;
        Ok(())
    }
    /// Kiểm tra unique owner trước và sau lượt đọc; chấp nhận cold-start activation (`None -> Some`).
    pub async fn refresh_live(&self) -> Result<(), ApiError> {
        self.refresh_live_mode(true).await
    }
    async fn refresh_live_mode(&self, refresh_configs: bool) -> Result<(), ApiError> {
        let _refresh = self.refresh_lock.lock().await;
        let mut result = Box::pin(self.refresh_live_inner(refresh_configs)).await;
        if matches!(result, Ok(false)) {
            result = Box::pin(self.refresh_live_inner(refresh_configs)).await;
        }
        let result = match result {
            Ok(true) => Ok(()),
            Ok(false) => Err(ApiError::new(ErrorCode::Unavailable)),
            Err(e) => Err(e),
        };
        if result.is_err() {
            {
                let mut cache = self.cache.lock().await;
                if refresh_configs {
                    cache.config_refresh_failed = true;
                    cache.config_retry_after =
                        Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
                }
                if cache.snapshot.verified_at_ms.is_none()
                    && !cache
                        .snapshot
                        .errors
                        .iter()
                        .any(|e| e.code == ErrorCode::Unavailable)
                {
                    cache
                        .snapshot
                        .errors
                        .push(ApiError::new(ErrorCode::Unavailable));
                }
            }
            self.mark_unverified().await;
        }
        if result.is_ok() {
            self.emit_new_logs().await;
        }
        result
    }
    async fn mark_unverified(&self) {
        self.cache.lock().await.snapshot.freshness = "unverified".into();
        let _ = self.emit_snapshot().await;
    }
    /// `Ok(false)`: có mutation xen vào nên lượt đọc này đã cũ, cần đọc lại.
    async fn refresh_live_inner(&self, refresh_configs: bool) -> Result<bool, ApiError> {
        let mut state = self.state.lock().await;
        let readonly = state.readonly;
        let Backend::Live(live) = &mut state.backend else {
            return Ok(true);
        };
        let pending_sites = !readonly && sites_service::has_journal(live)?;
        let recovery_error = if pending_sites {
            sites_service::recover(live, &*self.sites_clock).await.err()
        } else {
            None
        };
        {
            let mut cache = self.cache.lock().await;
            if let Some(previous) = cache.sites_recovery_error.take() {
                cache.snapshot.errors.retain(|e| *e != previous);
            }
            cache.sites_recovery_error = recovery_error.clone();
            if let Some(error) = recovery_error {
                if !cache.snapshot.errors.contains(&error) {
                    cache.snapshot.errors.push(error);
                }
            }
        }
        // Recovery có thể vừa dọn object; đọc lại danh sách ngay trong cùng lượt refresh.
        let refresh_configs = refresh_configs || pending_sites;
        let bus = live.bus.clone();
        let previous_profiles = live.coordinator.view().profiles.clone();
        let previous_sessions = live.coordinator.view().sessions.clone();
        let app_created = live.coordinator.view().app_created_sessions.clone();
        let slot_fences: Vec<_> = self
            .cache
            .lock()
            .await
            .auth
            .values()
            .filter(|a| a.flow.is_active() && !a.busy)
            .map(|a| (a.session.clone(), a.round))
            .collect();
        drop(state);
        let before_cfg = if refresh_configs {
            match bus.get_name_owner(ovpn3_dbus::client::CONFIG).await {
                Ok(owner) => owner,
                Err(e) => {
                    {
                        let mut cache = self.cache.lock().await;
                        cache.config_refresh_failed = true;
                        cache.config_retry_after =
                            Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
                    }
                    return Err(e.into());
                }
            }
        } else {
            None
        };
        let before_sess = bus.get_name_owner(ovpn3_dbus::client::SESSIONS).await?;
        let profiles = if refresh_configs {
            match bus.fetch_available_configs().await {
                Ok(list) => list.into_iter().map(|c| c.reference).collect::<Vec<_>>(),
                Err(e) => {
                    {
                        let mut cache = self.cache.lock().await;
                        cache.config_refresh_failed = true;
                        cache.config_retry_after =
                            Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
                    }
                    return Err(e.into());
                }
            }
        } else {
            previous_profiles
        };
        let mut sessions = bus.fetch_available_sessions().await?;
        // Danh sách thiếu phiên do app tạo: hỏi thẳng object để phân biệt đã mất với đọc sót.
        for old in previous_sessions
            .iter()
            .filter(|s| app_created.contains(&s.reference))
        {
            if !sessions.iter().any(|s| s.path == old.reference.path) {
                match bus.session_created(&old.reference.path).await {
                    Ok(created) if created == old.reference.session_created => {
                        let details = match bus.session_details(&old.reference.path).await {
                            Ok(details) => details,
                            Err(DbusError::NotFound) => continue,
                            Err(e) => return Err(e.into()),
                        };
                        sessions.push(ovpn3_dbus::session_mgr::SessionSnapshot {
                            path: old.reference.path.clone(),
                            config_path: old.profile.as_ref().map(|k| k.path.clone()),
                            access: old.access,
                            details: Some(details),
                        });
                    }
                    Ok(_) | Err(DbusError::NotFound) => {}
                    Err(e) => return Err(e.into()),
                }
            }
        }
        let mut pending_slots = HashMap::new();
        for (reference, round) in slot_fences {
            if sessions.iter().any(|s| {
                s.path == reference.path
                    && s.details.as_ref().is_some_and(|d| {
                        matches!(
                            ovpn3_core::enums::to_phase(d.status.0, d.status.1)
                                .unwrap_or(Phase::Waiting),
                            Phase::Waiting | Phase::AuthFailed | Phase::Failed
                        )
                    })
            }) {
                let mut result = Err(DbusError::Unavailable);
                for _ in 0..3 {
                    result = bus.fetch_pending_slots(&reference.path).await;
                    if !matches!(result, Err(DbusError::Unavailable)) {
                        break;
                    }
                }
                // Phiên mất giữa hai lần đọc: đọc lại để lượt sau kết luận bằng danh sách mới.
                if matches!(result, Err(DbusError::NotFound))
                    && bus.session_created(&reference.path).await == Err(DbusError::NotFound)
                {
                    let rejected = sessions.iter().any(|s| {
                        s.path == reference.path
                            && s.details.as_ref().is_some_and(|d| {
                                matches!(
                                    ovpn3_core::enums::to_phase(d.status.0, d.status.1),
                                    Some(Phase::AuthFailed | Phase::Failed)
                                )
                            })
                    });
                    if !rejected {
                        return Ok(false);
                    }
                }
                pending_slots.insert(reference.path.clone(), (reference, round, result));
            }
        }
        let after_cfg = if refresh_configs {
            match bus.get_name_owner(ovpn3_dbus::client::CONFIG).await {
                Ok(owner) => owner,
                Err(e) => {
                    {
                        let mut cache = self.cache.lock().await;
                        cache.config_refresh_failed = true;
                        cache.config_retry_after =
                            Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
                    }
                    return Err(e.into());
                }
            }
        } else {
            self.cache
                .lock()
                .await
                .epoch
                .as_ref()
                .and_then(|e| e.config_owner.clone())
        };
        let after_sess = bus.get_name_owner(ovpn3_dbus::client::SESSIONS).await?;
        let epoch = resolve_refresh_epoch(before_cfg, before_sess, after_cfg, after_sess)?;
        let mut state = self.state.lock().await;
        let Backend::Live(live) = &mut state.backend else {
            return Ok(true);
        };
        // Một mutation có thể hoàn thành trong lúc đọc D-Bus ngoài khóa.
        // Không để lượt đọc cũ xóa tunnel vừa được NewTunnel trả về hoặc hoàn tác Cancel.
        if live.coordinator.view().sessions != previous_sessions {
            return Ok(false);
        }
        let mut cache = self.cache.lock().await;
        if cache.epoch.as_ref() != Some(&epoch) {
            let config_changed = cache
                .epoch
                .as_ref()
                .is_none_or(|prev| prev.bus != epoch.bus)
                || (epoch.config_owner.is_some()
                    && cache.last_config_owner.is_some()
                    && cache.last_config_owner != epoch.config_owner);
            let session_changed = cache.epoch.as_ref().is_none_or(|prev| {
                prev.bus != epoch.bus || prev.session_owner != epoch.session_owner
            });
            live.coordinator.rebind(epoch.clone());
            if config_changed {
                cache.metadata.clear();
            }
            if session_changed {
                cache.auth.clear();
                cache.snapshot.auth_prompts.clear();
            }
            cache.epoch = Some(epoch.clone());
        }
        if epoch.config_owner.is_some() {
            cache.last_config_owner = epoch.config_owner.clone();
        }
        // P2-3: ẩn các object path app vừa ngắt thành công cho tới khi daemon bỏ liệt kê hoặc hết 10 giây.
        let now_inst = std::time::Instant::now();
        cache.disconnected_paths.retain(|path, ts| {
            sessions.iter().any(|s| &s.path == path)
                && now_inst.saturating_duration_since(*ts) < std::time::Duration::from_secs(10)
        });
        let sessions: Vec<_> = sessions
            .into_iter()
            .filter(|s| !cache.disconnected_paths.contains_key(&s.path))
            .collect();

        cache
            .metadata
            .retain(|key, _| profiles.iter().any(|p| &p.key == key));
        cache
            .last_profile_error
            .retain(|key, _| profiles.iter().any(|p| &p.key == key));
        cache
            .otp_reject_streak
            .retain(|key, _| profiles.iter().any(|p| &p.key == key));
        if refresh_configs {
            for p in &profiles {
                if !cache.metadata.contains_key(&p.key) {
                    let meta = match live.bus.fetch_config_text(&p.key.path).await {
                        Ok(text) => text.map(zeroize::Zeroizing::new).and_then(|t| {
                            cache
                                .site_domains
                                .insert(p.key.clone(), ovpn3_core::sites::domains(&t));
                            ovpn3_core::ovpn_meta::parse(t.as_bytes()).ok()
                        }),
                        Err(e) => {
                            cache.config_refresh_failed = true;
                            return Err(e.into());
                        }
                    };
                    cache.metadata.insert(p.key.clone(), meta);
                }
            }
            cache.config_refresh_failed = false;
            cache.config_retry_after = None;
        }
        let core_sessions: Vec<_> = sessions
            .iter()
            .map(|s| {
                if s.details.is_none() {
                    if let Some(old) = live
                        .coordinator
                        .view()
                        .sessions
                        .iter()
                        .find(|o| o.reference.path == s.path)
                    {
                        let mut preserved = old.clone();
                        preserved.access = s.access;
                        return preserved;
                    }
                }
                Session {
                    reference: s.details.as_ref().map(|d| d.reference.clone()).unwrap_or(
                        SessionRef {
                            path: s.path.clone(),
                            session_created: 0,
                        },
                    ),
                    profile: ovpn3_core::model::profile_for_session(
                        &profiles,
                        s.config_path.as_deref(),
                        s.details.as_ref().map(|d| d.config_name.as_str()),
                    )
                    .map(|p| p.key.clone()),
                    phase: s
                        .details
                        .as_ref()
                        .and_then(|d| ovpn3_core::enums::to_phase(d.status.0, d.status.1))
                        .unwrap_or(Phase::Waiting),
                    access: s.access,
                }
            })
            .collect();
        let old = live.coordinator.view().sessions.clone();
        for s in &old {
            if !core_sessions
                .iter()
                .any(|n| n.reference == s.reference && n.phase != Phase::Done)
            {
                // Phiên Done còn được liệt kê đã báo lý do ở lượt trước, không gán lại cho lượt kết nối mới.
                if let Some(auth) = cache.auth.get(&s.reference.path) {
                    if !auth.user_stopped && s.phase != Phase::Done {
                        let key = auth.profile.key.clone();
                        let code = if auth.ever_connected {
                            "connection_dropped"
                        } else {
                            "connect_failed"
                        };
                        let unsaved = auth.remember == Some(true) && !auth.password_written;
                        cache
                            .last_profile_error
                            .entry(key.clone())
                            .or_insert_with(|| code.into());
                        if unsaved {
                            cache.unsaved_password.insert(key);
                        }
                    }
                }
                // Phiên còn trong danh sách với Done được ghi log ở vòng đổi trạng thái bên dưới.
                if s.phase != Phase::Done
                    && !core_sessions.iter().any(|n| n.reference == s.reference)
                {
                    cache.logs.append(
                        s.reference.clone(),
                        Some(wall_ms()),
                        ovpn3_core::event_log::SessionEventCode::Ended,
                    );
                }
                live.coordinator.ended(&epoch, &s.reference);
            }
        }
        for s in core_sessions.iter().filter(|s| s.phase == Phase::Done) {
            live.coordinator.ended(&epoch, &s.reference);
        }
        cache.seq += 1;
        live.coordinator.snapshot(
            &epoch,
            cache.seq,
            profiles.clone(),
            core_sessions.clone(),
            Coverage::Complete,
        );
        let now = cache.start.elapsed().as_secs_f64();
        for s in &core_sessions {
            if old
                .iter()
                .find(|o| o.reference == s.reference)
                .is_none_or(|o| o.phase != s.phase)
            {
                use ovpn3_core::event_log::SessionEventCode as C;
                let code = match s.phase {
                    Phase::Connected => C::Connected,
                    Phase::Done => C::Ended,
                    Phase::Waiting => C::Waiting,
                    Phase::Reconnecting => C::Reconnecting,
                    Phase::AuthFailed => C::Denied,
                    _ => continue,
                };
                cache
                    .logs
                    .append(s.reference.clone(), Some(wall_ms()), code);
            }
            if old.iter().any(|o| {
                o.reference == s.reference
                    && o.phase == Phase::Connected
                    && s.phase != Phase::Connected
            }) {
                live.coordinator.reconnect(&s.reference, now);
            }
            let counters = sessions
                .iter()
                .find(|d| d.path == s.reference.path)
                .and_then(|s| s.details.as_ref())
                .and_then(|d| {
                    Some((
                        u64::try_from(*d.statistics.get("BYTES_IN")?).ok()?,
                        u64::try_from(*d.statistics.get("BYTES_OUT")?).ok()?,
                    ))
                });
            live.coordinator.metrics(
                &epoch,
                &s.reference,
                now,
                if s.phase == Phase::Connected {
                    counters
                } else {
                    None
                },
            );
        }
        cache.telemetry.sessions = core_sessions
            .iter()
            .map(|s| {
                let d = sessions
                    .iter()
                    .find(|x| x.path == s.reference.path)
                    .and_then(|x| x.details.as_ref());
                let rx_bytes = d
                    .and_then(|d| d.statistics.get("BYTES_IN"))
                    .and_then(|v| u64::try_from(*v).ok());
                let tx_bytes = d
                    .and_then(|d| d.statistics.get("BYTES_OUT"))
                    .and_then(|v| u64::try_from(*v).ok());
                let points: Vec<_> = live
                    .coordinator
                    .telemetry()
                    .samples(&s.reference)
                    .iter()
                    .map(|p| TelemetryPointDto {
                        ts_ms: (p.timestamp * 1000.) as u64,
                        down_bps: p.down,
                        up_bps: p.up,
                    })
                    .collect();
                SessionTelemetryDto {
                    session_id: s.reference.path.clone(),
                    rx_bytes,
                    tx_bytes,
                    down_bps: points.last().and_then(|p| p.down_bps),
                    up_bps: points.last().and_then(|p| p.up_bps),
                    points,
                }
            })
            .collect();
        let mut partial_save = false;
        let mut cleanup_requests = Vec::new();
        for session in &core_sessions {
            // P2-2: đọc pending slots TRƯỚC khi đánh giá AuthFailed.
            if let Some(auth) = cache.auth.get_mut(&session.reference.path) {
                if auth.busy {
                    continue;
                }
                if matches!(
                    session.phase,
                    Phase::Waiting | Phase::AuthFailed | Phase::Failed
                ) && session.access == Access::Current
                    && auth.flow.is_active()
                    && !auth.busy
                {
                    let Some((reference, round, result)) =
                        pending_slots.remove(&session.reference.path)
                    else {
                        return Ok(false);
                    };
                    if reference != auth.session || round != auth.round {
                        return Ok(false);
                    }
                    match result {
                        Ok(slots) => {
                            let changed = auth
                                .slots
                                .iter()
                                .map(|s| (s.group.code(), s.id))
                                .collect::<Vec<_>>()
                                != slots
                                    .iter()
                                    .map(|s| (s.group.code(), s.id))
                                    .collect::<Vec<_>>();
                            if changed {
                                auth.flow.advance_round();
                                auth.round += 1;
                                auth.slots = slots;
                                update_web_handle(auth);
                            }
                        }
                        Err(DbusError::NotFound)
                            if matches!(session.phase, Phase::AuthFailed | Phase::Failed) =>
                        {
                            auth.slots.clear();
                        }
                        Err(e) => return Err(e.into()),
                    }
                }
                if session.phase != Phase::AuthFailed {
                    auth.stale_auth_failed = false;
                    auth.rejection_observed = false;
                } else if !auth.slots.is_empty() {
                    // UNVERIFIED live: AuthFailed kèm slot chờ là prompt (vd. dynamic challenge), không phải từ chối.
                    auth.stale_auth_failed = true;
                }
            }

            let LiveCache {
                auth,
                last_auth_error,
                last_profile_error,
                otp_reject_streak,
                compression_failed,
                compression_fixable,
                ..
            } = &mut *cache;
            if let Some(auth) = auth.get_mut(&session.reference.path) {
                if auth.busy {
                    continue;
                }
                let key = auth.profile.key.clone();
                let is_genuine_auth_failed = session.phase == Phase::AuthFailed
                    && auth.slots.is_empty()
                    && !auth.stale_auth_failed;
                if is_genuine_auth_failed {
                    let mut two_otp_rejections = false;
                    if auth.auto_submitted && !readonly {
                        // Phiên có OTP cần 2 lần từ chối liên tiếp chưa kết nối mới đánh dấu saved_suspect.
                        let mark_suspect = if auth.otp_submitted {
                            let count = otp_reject_streak.entry(key.clone()).or_insert(0);
                            *count = count.saturating_add(1);
                            if *count >= 2 {
                                otp_reject_streak.remove(&key);
                                two_otp_rejections = true;
                                true
                            } else {
                                false
                            }
                        } else {
                            true
                        };
                        if mark_suspect {
                            live.config
                                .update(|c| {
                                    if let Some(p) = c.profiles.get_mut(&auth.profile.name) {
                                        p.saved_suspect = Some(true);
                                    }
                                })
                                .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
                        }
                        auth.auto_submitted = false;
                    }
                    if !auth.rejection_observed {
                        let reason = if two_otp_rejections {
                            "auth_rejected_otp_twice"
                        } else if auth.otp_submitted {
                            "auth_rejected_otp"
                        } else {
                            "auth_rejected"
                        };
                        last_auth_error.insert(key.clone(), reason.into());
                        last_profile_error.insert(key.clone(), reason.into());
                        auth.error_code = Some(reason.into());
                        auth.rejection_observed = true;
                    }
                } else if session.phase == Phase::Failed {
                    if !auth.failure_observed {
                        let reason = sessions
                            .iter()
                            .find(|s| s.path == session.reference.path)
                            .and_then(|s| s.details.as_ref())
                            .and_then(|d| d.failure_reason);
                        let code = match reason {
                            Some(ovpn3_dbus::session_mgr::FailureReason::CompressionBlocked) => {
                                compression_failed.insert(key.clone());
                                if compression_fixable.get(&key).copied().unwrap_or(false) {
                                    "compression_blocked"
                                } else {
                                    "compression_locked"
                                }
                            }
                            None => "connect_failed",
                        };
                        last_profile_error.insert(key.clone(), code.into());
                    }
                } else if session.phase == Phase::Connected {
                    last_auth_error.remove(&key);
                    last_profile_error.remove(&key);
                    otp_reject_streak.remove(&key);
                    // Xóa cờ auto_submitted ngay khi kết nối thành công để lỗi về sau không đánh dấu nhầm.
                    auth.auto_submitted = false;
                    auth.ever_connected = true;
                }
                auth.failure_observed = session.phase == Phase::Failed;
                if session.phase == Phase::Connected && !readonly {
                    auth.error_code = None;
                    if auth.remember == Some(false) {
                        let _ = crate::keyring::forget_password(
                            &live.config,
                            &mut live.keyring,
                            &auth.profile.name,
                        )
                        .await;
                        auth.remember = None;
                    }
                    if let Some(pending) = auth.flow.on_session_connected(&session.reference) {
                        let backup = ovpn3_core::auth::PendingSave {
                            session: pending.session.clone(),
                            remember: pending.remember,
                            secret: ovpn3_core::auth::SecretString::new(
                                pending.secret.expose().into(),
                            ),
                        };
                        let bound = crate::config_store::BoundConfig {
                            path: auth.profile.key.path.clone(),
                            import_timestamp: auth.profile.key.import_timestamp,
                        };
                        let result = crate::keyring::save_connected(
                            &live.config,
                            &mut live.keyring,
                            &auth.profile.name,
                            bound,
                            pending,
                        )
                        .await
                        .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
                        if result == crate::keyring::KeyringWrite::Partial {
                            partial_save = true;
                        }
                        if !matches!(
                            result,
                            crate::keyring::KeyringWrite::Saved { .. }
                                | crate::keyring::KeyringWrite::Partial
                        ) {
                            auth.retry = Some(backup);
                        } else {
                            auth.password_written = true;
                            auth.retry = None;
                        }
                    }
                    // U-14: đăng nhập thành công xóa saved_suspect bất kể lựa chọn ghi nhớ; chỉ ghi đĩa khi giá trị đổi.
                    if live.config.load().ok().and_then(|c| {
                        c.profiles
                            .get(&auth.profile.name)
                            .and_then(|p| p.saved_suspect)
                    }) == Some(true)
                    {
                        live.config
                            .update(|c| {
                                if let Some(p) = c.profiles.get_mut(&auth.profile.name) {
                                    p.saved_suspect = Some(false);
                                }
                            })
                            .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
                    }
                }
                if (is_genuine_auth_failed
                    || (session.phase == Phase::Failed && auth.slots.is_empty()))
                    && !readonly
                    && live
                        .coordinator
                        .view()
                        .app_created_sessions
                        .contains(&session.reference)
                    && !auth.cleanup_attempted
                {
                    auth.cleanup_attempted = true;
                    cleanup_requests.push(session.reference.clone());
                }
                if matches!(session.phase, Phase::Done | Phase::Disconnecting) {
                    auth.flow.cancel();
                    auth.slots.clear();
                    auth.web_handle = None;
                    auth.retry = None;
                }
            }
        }
        if partial_save {
            notice_keyring_duplicate(&mut cache.snapshot);
        }
        cache
            .auth
            .retain(|_, a| core_sessions.iter().any(|s| s.reference == a.session));
        // Đọc ConfigStore SAU mọi cập nhật save_connected / saved_suspect để snapshot không trễ 1 nhịp.
        let mut config = live
            .config
            .load()
            .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
        let mut favorites = vec![];
        for value in &config.settings.favorites {
            let matches: Vec<_> = profiles
                .iter()
                .filter(|p| &p.key.path == value || &p.name == value)
                .map(|p| p.key.path.clone())
                .collect();
            if matches.is_empty() {
                favorites.push(value.clone());
            } else {
                favorites.extend(matches);
            }
        }
        favorites.sort();
        favorites.dedup();
        if favorites != config.settings.favorites {
            if !readonly {
                live.config
                    .update(|c| c.settings.favorites = favorites.clone())
                    .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
            }
            config.settings.favorites = favorites;
        }
        let profile_dtos = profiles
            .iter()
            .map(|p| {
                let saved = config.profiles.get(&p.name);
                let meta = cache.metadata.get(&p.key).and_then(|m| m.as_ref());
                let active_conn = sessions
                    .iter()
                    .find(|s| s.config_path.as_deref() == Some(p.key.path.as_str()))
                    .and_then(|s| s.details.as_ref())
                    .map(|d| &d.connected_to);
                let server = meta
                    .and_then(|m| m.remotes.first())
                    .map(|r| r.host.clone())
                    .or_else(|| {
                        active_conn
                            .map(|c| c.1.trim())
                            .filter(|h| !h.is_empty())
                            .map(str::to_owned)
                    });
                let protocol = meta
                    .and_then(|m| m.remotes.first())
                    .map(|r| r.proto.clone())
                    .or_else(|| {
                        active_conn
                            .map(|c| c.0.trim())
                            .filter(|proto| !proto.is_empty())
                            .map(str::to_owned)
                    });
                ProfileDto {
                    id: p.key.path.clone(),
                    path: p.key.path.clone(),
                    name: p.name.clone(),
                    usable: p.usable,
                    site_count: cache.site_domains.get(&p.key).map_or(0, |d| {
                        d.iter().collect::<std::collections::HashSet<_>>().len()
                    }),
                    favorite: config.settings.favorites.contains(&p.key.path)
                        || config.settings.favorites.contains(&p.name),
                    remember: saved.is_some_and(|m| m.remember),
                    can_auto_fill: saved.is_some_and(|m| {
                        m.saved == Some(true)
                            && m.saved_suspect != Some(true)
                            && !m.auto_fill_revoked
                            && m.bound_config.as_ref().is_some_and(|b| {
                                b.path == p.key.path && b.import_timestamp == p.key.import_timestamp
                            })
                    }),
                    saved: saved.and_then(|p| p.saved).unwrap_or(false),
                    saved_suspect: saved.and_then(|p| p.saved_suspect).unwrap_or(false),
                    password_not_saved: cache.last_profile_error.contains_key(&p.key)
                        && cache.unsaved_password.contains(&p.key),
                    last_error_code: cache.last_profile_error.get(&p.key).cloned(),
                    username: saved.map(|p| p.username.clone()).filter(|u| !u.is_empty()),
                    server,
                    protocol,
                    auth_kind: if meta.is_some_and(|m| m.auth_user_pass) {
                        "user_password"
                    } else {
                        "unknown"
                    }
                    .into(),
                }
            })
            .collect();
        cache
            .dns_checked
            .retain(|key, _| core_sessions.iter().any(|s| s.reference == *key));
        for s in &core_sessions {
            if s.phase != Phase::Connected || cache.dns_checked.contains_key(&s.reference) {
                continue;
            }
            let Some(key) = s.profile.as_ref() else {
                continue;
            };
            if !config.vpn_sites.get(&key.path).is_some_and(|p| {
                p.import_timestamp == key.import_timestamp && !p.domains.is_empty()
            }) {
                continue;
            }
            let Some(device) = sessions
                .iter()
                .find(|d| d.path == s.reference.path)
                .and_then(|s| s.details.as_ref())
                .map(|d| d.device_name.as_str())
            else {
                continue;
            };
            if sessions
                .iter()
                .find(|d| d.path == s.reference.path)
                .and_then(|d| d.config_path.as_deref())
                != Some(key.path.as_str())
            {
                continue;
            }
            if !device.is_empty()
                && device
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
            {
                if let Ok(index) =
                    std::fs::read_to_string(format!("/sys/class/net/{device}/ifindex"))
                {
                    if let Ok(index) = index.trim().parse::<i32>() {
                        if let Ok(has_dns) = live.bus.link_has_dns(index).await {
                            cache.dns_checked.insert(s.reference.clone(), !has_dns);
                        }
                    }
                }
            }
        }
        let session_dtos = core_sessions
            .iter()
            .map(|s| {
                let d = sessions
                    .iter()
                    .find(|d| d.path == s.reference.path)
                    .and_then(|s| s.details.as_ref());
                let telem = cache
                    .telemetry
                    .sessions
                    .iter()
                    .find(|t| t.session_id == s.reference.path);
                let connected_to = d.and_then(|d| {
                    let host = d.connected_to.1.trim();
                    if host.is_empty() {
                        None
                    } else if d.connected_to.2 > 0 {
                        Some(format!("{host}:{}", d.connected_to.2))
                    } else {
                        Some(host.to_string())
                    }
                });
                let device_name = d
                    .map(|d| d.device_name.trim())
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned);
                let config_name = d
                    .map(|d| d.config_name.trim())
                    .filter(|name| !name.is_empty())
                    .map(str::to_owned)
                    .or_else(|| {
                        s.profile
                            .as_ref()
                            .and_then(|key| profiles.iter().find(|p| &p.key == key))
                            .map(|p| p.name.clone())
                    });
                let session_created = d.map(|d| d.reference.session_created).filter(|&ts| ts > 0);
                if d.is_none() {
                    if let Some(previous) = cache
                        .snapshot
                        .sessions
                        .iter()
                        .find(|o| o.session_id == s.reference.path)
                    {
                        let mut preserved = previous.clone();
                        preserved.access_unverified = true;
                        preserved.can_stop = false;
                        return preserved;
                    }
                }
                SessionDto {
                    sites_pending: s.profile.as_ref().is_some_and(|key| {
                        config
                            .vpn_sites
                            .get(&key.path)
                            .is_some_and(|p| p.import_timestamp == key.import_timestamp)
                            && sessions
                                .iter()
                                .find(|raw| raw.path == s.reference.path)
                                .and_then(|raw| raw.config_path.as_deref())
                                .is_some_and(|raw| raw != key.path)
                    }),
                    sites_no_dns: cache.dns_checked.get(&s.reference) == Some(&true),
                    access_unverified: d.is_none(),
                    session_id: s.reference.path.clone(),
                    config_path: s.profile.as_ref().map(|p| p.path.clone()),
                    config_name,
                    phase: phase_name(s.phase).into(),
                    device_name,
                    connected_to,
                    session_created,
                    is_external: !live
                        .coordinator
                        .view()
                        .app_created_sessions
                        .contains(&s.reference),
                    can_stop: s.access == Access::Current,
                    rx_bytes: telem.and_then(|t| t.rx_bytes),
                    tx_bytes: telem.and_then(|t| t.tx_bytes),
                    down_bps: telem.and_then(|t| t.down_bps),
                    up_bps: telem.and_then(|t| t.up_bps),
                }
            })
            .collect();
        let prompts = cache
            .auth
            .values()
            .filter(|a| !a.slots.is_empty())
            .map(|a| auth_prompt(a, a.keyring_locked_read))
            .collect();
        cache.snapshot.auth_prompts = prompts;
        cache.snapshot.pending_keyring_save = cache
            .auth
            .values()
            .find(|a| a.retry.is_some())
            .map(|a| a.profile.name.clone());
        cache.snapshot.freshness = if cache.config_refresh_failed {
            "unverified"
        } else {
            "verified"
        }
        .into();
        cache.snapshot.verified_at_ms = Some(wall_ms());
        cache
            .snapshot
            .errors
            .retain(|e| e.code != ErrorCode::Unavailable);
        let view = live.coordinator.view();
        cache.snapshot.profiles = profile_dtos;
        cache.snapshot.sessions = session_dtos;
        cache.snapshot.attempts = live
            .coordinator
            .pending_attempts()
            .map(|a| AttemptDto {
                attempt_id: a.id,
                config_path: a.profile.path.clone(),
                session_id: a.session.as_ref().map(|s| s.path.clone()),
                phase: if a.outcome == Some(Outcome::Unknown) {
                    "unknown"
                } else {
                    "connecting"
                }
                .into(),
            })
            .collect();
        cache.snapshot.layout_count = view.layout_count();
        cache.snapshot.recommended_layout = match if cache.snapshot.list_browse_mode {
            LayoutMode::List
        } else {
            view.recommended_layout()
        } {
            LayoutMode::Hero => "hero",
            LayoutMode::List => "list",
        }
        .into();
        cache.snapshot.settings = SettingsDto {
            theme: config.settings.theme,
            language: config.settings.language,
            minimize_to_tray: config.settings.minimize_to_tray,
            favorites: config.settings.favorites,
        };
        cache
            .snapshot
            .app_notices
            .retain(|n| *n == AppNoticeCode::KeyringDuplicate);
        if config.profiles.values().any(|p| p.password.is_some()) {
            cache
                .snapshot
                .app_notices
                .push(AppNoticeCode::PlaintextLeft);
        }
        cache.snapshot.autostart_enabled = live
            .config
            .path
            .parent()
            .and_then(|p| p.parent())
            .is_some_and(|p| p.join("autostart/openvpn3-gui.desktop").is_file());
        cache.snapshot.readonly = readonly;
        drop(cache);
        drop(state);
        let had_cleanup = !cleanup_requests.is_empty();
        for reference in cleanup_requests {
            let result = bus.disconnect(&reference.path).await;
            if matches!(result, Ok(()) | Err(DbusError::NotFound)) {
                let mut state = self.state.lock().await;
                let Backend::Live(live) = &mut state.backend else {
                    continue;
                };
                let mut cache = self.cache.lock().await;
                if let Some(auth) = cache.auth.get_mut(&reference.path) {
                    if auth.session != reference {
                        continue;
                    }
                    auth.flow.cancel();
                    auth.slots.clear();
                    auth.web_handle = None;
                    auth.retry = None;
                }
                cache
                    .disconnected_paths
                    .insert(reference.path.clone(), std::time::Instant::now());
                cache.logs.append(
                    reference.clone(),
                    Some(wall_ms()),
                    ovpn3_core::event_log::SessionEventCode::Ended,
                );
                live.coordinator.ended(&epoch, &reference);
            }
        }
        if had_cleanup {
            return Box::pin(self.refresh_live_inner(false)).await;
        }
        Ok(true)
    }
}

fn strip_snapshot_metrics(value: &mut serde_json::Value) {
    if let Some(sessions) = value.get_mut("sessions").and_then(|v| v.as_array_mut()) {
        for session in sessions {
            if let Some(object) = session.as_object_mut() {
                for key in ["rx_bytes", "tx_bytes", "down_bps", "up_bps"] {
                    object.remove(key);
                }
            }
        }
    }
}
fn notice_keyring_duplicate(snapshot: &mut AppSnapshotDto) {
    if !snapshot
        .app_notices
        .contains(&AppNoticeCode::KeyringDuplicate)
    {
        snapshot.app_notices.push(AppNoticeCode::KeyringDuplicate);
    }
}
/// Kiểm tra tính nhất quán owner trước/sau khi đọc D-Bus; chấp nhận kích hoạt cold-start (`None -> Some`).
pub fn resolve_refresh_epoch(
    before_cfg: Option<String>,
    before_sess: Option<String>,
    after_cfg: Option<String>,
    after_sess: Option<String>,
) -> Result<Epoch, ApiError> {
    if (before_cfg.is_some() && after_cfg != before_cfg)
        || (before_sess.is_some() && after_sess != before_sess)
    {
        return Err(ApiError::new(ErrorCode::Unavailable));
    }
    Ok(Epoch {
        bus: 0,
        config_owner: after_cfg,
        session_owner: after_sess,
    })
}
fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Ready => "ready",
        Phase::Waiting => "waiting",
        Phase::Connecting => "connecting",
        Phase::Connected => "connected",
        Phase::Reconnecting => "reconnecting",
        Phase::Paused => "paused",
        Phase::Resuming => "resuming",
        Phase::Disconnecting => "disconnecting",
        Phase::Failed => "failed",
        Phase::AuthFailed => "auth_failed",
        Phase::Done => "done",
    }
}

async fn provide_live_slot(
    bus: &OpenVpnBus,
    last_auth_error: &mut HashMap<ProfileKey, String>,
    last_profile_error: &mut HashMap<ProfileKey, String>,
    auth: &mut LiveAuth,
    slot: &ovpn3_dbus::auth_queue::PendingSlot,
    secret: ovpn3_core::auth::SecretString,
    clear_error: bool,
) -> Result<(), ApiError> {
    if !auth.flow.is_active() {
        return Err(ApiError::new(ErrorCode::Canceled));
    }
    let owner = bus
        .get_name_owner(ovpn3_dbus::client::SESSIONS)
        .await?
        .ok_or_else(|| ApiError::new(ErrorCode::HandleRevoked))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let handle = auth
        .flow
        .issue_handle(uuid::Uuid::new_v4(), now.saturating_add(60_000));
    let slot = ovpn3_dbus::auth_queue::SlotHandle {
        auth: handle.clone(),
        attention_type: slot.attention_type.code(),
        group: slot.group.code(),
        id: slot.id,
    };
    bus.provide_slot(
        &auth.session.path,
        &slot,
        &owner,
        || bus.get_name_owner(ovpn3_dbus::client::SESSIONS),
        secret,
        |h| auth.flow.validate_handle(h, &owner, now).is_ok(),
    )
    .await?;
    if clear_error {
        auth.error_code = None;
        last_auth_error.remove(&auth.profile.key);
        last_profile_error.remove(&auth.profile.key);
    }
    auth.flow
        .take_handle(&handle, &owner, now)
        .map_err(|_| ApiError::new(ErrorCode::HandleRevoked))
}
fn extract_web_endpoint(
    slots: &[ovpn3_dbus::auth_queue::PendingSlot],
) -> (Option<String>, Option<u16>) {
    for slot in slots
        .iter()
        .filter(|s| s.purpose == ovpn3_core::enums::SlotPurpose::WebAuth)
    {
        let candidates = std::iter::once(slot.description.trim())
            .chain(slot.description.split_whitespace())
            .chain(std::iter::once(slot.name.trim()));
        for candidate in candidates {
            if let Ok(validated) = ovpn3_core::auth::validate_open_url(candidate) {
                if let Ok(parsed) = url::Url::parse(validated.as_str()) {
                    return (
                        parsed.host_str().map(str::to_owned),
                        parsed.port_or_known_default(),
                    );
                }
            }
        }
    }
    (None, None)
}
/// Cho người dùng chủ động dùng lại mật khẩu đã lưu khi app không tự điền: bản ghi cũ chưa gắn
/// profile, hoặc nghi sai sau OTP nhưng đúng profile này; loại mật khẩu đã bị từ chối trực tiếp.
fn can_offer_saved(
    meta: &crate::config_store::Profile,
    key: &ProfileKey,
    last_error: Option<&str>,
) -> bool {
    meta.saved == Some(true)
        && !meta.auto_fill_revoked
        && match &meta.bound_config {
            None => true,
            Some(b) => {
                last_error != Some("auth_rejected")
                    && meta.saved_suspect == Some(true)
                    && b.path == key.path
                    && b.import_timestamp == key.import_timestamp
            }
        }
}
fn auth_prompt(auth: &LiveAuth, locked: bool) -> AuthPromptDto {
    use ovpn3_core::enums::SlotPurpose as P;
    let step = if auth.slots.iter().any(|s| s.purpose == P::VpnCredentials) {
        "login"
    } else if auth.slots.iter().any(|s| {
        matches!(
            s.purpose,
            P::ChallengeDynamic | P::ChallengeStatic | P::AuthPending
        )
    }) {
        "otp"
    } else if auth.slots.iter().any(|s| s.purpose == P::WebAuth) {
        "web"
    } else {
        "typed"
    };
    let (web_host, web_port) = if step == "web" {
        extract_web_endpoint(&auth.slots)
    } else {
        (None, None)
    };
    AuthPromptDto {
        session_id: auth.session.path.clone(),
        round: auth.round,
        step: step.into(),
        slots: auth
            .slots
            .iter()
            .map(|s| AuthSlotDto {
                name: if s.purpose == P::WebAuth
                    && ovpn3_core::auth::validate_open_url(&s.name).is_ok()
                {
                    "open_url".into()
                } else {
                    s.name.clone()
                },
                label: if s.purpose == ovpn3_core::enums::SlotPurpose::WebAuth {
                    "Xác thực qua trình duyệt".into()
                } else {
                    s.description.clone()
                },
                purpose: format!("{:?}", s.purpose),
                echo: !s.hidden_input,
                secret: s.hidden_input,
            })
            .collect(),
        keyring_locked_read: auth.keyring_locked_read,
        can_use_saved_unbound: auth.can_use_saved_unbound
            && auth
                .slots
                .iter()
                .any(|s| s.purpose == ovpn3_core::enums::SlotPurpose::VpnCredentials),
        web_auth_handle: auth.web_handle.as_ref().map(|(h, _)| h.clone()),
        username: auth.username.clone(),
        error_code: auth.error_code.clone(),
        web_host,
        web_port,
        keyring_locked_profile: (locked || auth.keyring_locked_read)
            .then(|| auth.profile.name.clone()),
    }
}

impl AppService {
    /// Các task chỉ tồn tại trong runtime của shell; fixture không mở socket.
    pub async fn sample_live_telemetry(&self) -> Result<(), ApiError> {
        let (bus, known, sampled_epoch) = {
            let state = self.state.lock().await;
            let Backend::Live(live) = &state.backend else {
                return Ok(());
            };
            (
                live.bus.clone(),
                live.coordinator
                    .view()
                    .sessions
                    .iter()
                    .filter(|s| {
                        s.access == Access::Current
                            && matches!(s.phase, Phase::Connected | Phase::Reconnecting)
                    })
                    .cloned()
                    .collect::<Vec<_>>(),
                self.cache.lock().await.epoch.clone(),
            )
        };
        let mut reads = vec![];
        for session in known {
            match bus.session_metrics(&session.reference.path).await {
                Ok(metrics) => reads.push((session, metrics)),
                Err(_) => {
                    // P2-6: phiên đã biết đọc lỗi -> đọc lại danh sách phiên để phiên biến mất được gỡ ngay, không đánh thức configmgr.
                    if self.refresh_live_mode(false).await.is_ok() {
                        let _ = self.emit_snapshot().await;
                        return Ok(());
                    }
                    return Err(ApiError::new(ErrorCode::Unavailable));
                }
            }
        }
        let mut state = self.state.lock().await;
        let Backend::Live(live) = &mut state.backend else {
            return Ok(());
        };
        let mut cache = self.cache.lock().await;
        let Some(epoch) = cache.epoch.clone() else {
            return Ok(());
        };
        if sampled_epoch.as_ref() != Some(&epoch) {
            return Ok(());
        }
        let now = cache.start.elapsed().as_secs_f64();
        let had_reads = !reads.is_empty();
        let mut phase_changed = false;
        for (session, (status, statistics)) in reads {
            if !live.coordinator.view().sessions.iter().any(|current| {
                current.reference == session.reference
                    && current.phase == session.phase
                    && current.access == Access::Current
            }) {
                continue;
            }
            let phase = ovpn3_core::enums::to_phase(status.0, status.1).unwrap_or(session.phase);
            phase_changed |= phase != session.phase;
            if phase != Phase::Connected {
                live.coordinator.reconnect(&session.reference, now);
            }
            let counters = if phase == Phase::Connected {
                statistics
                    .get("BYTES_IN")
                    .zip(statistics.get("BYTES_OUT"))
                    .and_then(|(r, t)| Some((u64::try_from(*r).ok()?, u64::try_from(*t).ok()?)))
            } else {
                None
            };
            live.coordinator
                .metrics(&epoch, &session.reference, now, counters);
            if let Some(t) = cache
                .telemetry
                .sessions
                .iter_mut()
                .find(|t| t.session_id == session.reference.path)
            {
                t.rx_bytes = counters.map(|c| c.0);
                t.tx_bytes = counters.map(|c| c.1);
                t.points = live
                    .coordinator
                    .telemetry()
                    .samples(&session.reference)
                    .iter()
                    .map(|p| TelemetryPointDto {
                        ts_ms: (p.timestamp * 1000.) as u64,
                        down_bps: p.down,
                        up_bps: p.up,
                    })
                    .collect();
                t.down_bps = t.points.last().and_then(|p| p.down_bps);
                t.up_bps = t.points.last().and_then(|p| p.up_bps);
            }
        }
        // Số liệu của phiên đã biết không chứng minh danh sách phiên/profile còn đúng,
        // nên chỉ một lượt đọc lại đầy đủ mới được trả về "verified".
        let recheck = had_reads && cache.snapshot.freshness == "unverified";
        let recheck_configs = false;
        drop(cache);
        drop(state);
        if phase_changed {
            self.refresh_live_mode(recheck_configs).await?;
            self.emit_snapshot().await?;
        } else if recheck && self.refresh_live_mode(recheck_configs).await.is_ok() {
            self.emit_snapshot().await?;
        }
        Ok(())
    }
    pub async fn open_web_auth(&self, handle: &str) -> Result<(), ApiError> {
        self.guard_mutation().await?;
        let url = {
            let cache = self.cache.lock().await;
            cache
                .auth
                .values()
                .filter(|a| a.flow.is_active() && !a.busy)
                .find_map(|a| {
                    a.web_handle
                        .as_ref()
                        .filter(|(h, _)| h == handle)
                        .map(|(_, u)| u.clone())
                })
                .ok_or_else(|| ApiError::new(ErrorCode::HandleRevoked))?
        };
        let bus = zbus::Connection::session()
            .await
            .map_err(|_| ApiError::new(ErrorCode::Unavailable))?;
        ovpn3_dbus::portal::open_https_uri(&bus, "", &url)
            .await
            .map_err(Into::into)
    }
    pub async fn use_saved_credential(
        &self,
        session_path: &str,
        round: u64,
        remember: bool,
    ) -> Result<(), ApiError> {
        self.guard_mutation().await?;
        let mut state = self.state.lock().await;
        let Backend::Live(live) = &mut state.backend else {
            return Err(ApiError::new(ErrorCode::NotFound));
        };
        let mut cache = self.cache.lock().await;
        let auth = cache
            .auth
            .get_mut(session_path)
            .filter(|a| {
                a.round == round
                    && a.flow.is_active()
                    && a.can_use_saved_unbound
                    && a.slots
                        .iter()
                        .any(|s| s.purpose == ovpn3_core::enums::SlotPurpose::VpnCredentials)
            })
            .ok_or_else(|| ApiError::new(ErrorCode::HandleRevoked))?;
        let meta = live
            .config
            .load()
            .map_err(|_| ApiError::new(ErrorCode::Unavailable))?
            .profiles
            .remove(&auth.profile.name)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?;
        if !can_offer_saved(&meta, &auth.profile.key, auth.error_code.as_deref()) {
            return Err(ApiError::new(ErrorCode::HandleRevoked));
        }
        let secret = match live.keyring.get_secret(&auth.profile.name).await {
            crate::keyring::KeyringRead::Found { secret, .. } => secret,
            crate::keyring::KeyringRead::Locked => {
                auth.keyring_locked_read = true;
                drop(cache);
                drop(state);
                self.publish_after_action().await?;
                return Err(ApiError::new(ErrorCode::KeyringLocked));
            }
            _ => return Err(ApiError::new(ErrorCode::KeyringUnavailable)),
        };
        let fields = auth
            .slots
            .iter()
            .filter(|s| s.purpose == ovpn3_core::enums::SlotPurpose::VpnCredentials)
            .map(|s| {
                (
                    s.name.clone(),
                    if s.hidden_input {
                        secret.expose().to_owned()
                    } else {
                        meta.username.clone()
                    },
                )
            })
            .collect();
        drop(cache);
        drop(state);
        self.submit_auth(session_path, round, fields, remember)
            .await
    }
    pub async fn spawn_live_watchers(&self) -> Result<(), ApiError> {
        use futures_util::StreamExt;
        let bus = {
            let state = self.state.lock().await;
            let Backend::Live(live) = &state.backend else {
                return Ok(());
            };
            live.bus.clone()
        };
        for (sender, member) in [
            (ovpn3_dbus::client::CONFIG, "ConfigurationManagerEvent"),
            (ovpn3_dbus::client::SESSIONS, "SessionManagerEvent"),
            (ovpn3_dbus::client::SESSIONS, "AttentionRequired"),
        ] {
            let service = self.clone();
            let bus = bus.clone();
            tokio::spawn(async move {
                loop {
                    match ovpn3_dbus::client::signal_stream(
                        bus.connection(),
                        sender,
                        sender,
                        member,
                        None,
                    )
                    .await
                    {
                        Ok(mut stream) => {
                            while let Some(message) = stream.next().await {
                                if message.is_err() {
                                    break;
                                }
                                let _ = service
                                    .refresh_live_mode(member == "ConfigurationManagerEvent")
                                    .await;
                                let _ = service.emit_snapshot().await;
                            }
                        }
                        Err(_) => eprintln!("ovpn3-gui: không khởi tạo được watcher {member}"),
                    }
                    service.mark_unverified().await;
                    eprintln!("ovpn3-gui: watcher {member} lỗi/đóng; thử lại");
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                }
            });
        }
        for kind in 0..3 {
            let service = self.clone();
            let system_bus = bus.connection().clone();
            tokio::spawn(async move {
                loop {
                    let stream: Result<SystemStream, DbusError> = match kind {
                        0 => ovpn3_dbus::system_watch::watch_sleep_events(&system_bus)
                            .await
                            .map(|s| Box::pin(s) as _),
                        1 => ovpn3_dbus::system_watch::watch_lock_events(&system_bus)
                            .await
                            .map(|s| Box::pin(s) as _),
                        _ => match zbus::Connection::session().await {
                            Ok(connection) => {
                                ovpn3_dbus::system_watch::watch_gnome_lock(&connection)
                                    .await
                                    .map(|s| Box::pin(s) as _)
                            }
                            Err(e) => Err(e.into()),
                        },
                    };
                    match stream {
                        Ok(mut stream) => {
                            while let Some(event) = stream.next().await {
                                match event {
                                    Ok(ovpn3_dbus::system_watch::SystemEvent::Lock) => {
                                        service
                                            .emit("clear_secret_inputs", serde_json::json!({}))
                                            .await
                                    }
                                    Ok(ovpn3_dbus::system_watch::SystemEvent::Wake) => {
                                        let mut state = service.state.lock().await;
                                        if let Backend::Live(live) = &mut state.backend {
                                            live.coordinator.on_wake(
                                                service
                                                    .cache
                                                    .lock()
                                                    .await
                                                    .start
                                                    .elapsed()
                                                    .as_secs_f64(),
                                            );
                                        }
                                        drop(state);
                                        let _ = service.refresh_and_emit().await;
                                    }
                                    Err(_) => break,
                                }
                            }
                        }
                        Err(_) => eprintln!("ovpn3-gui: không khởi tạo được system watcher {kind}"),
                    }
                    eprintln!("ovpn3-gui: system watcher {kind} khởi động lại sau lỗi/đóng stream");
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                }
            });
        }
        let service = self.clone();
        let epoch_bus = bus.clone();
        tokio::spawn(async move {
            loop {
                match epoch_bus.watch_epochs(0).await {
                    Ok(watch) => {
                        let mut previous = watch.state.read().await.clone();
                        let mut last_cfg_owner = previous.config_owner.clone();
                        loop {
                            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                            let current = watch.state.read().await.clone();
                            if current != previous {
                                let session_changed =
                                    current.session_owner != previous.session_owner;
                                // P2-6: configmgr tự thoát lúc rảnh (Some -> None) là bình thường; chỉ đổi sang owner khác mới làm mới.
                                let new_cfg_owner = current.config_owner.is_some()
                                    && last_cfg_owner.is_some()
                                    && current.config_owner != last_cfg_owner;
                                if current.config_owner.is_some() {
                                    last_cfg_owner = current.config_owner.clone();
                                }
                                if session_changed || new_cfg_owner {
                                    service.mark_unverified().await;
                                    if current.session_owner.is_some()
                                        && service.refresh_live_mode(new_cfg_owner).await.is_ok()
                                    {
                                        let _ = service.emit_snapshot().await;
                                    }
                                }
                                previous = current;
                            }
                            if watch.is_finished() {
                                service.mark_unverified().await;
                                break;
                            }
                        }
                    }
                    Err(_) => service.mark_unverified().await,
                }
                eprintln!("ovpn3-gui: epoch watcher khởi động lại");
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
        });
        if let Ok(session_bus) = zbus::Connection::session().await {
            let service = self.clone();
            let connection = session_bus.clone();
            tokio::spawn(async move {
                let Ok(stream) = ovpn3_dbus::portal::watch_color_scheme(&connection).await else {
                    return;
                };
                if let Ok(scheme) = ovpn3_dbus::portal::read_color_scheme(&connection).await {
                    service.set_system_theme(scheme).await;
                }
                futures_util::pin_mut!(stream);
                while let Some(Ok(scheme)) = stream.next().await {
                    service.set_system_theme(scheme).await;
                }
            });
            let service = self.clone();
            tokio::spawn(async move {
                let Ok(stream) =
                    ovpn3_dbus::system_watch::watch_status_notifier_watcher(&session_bus).await
                else {
                    return;
                };
                if let Ok(available) =
                    ovpn3_dbus::system_watch::has_status_notifier_watcher(&session_bus).await
                {
                    service.cache.lock().await.snapshot.tray_available = available;
                }
                futures_util::pin_mut!(stream);
                while let Some(Ok(available)) = stream.next().await {
                    service.cache.lock().await.snapshot.tray_available = available;
                    let _ = service.emit_snapshot().await;
                }
            });
        }
        let service = self.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut ticks = 0u64;
            loop {
                interval.tick().await;
                ticks = ticks.wrapping_add(1);
                let needs_recovery = {
                    let state = service.state.lock().await;
                    !state.readonly
                        && match &state.backend {
                            Backend::Live(live) => {
                                sites_service::has_journal(live).unwrap_or(false)
                            }
                            Backend::Fixture(_) => false,
                        }
                };
                let needs_refresh = service
                    .cache
                    .lock()
                    .await
                    .snapshot
                    .sessions
                    .iter()
                    .any(|s| {
                        matches!(
                            s.phase.as_str(),
                            "connected"
                                | "reconnecting"
                                | "connecting"
                                | "waiting"
                                | "resuming"
                                | "disconnecting"
                                | "ready"
                        )
                    });
                // Một deadline duy nhất cho full refresh, kể cả khi không còn phiên.
                let (retry_full, only_external_waiting) = {
                    let mut cache = service.cache.lock().await;
                    let pending =
                        cache.config_refresh_failed || cache.snapshot.freshness == "unverified";
                    let due = pending
                        && cache
                            .config_retry_after
                            .is_none_or(|deadline| std::time::Instant::now() >= deadline);
                    if due {
                        cache.config_retry_after =
                            Some(std::time::Instant::now() + std::time::Duration::from_secs(5));
                    }
                    (
                        due,
                        !cache.snapshot.sessions.is_empty()
                            && cache
                                .snapshot
                                .sessions
                                .iter()
                                .all(|s| s.is_external && s.phase == "waiting"),
                    )
                };
                if (retry_full
                    || needs_recovery
                    || (needs_refresh && (!only_external_waiting || ticks.is_multiple_of(5))))
                    && service.refresh_live_mode(retry_full).await.is_ok()
                {
                    let _ = service.emit_snapshot().await;
                    service.emit_new_logs().await;
                }
                if needs_refresh
                    && service.sample_live_telemetry().await.is_ok()
                    && !service.presentation.lock().await.hidden
                {
                    if let Ok(tick) = service.get_telemetry_windows().await {
                        service
                            .emit(
                                "telemetry_tick",
                                serde_json::to_value(tick).expect("DTO JSON"),
                            )
                            .await;
                    }
                }
            }
        });
        self.refresh_and_emit().await
    }
    async fn emit_snapshot(&self) -> Result<(), ApiError> {
        let value = serde_json::to_value(self.get_snapshot().await?).expect("DTO JSON");
        self.emit("state_changed", value).await;
        Ok(())
    }
    async fn refresh_and_emit(&self) -> Result<(), ApiError> {
        self.refresh_live().await?;
        self.emit_snapshot().await?;
        self.emit_new_logs().await;
        Ok(())
    }
    async fn emit_new_logs(&self) {
        let before = self.cache.lock().await.last_emitted_log_seq;
        let entries = self
            .get_logs(None, true)
            .await
            .unwrap_or(LogsResponseDto {
                entries: vec![],
                redacted: true,
            })
            .entries
            .into_iter()
            .filter(|e| e.sequence > before);
        let sink = self.presentation.lock().await.sink.clone();
        if let Some(sink) = sink {
            for entry in entries {
                self.cache.lock().await.last_emitted_log_seq = entry.sequence;
                sink.emit(
                    "logs",
                    "log_appended",
                    serde_json::to_value(entry).expect("DTO JSON"),
                );
            }
        }
    }
    pub async fn set_tray_available(&self, available: bool) {
        self.cache.lock().await.snapshot.tray_available = available;
    }
    pub async fn set_system_theme(&self, scheme: ovpn3_dbus::portal::ColorScheme) {
        self.cache.lock().await.snapshot.system_theme = match scheme {
            ovpn3_dbus::portal::ColorScheme::Dark => "dark",
            ovpn3_dbus::portal::ColorScheme::Light => "light",
            _ => "system",
        }
        .into();
        let _ = self.emit_snapshot().await;
        if let Ok(snapshot) = self.get_snapshot().await {
            self.emit(
                "theme_or_lang_changed",
                serde_json::to_value(snapshot.settings).expect("DTO JSON"),
            )
            .await;
        }
    }
}

fn wall_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn update_web_handle(auth: &mut LiveAuth) {
    auth.web_handle = None;
    for slot in &auth.slots {
        if slot.purpose != ovpn3_core::enums::SlotPurpose::WebAuth {
            continue;
        }
        for candidate in std::iter::once(slot.description.trim())
            .chain(slot.description.split_whitespace())
            .chain(std::iter::once(slot.name.as_str()))
        {
            if let Ok(url) = ovpn3_core::auth::validate_open_url(candidate) {
                auth.web_handle = Some((uuid::Uuid::new_v4().to_string(), url));
                return;
            }
        }
    }
}
struct Inflight(Arc<std::sync::atomic::AtomicUsize>);
impl Inflight {
    fn new(counter: Arc<std::sync::atomic::AtomicUsize>) -> Self {
        counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Self(counter)
    }
}
impl Drop for Inflight {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

#[cfg(test)]
mod regression_tests {
    use super::*;
    fn auth() -> LiveAuth {
        let session = SessionRef {
            path: "/net/openvpn/v3/sessions/test".into(),
            session_created: 123,
        };
        LiveAuth {
            busy: false,
            flow: ovpn3_core::auth::AuthFlow::new(session.clone(), ":1.2".into(), 1, true),
            profile: ConfigRef {
                key: ProfileKey {
                    owner_uid: 1000,
                    path: "/config/test".into(),
                    import_timestamp: 1,
                },
                name: "Test".into(),
                usable: true,
                access: Access::Current,
            },
            session,
            round: 0,
            slots: vec![],
            auto_submitted: false,
            otp_submitted: false,
            keyring_locked_read: false,
            can_use_saved_unbound: false,
            username: Some("alice".into()),
            error_code: Some("auth_rejected".into()),
            rejection_observed: false,
            stale_auth_failed: false,
            failure_observed: false,
            ever_connected: false,
            password_written: false,
            user_stopped: false,
            cleanup_attempted: false,
            web_handle: None,
            remember: None,
            retry: None,
        }
    }
    fn slot(
        group: u32,
        name: &str,
        description: &str,
        hidden_input: bool,
    ) -> ovpn3_dbus::auth_queue::PendingSlot {
        let group = ovpn3_core::enums::ClientAttentionGroup::from(group);
        ovpn3_dbus::auth_queue::PendingSlot {
            attention_type: 1.into(),
            group,
            id: 0,
            name: name.into(),
            description: description.into(),
            hidden_input,
            purpose: group.purpose(),
        }
    }
    #[test]
    fn typed_descriptors_priority_and_web_revocation() {
        let mut a = auth();
        a.slots = vec![
            slot(1, "username", "Username", false),
            slot(4, "static_challenge", "OTP", false),
        ];
        let prompt = auth_prompt(&a, false);
        assert_eq!(prompt.step, "login");
        assert_eq!(prompt.slots.len(), 2);
        assert_eq!(prompt.username.as_deref(), Some("alice"));
        assert_eq!(prompt.error_code, Some("auth_rejected".into()));
        a.slots.remove(0);
        assert_eq!(auth_prompt(&a, false).step, "otp");
        a.slots = vec![slot(3, "key_password", "Private key", true)];
        assert_eq!(auth_prompt(&a, false).step, "typed");
        let url = "https://sso.example.test:8443/saml/login?state=a%2Fb%3D&next=%2Fvpn";
        a.slots = vec![slot(9, "openurl", url, false)];
        update_web_handle(&mut a);
        let (handle, target) = a.web_handle.as_ref().unwrap();
        assert_eq!(target.as_str(), url);
        assert_eq!(
            auth_prompt(&a, false).web_auth_handle.as_deref(),
            Some(handle.as_str())
        );
        let previous = handle.clone();
        a.round += 1;
        a.flow.advance_round();
        update_web_handle(&mut a);
        assert_ne!(a.web_handle.as_ref().unwrap().0, previous);
        a.flow.cancel();
        a.web_handle = None;
        assert!(!a.flow.is_active());
        assert!(auth_prompt(&a, false).web_auth_handle.is_none());
    }
    #[tokio::test]
    async fn quit_deadline_includes_state_mutex() {
        let service = AppService::fixture("idle", false).unwrap();
        let guard = service.state.lock().await;
        let outcome = service.request_quit(false).await;
        assert!(matches!(
            outcome,
            QuitOutcome::Finished {
                inflight_ok: false,
                ..
            }
        ));
        drop(guard);
    }
    #[test]
    fn reconnect_gap_drops_baseline_with_and_without_reset() {
        for reset in [false, true] {
            let mut telemetry = ovpn3_core::telemetry::Telemetry::default();
            let session = auth().session;
            telemetry.sample(session.clone(), 1., Some((100, 10)));
            telemetry.sample(session.clone(), 2., Some((200, 20)));
            telemetry.reconnect(&session, 3.);
            let base = if reset { 0 } else { 1_000_000 };
            telemetry.sample(session.clone(), 5., Some((base, base)));
            assert!(telemetry.samples(&session).back().unwrap().down.is_none());
            telemetry.sample(session.clone(), 6., Some((base + 100, base + 10)));
            assert_eq!(telemetry.samples(&session).back().unwrap().down, Some(100.));
            assert!(telemetry
                .samples(&session)
                .iter()
                .any(|s| s.timestamp == 3. && s.down.is_none()));
        }
    }
    #[test]
    fn bound_saved_offer_excludes_plain_password_rejection() {
        let key = auth().profile.key;
        let mut meta = crate::config_store::Profile {
            saved: Some(true),
            saved_suspect: Some(true),
            bound_config: Some(crate::config_store::BoundConfig {
                path: key.path.clone(),
                import_timestamp: key.import_timestamp,
            }),
            ..Default::default()
        };
        assert!(!can_offer_saved(&meta, &key, Some("auth_rejected")));
        for error in [
            None,
            Some("auth_rejected_otp"),
            Some("auth_rejected_otp_twice"),
        ] {
            assert!(can_offer_saved(&meta, &key, error));
        }
        meta.bound_config = None;
        assert!(can_offer_saved(&meta, &key, Some("auth_rejected")));
        meta.auto_fill_revoked = true;
        assert!(!can_offer_saved(&meta, &key, Some("auth_rejected")));
    }
}
