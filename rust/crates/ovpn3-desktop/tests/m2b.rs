//! Kiểm chứng biên metadata IPC; không mở socket hoặc kết nối dịch vụ.
use ovpn3_core::auth::SecretString;
use ovpn3_desktop::dto::{ApiError, ErrorCode};
use ovpn3_desktop::fixture::{Fixture, PRESETS};

#[tokio::test]
async fn t_m2b_fixture_cli_and_cancel() {
    use ovpn3_desktop::{service::AppService, Options};
    let options = Options::parse(["--fixture".into(), "creating_attempt".into()]).unwrap();
    assert!(options.skips_instance_lock());
    assert_eq!(
        options.secret_backend,
        ovpn3_desktop::keyring::SecretBackend::Mock
    );
    assert_eq!(
        options.webview_path(std::path::Path::new("/tmp/fixture")),
        std::path::PathBuf::from("/tmp/fixture/webview")
    );
    assert!(Options::parse(["--fixture".into()]).is_err());
    let service = AppService::fixture(options.fixture.as_deref().unwrap(), false).unwrap();
    service.cancel_attempt("/fixture/config/1").await.unwrap();
    let snapshot = service.get_snapshot().await.unwrap();
    assert!(snapshot.attempts.is_empty());
    assert!(snapshot.sessions.is_empty());
}

#[tokio::test]
async fn t_m2b_sigterm_non_interactive_quit() {
    use ovpn3_desktop::{
        lifecycle::QuitOutcome,
        service::{AppService, Backend},
    };
    let service = AppService::fixture("creating_attempt", false).unwrap();
    {
        let mut state = service.state.lock().await;
        let Backend::Fixture(f) = &mut state.backend else {
            panic!("fixture")
        };
        f.connect_profile("/fixture/config/2").unwrap();
    }
    assert_eq!(service.request_quit(true).await, QuitOutcome::Aborted);
    assert!(matches!(
        service.request_quit(false).await,
        QuitOutcome::Finished { quitted: true, .. }
    ));
    let snapshot = service.get_snapshot().await.unwrap();
    assert!(snapshot.attempts.is_empty());
    assert_eq!(snapshot.sessions.len(), 1);
    assert_eq!(snapshot.sessions[0].phase, "connected");
    // Chỉ kiểm tra kiểu future: không cài handler hay gửi signal cho test runner.
    drop(service.wait_for_sigterm());
}

#[derive(Default)]
struct RecordedEvents(std::sync::Mutex<Vec<(String, String, serde_json::Value)>>);
impl ovpn3_desktop::service::EventSink for RecordedEvents {
    fn emit(&self, window: &str, event: &str, payload: serde_json::Value) {
        self.0
            .lock()
            .unwrap()
            .push((window.into(), event.into(), payload));
    }
}

#[tokio::test]
async fn t_m2b_hidden_telemetry_flush() {
    use ovpn3_desktop::service::AppService;
    let service = AppService::fixture("hero", false).unwrap();
    let sink = std::sync::Arc::new(RecordedEvents::default());
    service.set_event_sink(sink.clone()).await;
    service.set_main_visible(false).await.unwrap();
    for i in 0..65 {
        service
            .sample_fixture_telemetry(1_700_000_060_000 + i * 1000)
            .await
            .unwrap();
    }
    assert!(sink.0.lock().unwrap().is_empty());
    let windows = service.get_telemetry_windows().await.unwrap();
    assert_eq!(windows.sessions[0].points.len(), 60);
    assert_eq!(windows.sessions[0].points[0].ts_ms, 1_700_000_065_000);
    service.set_main_visible(true).await.unwrap();
    let events = sink.0.lock().unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!((&*events[0].0, &*events[0].1), ("main", "state_changed"));
    assert_eq!((&*events[1].0, &*events[1].1), ("main", "telemetry_tick"));
    assert_eq!(events[1].2, serde_json::to_value(windows).unwrap());
}

