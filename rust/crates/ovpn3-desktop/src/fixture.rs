//! Dữ liệu mô phỏng xác định; các thao tác chỉ thay đổi bộ nhớ.
use crate::dto::*;
use ovpn3_core::auth::SecretString;
use serde::Deserialize;

pub const PRESETS: &[&str] = &[
    "creating_attempt",
    "idle",
    "hero",
    "hero_reconnect",
    "multi_otp",
    "multi_3",
    "auth_error",
    "keyring_locked",
    "many_20",
];

pub struct Fixture {
    pub snapshot: AppSnapshotDto,
    pub telemetry: TelemetryTickDto,
    pub logs: LogsResponseDto,
    next_id: u64,
}

impl Fixture {
    /// JSON có ba khóa snapshot, telemetry, logs; không chứa trạng thái bí mật.
    pub fn load(source: &str) -> Result<Self, ApiError> {
        if !source.ends_with(".json") {
            return Self::preset(source);
        }
        #[derive(Deserialize)]
        struct Document {
            snapshot: AppSnapshotDto,
            telemetry: TelemetryTickDto,
            logs: LogsResponseDto,
        }
        let bytes = std::fs::read(source).map_err(|_| ApiError::new(ErrorCode::NotFound))?;
        let doc: Document =
            serde_json::from_slice(&bytes).map_err(|_| ApiError::new(ErrorCode::InvalidInput))?;
        let mut result = Self {
            snapshot: doc.snapshot,
            telemetry: doc.telemetry,
            logs: doc.logs,
            next_id: 1,
        };
        while result
            .snapshot
            .sessions
            .iter()
            .any(|s| s.session_id == format!("/fixture/session/{}", result.next_id))
            || result
                .snapshot
                .profiles
                .iter()
                .any(|p| p.path == format!("/fixture/import/{}", result.next_id))
        {
            result.next_id += 1;
        }
        result.layout();
        Ok(result)
    }
    pub fn preset(name: &str) -> Result<Self, ApiError> {
        if !PRESETS.contains(&name) {
            return Err(ApiError::new(ErrorCode::InvalidInput));
        }
        let profiles = (1..=if name == "many_20" { 20 } else { 5 })
            .map(|i| ProfileDto {
                site_count: 0,
                remember: false,
                can_auto_fill: false,
                id: format!("/fixture/config/{i}"),
                path: format!("/fixture/config/{i}"),
                name: format!("Văn phòng {i:02}"),
                usable: true,
                favorite: i == 1,
                saved: false,
                saved_suspect: false,
                last_error_code: None,
                password_not_saved: false,
                username: Some("demo".into()),
                server: Some(format!("vpn{i}.example.test")),
                protocol: Some("udp".into()),
                auth_kind: "login".into(),
            })
            .collect();
        let mut out = Self {
            snapshot: AppSnapshotDto {
                freshness: "verified".into(),
                verified_at_ms: None,
                pending_keyring_save: None,
                profiles,
                sessions: vec![],
                attempts: vec![],
                layout_count: 0,
                recommended_layout: "list".into(),
                list_browse_mode: false,
                auth_prompts: vec![],
                errors: vec![],
                app_notices: vec![],
                compression_notices: vec![],
                settings: SettingsDto {
                    favorites: vec!["/fixture/config/1".into()],
                    ..Default::default()
                },
                autostart_enabled: false,
                tray_available: true,
                system_theme: "dark".into(),
                readonly: false,
            },
            telemetry: TelemetryTickDto { sessions: vec![] },
            logs: LogsResponseDto {
                entries: vec![],
                redacted: true,
            },
            next_id: 1,
        };
        let count = match name {
            "idle" | "many_20" => 0,
            "multi_otp" => 2,
            "multi_3" => 3,
            _ => 1,
        };
        for i in 1..=count {
            out.connect_profile(&format!("/fixture/config/{i}"))?;
        }
        if name == "hero_reconnect" {
            out.snapshot.sessions[0].phase = "reconnecting".into();
        }
        if matches!(name, "multi_otp" | "auth_error" | "keyring_locked") {
            let s = out.snapshot.sessions.last_mut().unwrap();
            s.phase = "waiting".into();
            out.snapshot.auth_prompts.push(AuthPromptDto {
                slots: vec![],
                keyring_locked_read: false,
                can_use_saved_unbound: false,
                web_auth_handle: None,
                session_id: s.session_id.clone(),
                round: 1,
                step: if name == "multi_otp" { "otp" } else { "login" }.into(),
                username: Some("demo".into()),
                error_code: (name == "auth_error").then(|| "auth_rejected".into()),
                web_host: None,
                web_port: None,
                keyring_locked_profile: (name == "keyring_locked")
                    .then(|| "/fixture/config/1".into()),
            });
        }
        if name == "creating_attempt" {
            out.snapshot.attempts.push(AttemptDto {
                attempt_id: 1,
                config_path: "/fixture/config/1".into(),
                session_id: Some(out.snapshot.sessions[0].session_id.clone()),
                phase: "creating".into(),
            });
            out.snapshot.sessions[0].phase = "connecting".into();
        }
        Ok(out)
    }

