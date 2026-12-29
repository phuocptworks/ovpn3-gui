//! Metadata IPC; không nhận model cấu hình hoặc bí mật trực tiếp.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsDto {
    pub theme: String,
    pub language: String,
    pub minimize_to_tray: bool,
    pub favorites: Vec<String>,
}

impl Default for SettingsDto {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            language: "vi".into(),
            minimize_to_tray: true,
            favorites: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileDto {
    #[serde(default)]
    pub site_count: usize,
    pub id: String,
    pub path: String,
    pub name: String,
    pub usable: bool,
    pub favorite: bool,
    #[serde(default)]
    pub remember: bool,
    #[serde(default)]
    pub can_auto_fill: bool,
    pub saved: bool,
    pub saved_suspect: bool,
    #[serde(default)]
    pub last_error_code: Option<String>,
    #[serde(default)]
    pub password_not_saved: bool,
    pub username: Option<String>,
    pub server: Option<String>,
    pub protocol: Option<String>,
    pub auth_kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionDto {
    #[serde(default)]
    pub sites_pending: bool,
    #[serde(default)]
    pub sites_no_dns: bool,
    pub session_id: String,
    pub config_path: Option<String>,
    pub config_name: Option<String>,
    pub phase: String,
    pub device_name: Option<String>,
    pub connected_to: Option<String>,
    pub session_created: Option<u64>,
    #[serde(default)]
    pub access_unverified: bool,
    pub is_external: bool,
    pub can_stop: bool,
    pub rx_bytes: Option<u64>,
    pub tx_bytes: Option<u64>,
    pub down_bps: Option<f64>,
    pub up_bps: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttemptDto {
    pub attempt_id: u64,
    pub config_path: String,
    pub session_id: Option<String>,
    pub phase: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthSlotDto {
    pub name: String,
    pub label: String,
    pub purpose: String,
    pub echo: bool,
    pub secret: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthPromptDto {
    pub session_id: String,
    pub round: u64,
    #[serde(default)]
    pub slots: Vec<AuthSlotDto>,
    #[serde(default)]
    pub keyring_locked_read: bool,
    #[serde(default)]
    pub can_use_saved_unbound: bool,
    #[serde(default)]
    pub web_auth_handle: Option<String>,
    pub step: String,
    pub username: Option<String>,
    pub error_code: Option<String>,
    pub web_host: Option<String>,
    pub web_port: Option<u16>,
    pub keyring_locked_profile: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSnapshotDto {
    #[serde(default = "unverified")]
    pub freshness: String,
    #[serde(default)]
    pub verified_at_ms: Option<u64>,
    #[serde(default)]
    pub pending_keyring_save: Option<String>,
    pub profiles: Vec<ProfileDto>,
    pub sessions: Vec<SessionDto>,
    pub attempts: Vec<AttemptDto>,
    pub layout_count: usize,
    pub recommended_layout: String,
    pub list_browse_mode: bool,
    pub auth_prompts: Vec<AuthPromptDto>,
    pub errors: Vec<ApiError>,
    pub app_notices: Vec<AppNoticeCode>,
    #[serde(default)]
    pub compression_notices: Vec<CompressionNoticeDto>,
    pub settings: SettingsDto,
    pub autostart_enabled: bool,
    pub tray_available: bool,
    pub system_theme: String,
    pub readonly: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErrorCode {
    Canceled,
    SitesBusy,
    SitesAmbiguousName,
    SitesNotEditable,
    ReadOnly,
    Denied,
    NotFound,
    Unavailable,
    DuplicateConfigName,
    InvalidInput,
    ExternalFileRefs,
    KeyringLocked,
    KeyringUnavailable,
    HandleRevoked,
    AuthRejected,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApiError {
    pub code: ErrorCode,
    details: Vec<String>,
}

impl ApiError {
    pub fn new(code: ErrorCode) -> Self {
        Self {
            code,
            details: vec![],
        }
    }

    pub fn external_file_refs(names: &[String]) -> Self {
        const DIRECTIVES: &[&str] = &[
            "ca",
            "cert",
            "key",
            "dh",
            "extra-certs",
            "pkcs12",
            "tls-auth",
            "tls-crypt",
            "tls-crypt-v2",
            "auth-user-pass",
            "askpass",
            "crl-verify",
        ];
        Self {
            code: ErrorCode::ExternalFileRefs,
            details: names
                .iter()
                .filter(|n| DIRECTIVES.contains(&n.as_str()))
                .cloned()
                .collect(),
        }
    }
}

impl<'de> Deserialize<'de> for ApiError {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Wire {
            code: ErrorCode,
            #[serde(default)]
            details: Vec<String>,
        }
        let wire = Wire::deserialize(deserializer)?;
        Ok(if wire.code == ErrorCode::ExternalFileRefs {
            Self::external_file_refs(&wire.details)
        } else {
            Self::new(wire.code)
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppNoticeCode {
    KeyringDuplicate,
    PlaintextLeft,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryPointDto {
    pub ts_ms: u64,
    pub down_bps: Option<f64>,
    pub up_bps: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionTelemetryDto {
    pub session_id: String,
    pub rx_bytes: Option<u64>,
    pub tx_bytes: Option<u64>,
    pub down_bps: Option<f64>,
    pub up_bps: Option<f64>,
    pub points: Vec<TelemetryPointDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryTickDto {
    pub sessions: Vec<SessionTelemetryDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntryDto {
    pub sequence: u64,
    pub timestamp_ms: Option<u64>,
    pub alias: String,
    pub code: String,
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogsResponseDto {
    pub entries: Vec<LogEntryDto>,
    pub redacted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OvpnPreviewDto {
    #[serde(default)]
    pub sites: Vec<String>,
    pub filename: String,
    pub suggested_name: String,
    pub remotes: Vec<String>,
    pub auth_user_pass: bool,
    pub static_challenge: bool,
}

fn unverified() -> String {
    "unverified".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompressionNoticeDto {
    pub profile_path: String,
    pub profile_name: String,
}