#[tokio::test]
async fn delete_failure_keeps_secret_and_favorite() {
    use ovpn3_dbus::error::DbusError;
    use ovpn3_desktop::{
        config_store::ConfigStore,
        keyring::{Keyring, SecretBackend},
        service::remove_then_cleanup,
    };
    let root = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(Some(root.path()), false);
    store
        .update(|c| c.settings.favorites.push("/config/1".into()))
        .unwrap();
    let mut keyring = Keyring::new(SecretBackend::Mock, false);
    keyring
        .save_secret("demo", SecretString::new("DO_NOT_EXPORT".into()))
        .await;
    let result = remove_then_cleanup(
        false,
        async { Err(DbusError::Denied) },
        &store,
        &mut keyring,
        "demo",
        "/config/1",
    )
    .await;
    assert_eq!(result.unwrap_err().code, ErrorCode::Denied);
    assert_eq!(keyring.mock.items["demo"].len(), 1);
    assert_eq!(store.load().unwrap().settings.favorites, vec!["/config/1"]);
    remove_then_cleanup(
        false,
        async { Ok(()) },
        &store,
        &mut keyring,
        "demo",
        "/config/1",
    )
    .await
    .unwrap();
    assert!(keyring.mock.items["demo"].is_empty());
    assert!(store.load().unwrap().settings.favorites.is_empty());
}

#[tokio::test]
async fn termination_preserves_established_sessions() {
    use ovpn3_core::{coordinator::Coordinator, model::*};
    use std::{cell::RefCell, rc::Rc};
    let epoch = Epoch {
        bus: 1,
        config_owner: Some(":1.1".into()),
        session_owner: Some(":1.2".into()),
    };
    let key = |id| ProfileKey {
        owner_uid: 1000,
        path: format!("/config/{id}"),
        import_timestamp: 1,
    };
    let profiles: Vec<_> = (1..=2)
        .map(|id| ConfigRef {
            key: key(id),
            name: format!("VPN {id}"),
            usable: true,
            access: Access::Current,
        })
        .collect();
    let mut c = Coordinator::new(epoch.clone());
    c.snapshot(&epoch, 1, profiles.clone(), vec![], Coverage::Complete);
    let a = c.connect(&key(1)).unwrap();
    let established = SessionRef {
        path: "/session/established".into(),
        session_created: 1,
    };
    c.created(&a.fence, Outcome::Ok, Some(established.clone()));
    c.snapshot(
        &epoch,
        2,
        profiles,
        vec![Session {
            reference: established.clone(),
            profile: Some(key(1)),
            phase: Phase::Connected,
            access: Access::Current,
        }],
        Coverage::Complete,
    );
    let b = c.connect(&key(2)).unwrap();
    c.created(
        &b.fence,
        Outcome::Ok,
        Some(SessionRef {
            path: "/session/creating".into(),
            session_created: 2,
        }),
    );
    let effects = Rc::new(RefCell::new(vec![]));
    let captured = effects.clone();
    let result = ovpn3_desktop::service::terminate_coordinator(&mut c, move |e| {
        captured.borrow_mut().push(e);
        async {}
    })
    .await;
    assert!(matches!(
        result,
        ovpn3_desktop::lifecycle::QuitOutcome::Finished { quitted: true, .. }
    ));
    let effects = effects.borrow();
    assert_eq!(effects.len(), 1);
    assert_eq!(
        effects[0].session.as_ref().unwrap().path,
        "/session/creating"
    );
    assert!(c
        .view()
        .sessions
        .iter()
        .any(|s| s.reference == established && s.phase == Phase::Connected));
}

#[test]
fn fixture_presets_and_mutations_are_deterministic() {
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    for preset in PRESETS {
        let mut f = Fixture::preset(preset).unwrap();
        let mut other = Fixture::preset(preset).unwrap();
        for (a, b) in f
            .snapshot
            .sessions
            .iter_mut()
            .zip(other.snapshot.sessions.iter_mut())
        {
            let ca = a.session_created.expect("session_created động");
            let cb = b.session_created.expect("session_created động");
            assert!(cb.abs_diff(ca) <= 2);
            let expected = now_secs.saturating_sub(4925);
            assert!(ca.abs_diff(expected) <= 5);
            b.session_created = a.session_created;
        }
        assert_eq!(
            serde_json::to_value(&f.snapshot).unwrap(),
            serde_json::to_value(&other.snapshot).unwrap()
        );
        for session in &f.telemetry.sessions {
            assert_eq!(session.points.len(), 60);
            assert!(session.points[30].down_bps.is_none());
            assert!(session.points[30].up_bps.is_none());
            assert_eq!(session.points[59].ts_ms - session.points[0].ts_ms, 59_000);
        }
        for prompt in f.snapshot.auth_prompts.clone() {
            f.submit_auth(
                &prompt.session_id,
                prompt.round,
                SecretString::new("DO_NOT_EXPORT".into()),
            )
            .unwrap();
        }
        assert!(!serde_json::to_string(&f.snapshot)
            .unwrap()
            .contains("DO_NOT_EXPORT"));
        assert!(!format!("{:?}", f.snapshot).contains("DO_NOT_EXPORT"));
        for session in f.snapshot.sessions.clone() {
            f.disconnect_session(&session.session_id).unwrap();
        }
        assert_eq!(f.snapshot.layout_count, 0);
        f.connect_profile("/fixture/config/1").unwrap();
        assert_eq!(f.snapshot.recommended_layout, "hero");
        f.set_list_browse_mode(true);
        assert_eq!(f.snapshot.recommended_layout, "list");
        f.toggle_favorite("/fixture/config/1").unwrap();
        assert!(!f.snapshot.profiles[0].favorite);
        let mut settings = f.snapshot.settings.clone();
        settings.language = "en".into();
        f.save_settings(settings).unwrap();
        f.set_autostart(true).unwrap();
        assert!(f.snapshot.autostart_enabled);
        let path = f.import_profile("Tệp mới").unwrap();
        assert_eq!(
            f.import_profile("Tệp mới").unwrap_err().code,
            ErrorCode::DuplicateConfigName
        );
        f.delete_profile(&path).unwrap();
        f.clear_logs(None).unwrap();
        assert_eq!(
            f.cancel_attempt(u64::MAX).unwrap_err().code,
            ErrorCode::NotFound
        );
    }
    assert_eq!(
        Fixture::preset("many_20").unwrap().snapshot.profiles.len(),
        20
    );
    assert!(Fixture::preset("unknown").is_err());
}

