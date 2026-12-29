//! Thay profile có journal; không gọi luồng xóa có tác động tới Keyring.
use super::*;
use crate::config_store::{SitesImport, SitesProfile, SitesSwap};
use ovpn3_core::sites::{self, SiteList};

type Clock = dyn Fn() -> u64 + Send + Sync;
const SETTLE_SECONDS: u64 = 60;

pub(super) fn clock() -> Arc<Clock> {
    let epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let start = std::time::Instant::now();
    // Sau khi mở app, NTP/chỉnh giờ không rút ngắn kỳ chờ đang chạy.
    Arc::new(move || epoch.saturating_add(start.elapsed().as_secs()))
}

fn settled(sent_at: &mut Option<u64>, now: u64) -> bool {
    match *sent_at {
        Some(sent) if sent <= now => now - sent >= SETTLE_SECONDS,
        // Journal cũ thiếu giờ, hoặc đồng hồ lùi qua mốc đã lưu: chờ đủ một kỳ mới.
        _ => {
            *sent_at = Some(now);
            false
        }
    }
}
fn swap_settled(live: &LiveState, j: &mut SitesSwap, clock: &Clock) -> Result<bool, ApiError> {
    let previous = j.mutation_sent_at;
    let elapsed = settled(&mut j.mutation_sent_at, clock());
    if previous != j.mutation_sent_at {
        live.config
            .update(|c| c.sites_swap = Some(j.clone()))
            .map_err(config_error)?;
    }
    Ok(elapsed)
}
fn import_settled(live: &LiveState, j: &mut SitesImport, clock: &Clock) -> Result<bool, ApiError> {
    let previous = j.mutation_sent_at;
    let elapsed = settled(&mut j.mutation_sent_at, clock());
    if previous != j.mutation_sent_at {
        live.config
            .update(|c| c.sites_import = Some(j.clone()))
            .map_err(config_error)?;
    }
    Ok(elapsed)
}

pub(super) fn has_journal(live: &LiveState) -> Result<bool, ApiError> {
    let c = live.config.load().map_err(config_error)?;
    Ok(c.sites_swap.is_some() || c.sites_import.is_some())
}

pub(super) async fn guard_connect(live: &LiveState, profile: &ConfigRef) -> Result<(), ApiError> {
    let c = live.config.load().map_err(config_error)?;
    if c.sites_import.as_ref().is_some_and(|j| {
        j.new.as_ref().is_some_and(|n| n.path == profile.key.path)
            || j.temporary_name == profile.name
    }) {
        // Import chưa ghi managed list có thể đã hiện trong danh sách profile.
        // Chặn cho tới khi metadata hoàn tất hoặc object tạm được dọn.
        return Err(ApiError::new(ErrorCode::Unknown));
    }
    let Some(j) = c.sites_swap else {
        return Ok(());
    };
    if j.new.as_ref().is_some_and(|n| n.path == profile.key.path)
        || j.temporary_name == profile.name
    {
        return Err(ApiError::new(ErrorCode::Unknown));
    }
    if j.old.path != profile.key.path {
        return Ok(());
    }
    let p = live.bus.site_config_properties(&j.old.path).await?;
    if identity(&p, &j.old.path) != j.old {
        return Err(ApiError::new(ErrorCode::Unknown));
    }
    // Trong swap hai path có thể cùng tên. Đọc phiên mới nhất, kể cả phiên do app khác tạo.
    if live.bus.fetch_available_sessions().await?.iter().any(|s| {
        (s.config_path.as_deref() == Some(j.old.path.as_str())
            || j.new
                .as_ref()
                .is_some_and(|n| s.config_path.as_deref() == Some(n.path.as_str()))
            || s.details.as_ref().is_some_and(|d| d.config_name == j.name))
            && s.details.as_ref().is_none_or(|d| {
                ovpn3_core::enums::to_phase(d.status.0, d.status.1) != Some(Phase::Done)
            })
    }) {
        return Err(ApiError::new(ErrorCode::SitesBusy));
    }
    Ok(())
}

