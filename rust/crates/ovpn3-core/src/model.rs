use serde::{Deserialize, Serialize};
use std::collections::HashSet;
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Epoch {
    pub bus: u64,
    pub config_owner: Option<String>,
    pub session_owner: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ProfileKey {
    pub owner_uid: u32,
    pub path: String,
    pub import_timestamp: u64,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigRef {
    pub key: ProfileKey,
    pub name: String,
    pub usable: bool,
    pub access: Access,
}
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionRef {
    pub path: String,
    pub session_created: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundConfig {
    pub path: String,
    pub import_timestamp: u64,
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedCredentialMeta {
    pub saved: bool,
    pub saved_suspect: bool,
    #[serde(default)]
    pub auto_fill_revoked: bool,
    pub credential_version: u64,
    pub bound_config: Option<BoundConfig>,
}
impl SavedCredentialMeta {
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Ready,
    Waiting,
    Connecting,
    Connected,
    Reconnecting,
    Paused,
    Resuming,
    Disconnecting,
    Failed,
    AuthFailed,
    Done,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Current,
    Stale,
    Denied,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Coverage {
    #[default]
    Complete,
    Partial,
    Failed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Connect,
    Cancel,
    Disconnect,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    NewTunnel,
    StartRound,
    Disconnect,
    Import,
    Remove,
}
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Fence {
    pub epoch: Epoch,
    pub op_id: u64,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effect {
    pub fence: Fence,
    pub verb: Verb,
    pub profile: Option<ProfileKey>,
    pub session: Option<SessionRef>,
    pub round: Option<u64>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    Denied,
    Failed,
    Unknown,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub operation: Verb,
    pub outcome: Outcome,
}
#[derive(Debug, Clone)]
pub struct Attempt {
    pub id: u64,
    pub profile: ProfileKey,
    pub fence: Fence,
    pub session: Option<SessionRef>,
    pub cancel_requested: bool,
    pub ever_connected: bool,
    pub started_round: Option<u64>,
    pub outcome: Option<Outcome>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub reference: SessionRef,
    pub profile: Option<ProfileKey>,
    pub phase: Phase,
    pub access: Access,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutMode {
    Hero,
    List,
}
#[derive(Debug, Clone, Default)]
pub struct ViewState {
    pub profiles: Vec<ConfigRef>,
    pub sessions: Vec<Session>,
    pub app_created_sessions: HashSet<SessionRef>,
    pub coverage: Coverage,
    pub browse_list: bool,
}
impl ViewState {
    pub fn layout_count(&self) -> usize {
        self.sessions
            .iter()
            .filter(|s| {
                matches!(s.phase, Phase::Connected | Phase::Reconnecting)
                    || (matches!(s.phase, Phase::Connecting | Phase::Waiting)
                        && self.app_created_sessions.contains(&s.reference))
            })
            .count()
    }
    pub fn recommended_layout(&self) -> LayoutMode {
        if !self.browse_list && self.layout_count() == 1 {
            LayoutMode::Hero
        } else {
            LayoutMode::List
        }
    }
}

/// Path thắng trước; chỉ fallback bằng tên duy nhất khi path gốc không còn.
pub fn profile_for_session<'a>(
    profiles: &'a [ConfigRef],
    path: Option<&str>,
    name: Option<&str>,
) -> Option<&'a ConfigRef> {
    if let Some(profile) = profiles.iter().find(|p| Some(p.key.path.as_str()) == path) {
        return Some(profile);
    }
    let mut matches = profiles.iter().filter(|p| Some(p.name.as_str()) == name);
    let profile = matches.next()?;
    matches.next().is_none().then_some(profile)
}

#[cfg(test)]
mod sites_session_tests {
    use super::*;
    fn profile(path: &str) -> ConfigRef {
        ConfigRef {
            key: ProfileKey {
                owner_uid: 1000,
                path: path.into(),
                import_timestamp: 1,
            },
            name: "Office".into(),
            usable: true,
            access: Access::Current,
        }
    }
    #[test]
    fn session_mapping_prefers_path_and_falls_back_only_to_unique_name() {
        let profiles = vec![profile("/new")];
        assert_eq!(
            profile_for_session(&profiles, Some("/old"), Some("Office"))
                .unwrap()
                .key
                .path,
            "/new"
        );
        assert!(profile_for_session(&profiles, Some("/old"), Some("Unknown")).is_none());
        let profiles = vec![profile("/new"), profile("/other")];
        assert!(profile_for_session(&profiles, Some("/old"), Some("Office")).is_none());
        assert_eq!(
            profile_for_session(&profiles, Some("/other"), Some("Office"))
                .unwrap()
                .key
                .path,
            "/other"
        );
    }
}