#[test]
fn fixture_readonly_rejects_mutations() {
    let mut f = Fixture::preset("multi_otp").unwrap();
    f.snapshot.readonly = true;
    let before = serde_json::to_value(&f.snapshot).unwrap();
    let session = f.snapshot.sessions[0].session_id.clone();
    for result in [
        f.connect_profile("/fixture/config/3"),
        f.disconnect_session(&session),
        f.cancel_attempt(1),
        f.submit_auth(&session, 1, SecretString::new("DO_NOT_EXPORT".into())),
        f.toggle_favorite("/fixture/config/1"),
        f.set_autostart(true),
        f.delete_profile("/fixture/config/1"),
        f.clear_logs(None),
    ] {
        assert_eq!(result.unwrap_err().code, ErrorCode::ReadOnly);
    }
    let settings = f.snapshot.settings.clone();
    assert_eq!(
        f.save_settings(settings).unwrap_err().code,
        ErrorCode::ReadOnly
    );
    assert_eq!(
        f.import_profile("Mới").unwrap_err().code,
        ErrorCode::ReadOnly
    );
    assert_eq!(before, serde_json::to_value(&f.snapshot).unwrap());
}

#[test]
fn fixture_json_roundtrip_filters_error_details() {
    let fixture = Fixture::preset("hero").unwrap();
    let mut snapshot = serde_json::to_value(&fixture.snapshot).unwrap();
    snapshot["errors"] = serde_json::json!([
        {"code": "ExternalFileRefs", "details": ["ca", "DO_NOT_EXPORT"]},
        {"code": "Unknown", "details": ["DO_NOT_EXPORT"]}
    ]);
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("fixture.json");
    std::fs::write(
        &path,
        serde_json::to_vec(&serde_json::json!({
            "snapshot": snapshot, "telemetry": fixture.telemetry, "logs": fixture.logs
        }))
        .unwrap(),
    )
    .unwrap();
    let loaded = Fixture::load(path.to_str().unwrap()).unwrap();
    let serialized = serde_json::to_string(&loaded.snapshot).unwrap();
    assert!(!serialized.contains("DO_NOT_EXPORT"));
    assert!(!format!("{:?}", loaded.snapshot).contains("DO_NOT_EXPORT"));
    assert_eq!(loaded.snapshot.layout_count, 1);
}

#[test]
fn error_details_reject_untrusted_values() {
    let error = ApiError::external_file_refs(&[
        "ca".into(),
        "password=DO_NOT_EXPORT".into(),
        "/tmp/DO_NOT_EXPORT.key".into(),
    ]);
    assert_eq!(
        serde_json::to_value(&error).unwrap(),
        serde_json::json!({"code": "ExternalFileRefs", "details": ["ca"]})
    );
    assert!(!format!("{error:?}").contains("DO_NOT_EXPORT"));
    for code in [ErrorCode::Denied, ErrorCode::Unknown, ErrorCode::ReadOnly] {
        assert_eq!(
            serde_json::to_value(ApiError::new(code)).unwrap()["details"],
            serde_json::json!([])
        );
    }
}