fn config_error(_: crate::config_store::ConfigError) -> ApiError {
    ApiError::new(ErrorCode::Unavailable)
}
fn identity(p: &ovpn3_dbus::config_mgr::SiteConfigProperties, path: &str) -> ProfileKey {
    ProfileKey {
        owner_uid: p.owner,
        path: path.into(),
        import_timestamp: p.import_timestamp,
    }
}
fn managed(config: &crate::config_store::Config, key: &ProfileKey) -> Vec<String> {
    config
        .vpn_sites
        .get(&key.path)
        .filter(|p| p.import_timestamp == key.import_timestamp)
        .map(|p| p.domains.clone())
        .unwrap_or_default()
}
fn migrate(c: &mut crate::config_store::Config, j: &SitesSwap, forward: bool) {
    let Some(new) = &j.new else {
        return;
    };
    let (from, to) = if forward {
        (&j.old, new)
    } else {
        (new, &j.old)
    };
    if j.favorite_migrated {
        for p in &mut c.settings.favorites {
            if *p == from.path {
                *p = to.path.clone();
            }
        }
    }
    if j.selected_migrated && c.last_selected_profile == from.path {
        c.last_selected_profile = to.path.clone();
    }
    if j.bound_migrated {
        if let Some(p) = c.profiles.get_mut(&j.name) {
            if p.bound_config
                .as_ref()
                .is_some_and(|b| b.path == from.path && b.import_timestamp == from.import_timestamp)
            {
                p.bound_config = Some(crate::config_store::BoundConfig {
                    path: to.path.clone(),
                    import_timestamp: to.import_timestamp,
                });
            }
        }
    }
    if forward {
        c.vpn_sites.insert(
            new.path.clone(),
            SitesProfile {
                name: j.name.clone(),
                import_timestamp: new.import_timestamp,
                domains: j.sites.clone(),
            },
        );
    } else if new.path != j.old.path
        && c.vpn_sites
            .get(&new.path)
            .is_some_and(|p| p.import_timestamp == new.import_timestamp)
    {
        c.vpn_sites.remove(&new.path);
    }
}
// NotFound là trạng thái đã biết; các lỗi đọc khác phải giữ journal.
async fn read_profile(
    live: &LiveState,
    path: &str,
) -> Result<Option<ovpn3_dbus::config_mgr::SiteConfigProperties>, ApiError> {
    match live.bus.site_config_properties(path).await {
        Ok(p) => Ok(Some(p)),
        Err(DbusError::NotFound) => Ok(None),
        Err(e) => Err(e.into()),
    }
}
async fn read_new(
    live: &LiveState,
    key: Option<&ProfileKey>,
    temporary_name: &str,
) -> Result<Option<(String, ovpn3_dbus::config_mgr::SiteConfigProperties)>, ApiError> {
    if let Some(key) = key {
        return Ok(read_profile(live, &key.path)
            .await?
            .map(|p| (key.path.clone(), p)));
    }
    let paths = live.bus.lookup_config_name(temporary_name).await?;
    let mut found = None;
    for path in &paths {
        let p = read_profile(live, path).await?;
        if paths.len() == 1 {
            found = p.map(|p| (path.clone(), p));
        }
    }
    Ok(found)
}
fn reserved_name(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok())
}
// Journal không còn diễn tả được trạng thái thật: không xóa hoặc đổi tên object nào.
// Đọc cả trước lẫn sau kỳ chờ; chỉ identity ghi sẵn mới được dùng để chuyển metadata.
async fn release_swap(live: &LiveState, j: &mut SitesSwap, clock: &Clock) -> Result<(), ApiError> {
    read_profile(live, &j.old.path).await?;
    read_new(live, j.new.as_ref(), &j.temporary_name).await?;
    if !swap_settled(live, j, clock)? {
        return Err(ApiError::new(ErrorCode::Unknown));
    }
    let old = read_profile(live, &j.old.path).await?;
    let new = read_new(live, j.new.as_ref(), &j.temporary_name).await?;
    let old_matches = old
        .as_ref()
        .is_some_and(|p| identity(p, &j.old.path) == j.old);
    let new_matches = new
        .as_ref()
        .is_some_and(|(path, p)| j.new.as_ref() == Some(&identity(p, path)));
    live.config
        .update(|c| {
            if old_matches {
                migrate(c, j, false);
            } else if new_matches {
                migrate(c, j, true);
                if c.vpn_sites
                    .get(&j.old.path)
                    .is_some_and(|p| p.import_timestamp == j.old.import_timestamp)
                {
                    c.vpn_sites.remove(&j.old.path);
                }
            }
            c.sites_swap = None;
        })
        .map_err(config_error)
}
async fn release_import(
    live: &LiveState,
    j: &mut SitesImport,
    clock: &Clock,
) -> Result<(), ApiError> {
    read_new(live, j.new.as_ref(), &j.temporary_name).await?;
    if !import_settled(live, j, clock)? {
        return Err(ApiError::new(ErrorCode::Unknown));
    }
    let new = read_new(live, j.new.as_ref(), &j.temporary_name).await?;
    live.config
        .update(|c| {
            if let Some((path, p)) = &new {
                if j.new.as_ref() == Some(&identity(p, path)) {
                    c.vpn_sites.insert(
                        path.clone(),
                        SitesProfile {
                            name: p.name.clone(),
                            import_timestamp: p.import_timestamp,
                            domains: j.sites.clone(),
                        },
                    );
                }
            }
            c.sites_import = None;
        })
        .map_err(config_error)
}
async fn rollback(live: &LiveState, j: &SitesSwap, clock: &Clock) -> Result<(), ApiError> {
    let mut j = j.clone();
    let old = read_profile(live, &j.old.path).await?;
    let new = read_new(live, j.new.as_ref(), &j.temporary_name).await?;
    if old
        .as_ref()
        .is_none_or(|p| identity(p, &j.old.path) != j.old || p.name != j.name)
        || new.as_ref().is_some_and(|(path, p)| {
            j.new.as_ref() != Some(&identity(p, path))
                || p.owner != j.old.owner_uid
                || path == &j.old.path
                || (p.name != j.temporary_name && p.name != j.name)
        })
    {
        return release_swap(live, &mut j, clock).await;
    }
    // Khôi phục binding trước khi xóa new; nếu ghi đĩa lỗi, giữ cả hai object.
    live.config
        .update(|c| {
            migrate(c, &j, false);
            c.sites_swap = Some(j.clone());
        })
        .map_err(config_error)?;
    if let Some(new) = j.new.clone() {
        match live.bus.site_config_properties(&new.path).await {
            Ok(p)
                if identity(&p, &new.path) == new
                    && p.owner == j.old.owner_uid
                    && new.path != j.old.path
                    && (p.name == j.temporary_name || p.name == j.name) =>
            {
                if j.cleanup_started && !swap_settled(live, &mut j, clock)? {
                    return Err(ApiError::new(ErrorCode::Unknown));
                }
                let mut cleanup = j.clone();
                cleanup.cleanup_started = true;
                cleanup.mutation_sent_at = Some(clock());
                live.config
                    .update(|c| c.sites_swap = Some(cleanup))
                    .map_err(config_error)?;
                match live.bus.remove_sites_profile(&new.path).await {
                    Ok(()) | Err(DbusError::NotFound) => {}
                    Err(e) => {
                        if e != DbusError::Unknown {
                            let _ = live.config.update(|c| c.sites_swap = Some(j.clone()));
                        }
                        return Err(e.into());
                    }
                }
            }
            Err(DbusError::NotFound) => {}
            Ok(_) => return release_swap(live, &mut j, clock).await,
            Err(e) => return Err(e.into()),
        }
    }
    live.config
        .update(|c| c.sites_swap = None)
        .map_err(config_error)
}
/// Sau kỳ chờ, đọc lại là căn cứ cho quyết định mới; không gửi lại Import/Remove(old).
pub(super) async fn recover(live: &LiveState, clock: &Clock) -> Result<(), ApiError> {
    // Hai journal độc lập: lỗi import không được chặn rollback một swap.
    let import_result = recover_import(live, clock).await;
    let swap_result = recover_swap(live, clock).await;
    import_result.and(swap_result)
}
async fn recover_swap(live: &LiveState, clock: &Clock) -> Result<(), ApiError> {
    let Some(mut j) = live.config.load().map_err(config_error)?.sites_swap else {
        return Ok(());
    };
    let old = read_profile(live, &j.old.path).await?;
    let mut new = read_new(live, j.new.as_ref(), &j.temporary_name).await?;
    if j.old.owner_uid != rustix::process::getuid().as_raw()
        || !reserved_name(&j.temporary_name, "ovpn3-gui-sites-")
        || old
            .as_ref()
            .is_some_and(|p| identity(p, &j.old.path) != j.old || p.name != j.name)
    {
        return release_swap(live, &mut j, clock).await;
    }
    if j.new.is_none() {
        let Some((path, p)) = &new else {
            return release_swap(live, &mut j, clock).await;
        };
        if p.owner != j.old.owner_uid || p.name != j.temporary_name || path == &j.old.path {
            return release_swap(live, &mut j, clock).await;
        }
        j.new = Some(identity(p, path));
        live.config
            .update(|c| c.sites_swap = Some(j.clone()))
            .map_err(config_error)?;
        new = read_new(live, j.new.as_ref(), &j.temporary_name).await?;
    }
    let matches_new = new.as_ref().is_some_and(|(path, p)| {
        j.new.as_ref() == Some(&identity(p, path))
            && p.owner == j.old.owner_uid
            && path != &j.old.path
    });
    if new.is_some() && !matches_new
        || new
            .as_ref()
            .is_some_and(|(_, p)| p.name != j.name && p.name != j.temporary_name)
    {
        return release_swap(live, &mut j, clock).await;
    }
    if old.is_none() {
        // Một công cụ khác có thể xóa old trước khi app gửi Remove.
        // Chỉ hoàn tất forward khi bản đã xác minh vẫn mang tên đích.
        if j.ready && new.as_ref().is_some_and(|(_, p)| p.name == j.name) {
            if !j.removal_started && !swap_settled(live, &mut j, clock)? {
                return Err(ApiError::new(ErrorCode::Unknown));
            }
            return live
                .config
                .update(|c| {
                    migrate(c, &j, true);
                    if c.vpn_sites
                        .get(&j.old.path)
                        .is_some_and(|p| p.import_timestamp == j.old.import_timestamp)
                    {
                        c.vpn_sites.remove(&j.old.path);
                    }
                    c.sites_swap = None;
                })
                .map_err(config_error);
        }
        return release_swap(live, &mut j, clock).await;
    }
    if j.removal_started {
        if !swap_settled(live, &mut j, clock)? {
            return Err(ApiError::new(ErrorCode::Unknown));
        }
        // Remove cũ không có hiệu lực: giữ cũ, khôi phục metadata rồi dọn mới.
        j.removal_started = false;
    }
    rollback(live, &j, clock).await
}
/// Chỉ hoàn tất metadata khi object đã có tên đích; không gửi lại Import/Rename.
async fn recover_import(live: &LiveState, clock: &Clock) -> Result<(), ApiError> {
    let Some(mut j) = live.config.load().map_err(config_error)?.sites_import else {
        return Ok(());
    };
    let mut new = read_new(live, j.new.as_ref(), &j.temporary_name).await?;
    if j.owner_uid != rustix::process::getuid().as_raw()
        || !reserved_name(&j.temporary_name, "ovpn3-gui-import-sites-")
    {
        return release_import(live, &mut j, clock).await;
    }
    if j.new.is_none() {
        let Some((path, p)) = &new else {
            return release_import(live, &mut j, clock).await;
        };
        if p.owner != j.owner_uid || p.name != j.temporary_name {
            return release_import(live, &mut j, clock).await;
        }
        j.new = Some(identity(p, path));
        live.config
            .update(|c| c.sites_import = Some(j.clone()))
            .map_err(config_error)?;
        new = read_new(live, j.new.as_ref(), &j.temporary_name).await?;
    }
    match new {
        Some((path, p))
            if j.new.as_ref() == Some(&identity(&p, &path)) && p.owner == j.owner_uid =>
        {
            if p.name == j.name && !j.cleanup_started {
                return live
                    .config
                    .update(|c| {
                        c.vpn_sites.insert(
                            path.clone(),
                            SitesProfile {
                                name: j.name.clone(),
                                import_timestamp: p.import_timestamp,
                                domains: j.sites.clone(),
                            },
                        );
                        c.sites_import = None;
                    })
                    .map_err(config_error);
            }
            if p.name != j.temporary_name && !(j.cleanup_started && p.name == j.name) {
                return release_import(live, &mut j, clock).await;
            }
            if j.cleanup_started && !import_settled(live, &mut j, clock)? {
                return Err(ApiError::new(ErrorCode::Unknown));
            }
            j.cleanup_started = true;
            j.mutation_sent_at = Some(clock());
            live.config
                .update(|c| c.sites_import = Some(j.clone()))
                .map_err(config_error)?;
            live.bus.remove_sites_profile(&path).await?;
        }
        None => {}
        Some(_) => return release_import(live, &mut j, clock).await,
    }
    live.config
        .update(|c| c.sites_import = None)
        .map_err(config_error)
}