    fn guard(&self) -> Result<(), ApiError> {
        if self.snapshot.readonly {
            Err(ApiError::new(ErrorCode::ReadOnly))
        } else {
            Ok(())
        }
    }

    fn layout(&mut self) {
        self.snapshot.layout_count = self.snapshot.sessions.len();
        self.snapshot.recommended_layout =
            if self.snapshot.layout_count == 1 && !self.snapshot.list_browse_mode {
                "hero"
            } else {
                "list"
            }
            .into();
    }

    pub fn connect_profile(&mut self, path: &str) -> Result<(), ApiError> {
        self.guard()?;
        let p = self
            .snapshot
            .profiles
            .iter()
            .find(|p| p.path == path && p.usable)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?;
        if self
            .snapshot
            .sessions
            .iter()
            .any(|s| s.config_path.as_deref() == Some(path))
        {
            return Err(ApiError::new(ErrorCode::InvalidInput));
        }
        let id = format!("/fixture/session/{}", self.next_id);
        self.next_id += 1;
        let points: Vec<_> = (0..60)
            .map(|i| {
                let down = (i != 30).then(|| 800_000. + (i as f64 / 6.).sin() * 250_000.);
                TelemetryPointDto {
                    ts_ms: 1_700_000_000_000 + i * 1000,
                    down_bps: down,
                    up_bps: down.map(|v| v * 0.12),
                }
            })
            .collect();
        let now_unix_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.snapshot.sessions.push(SessionDto {
            sites_pending: false,
            sites_no_dns: false,
            access_unverified: false,
            session_id: id.clone(),
            config_path: Some(path.into()),
            config_name: Some(p.name.clone()),
            phase: "connected".into(),
            device_name: Some(format!("tun{}", self.next_id)),
            connected_to: p.server.clone(),
            session_created: Some(now_unix_secs.saturating_sub(4925)),
            is_external: false,
            can_stop: true,
            rx_bytes: Some(48_000_000),
            tx_bytes: Some(5_760_000),
            down_bps: points.last().unwrap().down_bps,
            up_bps: points.last().unwrap().up_bps,
        });
        self.telemetry.sessions.push(SessionTelemetryDto {
            session_id: id,
            rx_bytes: Some(48_000_000),
            tx_bytes: Some(5_760_000),
            down_bps: points.last().unwrap().down_bps,
            up_bps: points.last().unwrap().up_bps,
            points,
        });
        self.layout();
        Ok(())
    }

    pub fn disconnect_session(&mut self, id: &str) -> Result<(), ApiError> {
        self.guard()?;
        if !self.snapshot.sessions.iter().any(|s| s.session_id == id) {
            return Err(ApiError::new(ErrorCode::NotFound));
        }
        self.snapshot.sessions.retain(|s| s.session_id != id);
        self.snapshot.auth_prompts.retain(|p| p.session_id != id);
        self.telemetry.sessions.retain(|s| s.session_id != id);
        self.layout();
        Ok(())
    }

