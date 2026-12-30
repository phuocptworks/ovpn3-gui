use ovpn3_core::auth::SecretString;
#[derive(Default)]
struct CollectedEvents(std::sync::Mutex<Vec<(String, serde_json::Value)>>);
impl ovpn3_desktop::service::EventSink for CollectedEvents {
    fn emit(&self, _: &str, event: &str, payload: serde_json::Value) {
        self.0.lock().unwrap().push((event.into(), payload));
    }
}
async fn replay(saved: bool, mode: &str) {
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
        list_missing: bool,
        slot_calls: usize,
        slow_call: Option<(usize, u64)>,
        vanish_on_slots: bool,
        new_unknown: bool,
        new_dead: bool,
        traffic: bool,
        object_error: bool,
        fail_config_list: bool,
        slot_delay_ms: u64,
        session_fetches: usize,
        linger_failed: bool,
        second_config: bool,
        calls: Vec<String>,
        compression_text: String,
        override_value: Option<String>,
        config_readonly: bool,
        config_owner: u32,
        write_error: bool,
        write_unknown: bool,
        write_slow: bool,
        has_session: bool,
        status: (u32, u32, String),
        rx: i64,
        tx: i64,
        slots: Vec<(u32, u32, u32, String, String, bool)>,
        config_fetches: usize,
        provided: usize,
        provide_delay_ms: u64,
        provide_accept: bool,
        edited_secret_seen: bool,
        ready_calls: usize,
        connect_calls: usize,
        connect_hangs: bool,
        disconnect_calls: usize,
        remove_on_disconnect: bool,
        disconnect_error: Option<&'static str>,
        deny_details: bool,
        fail_session_list: bool,
        fail_new_tunnel_once: bool,
        new_gate: Option<(Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>)>,
        disconnect_gate: Option<(Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>)>,
    }

    struct MockCfgMgr(Arc<StdMutex<MockState>>);
    #[zbus::interface(name = "net.openvpn.v3.configuration")]
    impl MockCfgMgr {
        fn fetch_available_configs(&self) -> zbus::fdo::Result<Vec<OwnedObjectPath>> {
            let mut st = self.0.lock().unwrap();
            st.config_fetches += 1;
            if st.fail_config_list {
                return Err(zbus::fdo::Error::Failed("mock".into()));
            }
            let mut paths = vec![OwnedObjectPath::try_from(CFG_PATH).unwrap()];
            if st.second_config {
                paths
                    .push(OwnedObjectPath::try_from("/net/openvpn/v3/configuration/cfg2").unwrap());
            }
            Ok(paths)
        }
    }

    struct MockCfgObj(Arc<StdMutex<MockState>>, bool);
    #[zbus::interface(name = "net.openvpn.v3.configuration")]
    impl MockCfgObj {
        #[zbus(property, name = "name")]
        fn name(&self) -> &str {
            if self.1 {
                "Second"
            } else {
                "Corp"
            }
        }
        #[zbus(property, name = "owner")]
        fn owner(&self) -> u32 {
            self.0.lock().unwrap().config_owner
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
            self.0.lock().unwrap().config_readonly
        }
        #[zbus(property, name = "valid")]
        fn valid(&self) -> bool {
            true
        }
        #[zbus(property, name = "overrides")]
        fn overrides(&self) -> HashMap<String, zbus::OwnedVariant> {
            self.0
                .lock()
                .unwrap()
                .override_value
                .as_ref()
                .map(|v| {
                    HashMap::from([(
                        "allow-compression".into(),
                        zbus::OwnedVariant::from(zbus::Str::from(v.as_str())),
                    )])
                })
                .unwrap_or_default()
        }
        async fn set_override(
            &self,
            key: String,
            value: zbus::OwnedVariant,
        ) -> zbus::fdo::Result<()> {
            assert_eq!(key, "allow-compression");
            assert_eq!(<&str>::try_from(&value).unwrap(), "asym");
            let (slow, denied) = {
                let mut st = self.0.lock().unwrap();
                st.calls.push("SetOverride".into());
                (st.write_slow, st.write_error)
            };
            if slow {
                tokio::time::sleep(std::time::Duration::from_secs(6)).await;
            }
            if self.0.lock().unwrap().write_unknown {
                return Err(zbus::fdo::Error::UnknownMethod("mock".into()));
            }
            if denied {
                return Err(zbus::fdo::Error::AccessDenied("mock".into()));
            }
            self.0.lock().unwrap().override_value = Some("asym".into());
            Ok(())
        }
        fn fetch(&self) -> String {
            format!(
                "remote vpn.corp.test 1194 udp\nauth-user-pass\n{}",
                self.0.lock().unwrap().compression_text
            )
        }
    }

    struct MockSessMgr(Arc<StdMutex<MockState>>);
    #[zbus::interface(name = "net.openvpn.v3.sessions")]
    impl MockSessMgr {
        fn fetch_available_sessions(&self) -> zbus::fdo::Result<Vec<OwnedObjectPath>> {
            let mut state = self.0.lock().unwrap();
            state.session_fetches += 1;
            if !state.linger_failed && matches!(state.status.1, 1 | 10 | 16 | 29) {
                state.has_session = false;
            }
            if state.fail_session_list {
                return Err(zbus::fdo::Error::Failed("mock".into()));
            }
            Ok(if state.has_session && !state.list_missing {
                vec![OwnedObjectPath::try_from(SESS_PATH).unwrap()]
            } else {
                vec![]
            })
        }
        async fn new_tunnel(&self, _config: OwnedObjectPath) -> zbus::fdo::Result<OwnedObjectPath> {
            let gate = self.0.lock().unwrap().new_gate.clone();
            if let Some((entered, release)) = gate {
                entered.notify_one();
                release.notified().await;
            }
            let mut st = self.0.lock().unwrap();
            if st.new_unknown {
                return Err(zbus::fdo::Error::UnknownMethod("cold".into()));
            }
            if st.fail_new_tunnel_once {
                st.fail_new_tunnel_once = false;
                return Err(zbus::fdo::Error::Failed("transient daemon error".into()));
            }
            st.calls.push("NewTunnel".into());
            st.has_session = !st.new_dead;
            Ok(OwnedObjectPath::try_from(SESS_PATH).unwrap())
        }
    }

    struct MockSessObj(Arc<StdMutex<MockState>>);
    #[zbus::interface(name = "net.openvpn.v3.sessions")]
    impl MockSessObj {
        #[zbus(property, name = "config_name")]
        fn config_name(&self) -> zbus::fdo::Result<&str> {
            if self.0.lock().unwrap().deny_details {
                Err(zbus::fdo::Error::AccessDenied("mock".into()))
            } else {
                Ok("Corp")
            }
        }
        #[zbus(property, name = "config_path")]
        fn config_path(&self) -> zbus::fdo::Result<OwnedObjectPath> {
            if !self.0.lock().unwrap().has_session {
                return Err(zbus::fdo::Error::UnknownMethod("missing".into()));
            }
            Ok(OwnedObjectPath::try_from(CFG_PATH).unwrap())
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
            self.0.lock().unwrap().config_owner
        }
        #[zbus(property, name = "session_created")]
        fn session_created(&self) -> zbus::fdo::Result<u64> {
            if self.0.lock().unwrap().object_error {
                return Err(zbus::fdo::Error::AccessDenied("mock".into()));
            }
            if !self.0.lock().unwrap().has_session {
                return Err(zbus::fdo::Error::UnknownMethod("missing".into()));
            }
            Ok(1_750_000_123)
        }
        #[zbus(property, name = "statistics")]
        fn statistics(&self) -> HashMap<String, i64> {
            let mut s = self.0.lock().unwrap();
            if s.traffic {
                s.rx += 1000;
            }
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
        async fn user_input_queue_get_type_group(&self) -> zbus::fdo::Result<Vec<(u32, u32)>> {
            let delay = {
                let mut s = self.0.lock().unwrap();
                s.slot_calls += 1;
                if s.vanish_on_slots {
                    s.has_session = false;
                }
                match s.slow_call {
                    Some((n, ms)) if n == s.slot_calls => ms,
                    _ => s.slot_delay_ms,
                }
            };
            if !self.0.lock().unwrap().has_session {
                return Err(zbus::fdo::Error::UnknownMethod("missing".into()));
            }
            tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
            let s = self.0.lock().unwrap();
            let mut out = Vec::new();
            for (t, g, _, _, _, _) in &s.slots {
                if !out.contains(&(*t, *g)) {
                    out.push((*t, *g));
                }
            }
            Ok(out)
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
        async fn user_input_provide(
            &self,
            t: u32,
            g: u32,
            id: u32,
            _val: &str,
        ) -> zbus::fdo::Result<()> {
            if _val.is_empty() {
                return Err(zbus::fdo::Error::InvalidArgs("empty".into()));
            }
            let (delay, accept) = {
                let mut s = self.0.lock().unwrap();
                s.provided += 1;
                (s.provide_delay_ms, s.provide_accept)
            };
            if !accept {
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
                return Ok(());
            }
            if _val == "m5-private-sentinel" {
                self.0.lock().unwrap().edited_secret_seen = true;
            }
            self.0
                .lock()
                .unwrap()
                .slots
                .retain(|(st, sg, sid, _, _, _)| !(*st == t && *sg == g && *sid == id));
            tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
            Ok(())
        }
        fn ready(&self) {
            self.0.lock().unwrap().ready_calls += 1;
        }
        async fn connect(&self) {
            let hangs = {
                let mut s = self.0.lock().unwrap();
                s.connect_calls += 1;
                s.connect_hangs
            };
            if hangs {
                std::future::pending::<()>().await;
            }
        }
        async fn disconnect(&self) -> zbus::fdo::Result<()> {
            self.0.lock().unwrap().disconnect_calls += 1;
            let gate = self.0.lock().unwrap().disconnect_gate.clone();
            if let Some((entered, release)) = gate {
                entered.notify_one();
                release.notified().await;
            }
            let mut st = self.0.lock().unwrap();
            if let Some(err) = st.disconnect_error {
                return Err(match err {
                    "not_found" => {
                        st.has_session = false;
                        zbus::fdo::Error::UnknownObject("gone".into())
                    }
                    _ => zbus::fdo::Error::Failed("mock".into()),
                });
            }
            if st.remove_on_disconnect {
                st.has_session = false;
            }
            Ok(())
        }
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
        list_missing: false,
        slot_calls: 0,
        slow_call: None,
        vanish_on_slots: false,
        new_unknown: false,
        new_dead: false,
        traffic: false,
        object_error: false,
        fail_config_list: false,
        slot_delay_ms: 0,
        session_fetches: 0,
        new_gate: None,
        disconnect_gate: None,
        config_fetches: 0,
        provided: 0,
        provide_delay_ms: 0,
        provide_accept: true,
        edited_secret_seen: false,
        ready_calls: 0,
        connect_calls: 0,
        connect_hangs: false,
        disconnect_calls: 0,
        remove_on_disconnect: mode.starts_with("m5d_"),
        disconnect_error: None,
        deny_details: false,
        fail_session_list: false,
        fail_new_tunnel_once: mode == "unknown_retry",
        linger_failed: matches!(mode, "m5d_connect_failed" | "m5k_compression"),
        second_config: mode == "m5k_d_order",
        calls: vec![],
        compression_text: String::new(),
        override_value: None,
        config_readonly: false,
        config_owner: rustix::process::getuid().as_raw(),
        write_error: false,
        write_unknown: false,
        write_slow: false,
        has_session: false,
        status: (2, 20, "Auth required".into()), // Waiting (SessAuthUserpass)
        rx: 1000,
        tx: 500,
        slots: {
            let capture: serde_json::Value = serde_json::from_str(include_str!(
                "../../ovpn3-dbus/fixtures/transcripts/capture_static_challenge.json"
            ))
            .unwrap();
            capture["events"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["tag"] == "before_ready")
                .unwrap()["slots"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| {
                    (
                        s["type"].as_u64().unwrap() as u32,
                        s["group"].as_u64().unwrap() as u32,
                        s["id"].as_u64().unwrap() as u32,
                        s["name"].as_str().unwrap().into(),
                        s["description"].as_str().unwrap().into(),
                        s["hidden"].as_bool().unwrap(),
                    )
                })
                .collect()
        },
    }));

    let _server = zbus::connection::Builder::address(address.trim())
        .name(ovpn3_dbus::client::CONFIG)
        .name(ovpn3_dbus::client::SESSIONS)
        .serve_at(
            ovpn3_dbus::client::CONFIG_PATH,
            MockCfgMgr(mock_state.clone()),
        )
        .serve_at(CFG_PATH, MockCfgObj(mock_state.clone(), false))
        .serve_at(
            "/net/openvpn/v3/configuration/cfg2",
            MockCfgObj(mock_state.clone(), true),
        )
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
    let store = ConfigStore::new(Some(root.path()), false);
    store
        .update(|c| {
            let p = c.profiles.entry("Corp".into()).or_default();
            p.username = "alice".into();
            p.remember = saved;
            p.saved = Some(saved);
            if saved && !mode.starts_with("legacy") {
                p.bound_config = Some(ovpn3_desktop::config_store::BoundConfig {
                    path: CFG_PATH.into(),
                    import_timestamp: 1_750_000_000,
                });
            }
        })
        .unwrap();
    keyring.mock.locked = mode == "locked" || mode == "forget";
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

    let events = Arc::new(CollectedEvents::default());
    service.set_event_sink(events.clone()).await;
    service.refresh_live().await.unwrap();
    if mode.starts_with("review_") {
        Box::pin(async {
            use std::time::{Duration, Instant};
            macro_rules! snap { () => { service.get_snapshot().await.unwrap() }; }
            macro_rules! js { () => { serde_json::to_value(snap!()).unwrap() }; }
            macro_rules! round { () => { snap!().auth_prompts[0].round }; }
            let creds = || std::collections::BTreeMap::from([
                ("username".to_string(), "bob".to_string()),
                ("password".to_string(), "typed-secret".to_string()),
            ]);
            let otp = || std::collections::BTreeMap::from([("static_challenge".to_string(), "654321".to_string())]);
            let show = |tag: &str, v: &serde_json::Value| {
                println!("{tag}: fresh={} sessions={} prompts={} attempts={} err={} unsaved={} saved={} pending_save={}",
                    v["freshness"], v["sessions"], v["auth_prompts"].as_array().unwrap().len(), v["attempts"],
                    v["profiles"][0]["last_error_code"], v["profiles"][0]["password_not_saved"], v["profiles"][0]["saved"], v["pending_keyring_save"]);
            };
            if mode == "review_idle_retry" || mode == "review_idle_verified" {
                service.spawn_live_watchers().await.unwrap();
                tokio::time::sleep(Duration::from_millis(1200)).await;
                if mode == "review_idle_retry" {
                    { let mut m = mock_state.lock().unwrap(); m.second_config = true; m.fail_session_list = true; }
                    assert!(service.refresh_live().await.is_err());
                    mock_state.lock().unwrap().fail_session_list = false;
                    tokio::time::timeout(Duration::from_secs(7), async {
                        loop {
                            let snapshot = snap!();
                            if snapshot.freshness == "verified" && snapshot.profiles.len() == 2 { break; }
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    }).await.unwrap();
                } else {
                    let before = { let m = mock_state.lock().unwrap(); (m.config_fetches, m.session_fetches) };
                    tokio::time::sleep(Duration::from_secs(6)).await;
                    let m = mock_state.lock().unwrap();
                    assert_eq!((m.config_fetches, m.session_fetches), before);
                }
                return;
            }
            if mode == "review_connect_timeout" {
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                service.submit_auth(SESS_PATH, round!(), creds(), false).await.unwrap();
                mock_state.lock().unwrap().connect_hangs = true;
                let error = tokio::time::timeout(Duration::from_secs(12), service.submit_auth(SESS_PATH, round!(), otp(), false)).await.unwrap().unwrap_err();
                assert_eq!(error.code, ovpn3_desktop::dto::ErrorCode::Unavailable);
                assert_eq!(mock_state.lock().unwrap().connect_calls, 1);
                service.cancel_attempt(CFG_PATH).await.unwrap();
                assert_eq!(mock_state.lock().unwrap().disconnect_calls, 1);
                assert_eq!(mock_state.lock().unwrap().connect_calls, 1);
                return;
            }
            if mode == "review_newtunnel_cold" {
                mock_state.lock().unwrap().new_unknown = true;
                let e = Box::pin(service.connect_profile(CFG_PATH)).await.unwrap_err();
                println!("NewTunnel UnknownMethod on root -> {:?}", e.code);
                assert_eq!(e.code, ovpn3_desktop::dto::ErrorCode::Unavailable);
                return;
            }
            if mode.starts_with("review_saved_slow") {
                {
                    let mut m = mock_state.lock().unwrap();
                    m.slots.retain(|s| s.3 != "static_challenge");
                    let n = m.slot_calls + mode.rsplit_once('_').and_then(|(_, n)| n.parse::<usize>().ok()).unwrap_or(2);
                    m.slow_call = Some((n, 2500));
                }
                let r = Box::pin(service.connect_profile(CFG_PATH)).await;
                println!("connect (saved) -> {:?}", r.map_err(|e| e.code));
                for _ in 0..3 { let _ = service.refresh_live().await; }
                show("after saved", &js!());
                let m = mock_state.lock().unwrap();
                println!("provided={} ready={} connect={}", m.provided, m.ready_calls, m.connect_calls);
                assert_eq!(m.connect_calls, 1);
                return;
            }
            if mode == "review_newtunnel_dead" {
                mock_state.lock().unwrap().new_dead = true;
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                let snapshot = snap!();
                assert!(snapshot.errors.is_empty());
                assert!(snapshot.attempts.is_empty());
                assert_eq!(snapshot.freshness, "verified");
                show("dead at once", &js!());
                assert_eq!(snap!().profiles[0].last_error_code.as_deref(), Some("connect_failed"));
                return;
            }
            if mode == "review_cancel_epoch" {
                let entered = Arc::new(tokio::sync::Notify::new());
                let release = Arc::new(tokio::sync::Notify::new());
                {
                    let mut m = mock_state.lock().unwrap();
                    m.new_gate = Some((entered.clone(), release.clone()));
                    m.remove_on_disconnect = true;
                }
                let svc = service.clone();
                let h = tokio::spawn(async move { Box::pin(svc.connect_profile(CFG_PATH)).await });
                entered.notified().await;
                assert!(_server.release_name(ovpn3_dbus::client::CONFIG).await.unwrap());
                let _server2 = zbus::connection::Builder::address(address.trim())
                    .name(ovpn3_dbus::client::CONFIG)
                    .serve_at(ovpn3_dbus::client::CONFIG_PATH, MockCfgMgr(mock_state.clone()))
                    .serve_at(CFG_PATH, MockCfgObj(mock_state.clone(), false))
                    .build().await.unwrap();
                service.refresh_live().await.unwrap();
                service.cancel_attempt(CFG_PATH).await.unwrap();
                release.notify_one();
                h.await.unwrap().unwrap();
                service.refresh_live().await.unwrap();
                show("cancel epoch", &js!());
                let n = service.get_logs(None, true).await.unwrap().entries.iter().filter(|e| e.code == "ended").count();
                println!("ended entries = {n}");
                assert!(snap!().sessions.is_empty() && snap!().attempts.is_empty());
                assert_eq!(n, 1);
                return;
            }
            if mode == "review_ok_orphan" {
                let entered = Arc::new(tokio::sync::Notify::new());
                let release = Arc::new(tokio::sync::Notify::new());
                {
                    let mut m = mock_state.lock().unwrap();
                    m.new_gate = Some((entered.clone(), release.clone()));
                    m.disconnect_error = Some("failed");
                }
                let svc = service.clone();
                let h = tokio::spawn(async move { Box::pin(svc.connect_profile(CFG_PATH)).await });
                entered.notified().await;
                service.cancel_attempt(CFG_PATH).await.unwrap();
                release.notify_one();
                assert!(h.await.unwrap().is_err());
                service.refresh_live().await.unwrap();
                assert!(!snap!().sessions[0].is_external);
                mock_state.lock().unwrap().has_session = false;
                service.refresh_live().await.unwrap();
                show("orphan gone", &js!());
                assert!(snap!().profiles[0].last_error_code.is_none());
                assert!(snap!().attempts.is_empty());
                return;
            }
            if mode == "review_cancel_submit" || mode == "review_provide_accepted" || mode == "review_provide_unaccepted" {
                mock_state.lock().unwrap().slots.retain(|s| s.3 != "static_challenge");
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                if mode == "review_cancel_submit" {
                    let before = round!();
                    {
                        let mut m = mock_state.lock().unwrap();
                        m.slow_call = Some((m.slot_calls + 1, 5000));
                        m.remove_on_disconnect = true;
                    }
                    let svc = service.clone();
                    let h = tokio::spawn(async move { svc.submit_auth(SESS_PATH, before, creds(), true).await });
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    tokio::time::timeout(Duration::from_millis(500), service.cancel_attempt(CFG_PATH)).await.unwrap().unwrap();
                    h.await.unwrap().unwrap();
                    let m = mock_state.lock().unwrap();
                    assert_eq!(m.disconnect_calls, 1);
                    assert_eq!(m.connect_calls, 0);
                } else {
                    // Một ô duy nhất để kết quả Provide hết giờ quyết định cả lượt.
                    mock_state.lock().unwrap().slots.retain(|s| s.3 == "password");
                    service.refresh_live().await.unwrap();
                    {
                        let mut m = mock_state.lock().unwrap();
                        m.provide_delay_ms = 5000;
                        m.provide_accept = mode == "review_provide_accepted";
                    }
                    tokio::time::timeout(Duration::from_secs(3), service.submit_auth(SESS_PATH, round!(), std::collections::BTreeMap::from([("password".into(), "typed-secret".into())]), true)).await.unwrap().unwrap();
                    let snapshot = snap!();
                    let m = mock_state.lock().unwrap();
                    assert_eq!(m.provided, 1);
                    if mode == "review_provide_accepted" {
                        assert_eq!(m.ready_calls, 1);
                        assert_eq!(m.connect_calls, 1);
                    } else {
                        assert_eq!(m.connect_calls, 0);
                        assert!(!snapshot.auth_prompts.is_empty());
                    }
                }
                return;
            }
            if mode.starts_with("review_no_static_slow") {
                mock_state.lock().unwrap().slots.retain(|s| s.3 != "static_challenge");
            }
            Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
            if mode.starts_with("review_no_static_slow") {
                // Lần đọc ô chờ ngay sau khi gửi mật khẩu (ô cuối) chậm một lần 2,5 giây.
                {
                    let mut m = mock_state.lock().unwrap();
                    let n = m.slot_calls + mode.rsplit_once('_').and_then(|(_, n)| n.parse::<usize>().ok()).unwrap_or(2);
                    m.slow_call = Some((n, 2500));
                }
                let r = service.submit_auth(SESS_PATH, round!(), creds(), true).await;
                println!("submit -> {:?}", r.as_ref().map_err(|e| e.code));
                for _ in 0..3 { let _ = service.refresh_live().await; }
                show("after", &js!());
                let m = mock_state.lock().unwrap();
                println!("provided={} ready={} connect={}", m.provided, m.ready_calls, m.connect_calls);
                assert_eq!(m.connect_calls, 1, "da nhan du thong tin nhung khong goi Connect");
                return;
            }
            if mode == "review_ok_stale_slots" {
                {
                    let mut m = mock_state.lock().unwrap();
                    let n = m.slot_calls + 1;
                    m.slow_call = Some((n, 1500));
                }
                let before = round!();
                let svc = service.clone();
                let h = tokio::spawn(async move { svc.refresh_live().await });
                tokio::time::sleep(Duration::from_millis(150)).await;
                service.submit_auth(SESS_PATH, before, creds(), false).await.unwrap();
                h.await.unwrap().unwrap();
                let s = snap!();
                println!("round {} -> {}, step {}", before, s.auth_prompts[0].round, s.auth_prompts[0].step);
                assert_eq!(s.auth_prompts[0].step, "otp");
                assert_eq!(s.auth_prompts[0].round, before + 1);
                assert_eq!(s.freshness, "verified");
                return;
            }
            if mode.starts_with("review_remember_slow") {
                {
                    let mut m = mock_state.lock().unwrap();
                    let n = m.slot_calls + mode.rsplit_once('_').and_then(|(_, n)| n.parse::<usize>().ok()).unwrap_or(2);
                    m.slow_call = Some((n, 2500));
                }
                let r = service.submit_auth(SESS_PATH, round!(), creds(), true).await;
                println!("submit -> {:?}", r.as_ref().map_err(|e| e.code));
                service.refresh_live().await.unwrap();
                show("after submit", &js!());
                service.submit_auth(SESS_PATH, round!(), otp(), false).await.unwrap();
                mock_state.lock().unwrap().status = (2, 7, "Connected".into());
                service.refresh_live().await.unwrap();
                let v = js!();
                show("connected", &v);
                assert_eq!(store.load().unwrap().profiles["Corp"].saved, Some(true), "tich ghi nho nhung khong luu");
                return;
            }
            if mode == "review_submit_snapshot_slow" || mode == "review_ready_quit_slow" {
                service.submit_auth(SESS_PATH, round!(), creds(), true).await.unwrap();
                let nth = if mode == "review_ready_quit_slow" { 3 } else { 1 };
                {
                    let mut m = mock_state.lock().unwrap();
                    let n = m.slot_calls + nth;
                    m.slow_call = Some((n, 5000));
                }
                let svc = service.clone();
                let rnd = round!();
                let fields = otp();
                let h = tokio::spawn(async move { svc.submit_auth(SESS_PATH, rnd, fields, false).await });
                tokio::time::sleep(Duration::from_millis(150)).await;
                let t = Instant::now();
                if mode == "review_submit_snapshot_slow" {
                    let _ = snap!();
                    println!("get_snapshot took {:?}", t.elapsed());
                    let took = t.elapsed();
                    let _ = h.await;
                    assert!(took < Duration::from_millis(500));
                } else {
                    let out = service.request_quit(false).await;
                    println!("quit {:?} after {:?}, Disconnect={}", out, t.elapsed(), mock_state.lock().unwrap().disconnect_calls);
                    assert_eq!(mock_state.lock().unwrap().disconnect_calls, 1);
                    let _ = h.await;
                }
                return;
            }
            service.submit_auth(SESS_PATH, round!(), creds(), true).await.unwrap();
            mock_state.lock().unwrap().status = (2, 6, "Connecting".into());
            service.submit_auth(SESS_PATH, round!(), otp(), false).await.unwrap();
            if mode == "review_auth_vanish" {
                {
                    let mut m = mock_state.lock().unwrap();
                    m.status = (2, 11, "Authentication failed".into());
                    m.vanish_on_slots = true;
                }
                let r = service.refresh_live().await;
                println!("refresh -> {:?}", r.map_err(|e| e.code));
                let v = js!();
                show("after", &v);
                assert!(v["profiles"][0]["last_error_code"].as_str().unwrap_or("").starts_with("auth_rejected"));
                return;
            }
            if mode == "review_cleanup_hang" {
                let entered = Arc::new(tokio::sync::Notify::new());
                let release = Arc::new(tokio::sync::Notify::new());
                {
                    let mut m = mock_state.lock().unwrap();
                    m.status = (2, 11, "Authentication failed".into());
                    m.slots.clear();
                    m.disconnect_gate = Some((entered.clone(), release.clone()));
                }
                let svc = service.clone();
                let h = tokio::spawn(async move { svc.refresh_live().await });
                entered.notified().await;
                let t = Instant::now();
                let r = tokio::time::timeout(Duration::from_millis(500), service.get_snapshot()).await;
                println!("get_snapshot while cleanup Disconnect hangs: answered={} after {:?}", r.is_ok(), t.elapsed());
                release.notify_one();
                let _ = h.await;
                assert!(r.is_ok());
                return;
            }
            mock_state.lock().unwrap().status = (2, 7, "Connected".into());
            service.refresh_live().await.unwrap();
            if mode == "review_hidden_traffic" {
                service.set_main_visible(false).await.unwrap();
                service.spawn_live_watchers().await.unwrap();
                tokio::time::sleep(Duration::from_millis(1500)).await;
                mock_state.lock().unwrap().traffic = true;
                events.0.lock().unwrap().clear();
                tokio::time::sleep(Duration::from_secs(5)).await;
                let n = events.0.lock().unwrap().iter().filter(|e| e.0 == "state_changed").count();
                println!("hidden, traffic, state_changed in 5s = {n}");
                assert_eq!(n, 0);
                return;
            }
            if mode == "review_config_down" {
                service.spawn_live_watchers().await.unwrap();
                tokio::time::sleep(Duration::from_millis(1500)).await;
                mock_state.lock().unwrap().fail_config_list = true;
                assert!(service.refresh_live().await.is_err());
                let before = mock_state.lock().unwrap().config_fetches;
                tokio::time::sleep(Duration::from_secs(10)).await;
                let reads = mock_state.lock().unwrap().config_fetches - before;
                println!("config list reads in 10s while failing = {reads}");
                assert!(reads <= 2, "reads={reads}");
                return;
            }
            if mode == "review_ok_owner" {
                assert!(_server.release_name(ovpn3_dbus::client::SESSIONS).await.unwrap());
                mock_state.lock().unwrap().has_session = false;
                let _server2 = zbus::connection::Builder::address(address.trim())
                    .name(ovpn3_dbus::client::SESSIONS)
                    .serve_at(ovpn3_dbus::client::SESSION_PATH, MockSessMgr(mock_state.clone()))
                    .build().await.unwrap();
                for i in 0..3 { println!("refresh {i}: {:?}", service.refresh_live().await.map_err(|e| e.code)); }
                show("owner changed", &js!());
                assert!(snap!().sessions.is_empty());
                assert!(snap!().profiles[0].last_error_code.is_none());
                assert_eq!(snap!().freshness, "verified");
                return;
            }
            if mode == "review_new_profile_lost" {
                service.spawn_live_watchers().await.unwrap();
                tokio::time::sleep(Duration::from_millis(1500)).await;
                {
                    let mut m = mock_state.lock().unwrap();
                    m.second_config = true;
                    m.fail_session_list = true;
                }
                assert!(service.refresh_live().await.is_err());
                mock_state.lock().unwrap().fail_session_list = false;
                tokio::time::sleep(Duration::from_secs(7)).await;
                let v = js!();
                println!("fresh={} profiles={}", v["freshness"], v["profiles"].as_array().unwrap().len());
                assert!(v["freshness"] == "unverified" || v["profiles"].as_array().unwrap().len() == 2);
            }
        })
        .await;
        return;
    }
    if mode.starts_with("j_") {
        Box::pin(async {
            use ovpn3_desktop::dto::ErrorCode;
            use std::time::Duration;
            macro_rules! snap {
                () => {
                    service.get_snapshot().await.unwrap()
                };
            }
            macro_rules! round {
                () => {
                    snap!().auth_prompts[0].round
                };
            }
            let creds = || {
                std::collections::BTreeMap::from([
                    ("username".into(), "bob".into()),
                    ("password".into(), "typed-secret".into()),
                ])
            };
            let otp =
                || std::collections::BTreeMap::from([("static_challenge".into(), "654321".into())]);
            if mode == "j_missing" {
                let state = service.state.lock().await;
                let Backend::Live(live) = &state.backend else {
                    panic!()
                };
                assert_eq!(
                    live.bus.session_created(SESS_PATH).await.unwrap_err(),
                    ovpn3_dbus::error::DbusError::NotFound
                );
                let started = std::time::Instant::now();
                assert_eq!(
                    live.bus
                        .fetch_pending_slots("/net/openvpn/v3/sessions/gone")
                        .await
                        .unwrap_err(),
                    ovpn3_dbus::error::DbusError::NotFound
                );
                assert!(
                    started.elapsed() < Duration::from_millis(300),
                    "missing session must not go through the cold-start retry"
                );
                return;
            }
            if mode == "j_external" || mode == "j_external_poll" {
                mock_state.lock().unwrap().has_session = true;
                service.refresh_live().await.unwrap();
                assert!(snap!().sessions[0].is_external);
                if mode == "j_external_poll" {
                    service.spawn_live_watchers().await.unwrap();
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    let before = mock_state.lock().unwrap().session_fetches;
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    let reads = mock_state.lock().unwrap().session_fetches - before;
                    assert!(reads <= 1, "external waiting reads={reads}");
                } else {
                    mock_state.lock().unwrap().has_session = false;
                    service.refresh_live().await.unwrap();
                    assert!(snap!().profiles[0].last_error_code.is_none());
                }
                return;
            }
            if mode == "j_cancel_new" || mode == "j_cancel_new_ok" {
                let entered = Arc::new(tokio::sync::Notify::new());
                let release = Arc::new(tokio::sync::Notify::new());
                {
                    let mut m = mock_state.lock().unwrap();
                    m.new_gate = Some((entered.clone(), release.clone()));
                    m.disconnect_error = (mode == "j_cancel_new").then_some("failed");
                }
                let svc = service.clone();
                let h = tokio::spawn(async move { Box::pin(svc.connect_profile(CFG_PATH)).await });
                entered.notified().await;
                service.cancel_attempt(CFG_PATH).await.unwrap();
                release.notify_one();
                let result = h.await.unwrap();
                if mode == "j_cancel_new" {
                    assert!(result.is_err());
                    {
                        let mut m = mock_state.lock().unwrap();
                        m.disconnect_error = None;
                        m.remove_on_disconnect = true;
                    }
                    service.disconnect_session(SESS_PATH).await.unwrap();
                    assert_eq!(mock_state.lock().unwrap().disconnect_calls, 2);
                } else {
                    result.unwrap();
                }
                assert!(snap!().sessions.is_empty());
                return;
            }
            if mode == "j_partial_edit" {
                {
                    let mut state = service.state.lock().await;
                    let Backend::Live(live) = &mut state.backend else {
                        panic!()
                    };
                    live.keyring.mock.partial_write = true;
                }
                service
                    .save_credentials(
                        CFG_PATH,
                        "bob",
                        Some(SecretString::new("typed-secret".into())),
                    )
                    .await
                    .unwrap();
                assert_eq!(store.load().unwrap().profiles["Corp"].username, "bob");
                assert!(snap!()
                    .app_notices
                    .contains(&ovpn3_desktop::dto::AppNoticeCode::KeyringDuplicate));
                return;
            }
            Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
            if mode == "j_empty" {
                let mut fields = creds();
                fields.insert("password".into(), "".into());
                assert_eq!(
                    service
                        .submit_auth(SESS_PATH, round!(), fields, false)
                        .await
                        .unwrap_err()
                        .code,
                    ErrorCode::InvalidInput
                );
                assert_eq!(mock_state.lock().unwrap().provided, 0);
                return;
            }
            if mode == "j_blink" || mode == "j_check_error" {
                {
                    let mut m = mock_state.lock().unwrap();
                    m.list_missing = true;
                    m.object_error = mode == "j_check_error";
                }
                let result = service.refresh_live().await;
                if mode == "j_check_error" {
                    assert!(result.is_err());
                    assert_eq!(snap!().freshness, "unverified");
                } else {
                    result.unwrap();
                    assert!(!snap!().sessions[0].is_external);
                    assert!(!snap!().auth_prompts.is_empty());
                }
                assert!(snap!().profiles[0].last_error_code.is_none());
                return;
            }
            if mode == "j_slow" {
                mock_state.lock().unwrap().slot_delay_ms = 5000;
                let svc = service.clone();
                let h = tokio::spawn(async move { svc.refresh_live().await });
                tokio::time::sleep(Duration::from_millis(150)).await;
                tokio::time::timeout(Duration::from_millis(500), service.get_snapshot())
                    .await
                    .expect("snapshot blocked")
                    .unwrap();
                service.request_quit(false).await;
                assert_eq!(
                    mock_state.lock().unwrap().disconnect_calls,
                    1,
                    "Quit must send Disconnect before timeout"
                );
                let _ = h.await;
                return;
            }
            if mode == "j_ended_cancel" || mode == "j_pressed" {
                {
                    let mut m = mock_state.lock().unwrap();
                    m.remove_on_disconnect = true;
                    m.disconnect_error = (mode == "j_pressed").then_some("failed");
                }
                if mode == "j_pressed" {
                    assert!(service.disconnect_session(SESS_PATH).await.is_err());
                    mock_state.lock().unwrap().has_session = false;
                } else {
                    service.cancel_attempt(CFG_PATH).await.unwrap();
                }
                service.refresh_live().await.unwrap();
                service.refresh_live().await.unwrap();
                assert!(snap!().profiles[0].last_error_code.is_none());
                assert_eq!(
                    service
                        .get_logs(None, true)
                        .await
                        .unwrap()
                        .entries
                        .iter()
                        .filter(|e| e.code == "ended")
                        .count(),
                    1
                );
                return;
            }
            if mode == "j_unset" {
                mock_state.lock().unwrap().status = (0, 0, String::new());
                service.refresh_live().await.unwrap();
                assert_eq!(snap!().freshness, "verified");
                assert!(!snap!().auth_prompts.is_empty());
                return;
            }
            if mode == "j_done" {
                mock_state.lock().unwrap().status = (2, 9, "Done".into());
                service.refresh_live().await.unwrap();
                service.refresh_live().await.unwrap();
                mock_state.lock().unwrap().has_session = false;
                service.refresh_live().await.unwrap();
                assert_eq!(
                    service
                        .get_logs(None, true)
                        .await
                        .unwrap()
                        .entries
                        .iter()
                        .filter(|e| e.code == "ended")
                        .count(),
                    1
                );
                assert_eq!(
                    snap!().profiles[0].last_error_code.as_deref(),
                    Some("connect_failed")
                );
                return;
            }
            service
                .submit_auth(SESS_PATH, round!(), creds(), mode != "j_username")
                .await
                .unwrap();
            mock_state.lock().unwrap().status = (2, 6, "Connecting".into());
            service
                .submit_auth(SESS_PATH, round!(), otp(), false)
                .await
                .unwrap();
            if mode == "j_vanish" {
                let before = store.load().unwrap().profiles["Corp"].clone();
                mock_state.lock().unwrap().status = (2, 16, "Failed".into());
                service.refresh_live().await.unwrap();
                let snap = snap!();
                assert_eq!(
                    snap.profiles[0].last_error_code.as_deref(),
                    Some("connect_failed")
                );
                assert_eq!(
                    serde_json::to_value(&snap.profiles[0]).unwrap()["password_not_saved"],
                    true
                );
                let after = store.load().unwrap().profiles["Corp"].clone();
                assert_eq!(before.saved_suspect, after.saved_suspect);
                assert_eq!(before.saved, after.saved);
                assert!(snap.auth_prompts.is_empty());
                return;
            }
            if mode.starts_with("j_unsaved_") {
                let mut state = service.state.lock().await;
                let Backend::Live(live) = &mut state.backend else {
                    panic!()
                };
                live.keyring.mock.locked = true;
            }
            if mode == "j_partial_connected" {
                let mut state = service.state.lock().await;
                let Backend::Live(live) = &mut state.backend else {
                    panic!()
                };
                live.keyring.mock.partial_write = true;
            }
            mock_state.lock().unwrap().status = (2, 7, "Connected".into());
            service.refresh_live().await.unwrap();
            if mode == "j_username" {
                assert_eq!(store.load().unwrap().profiles["Corp"].username, "bob");
                return;
            }
            if mode == "j_partial_connected" {
                assert_eq!(store.load().unwrap().profiles["Corp"].saved, Some(true));
                assert!(snap!().pending_keyring_save.is_none());
                assert!(snap!()
                    .app_notices
                    .contains(&ovpn3_desktop::dto::AppNoticeCode::KeyringDuplicate));
                return;
            }
            if mode == "j_ended_disconnect" {
                mock_state.lock().unwrap().remove_on_disconnect = true;
                service.disconnect_session(SESS_PATH).await.unwrap();
                service.refresh_live().await.unwrap();
                assert_eq!(
                    service
                        .get_logs(None, true)
                        .await
                        .unwrap()
                        .entries
                        .iter()
                        .filter(|e| e.code == "ended")
                        .count(),
                    1
                );
                return;
            }
            if mode == "j_config_retry" || mode == "j_idle" {
                service.set_main_visible(false).await.unwrap();
                service.spawn_live_watchers().await.unwrap();
                tokio::time::sleep(Duration::from_millis(1500)).await;
                if mode == "j_config_retry" {
                    mock_state.lock().unwrap().fail_config_list = true;
                    assert!(service.refresh_live().await.is_err());
                    tokio::time::sleep(Duration::from_millis(1200)).await;
                    assert_eq!(snap!().freshness, "unverified");
                    mock_state.lock().unwrap().fail_config_list = false;
                    let before = mock_state.lock().unwrap().config_fetches;
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    let reads = mock_state.lock().unwrap().config_fetches - before;
                    assert_eq!(reads, 1);
                    assert_eq!(snap!().freshness, "verified");
                } else {
                    events.0.lock().unwrap().clear();
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    let ev = events.0.lock().unwrap();
                    assert_eq!(
                        ev.iter().filter(|e| e.0 == "state_changed").count(),
                        0,
                        "idle events over five seconds"
                    );
                    assert_eq!(ev.iter().filter(|e| e.0 == "telemetry_tick").count(), 0);
                }
                return;
            }
            if mode == "j_unsaved_retry" {
                {
                    let mut state = service.state.lock().await;
                    let Backend::Live(live) = &mut state.backend else {
                        panic!()
                    };
                    live.keyring.mock.locked = false;
                    live.keyring.mock.partial_write = true;
                }
                service.retry_keyring_save("Corp").await.unwrap();
                assert!(snap!().pending_keyring_save.is_none());
                assert!(snap!()
                    .app_notices
                    .contains(&ovpn3_desktop::dto::AppNoticeCode::KeyringDuplicate));
            }
            if mode == "j_unsaved_once" {
                service.use_credentials_once("Corp").await.unwrap();
            }
            mock_state.lock().unwrap().has_session = false;
            service.refresh_live().await.unwrap();
            assert_eq!(
                snap!().profiles[0].last_error_code.as_deref(),
                Some("connection_dropped")
            );
            assert_eq!(
                snap!().profiles[0].password_not_saved,
                mode == "j_unsaved_drop"
            );
        })
        .await;
        return;
    }
    if mode == "m5k_external_compression" {
        {
            let mut st = mock_state.lock().unwrap();
            st.has_session = true;
            st.status = (2, 10, "Compression is not available".into());
            st.slots.clear();
        }
        service.refresh_live().await.unwrap();
        assert!(service.get_snapshot().await.unwrap().profiles[0]
            .last_error_code
            .is_none());
        mock_state.lock().unwrap().has_session = false;
        service.refresh_live().await.unwrap();
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        assert_eq!(mock_state.lock().unwrap().calls, ["NewTunnel"]);
        return;
    }
    if mode.starts_with("m5k_d_") {
        let skip = mode.strip_prefix("m5k_d_").unwrap();
        {
            let mut st = mock_state.lock().unwrap();
            st.compression_text = "comp-lzo".into();
            match skip {
                "no" | "yes" | "asym" => st.override_value = Some(skip.into()),
                "readonly" => st.config_readonly = true,
                "owner" => st.config_owner = u32::MAX,
                "forbidden" => st.compression_text.push_str("\nallow-compression no"),
                "denied" => st.write_error = true,
                "unknown" => st.write_unknown = true,
                "slow" => st.write_slow = true,
                _ => {}
            }
        }
        if skip == "disabled" {
            if let Backend::Live(live) = &service.state.lock().await.backend {
                live.config
                    .update(|c| {
                        c.settings.extra.insert("auto_compat".into(), false.into());
                    })
                    .unwrap();
            }
        }
        if skip == "app_readonly" {
            service.state.lock().await.readonly = true;
            assert!(Box::pin(service.connect_profile(CFG_PATH)).await.is_err());
            assert!(mock_state.lock().unwrap().calls.is_empty());
            return;
        }
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        let expected_write = matches!(skip, "order" | "denied" | "unknown" | "slow");
        let calls = mock_state.lock().unwrap().calls.clone();
        assert_eq!(calls.iter().filter(|s| *s == "NewTunnel").count(), 1);
        assert_eq!(
            calls.iter().filter(|s| *s == "SetOverride").count(),
            usize::from(expected_write)
        );
        if expected_write {
            assert_eq!(calls, ["SetOverride", "NewTunnel"]);
        }
        for _ in 0..3 {
            service.refresh_live().await.unwrap();
        }
        let snap = service.get_snapshot().await.unwrap();
        assert_eq!(snap.compression_notices.len(), usize::from(skip == "order"));
        if skip == "order" {
            mock_state.lock().unwrap().override_value = None;
            Box::pin(service.connect_profile("/net/openvpn/v3/configuration/cfg2"))
                .await
                .unwrap();
            let notices = service.get_snapshot().await.unwrap().compression_notices;
            assert_eq!(notices.len(), 2);
            assert_eq!(notices[0].profile_path, CFG_PATH);
            assert_eq!(notices[1].profile_name, "Second");
        }
        return;
    }
    if mode.starts_with("m5i_") {
        service.spawn_live_watchers().await.unwrap();
        service
            .set_main_visible(mode == "m5i_rejected")
            .await
            .unwrap();
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        let login = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
        service
            .submit_auth(
                SESS_PATH,
                login.round,
                std::collections::BTreeMap::from([
                    ("username".into(), "alice".into()),
                    ("password".into(), "mock-secret".into()),
                ]),
                true,
            )
            .await
            .unwrap();
        let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
        assert_eq!(otp.step, "otp");
        service
            .submit_auth(
                SESS_PATH,
                otp.round,
                std::collections::BTreeMap::from([("static_challenge".into(), "123456".into())]),
                false,
            )
            .await
            .unwrap();
        let fetches = mock_state.lock().unwrap().config_fetches;
        mock_state.lock().unwrap().status = if mode == "m5i_rejected" {
            (2, 11, "Auth failed".into())
        } else {
            (2, 7, "Connected".into())
        };
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let snap = service.get_snapshot().await.unwrap();
                if mode == "m5i_rejected" {
                    if snap.profiles[0].last_error_code.as_deref() == Some("auth_rejected_otp") {
                        break;
                    }
                } else if snap.sessions.iter().any(|s| s.phase == "connected") {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("trạng thái phải đổi trong 2 giây khi không có signal");
        assert_eq!(mock_state.lock().unwrap().config_fetches, fetches);
        if mode == "m5i_rejected" {
            return;
        }
        let snap = service.get_snapshot().await.unwrap();
        assert_eq!(snap.sessions[0].rx_bytes, Some(1000));
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert!(events.0.lock().unwrap().iter().any(|(event, payload)| {
            event == "state_changed" && payload["sessions"][0]["phase"] == "connected"
        }));
        let config = store.load().unwrap();
        assert!(config.profiles["Corp"].bound_config.is_some());
        assert!(config.profiles["Corp"].credential_version.is_some());
        mock_state.lock().unwrap().status = (2, 8, "Disconnecting".into());
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
        assert_eq!(
            service.get_snapshot().await.unwrap().sessions[0].phase,
            "disconnecting"
        );
        mock_state.lock().unwrap().has_session = false;
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
        assert!(service.get_snapshot().await.unwrap().sessions.is_empty());
        return;
    }
    if mode.starts_with("p1_") || mode.starts_with("p2_") {
        return Box::pin(async {
            if mode == "p1_1_disconnect_retry" {
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                service
                    .submit_auth(
                        SESS_PATH,
                        otp.round,
                        std::collections::BTreeMap::from([(
                            "static_challenge".into(),
                            "123456".into(),
                        )]),
                        false,
                    )
                    .await
                    .unwrap();
                mock_state.lock().unwrap().status = (2, 7, "Connected".into());
                service.refresh_live().await.unwrap();
                mock_state.lock().unwrap().disconnect_error = Some("failed");
                assert!(service.disconnect_session(SESS_PATH).await.is_err());
                assert_eq!(mock_state.lock().unwrap().disconnect_calls, 1);
                {
                    let mut mock = mock_state.lock().unwrap();
                    mock.disconnect_error = None;
                    mock.remove_on_disconnect = true;
                }
                service.refresh_live().await.unwrap();
                service.disconnect_session(SESS_PATH).await.unwrap();
                assert_eq!(mock_state.lock().unwrap().disconnect_calls, 2);
                assert!(service.get_snapshot().await.unwrap().sessions.is_empty());
                return;
            }
            if mode == "p1_1_cancel_retry" {
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                mock_state.lock().unwrap().disconnect_error = Some("failed");
                assert!(service.cancel_attempt(CFG_PATH).await.is_err());
                service.refresh_live().await.unwrap();
                assert_eq!(service.get_snapshot().await.unwrap().auth_prompts.len(), 1);
                {
                    let mut mock = mock_state.lock().unwrap();
                    mock.disconnect_error = None;
                    mock.remove_on_disconnect = true;
                }
                service.cancel_attempt(CFG_PATH).await.unwrap();
                assert_eq!(mock_state.lock().unwrap().disconnect_calls, 2);
                assert!(service.get_snapshot().await.unwrap().sessions.is_empty());
                assert!(service.get_snapshot().await.unwrap().attempts.is_empty());
                return;
            }
            if mode == "p2_3_linger" {
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                service
                    .submit_auth(
                        SESS_PATH,
                        otp.round,
                        std::collections::BTreeMap::from([(
                            "static_challenge".into(),
                            "123456".into(),
                        )]),
                        false,
                    )
                    .await
                    .unwrap();
                mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
                // remove_on_disconnect = false: daemon vẫn liệt kê phiên sau khi Disconnect trả OK.
                service.refresh_live().await.unwrap();
                service.refresh_live().await.unwrap();
                let snap = service.get_snapshot().await.unwrap();
                assert!(snap.sessions.is_empty());
                assert_eq!(mock_state.lock().unwrap().disconnect_calls, 1);
                let denied_count = service
                    .get_logs(None, true)
                    .await
                    .unwrap()
                    .entries
                    .iter()
                    .filter(|e| e.code == "denied")
                    .count();
                assert_eq!(denied_count, 1);
                // Khi daemon ngừng liệt kê, path được quên và kết nối lại bình thường.
                mock_state.lock().unwrap().has_session = false;
                service.refresh_live().await.unwrap();
                mock_state.lock().unwrap().status = (2, 20, "Auth required".into());
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                assert_eq!(service.get_snapshot().await.unwrap().sessions.len(), 1);
                return;
            }
            if mode == "p2_6_idle_cfg" {
                service.spawn_live_watchers().await.unwrap();
                tokio::time::sleep(std::time::Duration::from_millis(350)).await;
                let before_fetches = mock_state.lock().unwrap().config_fetches;
                _server
                    .release_name(ovpn3_dbus::client::CONFIG)
                    .await
                    .unwrap();
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                assert_eq!(service.get_snapshot().await.unwrap().freshness, "verified");
                assert_eq!(mock_state.lock().unwrap().config_fetches, before_fetches);
                return;
            }
            if mode == "p2_1_config_write_fail" {
                use std::os::unix::fs::PermissionsExt;
                let dir = store.path.parent().unwrap().to_path_buf();
                std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
                let err = service
                    .save_credentials(
                        CFG_PATH,
                        "bob",
                        Some(SecretString::new("m5-private-sentinel".into())),
                    )
                    .await
                    .unwrap_err();
                std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
                assert_eq!(err.code, ovpn3_desktop::dto::ErrorCode::Unavailable);
                assert_eq!(store.load().unwrap().profiles["Corp"].username, "alice");
                let state = service.state.lock().await;
                let Backend::Live(live) = &state.backend else {
                    panic!()
                };
                assert_eq!(live.keyring.mock.secret_writes, 0);
                assert_eq!(live.keyring.mock.items["Corp"][0].1.expose(), "old-secret");
                return;
            }
            if mode == "p2_2_dynamic_authfailed" {
                // UNVERIFIED live: dynamic challenge (group 5) đến cùng trạng thái AuthFailed.
                let creds: Vec<_> = mock_state
                    .lock()
                    .unwrap()
                    .slots
                    .iter()
                    .filter(|(_, g, _, _, _, _)| *g == 1)
                    .cloned()
                    .collect();
                {
                    let mut m = mock_state.lock().unwrap();
                    m.slots = creds;
                    m.remove_on_disconnect = true;
                }
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                {
                    let mut m = mock_state.lock().unwrap();
                    m.status = (2, 11, "Auth failed".into());
                    m.slots = vec![(
                        1,
                        5,
                        0,
                        "dynamic_challenge".into(),
                        "Dynamic OTP".into(),
                        true,
                    )];
                }
                service.refresh_live().await.unwrap();
                assert_ne!(
                    store.load().unwrap().profiles["Corp"].saved_suspect,
                    Some(true)
                );
                let snap = service.get_snapshot().await.unwrap();
                assert!(snap.profiles[0].last_error_code.is_none());
                assert_eq!(snap.auth_prompts.len(), 1);
                assert_eq!(snap.auth_prompts[0].step, "otp");
                assert!(snap.auth_prompts[0].error_code.is_none());
                assert_eq!(mock_state.lock().unwrap().disconnect_calls, 0);
                // Gửi OTP khi daemon chưa rời AuthFailed: không được tự dọn hay đếm lỗi.
                service
                    .submit_auth(
                        SESS_PATH,
                        snap.auth_prompts[0].round,
                        std::collections::BTreeMap::from([(
                            "dynamic_challenge".into(),
                            "654321".into(),
                        )]),
                        false,
                    )
                    .await
                    .unwrap();
                service.refresh_live().await.unwrap();
                assert_eq!(mock_state.lock().unwrap().disconnect_calls, 0);
                assert_ne!(
                    store.load().unwrap().profiles["Corp"].saved_suspect,
                    Some(true)
                );
                let after = service.get_snapshot().await.unwrap();
                assert_eq!(after.sessions.len(), 1);
                assert!(after.sessions[0].can_stop);
                assert!(after.profiles[0].last_error_code.is_none());
                return;
            }
            if mode == "p2_3_cancel_auth_failed" {
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
                service.refresh_live().await.unwrap();
                assert_eq!(mock_state.lock().unwrap().disconnect_calls, 0);
                service.cancel_attempt(CFG_PATH).await.unwrap();
                service.refresh_live().await.unwrap();
                assert_eq!(mock_state.lock().unwrap().disconnect_calls, 1);
                assert!(service.get_snapshot().await.unwrap().sessions.is_empty());
                return;
            }
            if mode == "p2_6_telemetry_and_refresh" {
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                service
                    .submit_auth(
                        SESS_PATH,
                        otp.round,
                        std::collections::BTreeMap::from([(
                            "static_challenge".into(),
                            "123456".into(),
                        )]),
                        false,
                    )
                    .await
                    .unwrap();
                mock_state.lock().unwrap().status = (2, 7, "Connected".into());
                service.refresh_live().await.unwrap();
                let before_cfg = mock_state.lock().unwrap().config_fetches;
                // Lỗi đọc danh sách phiên (không phải lỗi config) rồi phiên biến mất khỏi daemon.
                mock_state.lock().unwrap().fail_session_list = true;
                assert!(service.refresh_live().await.is_err());
                {
                    let mut m = mock_state.lock().unwrap();
                    m.fail_session_list = false;
                    m.has_session = false;
                }
                _server
                    .object_server()
                    .remove::<MockSessObj, _>(SESS_PATH)
                    .await
                    .unwrap();
                service.sample_live_telemetry().await.unwrap();
                assert!(service.get_snapshot().await.unwrap().sessions.is_empty());
                // K-35: full refresh lỗi chưa xác minh lại profile; tick chỉ đọc phiên.
                assert_eq!(
                    service.get_snapshot().await.unwrap().freshness,
                    "unverified"
                );
                assert_eq!(mock_state.lock().unwrap().config_fetches, before_cfg + 1);
                // refresh_snapshot chủ động đọc lại daemon (gồm cả config).
                let refreshed = service.refresh_snapshot().await.unwrap();
                assert_eq!(refreshed.freshness, "verified");
                assert!(mock_state.lock().unwrap().config_fetches > before_cfg + 1);
                return;
            }
            if mode == "p2_7_forget_and_delete" {
                service.forget_credentials("Corp").await.unwrap();
                assert!(store.load().unwrap().profiles["Corp"].username.is_empty());
                assert!(service.get_snapshot().await.unwrap().profiles[0]
                    .username
                    .is_none());
                // Xóa profile thành công xóa luôn entry khỏi config.json; khi Keyring khóa thì giữ lại.
                store
                    .update(|c| {
                        let p = c.profiles.entry("Corp".into()).or_default();
                        p.username = "alice".into();
                        p.saved = Some(true);
                    })
                    .unwrap();
                let mut keyring = Keyring::new(SecretBackend::Mock, false);
                keyring
                    .mock
                    .items
                    .insert("Corp".into(), vec![(1, SecretString::new("secret".into()))]);
                keyring.mock.locked = true;
                assert!(ovpn3_desktop::service::remove_then_cleanup(
                    false,
                    async { Ok(()) },
                    &store,
                    &mut keyring,
                    "Corp",
                    CFG_PATH,
                )
                .await
                .is_err());
                assert!(store.load().unwrap().profiles.contains_key("Corp"));
                keyring.mock.locked = false;
                ovpn3_desktop::service::remove_then_cleanup(
                    false,
                    async { Ok(()) },
                    &store,
                    &mut keyring,
                    "Corp",
                    CFG_PATH,
                )
                .await
                .unwrap();
                assert!(!store.load().unwrap().profiles.contains_key("Corp"));
                return;
            }
            if mode == "p2_8_startup_errors" {
                let (vi_title, vi_body) =
                    ovpn3_desktop::startup_notice::StartupNotice::ConfigUnavailable.text(false);
                assert_eq!(vi_title, "Không đọc được cấu hình ovpn3-gui");
                assert!(vi_body.contains("config.json"));
                assert!(!vi_body.contains("openvpn3-client"));
                let (en_title, en_body) =
                    ovpn3_desktop::startup_notice::StartupNotice::ConfigUnavailable.text(true);
                assert_eq!(en_title, "Cannot read the ovpn3-gui settings");
                assert!(en_body.contains("config.json"));
                assert!(!en_body.contains("openvpn3-client"));
                // Lần đọc đầu tiên thất bại: snapshot mang lỗi Unavailable.
                let fresh_service = AppService::live(
                    LiveState {
                        bus: ovpn3_dbus::client::OpenVpnBus::from_connection(
                            zbus::connection::Builder::address(address.trim())
                                .build()
                                .await
                                .unwrap(),
                        ),
                        config: ConfigStore::new(Some(root.path()), false),
                        keyring: Keyring::new(SecretBackend::Mock, false),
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
                mock_state.lock().unwrap().fail_session_list = true;
                assert!(fresh_service.refresh_live().await.is_err());
                let snap = fresh_service.get_snapshot().await.unwrap();
                assert_eq!(snap.freshness, "unverified");
                assert!(snap
                    .errors
                    .iter()
                    .any(|e| e.code == ovpn3_desktop::dto::ErrorCode::Unavailable));
                return;
            }
            if mode == "p2_9_username_keeps_reason_and_twice_code" {
                let original_slots = mock_state.lock().unwrap().slots.clone();
                mock_state.lock().unwrap().remove_on_disconnect = true;
                // 1. Sửa chỉ username giữ nguyên lý do bị từ chối.
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                service
                    .submit_auth(
                        SESS_PATH,
                        otp.round,
                        std::collections::BTreeMap::from([(
                            "static_challenge".into(),
                            "111111".into(),
                        )]),
                        false,
                    )
                    .await
                    .unwrap();
                mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
                service.refresh_live().await.unwrap();
                assert_eq!(
                    service.get_snapshot().await.unwrap().profiles[0]
                        .last_error_code
                        .as_deref(),
                    Some("auth_rejected_otp")
                );
                service
                    .save_credentials(CFG_PATH, "alice2", None)
                    .await
                    .unwrap();
                assert_eq!(
                    service.get_snapshot().await.unwrap().profiles[0]
                        .last_error_code
                        .as_deref(),
                    Some("auth_rejected_otp")
                );
                // 2. Profile đã suspect sẵn, gõ tay mật khẩu + OTP bị từ chối 1 lần -> auth_rejected_otp (KHÔNG phải twice).
                store
                    .update(|c| c.profiles.get_mut("Corp").unwrap().saved_suspect = Some(true))
                    .unwrap();
                {
                    let mut m = mock_state.lock().unwrap();
                    m.status = (2, 20, "Auth required".into());
                    m.slots = original_slots.clone();
                }
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                let login = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                service
                    .submit_auth(
                        SESS_PATH,
                        login.round,
                        std::collections::BTreeMap::from([
                            ("username".into(), "alice2".into()),
                            ("password".into(), "typed".into()),
                        ]),
                        false,
                    )
                    .await
                    .unwrap();
                let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                service
                    .submit_auth(
                        SESS_PATH,
                        otp.round,
                        std::collections::BTreeMap::from([(
                            "static_challenge".into(),
                            "222222".into(),
                        )]),
                        false,
                    )
                    .await
                    .unwrap();
                mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
                service.refresh_live().await.unwrap();
                assert_eq!(
                    service.get_snapshot().await.unwrap().profiles[0]
                        .last_error_code
                        .as_deref(),
                    Some("auth_rejected_otp")
                );
            }
        })
        .await;
    }
    if mode == "m5d_rejected_cleanup" {
        let original_slots = mock_state.lock().unwrap().slots.clone();
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        let prompt = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
        service
            .submit_auth(
                SESS_PATH,
                prompt.round,
                std::collections::BTreeMap::from([
                    ("username".into(), "alice".into()),
                    ("password".into(), "wrong".into()),
                ]),
                false,
            )
            .await
            .unwrap();
        let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
        service
            .submit_auth(
                SESS_PATH,
                otp.round,
                std::collections::BTreeMap::from([("static_challenge".into(), "123456".into())]),
                false,
            )
            .await
            .unwrap();
        mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
        for _ in 0..3 {
            service.refresh_live().await.unwrap();
        }
        assert_eq!(mock_state.lock().unwrap().disconnect_calls, 1);
        let snap = service.get_snapshot().await.unwrap();
        assert!(snap.sessions.is_empty());
        assert_eq!(
            snap.profiles[0].last_error_code.as_deref(),
            Some("auth_rejected_otp")
        );
        {
            let mut mock = mock_state.lock().unwrap();
            mock.status = (2, 20, "Auth required".into());
            mock.slots = original_slots;
        }
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        let snap = service.get_snapshot().await.unwrap();
        assert!(snap.profiles[0].last_error_code.is_none());
        let next_prompt = snap.auth_prompts[0].clone();
        assert_eq!(next_prompt.error_code.as_deref(), Some("auth_rejected_otp"));
        return;
    }
    if mode == "m5d_daemon_removed"
        || mode == "m5d_disconnect_not_found"
        || mode == "m5d_disconnect_failed"
    {
        let original_slots = mock_state.lock().unwrap().slots.clone();
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        let prompt = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
        service
            .submit_auth(
                SESS_PATH,
                prompt.round,
                std::collections::BTreeMap::from([
                    ("username".into(), "alice".into()),
                    ("password".into(), "wrong".into()),
                ]),
                false,
            )
            .await
            .unwrap();
        let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
        service
            .submit_auth(
                SESS_PATH,
                otp.round,
                std::collections::BTreeMap::from([("static_challenge".into(), "123456".into())]),
                false,
            )
            .await
            .unwrap();
        {
            let mut mock = mock_state.lock().unwrap();
            mock.status = (2, 11, "Auth failed".into());
            if mode == "m5d_disconnect_not_found" {
                mock.disconnect_error = Some("not_found");
            } else if mode == "m5d_disconnect_failed" {
                mock.disconnect_error = Some("failed");
            }
        }
        for i in 0..3 {
            service.refresh_live().await.unwrap();
            if mode == "m5d_daemon_removed" && i == 0 {
                mock_state.lock().unwrap().has_session = false;
            }
        }
        assert_eq!(mock_state.lock().unwrap().disconnect_calls, 1);
        let snap = service.get_snapshot().await.unwrap();
        assert_eq!(
            snap.profiles[0].last_error_code.as_deref(),
            Some("auth_rejected_otp")
        );
        if mode == "m5d_disconnect_failed" {
            assert_eq!(snap.sessions.len(), 1);
            assert!(snap.sessions[0].can_stop);
            assert_eq!(snap.sessions[0].phase, "auth_failed");
            mock_state.lock().unwrap().disconnect_error = None;
            service.disconnect_session(SESS_PATH).await.unwrap();
            assert_eq!(mock_state.lock().unwrap().disconnect_calls, 2);
            assert!(service.get_snapshot().await.unwrap().sessions.is_empty());
        } else {
            assert!(snap.sessions.is_empty());
        }
        {
            let mut mock = mock_state.lock().unwrap();
            mock.status = (2, 20, "Auth required".into());
            mock.slots = original_slots;
            mock.disconnect_error = None;
        }
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        assert_eq!(service.get_snapshot().await.unwrap().sessions.len(), 1);
        return;
    }
    if mode == "m5d_connect_failed" || mode == "m5k_compression" {
        let original_slots = mock_state.lock().unwrap().slots.clone();
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        let prompt = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
        service
            .submit_auth(
                SESS_PATH,
                prompt.round,
                std::collections::BTreeMap::from([
                    ("username".into(), "alice".into()),
                    ("password".into(), "pass".into()),
                ]),
                false,
            )
            .await
            .unwrap();
        let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
        service
            .submit_auth(
                SESS_PATH,
                otp.round,
                std::collections::BTreeMap::from([("static_challenge".into(), "123456".into())]),
                false,
            )
            .await
            .unwrap();
        let compression = mode == "m5k_compression";
        let message = if compression {
            "Compression is not available"
        } else {
            "Connection failed"
        };
        mock_state.lock().unwrap().status = (2, 10, message.into());
        for _ in 0..3 {
            service.refresh_live().await.unwrap();
        }
        assert_eq!(mock_state.lock().unwrap().disconnect_calls, 1);
        assert_eq!(mock_state.lock().unwrap().calls, ["NewTunnel"]);
        let snap = service.get_snapshot().await.unwrap();
        assert!(!serde_json::to_string(&snap).unwrap().contains(message));
        assert!(!serde_json::to_string(&*events.0.lock().unwrap())
            .unwrap()
            .contains(message));
        assert!(snap.sessions.is_empty());
        assert_eq!(
            snap.profiles[0].last_error_code.as_deref(),
            Some(if compression {
                "compression_blocked"
            } else {
                "connect_failed"
            })
        );
        {
            let mut mock = mock_state.lock().unwrap();
            mock.status = (2, 20, "Auth required".into());
            mock.slots = original_slots;
        }
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        assert!(service.get_snapshot().await.unwrap().profiles[0]
            .last_error_code
            .is_none());
        if compression {
            assert_eq!(
                mock_state.lock().unwrap().calls,
                ["NewTunnel", "SetOverride", "NewTunnel"]
            );
            {
                let mut st = mock_state.lock().unwrap();
                st.status = (2, 10, "Compression is not available".into());
                st.slots.clear();
            }
            for _ in 0..3 {
                service.refresh_live().await.unwrap();
            }
            let snap = service.get_snapshot().await.unwrap();
            assert_eq!(
                snap.profiles[0].last_error_code.as_deref(),
                Some("compression_locked")
            );
            assert!(!snap.profiles[0].saved_suspect);
            assert_eq!(snap.compression_notices.len(), 1);
            assert_eq!(mock_state.lock().unwrap().calls.len(), 3);
        }
        return;
    }
    if mode == "m5d_pending_slots_skip" {
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
        for _ in 0..3 {
            service.refresh_live().await.unwrap();
        }
        assert_eq!(mock_state.lock().unwrap().disconnect_calls, 0);
        assert_eq!(service.get_snapshot().await.unwrap().sessions.len(), 1);
        return;
    }
    if mode == "m5d_external_skip" {
        {
            let mut mock = mock_state.lock().unwrap();
            mock.has_session = true;
            mock.slots.clear();
            mock.status = (2, 11, "Auth failed".into());
        }
        for _ in 0..3 {
            service.refresh_live().await.unwrap();
        }
        assert_eq!(mock_state.lock().unwrap().disconnect_calls, 0);
        assert_eq!(service.get_snapshot().await.unwrap().sessions.len(), 1);
        assert!(service.get_snapshot().await.unwrap().sessions[0].is_external);
        return;
    }
    if mode == "m5d_readonly_skip" {
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        let prompt = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
        service
            .submit_auth(
                SESS_PATH,
                prompt.round,
                std::collections::BTreeMap::from([
                    ("username".into(), "alice".into()),
                    ("password".into(), "wrong".into()),
                ]),
                false,
            )
            .await
            .unwrap();
        let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
        service
            .submit_auth(
                SESS_PATH,
                otp.round,
                std::collections::BTreeMap::from([("static_challenge".into(), "123456".into())]),
                false,
            )
            .await
            .unwrap();
        service.state.lock().await.readonly = true;
        mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
        for _ in 0..3 {
            service.refresh_live().await.unwrap();
        }
        assert_eq!(mock_state.lock().unwrap().disconnect_calls, 0);
        return;
    }
    if mode.starts_with("m5e_") {
        return Box::pin(async {
            mock_state.lock().unwrap().remove_on_disconnect = true;
            let original_slots = mock_state.lock().unwrap().slots.clone();
            let creds_only_slots: Vec<_> = original_slots
                .iter()
                .filter(|(_, g, _, _, _, _)| *g == 1)
                .cloned()
                .collect();
            let reset_mock = |slots: Vec<(u32, u32, u32, String, String, bool)>| {
                let mut mock = mock_state.lock().unwrap();
                mock.has_session = false;
                mock.status = (2, 20, "Auth required".into());
                mock.slots = slots;
            };
            if mode == "m5e_no_otp_immediate_suspect" {
                reset_mock(creds_only_slots);
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
                service.refresh_live().await.unwrap();
                assert_eq!(
                    store.load().unwrap().profiles["Corp"].saved_suspect,
                    Some(true)
                );
                assert_eq!(
                    service.get_snapshot().await.unwrap().profiles[0]
                        .last_error_code
                        .as_deref(),
                    Some("auth_rejected")
                );
                return;
            }
            if mode == "m5e_typed_otp_counter_untouched" {
                // Nhập tay + OTP bị từ chối: mã auth_rejected_otp nhưng không tăng bộ đếm auto-fill.
                store
                    .update(|c| c.profiles.get_mut("Corp").unwrap().saved_suspect = Some(false))
                    .unwrap();
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                let prompt = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                service
                    .submit_auth(
                        SESS_PATH,
                        prompt.round,
                        std::collections::BTreeMap::from([
                            ("username".into(), "alice".into()),
                            ("password".into(), "typed-pass".into()),
                        ]),
                        false,
                    )
                    .await
                    .unwrap();
                let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                service
                    .submit_auth(
                        SESS_PATH,
                        otp.round,
                        std::collections::BTreeMap::from([(
                            "static_challenge".into(),
                            "111111".into(),
                        )]),
                        false,
                    )
                    .await
                    .unwrap();
                mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
                service.refresh_live().await.unwrap();
                assert_eq!(
                    service.get_snapshot().await.unwrap().profiles[0]
                        .last_error_code
                        .as_deref(),
                    Some("auth_rejected_otp")
                );
                // Bật lại saved + auto-fill, bị từ chối 1 lần vẫn chưa suspect vì bộ đếm trước đó = 0.
                store
                    .update(|c| {
                        let p = c.profiles.get_mut("Corp").unwrap();
                        p.saved = Some(true);
                        p.remember = true;
                        p.auto_fill_revoked = false;
                        p.bound_config = Some(ovpn3_desktop::config_store::BoundConfig {
                            path: CFG_PATH.into(),
                            import_timestamp: 1_750_000_000,
                        });
                    })
                    .unwrap();
                reset_mock(original_slots);
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                service
                    .submit_auth(
                        SESS_PATH,
                        otp.round,
                        std::collections::BTreeMap::from([(
                            "static_challenge".into(),
                            "222222".into(),
                        )]),
                        false,
                    )
                    .await
                    .unwrap();
                mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
                service.refresh_live().await.unwrap();
                assert_ne!(
                    store.load().unwrap().profiles["Corp"].saved_suspect,
                    Some(true)
                );
                return;
            }
            if mode == "m5e_dynamic_challenge" {
                // UNVERIFIED live: mô phỏng dynamic challenge (group 5) ở round thứ hai.
                for attempt in 1..=2 {
                    reset_mock(creds_only_slots.clone());
                    Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                    {
                        let mut mock = mock_state.lock().unwrap();
                        mock.status = (2, 21, "Challenge".into());
                        mock.slots = vec![(
                            1,
                            5,
                            0,
                            "dynamic_challenge".into(),
                            "Dynamic OTP".into(),
                            true,
                        )];
                    }
                    service.refresh_live().await.unwrap();
                    let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                    assert_eq!(otp.step, "otp");
                    service
                        .submit_auth(
                            SESS_PATH,
                            otp.round,
                            std::collections::BTreeMap::from([(
                                "dynamic_challenge".into(),
                                "654321".into(),
                            )]),
                            false,
                        )
                        .await
                        .unwrap();
                    mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
                    service.refresh_live().await.unwrap();
                    assert_eq!(
                        service.get_snapshot().await.unwrap().profiles[0]
                            .last_error_code
                            .as_deref(),
                        Some(if attempt == 1 {
                            "auth_rejected_otp"
                        } else {
                            "auth_rejected_otp_twice"
                        })
                    );
                    if attempt == 1 {
                        assert_ne!(
                            store.load().unwrap().profiles["Corp"].saved_suspect,
                            Some(true)
                        );
                    } else {
                        assert_eq!(
                            store.load().unwrap().profiles["Corp"].saved_suspect,
                            Some(true)
                        );
                    }
                }
                return;
            }
            // Các kịch bản static challenge bắt đầu bằng 1 lần auto-fill + OTP bị từ chối.
            Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
            let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
            service
                .submit_auth(
                    SESS_PATH,
                    otp.round,
                    std::collections::BTreeMap::from([(
                        "static_challenge".into(),
                        "111111".into(),
                    )]),
                    false,
                )
                .await
                .unwrap();
            mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
            for _ in 0..3 {
                service.refresh_live().await.unwrap();
            }
            assert_ne!(
                store.load().unwrap().profiles["Corp"].saved_suspect,
                Some(true)
            );
            assert_eq!(
                service.get_snapshot().await.unwrap().profiles[0]
                    .last_error_code
                    .as_deref(),
                Some("auth_rejected_otp")
            );

            if mode == "m5e_first_reject_and_second_reject" {
                reset_mock(original_slots.clone());
                let before_provided = mock_state.lock().unwrap().provided;
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                assert!(mock_state.lock().unwrap().provided > before_provided);
                let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                assert_eq!(otp.step, "otp");
                assert_eq!(otp.error_code.as_deref(), Some("auth_rejected_otp"));
                service
                    .submit_auth(
                        SESS_PATH,
                        otp.round,
                        std::collections::BTreeMap::from([(
                            "static_challenge".into(),
                            "222222".into(),
                        )]),
                        false,
                    )
                    .await
                    .unwrap();
                mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
                service.refresh_live().await.unwrap();
                assert_eq!(
                    store.load().unwrap().profiles["Corp"].saved_suspect,
                    Some(true)
                );
                // Lần kết nối thứ 3 phải mở form đăng nhập và không tự gửi mật khẩu đã lưu.
                reset_mock(original_slots);
                let provided_before_third = mock_state.lock().unwrap().provided;
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                assert_eq!(mock_state.lock().unwrap().provided, provided_before_third);
                let login = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                assert_eq!(login.step, "login");
                assert_eq!(login.error_code.as_deref(), Some("auth_rejected_otp_twice"));
                return;
            }
            if mode == "m5e_reject_connect_reject" {
                reset_mock(original_slots.clone());
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                service
                    .submit_auth(
                        SESS_PATH,
                        otp.round,
                        std::collections::BTreeMap::from([(
                            "static_challenge".into(),
                            "222222".into(),
                        )]),
                        false,
                    )
                    .await
                    .unwrap();
                mock_state.lock().unwrap().status = (2, 7, "Connected".into());
                service.refresh_live().await.unwrap();
                service.disconnect_session(SESS_PATH).await.unwrap();
                reset_mock(original_slots);
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                service
                    .submit_auth(
                        SESS_PATH,
                        otp.round,
                        std::collections::BTreeMap::from([(
                            "static_challenge".into(),
                            "333333".into(),
                        )]),
                        false,
                    )
                    .await
                    .unwrap();
                mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
                service.refresh_live().await.unwrap();
                assert_ne!(
                    store.load().unwrap().profiles["Corp"].saved_suspect,
                    Some(true)
                );
                return;
            }
            if mode == "m5e_reject_save_reject" || mode == "m5e_reject_forget_save_reject" {
                if mode == "m5e_reject_forget_save_reject" {
                    service.forget_credentials("Corp").await.unwrap();
                }
                service
                    .save_credentials(
                        CFG_PATH,
                        "alice",
                        Some(SecretString::new("brand-new-secret".into())),
                    )
                    .await
                    .unwrap();
                reset_mock(original_slots);
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                service
                    .submit_auth(
                        SESS_PATH,
                        otp.round,
                        std::collections::BTreeMap::from([(
                            "static_challenge".into(),
                            "222222".into(),
                        )]),
                        false,
                    )
                    .await
                    .unwrap();
                mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
                service.refresh_live().await.unwrap();
                assert_ne!(
                    store.load().unwrap().profiles["Corp"].saved_suspect,
                    Some(true)
                );
                return;
            }
            if mode == "m5e_reject_username_edit_reject" {
                service
                    .save_credentials(CFG_PATH, "alice2", None)
                    .await
                    .unwrap();
                reset_mock(original_slots);
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                service
                    .submit_auth(
                        SESS_PATH,
                        otp.round,
                        std::collections::BTreeMap::from([(
                            "static_challenge".into(),
                            "222222".into(),
                        )]),
                        false,
                    )
                    .await
                    .unwrap();
                mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
                service.refresh_live().await.unwrap();
                assert_eq!(
                    store.load().unwrap().profiles["Corp"].saved_suspect,
                    Some(true)
                );
                return;
            }
            if mode == "m5e_reject_cancel_reject" {
                reset_mock(original_slots.clone());
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                service.cancel_attempt(CFG_PATH).await.unwrap();
                reset_mock(original_slots);
                Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
                let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
                service
                    .submit_auth(
                        SESS_PATH,
                        otp.round,
                        std::collections::BTreeMap::from([(
                            "static_challenge".into(),
                            "222222".into(),
                        )]),
                        false,
                    )
                    .await
                    .unwrap();
                mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
                service.refresh_live().await.unwrap();
                assert_eq!(
                    store.load().unwrap().profiles["Corp"].saved_suspect,
                    Some(true)
                );
            }
        })
        .await;
    }
    if mode == "m5d_autofill_connected_then_rejected" {
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
        service
            .submit_auth(
                SESS_PATH,
                otp.round,
                std::collections::BTreeMap::from([("static_challenge".into(), "123456".into())]),
                false,
            )
            .await
            .unwrap();
        mock_state.lock().unwrap().status = (2, 7, "Connected".into());
        service.refresh_live().await.unwrap();
        mock_state.lock().unwrap().status = (2, 11, "Auth failed".into());
        service.refresh_live().await.unwrap();
        assert_ne!(
            store.load().unwrap().profiles["Corp"].saved_suspect,
            Some(true)
        );
        assert!(!service.get_snapshot().await.unwrap().profiles[0].saved_suspect);
        return;
    }
    if mode == "m5d_suspect_manual_remember_off" {
        store
            .update(|c| c.profiles.get_mut("Corp").unwrap().saved_suspect = Some(true))
            .unwrap();
        service.refresh_live().await.unwrap();
        assert!(service.get_snapshot().await.unwrap().profiles[0].saved_suspect);
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        let prompt = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
        service
            .submit_auth(
                SESS_PATH,
                prompt.round,
                std::collections::BTreeMap::from([
                    ("username".into(), "alice".into()),
                    ("password".into(), "good-pass".into()),
                ]),
                false,
            )
            .await
            .unwrap();
        let otp = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
        service
            .submit_auth(
                SESS_PATH,
                otp.round,
                std::collections::BTreeMap::from([("static_challenge".into(), "123456".into())]),
                false,
            )
            .await
            .unwrap();
        mock_state.lock().unwrap().status = (2, 7, "Connected".into());
        service.refresh_live().await.unwrap();
        assert_eq!(
            store.load().unwrap().profiles["Corp"].saved_suspect,
            Some(false)
        );
        assert!(!service.get_snapshot().await.unwrap().profiles[0].saved_suspect);
        // Lần refresh tiếp theo khi đã Connected và saved_suspect không đổi không được ghi lại config.json.
        let mtime_before = std::fs::metadata(&store.path).unwrap().modified().unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        service.refresh_live().await.unwrap();
        assert_eq!(
            std::fs::metadata(&store.path).unwrap().modified().unwrap(),
            mtime_before
        );
        return;
    }
    if mode == "favorite_refresh_failure" {
        mock_state.lock().unwrap().fail_session_list = true;
        service.toggle_favorite("Corp").await.unwrap();
        assert!(store
            .load()
            .unwrap()
            .settings
            .favorites
            .contains(&CFG_PATH.to_string()));
        return;
    }
    if mode.starts_with("root_error") {
        let original_slots = mock_state.lock().unwrap().slots.clone();
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        {
            let mut mock = mock_state.lock().unwrap();
            mock.slots.clear();
            mock.status = (2, 11, "Auth failed".into());
        }
        service.refresh_live().await.unwrap();
        mock_state.lock().unwrap().has_session = false;
        service.refresh_live().await.unwrap();
        {
            let mut mock = mock_state.lock().unwrap();
            mock.status = (2, 6, "Connecting".into());
            mock.slots = original_slots;
        }
        if saved {
            store
                .update(|c| c.profiles.get_mut("Corp").unwrap().saved_suspect = Some(false))
                .unwrap();
        }
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        if !saved {
            let prompt = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
            assert_eq!(prompt.error_code.as_deref(), Some("auth_rejected"));
            service
                .submit_auth(
                    SESS_PATH,
                    prompt.round,
                    std::collections::BTreeMap::from([
                        ("username".into(), "alice".into()),
                        ("password".into(), "correct-password".into()),
                    ]),
                    false,
                )
                .await
                .unwrap();
        }
        let prompts = service.get_snapshot().await.unwrap().auth_prompts;
        assert!(!prompts.is_empty());
        if saved {
            // T-M5e: tự điền không được xóa lý do từ chối của lần trước.
            assert_eq!(prompts[0].error_code.as_deref(), Some("auth_rejected"));
        } else {
            assert!(prompts.iter().all(|p| p.error_code.is_none()));
        }
        return;
    }
    if mode == "edit_refresh_failure" {
        mock_state.lock().unwrap().fail_session_list = true;
        service
            .save_credentials(
                CFG_PATH,
                "bob",
                Some(SecretString::new("new-password".into())),
            )
            .await
            .unwrap();
        assert_eq!(store.load().unwrap().profiles["Corp"].username, "bob");
        assert_eq!(
            service.get_snapshot().await.unwrap().freshness,
            "unverified"
        );
        return;
    }
    if mode == "edit_rejected" {
        let original_slots = mock_state.lock().unwrap().slots.clone();
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        {
            let mut mock = mock_state.lock().unwrap();
            mock.slots.clear();
            mock.status = (2, 11, "Auth failed".into());
        }
        service.refresh_live().await.unwrap();
        assert_eq!(
            service.get_snapshot().await.unwrap().profiles[0]
                .last_error_code
                .as_deref(),
            Some("auth_rejected")
        );
        mock_state.lock().unwrap().has_session = false;
        service.refresh_live().await.unwrap();
        service
            .save_credentials(
                CFG_PATH,
                "alice",
                Some(SecretString::new("new-password".into())),
            )
            .await
            .unwrap();
        mock_state.lock().unwrap().has_session = false;
        service.refresh_live().await.unwrap();
        {
            let mut mock = mock_state.lock().unwrap();
            mock.status = (2, 6, "Connecting".into());
            mock.slots = original_slots;
        }
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        assert!(service
            .get_snapshot()
            .await
            .unwrap()
            .auth_prompts
            .iter()
            .all(|p| p.error_code.is_none()));
        return;
    }
    if mode == "edit_pending" {
        {
            let mut state = service.state.lock().await;
            let Backend::Live(live) = &mut state.backend else {
                panic!()
            };
            let key = live.coordinator.view().profiles[0].key.clone();
            assert!(live.coordinator.connect(&key).is_some());
        }
        assert_eq!(
            service
                .save_credentials(CFG_PATH, "alice", None)
                .await
                .unwrap_err()
                .code,
            ovpn3_desktop::dto::ErrorCode::InvalidInput
        );
        return;
    }
    if mode == "edit_errors" {
        use ovpn3_desktop::dto::ErrorCode;
        for (locked, unavailable, partial, expected) in [
            (true, false, false, ErrorCode::KeyringLocked),
            (false, true, false, ErrorCode::KeyringUnavailable),
        ] {
            {
                let mut state = service.state.lock().await;
                let Backend::Live(live) = &mut state.backend else {
                    panic!()
                };
                live.keyring.mock.locked = locked;
                live.keyring.mock.unavailable = unavailable;
                live.keyring.mock.partial_write = partial;
            }
            let before = std::fs::read(&store.path).unwrap();
            let error = service
                .save_credentials(
                    CFG_PATH,
                    "bob",
                    Some(SecretString::new("m5-private-sentinel".into())),
                )
                .await
                .unwrap_err();
            assert_eq!(error.code, expected);
            assert!(!format!("{error:?}").contains("m5-private-sentinel"));
            assert!(!serde_json::to_string(&error)
                .unwrap()
                .contains("m5-private-sentinel"));
            assert_eq!(std::fs::read(&store.path).unwrap(), before);
        }
        return;
    }
    if mode == "edit_empty" {
        assert!(service
            .save_credentials(CFG_PATH, "alice", None)
            .await
            .is_err());
        return;
    }
    if mode == "edit" {
        store
            .update(|c| c.profiles.get_mut("Corp").unwrap().saved_suspect = Some(true))
            .unwrap();
        service
            .save_credentials(
                CFG_PATH,
                "alice",
                Some(SecretString::new("m5-private-sentinel".into())),
            )
            .await
            .unwrap();
        let bytes = std::fs::read(store.path.clone()).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("m5-private-sentinel"));
        let snap = service.get_snapshot().await.unwrap();
        assert!(!serde_json::to_string(&snap)
            .unwrap()
            .contains("m5-private-sentinel"));
        assert!(!format!("{snap:?}").contains("m5-private-sentinel"));
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        assert!(mock_state.lock().unwrap().edited_secret_seen);
        assert_eq!(
            store.load().unwrap().profiles["Corp"].saved_suspect,
            Some(false)
        );
        assert!(service
            .save_credentials(CFG_PATH, "bob", None)
            .await
            .is_err());
        assert!(service
            .get_snapshot()
            .await
            .unwrap()
            .auth_prompts
            .iter()
            .all(|p| p.step != "login"));
        mock_state.lock().unwrap().status = (2, 7, "Connected".into());
        service.refresh_live().await.unwrap();
        service
            .save_credentials(CFG_PATH, "bob", None)
            .await
            .unwrap();
        service.state.lock().await.readonly = true;
        assert_eq!(
            service
                .save_credentials(CFG_PATH, "alice", None)
                .await
                .unwrap_err()
                .code,
            ovpn3_desktop::dto::ErrorCode::ReadOnly
        );
        assert!(
            !serde_json::to_string(&service.get_logs(None, true).await.unwrap())
                .unwrap()
                .contains("m5-private-sentinel")
        );
        return;
    }
    if mode == "edit_username" {
        store
            .update(|c| {
                let p = c.profiles.get_mut("Corp").unwrap();
                p.bound_config = None;
                p.saved_suspect = Some(true);
            })
            .unwrap();
        let before = store.load().unwrap().profiles["Corp"].clone();
        service
            .save_credentials(CFG_PATH, "bob", None)
            .await
            .unwrap();
        let after = store.load().unwrap().profiles["Corp"].clone();
        assert_eq!(after.username, "bob");
        assert_eq!(
            format!("{:?}", before.bound_config),
            format!("{:?}", after.bound_config)
        );
        assert_eq!(before.saved_suspect, after.saved_suspect);
        let mut state = service.state.lock().await;
        let Backend::Live(live) = &mut state.backend else {
            panic!()
        };
        assert_eq!(live.keyring.mock.secret_reads, 0);
        assert_eq!(live.keyring.mock.secret_writes, 0);
        assert_eq!(live.keyring.mock.items["Corp"][0].1.expose(), "old-secret");
        return;
    }
    if mode == "unknown_retry" {
        let err = Box::pin(service.connect_profile(CFG_PATH))
            .await
            .unwrap_err();
        assert_eq!(err.code, ovpn3_desktop::dto::ErrorCode::Unknown);
        let snap = service.get_snapshot().await.unwrap();
        assert!(snap
            .attempts
            .iter()
            .any(|a| a.config_path == CFG_PATH && a.session_id.is_none() && a.phase == "unknown"));
        service.cancel_attempt(CFG_PATH).await.unwrap();
        let cleared = service.get_snapshot().await.unwrap();
        assert!(cleared.attempts.is_empty());
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        let active = service.get_snapshot().await.unwrap();
        assert_eq!(active.sessions.len(), 1);
        return;
    }
    if mode == "forget" {
        assert!(service.forget_credentials("Corp").await.is_err());
        {
            let mut state = service.state.lock().await;
            let Backend::Live(live) = &mut state.backend else {
                panic!()
            };
            live.keyring.mock.locked = false;
        }
    }
    if mode == "quit" {
        let entered = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        mock_state.lock().unwrap().new_gate = Some((entered.clone(), release.clone()));
        let connect_service = service.clone();
        let task =
            tokio::spawn(async move { Box::pin(connect_service.connect_profile(CFG_PATH)).await });
        entered.notified().await;
        let quit_service = service.clone();
        let quit = tokio::spawn(async move { quit_service.request_quit(false).await });
        loop {
            let state = service.state.lock().await;
            let Backend::Live(live) = &state.backend else {
                panic!()
            };
            if live
                .coordinator
                .pending_attempts()
                .any(|a| a.cancel_requested)
            {
                break;
            }
            drop(state);
            tokio::task::yield_now().await;
        }
        assert!(!quit.is_finished());
        release.notify_one();
        task.await.unwrap().unwrap();
        assert!(matches!(
            quit.await.unwrap(),
            ovpn3_desktop::lifecycle::QuitOutcome::Finished {
                inflight_ok: true,
                ..
            }
        ));
        assert_eq!(mock_state.lock().unwrap().disconnect_calls, 1);
        assert_eq!(mock_state.lock().unwrap().provided, 0);
        return;
    }
    if mode.starts_with("suspect") {
        store
            .update(|c| {
                let p = c.profiles.get_mut("Corp").unwrap();
                p.saved_suspect = Some(true);
                if mode == "suspect_other_config" {
                    p.bound_config.as_mut().unwrap().import_timestamp += 1;
                }
            })
            .unwrap();
    }
    let retry_slots = mock_state.lock().unwrap().slots.clone();
    Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
    let prompt = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
    if mode == "rejected" || mode == "rejected_saved" || mode == "legacy_rejected" {
        if mode == "legacy_rejected" {
            service
                .submit_auth(
                    SESS_PATH,
                    prompt.round,
                    std::collections::BTreeMap::from([
                        ("username".into(), "alice".into()),
                        ("password".into(), "mock-secret".into()),
                    ]),
                    true,
                )
                .await
                .unwrap();
        }
        let original_slots = retry_slots;
        {
            let mut mock = mock_state.lock().unwrap();
            mock.slots.clear();
            mock.remove_on_disconnect = true;
            mock.status = (2, 11, "Auth failed".into());
        }
        service.refresh_live().await.unwrap();
        assert!(service
            .get_logs(None, true)
            .await
            .unwrap()
            .entries
            .iter()
            .any(|e| e.code == "denied"));
        {
            let mut mock = mock_state.lock().unwrap();
            mock.status = (2, 20, "Auth required".into());
            mock.slots = original_slots;
        }
        Box::pin(service.connect_profile(CFG_PATH)).await.unwrap();
        let prompt = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
        assert_eq!(prompt.username.as_deref(), Some("alice"));
        assert_eq!(prompt.error_code.as_deref(), Some("auth_rejected"));
        if mode == "rejected_saved" || mode == "legacy_rejected" {
            let allowed = mode == "legacy_rejected";
            assert_eq!(prompt.can_use_saved_unbound, allowed);
            let provided = mock_state.lock().unwrap().provided;
            let reads = {
                let state = service.state.lock().await;
                let Backend::Live(live) = &state.backend else {
                    panic!()
                };
                live.keyring.mock.secret_reads
            };
            let result = service
                .use_saved_credential(SESS_PATH, prompt.round, true)
                .await;
            if allowed {
                result.unwrap();
                assert!(mock_state.lock().unwrap().provided > provided);
            } else {
                assert_eq!(
                    result.unwrap_err().code,
                    ovpn3_desktop::dto::ErrorCode::HandleRevoked
                );
                assert_eq!(mock_state.lock().unwrap().provided, provided);
                let state = service.state.lock().await;
                let Backend::Live(live) = &state.backend else {
                    panic!()
                };
                assert_eq!(live.keyring.mock.secret_reads, reads);
            }
        }
        return;
    }
    if mode == "cancel" {
        let entered = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        mock_state.lock().unwrap().disconnect_gate = Some((entered.clone(), release.clone()));
        let cancel_service = service.clone();
        let cancel = tokio::spawn(async move { cancel_service.cancel_attempt(CFG_PATH).await });
        entered.notified().await;
        let submit_service = service.clone();
        let submit = tokio::spawn(async move {
            submit_service
                .submit_auth(
                    SESS_PATH,
                    prompt.round,
                    std::collections::BTreeMap::from([("password".into(), "mock-secret".into())]),
                    false,
                )
                .await
        });
        tokio::task::yield_now().await;
        assert_eq!(mock_state.lock().unwrap().provided, 0);
        release.notify_one();
        cancel.await.unwrap().unwrap();
        assert!(submit.await.unwrap().is_err());
        assert!(service
            .submit_auth(
                SESS_PATH,
                prompt.round,
                std::collections::BTreeMap::from([("password".into(), "mock-secret".into())]),
                false
            )
            .await
            .is_err());
        assert_eq!(mock_state.lock().unwrap().provided, 0);
        return;
    }
    if mode == "locked" {
        assert!(prompt.keyring_locked_read);
        assert_eq!(prompt.step, "login");
        service.use_credentials_once("Corp").await.unwrap();
        assert!(!service.get_snapshot().await.unwrap().auth_prompts[0].keyring_locked_read);
    }
    if mode == "suspect_other_config" {
        assert_eq!(prompt.step, "login");
        assert!(!prompt.can_use_saved_unbound);
        assert!(service
            .use_saved_credential(SESS_PATH, prompt.round, true)
            .await
            .is_err());
        assert_eq!(mock_state.lock().unwrap().provided, 0);
        return;
    }
    if mode.starts_with("legacy") || mode == "suspect" {
        assert_eq!(prompt.step, "login");
        assert!(prompt.can_use_saved_unbound);
        {
            let state = service.state.lock().await;
            let Backend::Live(live) = &state.backend else {
                panic!()
            };
            assert_eq!(live.keyring.mock.secret_reads, 0);
        }
        service
            .use_saved_credential(SESS_PATH, prompt.round, mode != "legacy_once")
            .await
            .unwrap();
    } else if !saved || mode == "locked" || mode == "forget" {
        assert_eq!(prompt.step, "login");
        assert_eq!(prompt.slots.len(), 3);
        if mode == "forget" {
            let state = service.state.lock().await;
            let Backend::Live(live) = &state.backend else {
                panic!()
            };
            assert_eq!(live.keyring.mock.secret_reads, 0);
            assert_eq!(mock_state.lock().unwrap().provided, 0);
        }
        service
            .submit_auth(
                SESS_PATH,
                prompt.round,
                std::collections::BTreeMap::from([
                    ("username".into(), "alice".into()),
                    ("password".into(), "mock-secret".into()),
                ]),
                mode == "save" || mode == "save_once",
            )
            .await
            .unwrap();
    }
    let prompt = service.get_snapshot().await.unwrap().auth_prompts[0].clone();
    assert_eq!(prompt.step, "otp");
    assert_eq!(prompt.slots.len(), 1);
    assert_eq!(prompt.slots[0].name, "static_challenge");
    assert_eq!(mock_state.lock().unwrap().ready_calls, 0);
    service
        .submit_auth(
            SESS_PATH,
            prompt.round,
            std::collections::BTreeMap::from([("static_challenge".into(), "123456".into())]),
            false,
        )
        .await
        .unwrap();
    assert_eq!(mock_state.lock().unwrap().ready_calls, 1);
    assert_eq!(mock_state.lock().unwrap().connect_calls, 1);
    if mode == "save" || mode == "save_once" {
        {
            let mut state = service.state.lock().await;
            let Backend::Live(live) = &mut state.backend else {
                panic!()
            };
            live.keyring.mock.locked = true;
        }
    }
    mock_state.lock().unwrap().status = (2, 7, "Connected".into());
    service.refresh_live().await.unwrap();
    if mode == "save" || mode == "save_once" {
        assert_eq!(
            service
                .get_snapshot()
                .await
                .unwrap()
                .pending_keyring_save
                .as_deref(),
            Some("Corp")
        );
        assert_eq!(
            service
                .save_credentials(CFG_PATH, "alice", None)
                .await
                .unwrap_err()
                .code,
            ovpn3_desktop::dto::ErrorCode::InvalidInput
        );
        assert!(service.retry_keyring_save("Corp").await.is_err());
        {
            let mut state = service.state.lock().await;
            let Backend::Live(live) = &mut state.backend else {
                panic!()
            };
            live.keyring.mock.locked = false;
        }
        if mode == "save_once" {
            service.use_credentials_once("Corp").await.unwrap();
            assert!(service
                .get_snapshot()
                .await
                .unwrap()
                .pending_keyring_save
                .is_none());
            return;
        }
        service.retry_keyring_save("Corp").await.unwrap();
        let snap = service.get_snapshot().await.unwrap();
        assert!(snap.pending_keyring_save.is_none());
        assert!(snap.profiles[0].saved);
    }
    if mode == "suspect" {
        let config = store.load().unwrap();
        assert_eq!(config.profiles["Corp"].saved, Some(true));
        assert_eq!(config.profiles["Corp"].saved_suspect, Some(false));
    }
    if mode.starts_with("legacy") {
        let config = store.load().unwrap();
        let profile = &config.profiles["Corp"];
        if mode == "legacy" {
            assert_eq!(profile.bound_config.as_ref().unwrap().path, CFG_PATH);
            assert!(!profile.auto_fill_revoked);
        } else {
            assert_eq!(profile.saved, Some(false));
            assert!(profile.auto_fill_revoked);
        }
    }
    let fetches = mock_state.lock().unwrap().config_fetches;
    service.sample_live_telemetry().await.unwrap();
    assert_eq!(mock_state.lock().unwrap().config_fetches, fetches);
    if mode == "telemetry" {
        for reset in [false, true] {
            mock_state.lock().unwrap().status = (2, 12, "Reconnecting".into());
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            service.sample_live_telemetry().await.unwrap();
            assert_eq!(
                service.get_snapshot().await.unwrap().sessions[0].phase,
                "reconnecting"
            );
            let base = if reset { 0 } else { 1_000_000 };
            {
                let mut mock = mock_state.lock().unwrap();
                mock.status = (2, 7, "Connected".into());
                mock.rx = base;
                mock.tx = base;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            service.sample_live_telemetry().await.unwrap();
            let tick = service.get_telemetry_windows().await.unwrap();
            assert!(tick.sessions[0].points.last().unwrap().down_bps.is_none());
            tokio::time::sleep(std::time::Duration::from_millis(600)).await;
            {
                let mut mock = mock_state.lock().unwrap();
                mock.rx += 100;
                mock.tx += 100;
            }
            service.sample_live_telemetry().await.unwrap();
            let tick = service.get_telemetry_windows().await.unwrap();
            assert!(tick.sessions[0].down_bps.is_some_and(|rate| rate < 1000.));
        }
        assert_eq!(mock_state.lock().unwrap().config_fetches, fetches);
    }
    // P2-N1: đọc được số liệu phiên không đủ để báo "verified" khi danh sách phiên còn lỗi.
    mock_state.lock().unwrap().fail_session_list = true;
    assert!(service.refresh_live().await.is_err());
    service.sample_live_telemetry().await.unwrap();
    assert_eq!(
        service.get_snapshot().await.unwrap().freshness,
        "unverified"
    );
    mock_state.lock().unwrap().fail_session_list = false;
    service.sample_live_telemetry().await.unwrap();
    // K-35: tick đọc phiên chưa xác minh lại danh sách profile của full refresh lỗi.
    assert_eq!(
        service.get_snapshot().await.unwrap().freshness,
        "unverified"
    );
    assert_eq!(
        service.refresh_snapshot().await.unwrap().freshness,
        "verified"
    );
    let before = service.get_snapshot().await.unwrap().sessions[0].clone();
    mock_state.lock().unwrap().deny_details = true;
    service.refresh_live().await.unwrap();
    let denied = service.get_snapshot().await.unwrap().sessions[0].clone();
    assert_eq!(denied.session_created, before.session_created);
    assert_eq!(denied.device_name, before.device_name);
    assert!(denied.access_unverified);
    mock_state.lock().unwrap().deny_details = false;
    service.refresh_live().await.unwrap();
    assert!(!service.get_snapshot().await.unwrap().sessions[0].access_unverified);
    assert!(!service
        .get_logs(None, true)
        .await
        .unwrap()
        .entries
        .iter()
        .any(|e| e.code == "ended"));
    mock_state.lock().unwrap().has_session = false;
    service.refresh_live().await.unwrap();
    let logs = service.get_logs(None, true).await.unwrap();
    assert!(logs.entries.iter().any(|e| e.code == "ended"));
    assert!(events
        .0
        .lock()
        .unwrap()
        .iter()
        .any(|(event, payload)| { event == "log_appended" && payload["code"] == "ended" }));
    assert!(logs
        .entries
        .iter()
        .all(|e| e.timestamp_ms.is_some_and(|ts| ts > 1_700_000_000_000)));
}
#[tokio::test]
async fn mixed_manual() {
    replay(false, "manual").await;
}
#[tokio::test]
async fn mixed_saved() {
    replay(true, "saved").await;
}
#[tokio::test]
async fn locked_read_use_once() {
    replay(true, "locked").await;
}
#[tokio::test]
async fn forget_locked_revokes_autofill() {
    replay(true, "forget").await;
}
#[tokio::test]
async fn canceled_submit_sends_nothing() {
    replay(false, "cancel").await;
}
#[tokio::test]
async fn failed_save_retry_is_visible() {
    replay(false, "save").await;
}

#[tokio::test]
async fn quit_drains_new_tunnel() {
    replay(false, "quit").await;
}

#[tokio::test]
async fn failed_save_use_once_clears_modal() {
    replay(false, "save_once").await;
}

#[tokio::test]
async fn legacy_saved_requires_explicit_reuse_and_binds_on_connected() {
    replay(true, "legacy").await;
}
#[tokio::test]
async fn suspect_saved_password_can_be_reused_on_request() {
    replay(true, "suspect").await;
}
#[tokio::test]
async fn suspect_saved_password_stays_hidden_for_another_config() {
    replay(true, "suspect_other_config").await;
}
#[tokio::test]
async fn legacy_use_once_deletes_previous_saved_secret_on_connected() {
    replay(true, "legacy_once").await;
}

#[tokio::test]
async fn auth_rejected_preserves_username_and_emits_denied() {
    replay(false, "rejected").await;
}
#[tokio::test]
async fn telemetry_reconnect_keeps_polling_and_drops_both_counter_baselines() {
    replay(false, "telemetry").await;
}
#[tokio::test]
async fn unknown_new_tunnel_can_be_canceled_and_retried() {
    replay(false, "unknown_retry").await;
}

#[tokio::test]
async fn explicit_save_autofills_new_secret_without_prompt() {
    replay(true, "edit").await;
}
#[tokio::test]
async fn explicit_username_save_never_reads_or_replaces_secret() {
    replay(true, "edit_username").await;
}

#[tokio::test]
async fn explicit_save_keyring_failures_preserve_config_bytes() {
    replay(true, "edit_errors").await;
}
#[tokio::test]
async fn explicit_empty_save_without_saved_password_is_refused() {
    replay(false, "edit_empty").await;
}

#[tokio::test]
async fn explicit_save_pending_attempt_is_refused() {
    replay(true, "edit_pending").await;
}

#[tokio::test]
async fn credential_save_clears_rejected_login_error() {
    replay(true, "edit_rejected").await;
}
#[tokio::test]
async fn credential_save_succeeds_even_when_refresh_fails() {
    replay(true, "edit_refresh_failure").await;
}

#[tokio::test]
async fn favorite_succeeds_even_when_refresh_fails() {
    replay(true, "favorite_refresh_failure").await;
}
#[tokio::test]
async fn provided_password_clears_previous_attempt_error() {
    replay(false, "root_error_manual").await;
}
#[tokio::test]
async fn autofill_clears_previous_attempt_error() {
    replay(true, "root_error_auto").await;
}
#[tokio::test]
async fn rejected_login_disconnects_once_and_allows_retry() {
    replay(false, "m5d_rejected_cleanup").await;
}
#[tokio::test]
async fn rejected_login_daemon_removed_keeps_reason_and_allows_retry() {
    replay(false, "m5d_daemon_removed").await;
}
#[tokio::test]
async fn rejected_login_disconnect_not_found_succeeds_and_allows_retry() {
    replay(false, "m5d_disconnect_not_found").await;
}
#[tokio::test]
async fn rejected_login_disconnect_error_does_not_loop_and_keeps_stop_button() {
    replay(false, "m5d_disconnect_failed").await;
}
#[tokio::test]
async fn connect_failed_disconnects_once_and_sets_profile_error() {
    replay(false, "m5d_connect_failed").await;
}
#[tokio::test]
async fn auth_failed_with_pending_slots_skips_disconnect() {
    replay(false, "m5d_pending_slots_skip").await;
}
#[tokio::test]
async fn external_session_auth_failed_skips_disconnect() {
    replay(false, "m5d_external_skip").await;
}
#[tokio::test]
async fn readonly_mode_auth_failed_skips_disconnect() {
    replay(false, "m5d_readonly_skip").await;
}
#[tokio::test]
async fn autofill_connected_then_auth_failed_keeps_saved_suspect_false() {
    replay(true, "m5d_autofill_connected_then_rejected").await;
}
#[tokio::test]
async fn suspect_manual_login_remember_off_clears_saved_suspect() {
    replay(true, "m5d_suspect_manual_remember_off").await;
}
#[tokio::test]
async fn otp_two_consecutive_rejections_mark_suspect_and_stop_autofill() {
    replay(true, "m5e_first_reject_and_second_reject").await;
}
#[tokio::test]
async fn otp_rejected_connected_rejected_is_not_suspect() {
    replay(true, "m5e_reject_connect_reject").await;
}
#[tokio::test]
async fn otp_rejected_save_new_password_rejected_is_not_suspect() {
    replay(true, "m5e_reject_save_reject").await;
}
#[tokio::test]
async fn otp_rejected_forget_save_rejected_is_not_suspect() {
    replay(true, "m5e_reject_forget_save_reject").await;
}
#[tokio::test]
async fn otp_rejected_username_only_edit_does_not_reset_streak() {
    replay(true, "m5e_reject_username_edit_reject").await;
}
#[tokio::test]
async fn otp_rejected_cancel_rejected_marks_suspect() {
    replay(true, "m5e_reject_cancel_reject").await;
}
#[tokio::test]
async fn autofill_without_otp_marks_suspect_on_first_rejection() {
    replay(true, "m5e_no_otp_immediate_suspect").await;
}
#[tokio::test]
async fn typed_password_with_otp_rejected_leaves_counter_untouched() {
    replay(false, "m5e_typed_otp_counter_untouched").await;
}
#[tokio::test]
async fn dynamic_challenge_counts_like_static_unverified_live() {
    replay(true, "m5e_dynamic_challenge").await;
}
#[tokio::test]
async fn p1_1_failed_disconnect_can_be_retried() {
    replay(true, "p1_1_disconnect_retry").await;
}
#[tokio::test]
async fn p1_1_failed_cancel_keeps_prompt_and_can_be_retried() {
    replay(true, "p1_1_cancel_retry").await;
}
#[tokio::test]
async fn p2_3_lingering_disconnected_session_is_hidden_and_not_duplicated() {
    replay(true, "p2_3_linger").await;
}
#[tokio::test(flavor = "multi_thread")]
async fn p2_6_configmgr_idle_exit_keeps_verified_without_waking() {
    replay(true, "p2_6_idle_cfg").await;
}
#[tokio::test]
async fn p2_1_unwritable_config_leaves_keyring_untouched() {
    replay(true, "p2_1_config_write_fail").await;
}
#[tokio::test]
async fn p2_2_dynamic_challenge_on_auth_failed_is_prompt_not_rejection() {
    replay(true, "p2_2_dynamic_authfailed").await;
}
#[tokio::test]
async fn p2_3_user_cancel_on_auth_failed_sends_single_disconnect() {
    replay(true, "p2_3_cancel_auth_failed").await;
}
#[tokio::test]
async fn p2_6_telemetry_tick_drops_vanished_session_and_refresh_snapshot_rereads() {
    replay(true, "p2_6_telemetry_and_refresh").await;
}
#[tokio::test]
async fn p2_7_forget_clears_username_and_delete_removes_config_entry() {
    replay(true, "p2_7_forget_and_delete").await;
}
#[tokio::test]
async fn p2_8_startup_config_notice_and_initial_unavailable_error() {
    replay(false, "p2_8_startup_errors").await;
}
#[tokio::test]
async fn p2_9_username_only_edit_keeps_reason_and_twice_code_is_distinct() {
    replay(true, "p2_9_username_keeps_reason_and_twice_code").await;
}

#[tokio::test]
async fn m5i_no_signals_connect_bind_disconnect() {
    replay(false, "m5i_connected").await;
}
#[tokio::test]
async fn m5i_no_signals_rejected_login() {
    replay(false, "m5i_rejected").await;
}

#[tokio::test]
async fn compression_failure_is_typed_private_and_clears_on_retry() {
    replay(false, "m5k_compression").await;
}

#[tokio::test]
async fn compression_preflight_order() {
    replay(false, "m5k_d_order").await;
}

#[tokio::test]
async fn compression_preflight_no() {
    replay(false, "m5k_d_no").await;
}

#[tokio::test]
async fn compression_preflight_yes() {
    replay(false, "m5k_d_yes").await;
}

#[tokio::test]
async fn compression_preflight_asym() {
    replay(false, "m5k_d_asym").await;
}

#[tokio::test]
async fn compression_preflight_readonly() {
    replay(false, "m5k_d_readonly").await;
}

#[tokio::test]
async fn compression_preflight_owner() {
    replay(false, "m5k_d_owner").await;
}

#[tokio::test]
async fn compression_preflight_forbidden() {
    replay(false, "m5k_d_forbidden").await;
}

#[tokio::test]
async fn compression_preflight_denied() {
    replay(false, "m5k_d_denied").await;
}

#[tokio::test]
async fn compression_preflight_unknown() {
    replay(false, "m5k_d_unknown").await;
}

#[tokio::test]
async fn compression_preflight_slow() {
    replay(false, "m5k_d_slow").await;
}

#[tokio::test]
async fn compression_preflight_disabled() {
    replay(false, "m5k_d_disabled").await;
}

#[tokio::test]
async fn compression_preflight_app_readonly() {
    replay(false, "m5k_d_app_readonly").await;
}
#[tokio::test]
async fn external_compression_failure_does_not_mark_profile() {
    replay(false, "m5k_external_compression").await;
}

#[tokio::test]
async fn j_missing() {
    replay(false, "j_missing").await;
}

#[tokio::test]
async fn j_vanish() {
    replay(false, "j_vanish").await;
}

#[tokio::test]
async fn j_drop() {
    replay(false, "j_drop").await;
}

#[tokio::test]
async fn j_pressed() {
    replay(false, "j_pressed").await;
}

#[tokio::test]
async fn j_external() {
    replay(false, "j_external").await;
}

#[tokio::test]
async fn j_blink() {
    replay(false, "j_blink").await;
}

#[tokio::test]
async fn j_check_error() {
    replay(false, "j_check_error").await;
}

#[tokio::test]
async fn j_done() {
    replay(false, "j_done").await;
}

#[tokio::test]
async fn j_cancel_new() {
    replay(false, "j_cancel_new").await;
}

#[tokio::test]
async fn j_cancel_new_ok() {
    replay(false, "j_cancel_new_ok").await;
}

#[tokio::test]
async fn j_ended_cancel() {
    replay(false, "j_ended_cancel").await;
}

#[tokio::test]
async fn j_ended_disconnect() {
    replay(false, "j_ended_disconnect").await;
}

#[tokio::test]
async fn j_config_retry() {
    replay(false, "j_config_retry").await;
}

#[tokio::test]
async fn j_slow() {
    replay(false, "j_slow").await;
}

#[tokio::test]
async fn j_idle() {
    replay(false, "j_idle").await;
}

#[tokio::test]
async fn j_external_poll() {
    replay(false, "j_external_poll").await;
}

#[tokio::test]
async fn j_empty() {
    replay(false, "j_empty").await;
}

#[tokio::test]
async fn j_username() {
    replay(false, "j_username").await;
}

#[tokio::test]
async fn j_partial_edit() {
    replay(false, "j_partial_edit").await;
}

#[tokio::test]
async fn j_partial_connected() {
    replay(false, "j_partial_connected").await;
}

#[tokio::test]
async fn j_unset() {
    replay(false, "j_unset").await;
}

#[tokio::test]
async fn j_unsaved_drop() {
    replay(false, "j_unsaved_drop").await;
}

#[tokio::test]
async fn j_unsaved_retry() {
    replay(false, "j_unsaved_retry").await;
}

#[tokio::test]
async fn j_unsaved_once() {
    replay(false, "j_unsaved_once").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_auth_vanish() {
    replay(false, "review_auth_vanish").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_cancel_epoch() {
    replay(false, "review_cancel_epoch").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_cleanup_hang() {
    replay(false, "review_cleanup_hang").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_config_down() {
    replay(false, "review_config_down").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_hidden_traffic() {
    replay(false, "review_hidden_traffic").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_new_profile_lost() {
    replay(false, "review_new_profile_lost").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_newtunnel_cold() {
    replay(false, "review_newtunnel_cold").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_newtunnel_dead() {
    replay(false, "review_newtunnel_dead").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_no_static_slow() {
    replay(false, "review_no_static_slow").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_ok_orphan() {
    replay(false, "review_ok_orphan").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_ok_owner() {
    replay(false, "review_ok_owner").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_ok_stale_slots() {
    replay(false, "review_ok_stale_slots").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_ready_quit_slow() {
    replay(false, "review_ready_quit_slow").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_remember_slow() {
    replay(false, "review_remember_slow").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_saved_slow() {
    replay(true, "review_saved_slow").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_submit_snapshot_slow() {
    replay(false, "review_submit_snapshot_slow").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_no_static_slow_read_1() {
    replay(false, "review_no_static_slow_1").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_no_static_slow_read_2() {
    replay(false, "review_no_static_slow_2").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_no_static_slow_read_3() {
    replay(false, "review_no_static_slow_3").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_no_static_slow_read_4() {
    replay(false, "review_no_static_slow_4").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_remember_slow_read_1() {
    replay(false, "review_remember_slow_1").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_remember_slow_read_2() {
    replay(false, "review_remember_slow_2").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_remember_slow_read_3() {
    replay(false, "review_remember_slow_3").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_remember_slow_read_4() {
    replay(false, "review_remember_slow_4").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_saved_slow_read_1() {
    replay(true, "review_saved_slow_1").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_saved_slow_read_2() {
    replay(true, "review_saved_slow_2").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_saved_slow_read_3() {
    replay(true, "review_saved_slow_3").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_saved_slow_read_4() {
    replay(true, "review_saved_slow_4").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_cancel_submit() {
    replay(false, "review_cancel_submit").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_provide_accepted() {
    replay(false, "review_provide_accepted").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_provide_unaccepted() {
    replay(false, "review_provide_unaccepted").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_idle_retry() {
    replay(false, "review_idle_retry").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_idle_verified() {
    replay(false, "review_idle_verified").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn review_connect_timeout() {
    replay(false, "review_connect_timeout").await;
}

#[tokio::test]
async fn rejected_bound_password_is_not_offered_or_read_again() {
    replay(true, "rejected_saved").await;
}

#[tokio::test]
async fn rejected_legacy_password_still_allows_explicit_reuse() {
    replay(true, "legacy_rejected").await;
}