#[test]
fn t_m2b_capability_split() {
    use std::collections::BTreeSet;
    let permissions = |source: &str| -> BTreeSet<String> {
        serde_json::from_str::<serde_json::Value>(source).unwrap()["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap().to_owned())
            .collect()
    };
    let logs = permissions(include_str!("../capabilities/logs.json"));
    let expected: BTreeSet<_> = [
        "core:event:allow-listen",
        "core:event:allow-unlisten",
        "allow-get-logs",
        "allow-export-logs-text",
        "allow-clear-logs",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(logs, expected);
    let main = permissions(include_str!("../capabilities/main.json"));
    assert!(main.is_disjoint(
        &logs
            .iter()
            .filter(|s| s.starts_with("allow-"))
            .cloned()
            .collect()
    ));
    let build = include_str!("../build.rs");
    let registered: BTreeSet<_> = build
        .split('"')
        .enumerate()
        .filter(|(i, s)| i % 2 == 1 && s.contains('_') && *s != "CARGO_FEATURE_DESKTOP")
        .map(|(_, s)| format!("allow-{}", s.replace('_', "-")))
        .collect();
    let allowed: BTreeSet<_> = main
        .union(&logs)
        .filter(|s| s.starts_with("allow-"))
        .cloned()
        .collect();
    assert_eq!(registered.len(), 33);
    assert_eq!(registered, allowed);
    assert_eq!(main.len(), 32);
    for permission in [
        "allow-get-profile-sites",
        "allow-evaluate-sites",
        "allow-save-profile-sites",
        "allow-reconnect-profile",
    ] {
        assert!(main.contains(permission));
        assert!(!logs.contains(permission));
    }
}

#[tokio::test]
async fn t_m2b_service_ipc_mutations() {
    use ovpn3_desktop::service::AppService;
    let service = AppService::fixture("idle", false).unwrap();
    service.connect_profile("/fixture/config/1").await.unwrap();
    let id = service.get_snapshot().await.unwrap().sessions[0]
        .session_id
        .clone();
    service.disconnect_session(&id).await.unwrap();
    service.toggle_favorite("Văn phòng 01").await.unwrap();
    service.retry_keyring_save("Văn phòng 01").await.unwrap();
    assert!(service.get_snapshot().await.unwrap().profiles[0].saved);
    service.forget_credentials("Văn phòng 01").await.unwrap();
    assert!(!service.get_snapshot().await.unwrap().profiles[0].saved);
    service.set_autostart(true).await.unwrap();
    service.set_list_browse_mode(true).await.unwrap();
    assert!(service.get_snapshot().await.unwrap().autostart_enabled);
    assert!(service
        .open_external_https("file:///etc/passwd")
        .await
        .is_err());
    let readonly = AppService::fixture("idle", true).unwrap();
    assert_eq!(
        readonly
            .connect_profile("/fixture/config/1")
            .await
            .unwrap_err()
            .code,
        ErrorCode::ReadOnly
    );
}

#[tokio::test]
async fn t_m2b_service_auth_import_logs() {
    use ovpn3_desktop::service::AppService;
    let service = AppService::fixture("multi_otp", false).unwrap();
    let prompt = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
    service
        .submit_auth(
            &prompt.session_id,
            prompt.round,
            std::collections::BTreeMap::from([("otp".into(), "123456".into())]),
            false,
        )
        .await
        .unwrap();
    assert!(service
        .get_snapshot()
        .await
        .unwrap()
        .auth_prompts
        .is_empty());
    assert_eq!(
        service
            .submit_auth(&prompt.session_id, prompt.round, Default::default(), false)
            .await
            .unwrap_err()
            .code,
        ErrorCode::HandleRevoked
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.ovpn");
    std::fs::write(&path, "remote vpn.example.test 1194\nauth-user-pass\n").unwrap();
    let path = path.to_str().unwrap();
    assert!(
        service
            .preview_ovpn_file(path)
            .await
            .unwrap()
            .auth_user_pass
    );
    let imported = service.import_profile("Test", path).await.unwrap();
    assert_eq!(
        service.import_profile("Test", path).await.unwrap_err().code,
        ErrorCode::DuplicateConfigName
    );
    service.delete_profile(&imported).await.unwrap();
    assert!(service
        .get_logs(None, true)
        .await
        .unwrap()
        .entries
        .is_empty());
    assert!(service
        .export_logs_text(None, vec![], true)
        .await
        .unwrap()
        .is_empty());
    service.clear_logs(None).await.unwrap();
}

#[test]
fn t_m2b_no_zenity_portal_only() {
    let commands = include_str!("../src/commands.rs");
    assert!(commands.contains("ovpn3_dbus::portal::open_ovpn_file_chooser(&session_bus, \"\")"));
    let source_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for entry in std::fs::read_dir(source_dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "rs") {
            let source = std::fs::read_to_string(&path).unwrap();
            assert!(
                !source.to_ascii_lowercase().contains("zenity"),
                "{}",
                path.display()
            );
        }
    }
}

#[test]
fn t_m2b_theme_targets_open_windows() {
    let shell = include_str!("../src/shell.rs");
    assert!(shell.contains("for target in [\"main\", \"logs\"]"));
    assert!(shell.contains("get_webview_window(target).is_some()"));
}

#[tokio::test]
async fn t_m2b_live_interactive_quit_no_pending() {
    use ovpn3_core::{coordinator::Coordinator, model::*};
    use ovpn3_desktop::{
        config_store::ConfigStore,
        keyring::{Keyring, SecretBackend},
        lifecycle::QuitOutcome,
        service::{AppService, Backend, LiveState},
    };
    use std::{
        io::{BufRead, BufReader},
        process::{Command, Stdio},
    };
    struct PrivateBus(std::process::Child);
    impl Drop for PrivateBus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let root = tempfile::tempdir().unwrap();
    let mut daemon = PrivateBus(
        Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .arg(format!("--address=unix:path={}/bus", root.path().display()))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut address = String::new();
    BufReader::new(daemon.0.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    assert!(
        !address.trim().is_empty(),
        "dbus-daemon không tạo được bus cô lập; cần quyền bind Unix socket"
    );
    let connection = zbus::connection::Builder::address(address.trim())
        .build()
        .await
        .unwrap();
    let epoch = Epoch {
        bus: 1,
        config_owner: Some(":1.1".into()),
        session_owner: Some(":1.2".into()),
    };
    let service = AppService::live(
        LiveState {
            bus: ovpn3_dbus::client::OpenVpnBus::from_connection(connection),
            config: ConfigStore::new(Some(root.path()), false),
            keyring: Keyring::new(SecretBackend::Mock, false),
            coordinator: Coordinator::new(epoch.clone()),
        },
        false,
    )
    .await
    .unwrap();
    let sink = std::sync::Arc::new(RecordedEvents::default());
    service.set_event_sink(sink.clone()).await;
    assert_eq!(
        service.request_quit(true).await,
        QuitOutcome::Finished {
            quitted: true,
            cancelled: vec![],
            inflight_ok: true
        }
    );
    assert!(sink.0.lock().unwrap().is_empty());
    let key = ProfileKey {
        owner_uid: 1000,
        path: "/config/creating".into(),
        import_timestamp: 1,
    };
    let attempt_id = {
        let mut state = service.state.lock().await;
        let Backend::Live(live) = &mut state.backend else {
            panic!("Live")
        };
        live.coordinator.snapshot(
            &epoch,
            1,
            vec![ConfigRef {
                key: key.clone(),
                name: "Test".into(),
                usable: true,
                access: Access::Current,
            }],
            vec![],
            Coverage::Complete,
        );
        live.coordinator.connect(&key).unwrap().fence.op_id
    };
    assert_eq!(service.request_quit(true).await, QuitOutcome::Aborted);
    let events = sink.0.lock().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, "main");
    assert_eq!(events[0].1, "quit_confirm_requested");
    assert_eq!(
        events[0].2,
        serde_json::json!({"attempt_ids": [attempt_id]})
    );
}

#[tokio::test]
async fn t_m4a_cold_start_epoch_and_readonly_browse() {
    use ovpn3_desktop::service::{resolve_refresh_epoch, AppService};

    // Cold-start activation: config_owner None -> Some(":1.42") phải được chấp nhận.
    let epoch = resolve_refresh_epoch(
        None,
        Some(":1.2".into()),
        Some(":1.42".into()),
        Some(":1.2".into()),
    )
    .unwrap();
    assert_eq!(epoch.config_owner.as_deref(), Some(":1.42"));
    assert_eq!(epoch.session_owner.as_deref(), Some(":1.2"));

    // Cả hai daemon đều cold-start: chấp nhận.
    let both_cold =
        resolve_refresh_epoch(None, None, Some(":1.10".into()), Some(":1.20".into())).unwrap();
    assert_eq!(both_cold.config_owner.as_deref(), Some(":1.10"));
    assert_eq!(both_cold.session_owner.as_deref(), Some(":1.20"));

    // Owner đã có nhưng đổi giữa chừng -> từ chối Unavailable.
    assert_eq!(
        resolve_refresh_epoch(
            Some(":1.1".into()),
            Some(":1.2".into()),
            Some(":1.9".into()),
            Some(":1.2".into()),
        )
        .unwrap_err()
        .code,
        ErrorCode::Unavailable
    );
    assert_eq!(
        resolve_refresh_epoch(
            Some(":1.1".into()),
            Some(":1.2".into()),
            Some(":1.1".into()),
            None,
        )
        .unwrap_err()
        .code,
        ErrorCode::Unavailable
    );

    // Chuyển đổi List <-> Hero là điều hướng UI chỉ đọc, phải chạy được khi --readonly.
    let readonly = AppService::fixture("hero", true).unwrap();
    assert_eq!(
        readonly.get_snapshot().await.unwrap().recommended_layout,
        "hero"
    );
    readonly.set_list_browse_mode(true).await.unwrap();
    let snap = readonly.get_snapshot().await.unwrap();
    assert!(snap.list_browse_mode);
    assert_eq!(snap.recommended_layout, "list");
    readonly.set_list_browse_mode(false).await.unwrap();
    let snap = readonly.get_snapshot().await.unwrap();
    assert!(!snap.list_browse_mode);
    assert_eq!(snap.recommended_layout, "hero");
}

#[tokio::test]
async fn t_m4a_live_refresh_no_keyring_retry_loop_telemetry_and_web_prompt() {
    use ovpn3_core::{coordinator::Coordinator, model::*};
    use ovpn3_desktop::{
        config_store::ConfigStore,
        keyring::{Keyring, SecretBackend},
        service::{AppService, Backend, LiveState},
    };
    use std::{
        collections::HashMap,
        io::{BufRead, BufReader},
        process::{Command, Stdio},
        sync::{Arc, Mutex as StdMutex},
    };
    use zbus::OwnedObjectPath;

    const CFG_PATH: &str = "/net/openvpn/v3/configuration/cfg1";
    const SESS_PATH: &str = "/net/openvpn/v3/sessions/sess1";

    struct MockState {
        has_session: bool,
        status: (u32, u32, String),
        rx: i64,
        tx: i64,
        slots: Vec<(u32, u32, u32, String, String, bool)>,
    }

    struct MockCfgMgr;
    #[zbus::interface(name = "net.openvpn.v3.configuration")]
    impl MockCfgMgr {
        fn fetch_available_configs(&self) -> Vec<OwnedObjectPath> {
            vec![OwnedObjectPath::try_from(CFG_PATH).unwrap()]
        }
    }

    struct MockCfgObj;
    #[zbus::interface(name = "net.openvpn.v3.configuration")]
    impl MockCfgObj {
        #[zbus(property, name = "name")]
        fn name(&self) -> &str {
            "Corp"
        }
        #[zbus(property, name = "owner")]
        fn owner(&self) -> u32 {
            1000
        }
        #[zbus(property, name = "import_timestamp")]
        fn import_timestamp(&self) -> u64 {
            1_750_000_000
        }
        #[zbus(property, name = "last_used_timestamp")]
        fn last_used_timestamp(&self) -> u64 {
            1_750_000_000
        }
        #[zbus(property, name = "persistent")]
        fn persistent(&self) -> bool {
            true
        }
        #[zbus(property, name = "readonly")]
        fn readonly(&self) -> bool {
            false
        }
        #[zbus(property, name = "valid")]
        fn valid(&self) -> bool {
            true
        }
        fn fetch(&self) -> String {
            "remote vpn.corp.test 1194 udp\nauth-user-pass\n".into()
        }
    }

    struct MockSessMgr(Arc<StdMutex<MockState>>);
    #[zbus::interface(name = "net.openvpn.v3.sessions")]
    impl MockSessMgr {
        fn fetch_available_sessions(&self) -> Vec<OwnedObjectPath> {
            if self.0.lock().unwrap().has_session {
                vec![OwnedObjectPath::try_from(SESS_PATH).unwrap()]
            } else {
                vec![]
            }
        }
        fn new_tunnel(&self, _config: OwnedObjectPath) -> OwnedObjectPath {
            self.0.lock().unwrap().has_session = true;
            OwnedObjectPath::try_from(SESS_PATH).unwrap()
        }
    }

    struct MockSessObj(Arc<StdMutex<MockState>>);
    #[zbus::interface(name = "net.openvpn.v3.sessions")]
    impl MockSessObj {
        #[zbus(property, name = "config_name")]
        fn config_name(&self) -> &str {
            "Corp"
        }
        #[zbus(property, name = "config_path")]
        fn config_path(&self) -> OwnedObjectPath {
            OwnedObjectPath::try_from(CFG_PATH).unwrap()
        }
        #[zbus(property, name = "connected_to")]
        fn connected_to(&self) -> (String, String, u32) {
            ("udp".into(), "vpn.corp.test".into(), 1194)
        }
        #[zbus(property, name = "device_name")]
        fn device_name(&self) -> &str {
            "tun0"
        }
        #[zbus(property, name = "owner")]
        fn owner(&self) -> u32 {
            1000
        }
        #[zbus(property, name = "session_created")]
        fn session_created(&self) -> u64 {
            1_750_000_123
        }
        #[zbus(property, name = "statistics")]
        fn statistics(&self) -> HashMap<String, i64> {
            let s = self.0.lock().unwrap();
            HashMap::from([("BYTES_IN".into(), s.rx), ("BYTES_OUT".into(), s.tx)])
        }
        #[zbus(property, name = "status")]
        fn status(&self) -> (u32, u32, String) {
            self.0.lock().unwrap().status.clone()
        }
        #[zbus(property, name = "backend_pid")]
        fn backend_pid(&self) -> u32 {
            4242
        }
        fn user_input_queue_get_type_group(&self) -> Vec<(u32, u32)> {
            let s = self.0.lock().unwrap();
            let mut out = Vec::new();
            for (t, g, _, _, _, _) in &s.slots {
                if !out.contains(&(*t, *g)) {
                    out.push((*t, *g));
                }
            }
            out
        }
        fn user_input_queue_check(&self, t: u32, g: u32) -> Vec<u32> {
            self.0
                .lock()
                .unwrap()
                .slots
                .iter()
                .filter(|(st, sg, _, _, _, _)| *st == t && *sg == g)
                .map(|(_, _, id, _, _, _)| *id)
                .collect()
        }
        fn user_input_queue_fetch(
            &self,
            t: u32,
            g: u32,
            id: u32,
        ) -> (u32, u32, u32, String, String, bool) {
            self.0
                .lock()
                .unwrap()
                .slots
                .iter()
                .find(|(st, sg, sid, _, _, _)| *st == t && *sg == g && *sid == id)
                .cloned()
                .unwrap()
        }
        fn user_input_provide(&self, t: u32, g: u32, id: u32, _val: &str) {
            self.0
                .lock()
                .unwrap()
                .slots
                .retain(|(st, sg, sid, _, _, _)| !(*st == t && *sg == g && *sid == id));
        }
        fn ready(&self) {}
        fn connect(&self) {}
        fn disconnect(&self) {}
    }

    struct PrivateBus(std::process::Child);
    impl Drop for PrivateBus {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let root = tempfile::tempdir().unwrap();
    let mut daemon = PrivateBus(
        Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .arg(format!("--address=unix:path={}/bus", root.path().display()))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut address = String::new();
    BufReader::new(daemon.0.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();

    let mock_state = Arc::new(StdMutex::new(MockState {
        has_session: false,
        status: (2, 20, "Auth required".into()), // Waiting (SessAuthUserpass)
        rx: 1000,
        tx: 500,
        slots: vec![
            (1, 1, 0, "username".into(), "Username".into(), false),
            (1, 1, 1, "password".into(), "Password".into(), true),
        ],
    }));

    let _server = zbus::connection::Builder::address(address.trim())
        .name(ovpn3_dbus::client::CONFIG)
        .name(ovpn3_dbus::client::SESSIONS)
        .serve_at(ovpn3_dbus::client::CONFIG_PATH, MockCfgMgr)
        .serve_at(CFG_PATH, MockCfgObj)
        .serve_at(
            ovpn3_dbus::client::SESSION_PATH,
            MockSessMgr(mock_state.clone()),
        )
        .serve_at(SESS_PATH, MockSessObj(mock_state.clone()))
        .build()
        .await
        .unwrap();

    let client_conn = zbus::connection::Builder::address(address.trim())
        .build()
        .await
        .unwrap();

    let mut keyring = Keyring::new(SecretBackend::Mock, false);
    keyring.mock.items.insert(
        "Corp".into(),
        vec![(1, SecretString::new("old-secret".into()))],
    );
    keyring.mock.locked = true;
    let service = AppService::live(
        LiveState {
            bus: ovpn3_dbus::client::OpenVpnBus::from_connection(client_conn),
            config: ConfigStore::new(Some(root.path()), false),
            keyring,
            coordinator: Coordinator::new(Epoch {
                bus: 0,
                config_owner: None,
                session_owner: None,
            }),
        },
        false,
    )
    .await
    .unwrap();

    // 1. Initial refresh discovers profile.
    service.refresh_live().await.unwrap();
    let snap = service.get_snapshot().await.unwrap();
    assert_eq!(snap.profiles.len(), 1);
    assert_eq!(snap.profiles[0].name, "Corp");

    // 2. Connect -> auth prompt -> submit with remember=true -> daemon transitions to Connected.
    service.connect_profile(CFG_PATH).await.unwrap();
    let prompt = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
    assert_eq!(prompt.step, "login");
    service
        .submit_auth(
            SESS_PATH,
            prompt.round,
            std::collections::BTreeMap::from([
                ("username".into(), "alice".into()),
                ("password".into(), "DO_NOT_EXPORT".into()),
            ]),
            true,
        )
        .await
        .unwrap();

    {
        let mut s = mock_state.lock().unwrap();
        s.status = (2, 7, "Connected".into()); // ConnConnected
    }

    // 3. First refresh after Connected tries save_secret ONCE -> Locked -> must NOT loop on subsequent refreshes!
    service.refresh_live().await.unwrap();
    let checks_after_first = {
        let state = service.state.lock().await;
        let Backend::Live(live) = &state.backend else {
            panic!("live")
        };
        live.keyring.mock.presence_checks
    };
    assert_eq!(checks_after_first, 1);

    // 4. Advance telemetry counters & wait >= 500ms, run 2 more refreshes -> NO extra Keyring retries AND telemetry rates populated!
    tokio::time::sleep(std::time::Duration::from_millis(550)).await;
    {
        let mut s = mock_state.lock().unwrap();
        s.rx = 11_000;
        s.tx = 2_500;
    }
    service.refresh_live().await.unwrap();
    service.refresh_live().await.unwrap();

    let checks_after_more_refreshes = {
        let state = service.state.lock().await;
        let Backend::Live(live) = &state.backend else {
            panic!("live")
        };
        live.keyring.mock.presence_checks
    };
    assert_eq!(
        checks_after_more_refreshes, checks_after_first,
        "refresh_live không được lặp vô hạn save_secret khi Keyring bị Locked"
    );

    let snap = service.get_snapshot().await.unwrap();
    assert!(!snap.profiles[0].saved);
    let sess = &snap.sessions[0];
    assert_eq!(sess.connected_to.as_deref(), Some("vpn.corp.test:1194"));
    assert_eq!(sess.device_name.as_deref(), Some("tun0"));
    assert_eq!(sess.session_created, Some(1_750_000_123));
    assert_eq!(sess.rx_bytes, Some(11_000));
    assert_eq!(sess.tx_bytes, Some(2_500));
    assert!(sess.down_bps.is_some_and(|v| v > 0.0));
    assert!(sess.up_bps.is_some_and(|v| v > 0.0));
    let telem = service.get_telemetry_windows().await.unwrap();
    assert_eq!(telem.sessions[0].rx_bytes, Some(11_000));
    assert_eq!(telem.sessions[0].tx_bytes, Some(2_500));
    assert!(telem.sessions[0].down_bps.is_some_and(|v| v > 0.0));

    // 5. Explicit retry_keyring_save succeeds after unlock & snapshot reflects saved=true immediately (zero 1-tick lag).
    {
        let mut state = service.state.lock().await;
        let Backend::Live(live) = &mut state.backend else {
            panic!("live")
        };
        live.keyring.mock.locked = false;
    }
    service.retry_keyring_save("Corp").await.unwrap();
    let snap = service.get_snapshot().await.unwrap();
    assert!(snap.profiles[0].saved);

    // 6. WebAuth slot populates web_host & web_port on AuthPromptDto.
    {
        let mut s = mock_state.lock().unwrap();
        s.status = (3, 22, "Web auth".into()); // SessAuthUrl -> Waiting
        s.slots = vec![(
            1,
            9, // OpenUrl -> WebAuth
            0,
            "openurl".into(),
            "https://sso.corp.test:8443/saml".into(),
            false,
        )];
    }
    service.refresh_live().await.unwrap();
    let snap = service.get_snapshot().await.unwrap();
    assert_eq!(snap.auth_prompts.len(), 1);
    assert_eq!(snap.auth_prompts[0].step, "web");
    assert_eq!(
        snap.auth_prompts[0].web_host.as_deref(),
        Some("sso.corp.test")
    );
    assert_eq!(snap.auth_prompts[0].web_port, Some(8443));
}