    pub fn cancel_attempt(&mut self, id: u64) -> Result<(), ApiError> {
        self.guard()?;
        let index = self
            .snapshot
            .attempts
            .iter()
            .position(|a| a.attempt_id == id)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?;
        let attempt = self.snapshot.attempts.remove(index);
        if let Some(s) = attempt.session_id {
            self.disconnect_session(&s)?;
        }
        Ok(())
    }

    pub fn submit_auth(
        &mut self,
        id: &str,
        round: u64,
        secret: SecretString,
    ) -> Result<(), ApiError> {
        self.guard()?;
        drop(secret);
        let index = self
            .snapshot
            .auth_prompts
            .iter()
            .position(|p| p.session_id == id && p.round == round)
            .ok_or_else(|| ApiError::new(ErrorCode::HandleRevoked))?;
        self.snapshot.auth_prompts.remove(index);
        if let Some(s) = self
            .snapshot
            .sessions
            .iter_mut()
            .find(|s| s.session_id == id)
        {
            s.phase = "connected".into();
        }
        Ok(())
    }

    pub fn toggle_favorite(&mut self, path: &str) -> Result<(), ApiError> {
        self.guard()?;
        let p = self
            .snapshot
            .profiles
            .iter_mut()
            .find(|p| p.path == path)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound))?;
        p.favorite = !p.favorite;
        self.snapshot.settings.favorites = self
            .snapshot
            .profiles
            .iter()
            .filter(|p| p.favorite)
            .map(|p| p.path.clone())
            .collect();
        Ok(())
    }

    pub fn save_settings(&mut self, settings: SettingsDto) -> Result<(), ApiError> {
        self.guard()?;
        if !["system", "dark", "light"].contains(&settings.theme.as_str())
            || !["vi", "en"].contains(&settings.language.as_str())
        {
            return Err(ApiError::new(ErrorCode::InvalidInput));
        }
        for p in &mut self.snapshot.profiles {
            p.favorite = settings.favorites.contains(&p.path);
        }
        self.snapshot.settings = settings;
        Ok(())
    }

    pub fn set_autostart(&mut self, enabled: bool) -> Result<(), ApiError> {
        self.guard()?;
        self.snapshot.autostart_enabled = enabled;
        Ok(())
    }

    pub fn import_profile(&mut self, name: &str) -> Result<String, ApiError> {
        self.guard()?;
        if name.trim().is_empty() {
            return Err(ApiError::new(ErrorCode::InvalidInput));
        }
        if self.snapshot.profiles.iter().any(|p| p.name == name) {
            return Err(ApiError::new(ErrorCode::DuplicateConfigName));
        }
        let path = format!("/fixture/import/{}", self.next_id);
        self.next_id += 1;
        self.snapshot.profiles.push(ProfileDto {
            site_count: 0,
            remember: false,
            can_auto_fill: false,
            id: path.clone(),
            path: path.clone(),
            name: name.into(),
            usable: true,
            favorite: false,
            saved: false,
            saved_suspect: false,
            last_error_code: None,
            password_not_saved: false,
            username: None,
            server: None,
            protocol: None,
            auth_kind: "login".into(),
        });
        Ok(path)
    }

    pub fn delete_profile(&mut self, path: &str) -> Result<(), ApiError> {
        self.guard()?;
        if !self.snapshot.profiles.iter().any(|p| p.path == path) {
            return Err(ApiError::new(ErrorCode::NotFound));
        }
        self.snapshot.profiles.retain(|p| p.path != path);
        self.snapshot.settings.favorites.retain(|p| p != path);
        Ok(())
    }

    pub fn clear_logs(&mut self, session_id: Option<&str>) -> Result<(), ApiError> {
        self.guard()?;
        self.logs
            .entries
            .retain(|e| session_id.is_some() && e.session_id.as_deref() != session_id);
        Ok(())
    }

    pub fn set_list_browse_mode(&mut self, enabled: bool) {
        self.snapshot.list_browse_mode = enabled;
        self.layout();
    }
}