pub(super) async fn import_with_sites(
    live: &LiveState,
    name: &str,
    text: &str,
    domains: Vec<String>,
    clock: &Clock,
) -> Result<String, ApiError> {
    recover(live, clock).await?;
    live.config
        .guard_write()
        .map_err(|_| ApiError::new(ErrorCode::ReadOnly))?;
    if !live.bus.lookup_config_name(name).await?.is_empty() {
        return Err(DbusError::DuplicateConfigName.into());
    }
    let mut j = SitesImport {
        owner_uid: rustix::process::getuid().as_raw(),
        name: name.into(),
        temporary_name: format!("ovpn3-gui-import-sites-{}", uuid::Uuid::new_v4()),
        new: None,
        cleanup_started: false,
        mutation_sent_at: Some(clock()),
        sites: domains,
    };
    live.config
        .update(|c| c.sites_import = Some(j.clone()))
        .map_err(config_error)?;
    let result = async {
        let path = match live
            .bus
            .import_sites_replacement(&j.temporary_name, text, false, true)
            .await
        {
            Ok(path) => path,
            Err(e) => {
                if e != DbusError::Unknown {
                    live.config
                        .update(|c| c.sites_import = None)
                        .map_err(config_error)?;
                }
                return Err(e.into());
            }
        };
        let p = live.bus.site_config_properties(&path).await?;
        if p.owner != j.owner_uid || p.name != j.temporary_name {
            return Err(ApiError::new(ErrorCode::Unknown));
        }
        j.new = Some(identity(&p, &path));
        live.config
            .update(|c| c.sites_import = Some(j.clone()))
            .map_err(config_error)?;
        let fetched = zeroize::Zeroizing::new(
            live.bus
                .fetch_config_text(&path)
                .await?
                .ok_or_else(|| ApiError::new(ErrorCode::Denied))?,
        );
        if sites::config_tokens(&fetched) != sites::config_tokens(text) {
            return Err(ApiError::new(ErrorCode::Unknown));
        }
        live.bus.rename_sites_replacement(&path, name).await?;
        recover_import(live, clock).await?;
        Ok(path)
    }
    .await;
    if result.is_err() {
        let _ = recover_import(live, clock).await;
    }
    result
}

