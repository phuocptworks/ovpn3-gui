use crate::{enums::SlotPurpose, model::*};
use std::{collections::HashSet, fmt};
use uuid::Uuid;
use zeroize::Zeroizing;
/// Bí mật không được nhân bản hay đưa vào DTO.
/// ```compile_fail
/// use ovpn3_core::auth::SecretString;
/// let s = SecretString::new("secret".into());
/// let _ = s.clone();
/// ```
/// ```compile_fail
/// use ovpn3_core::auth::SecretString;
/// let _ = serde_json::to_string(&SecretString::new("secret".into()));
/// ```
pub struct SecretString(Zeroizing<String>);
impl SecretString {
    pub fn new(value: String) -> Self {
        Self(Zeroizing::new(value))
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}
impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}
pub struct AuthForm {
    pub username: String,
    pub secret: Option<SecretString>,
    pub remember: bool,
}
impl fmt::Debug for AuthForm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthForm")
            .field("secret", &"***")
            .field("remember", &self.remember)
            .finish()
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthHandle {
    pub session: SessionRef,
    pub owner_unique_name: String,
    pub attempt: u64,
    pub round: u64,
    pub nonce: Uuid,
    pub deadline_ms: u64,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Yêu cầu xác thực không còn hiệu lực")]
pub struct AuthError;
#[derive(Debug)]
pub struct PendingSave {
    pub session: SessionRef,
    pub remember: bool,
    pub secret: SecretString,
}
pub struct AuthFlow {
    session: SessionRef,
    owner: String,
    attempt: u64,
    round: u64,
    app_created: bool,
    active: bool,
    handles: Vec<AuthHandle>,
    groups: HashSet<(u32, u32)>,
    pending: Option<PendingSave>,
}
impl AuthFlow {
    pub fn new(session: SessionRef, owner: String, attempt: u64, app_created: bool) -> Self {
        Self {
            session,
            owner,
            attempt,
            round: 0,
            app_created,
            active: true,
            handles: vec![],
            groups: HashSet::new(),
            pending: None,
        }
    }
    /// Nonce được adapter cung cấp; core không đọc nguồn ngẫu nhiên của OS.
    pub fn is_active(&self) -> bool {
        self.active
    }
    pub fn issue_handle(&mut self, nonce: Uuid, deadline_ms: u64) -> AuthHandle {
        let h = AuthHandle {
            session: self.session.clone(),
            owner_unique_name: self.owner.clone(),
            attempt: self.attempt,
            round: self.round,
            nonce,
            deadline_ms,
        };
        self.handles.push(h.clone());
        h
    }
    pub fn validate_handle(
        &self,
        h: &AuthHandle,
        current_owner: &str,
        now_ms: u64,
    ) -> Result<(), AuthError> {
        if self.active
            && h.session == self.session
            && h.attempt == self.attempt
            && h.round == self.round
            && h.owner_unique_name == self.owner
            && current_owner == self.owner
            && now_ms < h.deadline_ms
            && self.handles.contains(h)
        {
            Ok(())
        } else {
            Err(AuthError)
        }
    }
    pub fn take_handle(
        &mut self,
        h: &AuthHandle,
        current_owner: &str,
        now_ms: u64,
    ) -> Result<(), AuthError> {
        self.validate_handle(h, current_owner, now_ms)?;
        self.handles.retain(|x| x != h);
        Ok(())
    }
    pub fn add_slot(&mut self, group: u32, id: u32) {
        self.groups.insert((group, id));
    }
    pub fn slots(&self) -> &HashSet<(u32, u32)> {
        &self.groups
    }
    pub fn advance_round(&mut self) {
        self.round += 1;
        self.handles.clear();
        self.groups.clear();
    }
    pub fn can_auto_fill(
        &self,
        purpose: SlotPurpose,
        meta: &SavedCredentialMeta,
        config: &ConfigRef,
    ) -> bool {
        self.active
            && self.app_created
            && purpose == SlotPurpose::VpnCredentials
            && meta.saved
            && !meta.saved_suspect
            && !meta.auto_fill_revoked
            && meta.bound_config.as_ref().is_some_and(|b| {
                b.path == config.key.path && b.import_timestamp == config.key.import_timestamp
            })
    }
    pub fn pending_save(&mut self, remember: bool, secret: SecretString) {
        if self.active && self.app_created {
            self.pending = Some(PendingSave {
                session: self.session.clone(),
                remember,
                secret,
            });
        }
    }
    pub fn on_session_connected(&mut self, s: &SessionRef) -> Option<PendingSave> {
        if s != &self.session || !self.active {
            return None;
        }
        self.handles.clear();
        self.pending.take().filter(|p| p.remember)
    }
    pub fn cancel(&mut self) {
        self.active = false;
        self.handles.clear();
        self.pending = None;
        self.groups.clear();
    }
    pub fn forget(&mut self) {
        self.cancel();
    }
}
pub fn on_auth_failed_after_auto_submit(meta: &mut SavedCredentialMeta) {
    meta.saved_suspect = true;
}
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("URL xác thực không hợp lệ")]
pub struct UrlError;
#[derive(Clone, PartialEq, Eq)]
pub struct ValidatedWebUrl(url::Url);
impl ValidatedWebUrl {
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}
pub fn validate_open_url(raw: &str) -> Result<ValidatedWebUrl, UrlError> {
    if raw
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(UrlError);
    }
    let u = url::Url::parse(raw).map_err(|_| UrlError)?;
    let authority = raw
        .strip_prefix("https://")
        .ok_or(UrlError)?
        .split('/')
        .next()
        .ok_or(UrlError)?
        .split(['?', '#'])
        .next()
        .ok_or(UrlError)?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || authority.contains('@')
        || authority.contains('%')
        || authority.ends_with(':')
        || u.port() == Some(0)
    {
        return Err(UrlError);
    }
    match u.host().ok_or(UrlError)? {
        url::Host::Domain(d) => {
            if d.len() > 253
                || !d.split('.').all(|s| {
                    !s.is_empty()
                        && s.len() <= 63
                        && !s.starts_with('-')
                        && !s.ends_with('-')
                        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                })
            {
                return Err(UrlError);
            }
        }
        url::Host::Ipv4(_) | url::Host::Ipv6(_) => {}
    }
    Ok(ValidatedWebUrl(u))
}