impl AppService {
    /// Đọc danh sách gốc từ Rust. Không gửi nội dung profile ra WebView.
    pub async fn get_profile_sites(&self, config_path: &str) -> Result<SiteList, ApiError> {
        let state = self.state.lock().await;
        match &state.backend {
            Backend::Live(live) => {
                let props = live.bus.site_config_properties(config_path).await?;
                let text = zeroize::Zeroizing::new(
                    live.bus
                        .fetch_config_text(config_path)
                        .await?
                        .ok_or_else(|| ApiError::new(ErrorCode::Denied))?,
                );
                let c = live.config.load().map_err(config_error)?;
                let owned = managed(&c, &identity(&props, config_path));
                let fixed = sites::unmanaged(&text, &owned);
                Ok(sites::evaluate(&owned, &fixed, "", None, &[]))
            }
            Backend::Fixture(_) => Ok(SiteList::default()),
        }
    }
    pub async fn evaluate_sites(
        &self,
        managed: Vec<String>,
        fixed: Vec<String>,
        paste: String,
        merge: Option<String>,
        exclude: Option<String>,
    ) -> Result<SiteList, ApiError> {
        // Draft chỉ là dữ liệu trình bày. Save luôn đọc lại fixed và kiểm mọi host.
        let state = self.state.lock().await;
        let mut others = Vec::new();
        if let Backend::Live(live) = &state.backend {
            let config = live.config.load().map_err(config_error)?;
            for profile in &live.coordinator.view().profiles {
                if exclude.as_deref() == Some(&profile.key.path) {
                    continue;
                }
                if let Some(text) = live.bus.fetch_config_text(&profile.key.path).await? {
                    others.push((profile.name.clone(), sites::domains(&text)));
                } else {
                    others.push((
                        profile.name.clone(),
                        managed_for_other(&config, &profile.key),
                    ));
                }
            }
        }
        Ok(sites::evaluate(
            &managed,
            &fixed,
            &paste,
            merge.as_deref(),
            &others,
        ))
    }
    pub async fn save_profile_sites(
        &self,
        path: &str,
        requested: Vec<String>,
    ) -> Result<String, ApiError> {
        if self
            .sites_reconnecting
            .lock()
            .expect("reconnect lock")
            .contains(path)
        {
            return Err(ApiError::new(ErrorCode::SitesBusy));
        }
        self.guard_mutation().await?;
        let requested =
            sites::validated(&requested).map_err(|_| ApiError::new(ErrorCode::InvalidInput))?;
        let result = {
            let _refresh = self.refresh_lock.lock().await;
            let mut state = self.state.lock().await;
            let Backend::Live(live) = &mut state.backend else {
                return Err(ApiError::new(ErrorCode::Unavailable));
            };
            live.config
                .guard_write()
                .map_err(|_| ApiError::new(ErrorCode::ReadOnly))?;
            recover(live, &*self.sites_clock).await?;
            let cache = self.cache.lock().await;
            if self
                .sites_reconnecting
                .lock()
                .expect("reconnect lock")
                .contains(path)
                || live
                    .coordinator
                    .pending_attempts()
                    .any(|a| a.profile.path == path)
                || cache.auth.values().any(|a| {
                    a.profile.key.path == path
                        && (a.busy || a.retry.is_some() || !a.slots.is_empty())
                })
                || cache.snapshot.sessions.iter().any(|s| {
                    s.config_path.as_deref() == Some(path)
                        && matches!(
                            s.phase.as_str(),
                            "connecting" | "waiting" | "reconnecting" | "disconnecting"
                        )
                })
            {
                return Err(ApiError::new(ErrorCode::SitesBusy));
            }
            drop(cache);
            self.swap_sites(live, path, requested).await
        };
        // Dù lỗi/timeout vẫn đọc lại, không gửi mutation lần hai.
        self.publish_after_action().await?;
        result
    }
    async fn swap_sites(
        &self,
        live: &LiveState,
        path: &str,
        requested: Vec<String>,
    ) -> Result<String, ApiError> {
        let old = live.bus.site_config_properties(path).await?;
        if !old.editable_by(rustix::process::getuid().as_raw()) {
            return Err(ApiError::new(ErrorCode::SitesNotEditable));
        }
        let key = identity(&old, path);
        let text = zeroize::Zeroizing::new(
            live.bus
                .fetch_config_text(path)
                .await?
                .ok_or_else(|| ApiError::new(ErrorCode::Denied))?,
        );
        let c = live.config.load().map_err(config_error)?;
        let previous = managed(&c, &key);
        let fixed = sites::unmanaged(&text, &previous);
        let requested: Vec<_> = requested
            .into_iter()
            .filter(|h| !fixed.contains(h))
            .collect();
        if fixed.len() + requested.len() > sites::MAX_SITES {
            return Err(ApiError::new(ErrorCode::InvalidInput));
        }
        let updated = zeroize::Zeroizing::new(sites::rewrite(&text, &previous, &requested));
        ovpn3_core::ovpn_meta::parse(updated.as_bytes())
            .map_err(|_| ApiError::new(ErrorCode::InvalidInput))?;
        if sites::config_tokens(&updated) == sites::config_tokens(&text) {
            return Ok(path.into());
        }
        // Kiểm lại phiên và thuộc tính ngay trước mutation để chặn login từ app khác.
        let sessions = live.bus.fetch_available_sessions().await?;
        // Sau swap chỉ fallback được bằng tên duy nhất. Không tạo phiên mồ côi mơ hồ.
        if live
            .coordinator
            .view()
            .profiles
            .iter()
            .filter(|p| p.name == old.name)
            .count()
            > 1
            && sessions.iter().any(|s| {
                s.config_path.as_deref() == Some(path)
                    || s.details
                        .as_ref()
                        .is_some_and(|d| d.config_name == old.name)
            })
        {
            return Err(ApiError::new(ErrorCode::SitesAmbiguousName));
        }
        if sessions.iter().any(|s| {
            ovpn3_core::model::profile_for_session(
                &live.coordinator.view().profiles,
                s.config_path.as_deref(),
                s.details.as_ref().map(|d| d.config_name.as_str()),
            )
            .is_some_and(|p| p.key.path == path)
                && s.details.as_ref().is_none_or(|d| {
                    !matches!(
                        ovpn3_core::enums::to_phase(d.status.0, d.status.1),
                        Some(Phase::Connected | Phase::Done)
                    )
                })
        }) {
            return Err(ApiError::new(ErrorCode::SitesBusy));
        }
        if live.bus.site_config_properties(path).await? != old {
            return Err(ApiError::new(ErrorCode::Unknown));
        }
        let mut j = SitesSwap {
            old: key,
            name: old.name.clone(),
            temporary_name: format!("ovpn3-gui-sites-{}", uuid::Uuid::new_v4()),
            new: None,
            ready: false,
            removal_started: false,
            cleanup_started: false,
            mutation_sent_at: Some((self.sites_clock)()),
            migrated: false,
            bound_migrated: c
                .profiles
                .get(&old.name)
                .and_then(|p| p.bound_config.as_ref())
                .is_some_and(|b| b.path == path && b.import_timestamp == old.import_timestamp),
            favorite_migrated: c.settings.favorites.contains(&path.to_owned()),
            selected_migrated: c.last_selected_profile == path,
            sites: requested,
        };
        live.config
            .update(|c| c.sites_swap = Some(j.clone()))
            .map_err(config_error)?;
        let before_remove: Result<(), ApiError> = async {
            let new_path = live
                .bus
                .import_sites_replacement(
                    &j.temporary_name,
                    &updated,
                    old.single_use,
                    old.persistent,
                )
                .await?;
            let props = live.bus.site_config_properties(&new_path).await?;
            j.new = Some(identity(&props, &new_path));
            live.config
                .update(|c| c.sites_swap = Some(j.clone()))
                .map_err(config_error)?;
            live.bus.copy_sites_properties(&new_path, &old).await?;
            let verified = live.bus.site_config_properties(&new_path).await?;
            let fetched = zeroize::Zeroizing::new(
                live.bus
                    .fetch_config_text(&new_path)
                    .await?
                    .ok_or_else(|| ApiError::new(ErrorCode::Denied))?,
            );
            // Fetch chuẩn hóa comments/whitespace: so sánh toàn bộ directive ngoài comment,
            // bao gồm thứ tự và inline block, không chỉ kiểm DOMAIN.
            if j.new.as_ref() != Some(&identity(&verified, &new_path))
                || !verified.copied_from(&old)
                || sites::config_tokens(&fetched) != sites::config_tokens(&updated)
            {
                return Err(ApiError::new(ErrorCode::Unknown));
            }
            live.bus
                .rename_sites_replacement(&new_path, &j.name)
                .await?;
            let renamed = live.bus.site_config_properties(&new_path).await?;
            if j.new.as_ref() != Some(&identity(&renamed, &new_path))
                || renamed.name != j.name
                || !renamed.copied_from(&old)
            {
                return Err(ApiError::new(ErrorCode::Unknown));
            }
            j.ready = true;
            j.migrated = true;
            live.config
                .update(|c| {
                    migrate(c, &j, true);
                    c.sites_swap = Some(j.clone());
                })
                .map_err(config_error)?;
            Ok(())
        }
        .await;
        if let Err(error) = before_remove {
            // Import timeout có thể đã tạo object: lookup tên đã reserve, tuyệt đối không Import lại.
            if j.new.is_none() {
                if let Ok(paths) = live.bus.lookup_config_name(&j.temporary_name).await {
                    if paths.len() == 1 {
                        if let Ok(p) = live.bus.site_config_properties(&paths[0]).await {
                            if p.owner == j.old.owner_uid && p.name == j.temporary_name {
                                j.new = Some(identity(&p, &paths[0]));
                            }
                        }
                    }
                }
            }
            if j.new.is_some() || error.code != ErrorCode::Unknown {
                // Nếu Import còn đang chạy mà chưa lộ object, giữ journal cho lần khởi động sau.
                let _ = live.config.update(|c| c.sites_swap = Some(j.clone()));
                let _ = rollback(live, &j, &*self.sites_clock).await;
            }
            return Err(error);
        }
        j.removal_started = true;
        j.mutation_sent_at = Some((self.sites_clock)());
        if live
            .config
            .update(|c| c.sites_swap = Some(j.clone()))
            .is_err()
        {
            j.removal_started = false;
            let _ = rollback(live, &j, &*self.sites_clock).await;
            return Err(ApiError::new(ErrorCode::Unavailable));
        }
        match live.bus.remove_sites_profile(path).await {
            Ok(()) | Err(DbusError::NotFound) => {}
            Err(DbusError::Unknown) => {
                let _ = recover(live, &*self.sites_clock).await;
                return Err(ApiError::new(ErrorCode::Unknown));
            }
            Err(e) => {
                j.removal_started = false;
                let _ = rollback(live, &j, &*self.sites_clock).await;
                return Err(e.into());
            }
        }
        let new_path = j.new.as_ref().expect("verified replacement").path.clone();
        live.config
            .update(|c| {
                c.vpn_sites.remove(path);
                c.sites_swap = None;
            })
            .map_err(config_error)?;
        Ok(new_path)
    }
    pub async fn reconnect_profile(&self, path: &str) -> Result<(), ApiError> {
        let _reservation = ReconnectReservation::new(self.sites_reconnecting.clone(), path)?;
        self.guard_mutation().await?;
        let (bus, session) = {
            let state = self.state.lock().await;
            let Backend::Live(live) = &state.backend else {
                return Err(ApiError::new(ErrorCode::Unavailable));
            };
            let cache = self.cache.lock().await;
            let mut sessions = cache
                .snapshot
                .sessions
                .iter()
                .filter(|s| s.config_path.as_deref() == Some(path));
            let session = sessions
                .next()
                .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?
                .clone();
            if sessions.next().is_some() || session.phase != "connected" {
                return Err(ApiError::new(ErrorCode::SitesBusy));
            }
            (live.bus.clone(), session)
        };
        if let Err(mut error) = self.disconnect_session(&session.session_id).await {
            if error.code == ErrorCode::Unavailable {
                error.code = ErrorCode::Unknown;
            }
            return Err(error);
        }
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            match bus.session_created(&session.session_id).await {
                Err(DbusError::NotFound) => break,
                Ok(created) if Some(created) != session.session_created => break,
                Ok(_) => {}
                Err(e) => return Err(e.into()),
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(ApiError::new(ErrorCode::Unknown));
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        self.refresh_live().await?;
        self.connect_profile_inner(path, true).await
    }
}
fn managed_for_other(config: &crate::config_store::Config, key: &ProfileKey) -> Vec<String> {
    managed(config, key)
}

/// Reservation riêng giữ tới khi kết nối mới đi qua đường xác thực thường.
struct ReconnectReservation(
    Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    String,
);
impl ReconnectReservation {
    fn new(
        paths: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
        path: &str,
    ) -> Result<Self, ApiError> {
        if !paths.lock().expect("reconnect lock").insert(path.into()) {
            return Err(ApiError::new(ErrorCode::SitesBusy));
        }
        Ok(Self(paths, path.into()))
    }
}
impl Drop for ReconnectReservation {
    fn drop(&mut self) {
        self.0.lock().expect("reconnect lock").remove(&self.1);
    }
}
