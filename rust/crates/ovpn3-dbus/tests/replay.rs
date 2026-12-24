//! CAPTURED: round tĩnh từ transcript v27.2; các dịch vụ hệ thống dùng mock.
use futures_util::{pin_mut, StreamExt};
use ovpn3_core::auth::{validate_open_url, AuthFlow, SecretString};
use ovpn3_dbus::{auth_queue::SlotHandle, client::*, error::DbusError, portal::*, system_watch::*};
use serde_json::Value;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Variant};
const CP: &str = "/net/openvpn/v3/configuration/captured";
const SP: &str = "/net/openvpn/v3/sessions/captured";
fn path(p: &str) -> OwnedObjectPath {
    p.try_into().unwrap()
}
fn transcript() -> Value {
    serde_json::from_str(include_str!(
        "../fixtures/transcripts/capture_static_challenge.json"
    ))
    .unwrap()
}
fn slots() -> Vec<Value> {
    transcript()["events"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["tag"] == "before_ready")
        .unwrap()["slots"]
        .as_array()
        .unwrap()
        .clone()
}
#[derive(Default)]
struct State {
    calls: Vec<String>,
    cold: usize,
    duplicate: bool,
    remove_error: u8,
    object_cold: usize,
    object_missing: bool,
    object_calls: Vec<String>,
    successful_removes: usize,
    provided: Vec<(u32, u32, u32)>,
    connected: bool,
}
type Shared = Arc<Mutex<State>>;
struct Config(Shared);
impl Config {
    // Chung cho bước đọc và lệnh ghi: hai lời gọi đầu đều có thể gặp object chưa tải.
    fn object_call(&self, method: &str) -> zbus::fdo::Result<()> {
        let mut s = self.0.lock().unwrap();
        s.object_calls.push(method.into());
        if s.object_missing || s.object_cold > 0 {
            s.object_cold = s.object_cold.saturating_sub(1);
            return Err(zbus::fdo::Error::UnknownMethod(
                "Object does not exist".into(),
            ));
        }
        Ok(())
    }
}
#[zbus::interface(name = "net.openvpn.v3.configuration")]
impl Config {
    fn fetch_available_configs(&self) -> zbus::fdo::Result<Vec<OwnedObjectPath>> {
        let mut s = self.0.lock().unwrap();
        s.calls.push("FetchAvailableConfigs".into());
        if s.cold > 0 {
            s.cold -= 1;
            return Err(zbus::fdo::Error::UnknownMethod(
                "Object does not exist".into(),
            ));
        }
        Ok(vec![path(CP)])
    }
    fn lookup_config_name(&self, _name: &str) -> Vec<OwnedObjectPath> {
        let mut s = self.0.lock().unwrap();
        s.calls.push("LookupConfigName".into());
        if s.duplicate {
            vec![path(CP)]
        } else {
            vec![]
        }
    }
    fn import(
        &self,
        _name: &str,
        _config: &str,
        single_use: bool,
        persistent: bool,
    ) -> OwnedObjectPath {
        assert!(!single_use && persistent);
        self.0.lock().unwrap().calls.push("Import".into());
        path(CP)
    }
    fn fetch(&self) -> zbus::fdo::Result<String> {
        Err(zbus::fdo::Error::AccessDenied("locked down".into()))
    }
    fn remove(&self) -> zbus::fdo::Result<()> {
        self.object_call("Remove")?;
        let mut s = self.0.lock().unwrap();
        s.calls.push("Remove".into());
        match s.remove_error {
            1 => Err(zbus::fdo::Error::AccessDenied("denied".into())),
            2 => Err(zbus::fdo::Error::NoReply("unknown outcome".into())),
            3 => Err(zbus::fdo::Error::UnknownMethod(
                "single-use object removed".into(),
            )),
            _ => {
                s.successful_removes += 1;
                Ok(())
            }
        }
    }
    #[zbus(property, name = "name")]
    fn name(&self) -> &str {
        "captured"
    }
    #[zbus(property, name = "owner")]
    fn owner(&self) -> u32 {
        1000
    }
    #[zbus(property, name = "import_timestamp")]
    fn import_timestamp(&self) -> zbus::fdo::Result<u64> {
        self.object_call("import_timestamp")?;
        Ok(1797818862)
    }
    fn set_override(&self, key: &str, value: Variant<'_>) -> zbus::fdo::Result<()> {
        self.object_call("SetOverride")?;
        assert_eq!(key, "allow-compression");
        assert_eq!(<&str>::try_from(&value).unwrap(), "asym");
        self.0.lock().unwrap().calls.push("SetOverride".into());
        Ok(())
    }
    #[zbus(property, name = "last_used_timestamp")]
    fn last_used_timestamp(&self) -> u64 {
        0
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
}
struct Sessions(Shared);
#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "net.openvpn.v3.error")]
enum ReadyError {
    #[zbus(name = "ready")]
    Missing(String),
}
#[zbus::interface(name = "net.openvpn.v3.sessions")]
impl Sessions {
    fn fetch_available_sessions(&self) -> Vec<OwnedObjectPath> {
        vec![path(SP)]
    }
    fn new_tunnel(&self, config: OwnedObjectPath) -> OwnedObjectPath {
        assert_eq!(config.as_str(), CP);
        self.0.lock().unwrap().calls.push("NewTunnel".into());
        path(SP)
    }
    fn user_input_queue_get_type_group(&self) -> Vec<(u32, u32)> {
        let s = self.0.lock().unwrap();
        let mut groups = vec![];
        for x in slots() {
            let k = (
                x["type"].as_u64().unwrap() as u32,
                x["group"].as_u64().unwrap() as u32,
                x["id"].as_u64().unwrap() as u32,
            );
            if !s.provided.contains(&k) && !groups.contains(&(k.0, k.1)) {
                groups.push((k.0, k.1));
            }
        }
        groups
    }
    fn user_input_queue_check(&self, t: u32, g: u32) -> Vec<u32> {
        let s = self.0.lock().unwrap();
        slots()
            .iter()
            .filter(|x| x["type"] == t && x["group"] == g)
            .map(|x| x["id"].as_u64().unwrap() as u32)
            .filter(|id| !s.provided.contains(&(t, g, *id)))
            .collect()
    }
    #[zbus(out_args("type", "group", "id", "name", "description", "hidden_input"))]
    fn user_input_queue_fetch(
        &self,
        t: u32,
        g: u32,
        id: u32,
    ) -> (u32, u32, u32, String, String, bool) {
        let x = slots()
            .into_iter()
            .find(|x| x["type"] == t && x["group"] == g && x["id"] == id)
            .unwrap();
        (
            t,
            g,
            id,
            x["name"].as_str().unwrap().into(),
            x["description"].as_str().unwrap().into(),
            x["hidden"].as_bool().unwrap(),
        )
    }
    fn user_input_provide(&self, t: u32, g: u32, id: u32, value: &str) {
        assert!(!value.is_empty());
        let mut s = self.0.lock().unwrap();
        s.calls.push("UserInputProvide".into());
        s.provided.push((t, g, id));
    }
    fn ready(&self) -> Result<(), ReadyError> {
        self.0.lock().unwrap().calls.push("Ready".into());
        if !self.user_input_queue_get_type_group().is_empty() {
            Err(ReadyError::Missing("Missing user credentials".into()))
        } else {
            Ok(())
        }
    }
    fn connect(&self) {
        let mut s = self.0.lock().unwrap();
        s.calls.push("Connect".into());
        s.connected = true;
    }
    fn disconnect(&self) {
        self.0.lock().unwrap().calls.push("Disconnect".into());
    }
    fn log_forward(&self, _enable: bool) {
        panic!("T-M1B-NO-LOGFORWARD");
    }
    #[zbus(property, name = "config_name")]
    fn config_name(&self) -> &str {
        "captured"
    }
    #[zbus(property, name = "config_path")]
    fn config_path(&self) -> OwnedObjectPath {
        path(CP)
    }
    #[zbus(property, name = "connected_to")]
    fn connected_to(&self) -> (String, String, u32) {
        ("tcp".into(), "127.0.0.1".into(), 1)
    }
    #[zbus(property, name = "device_name")]
    fn device_name(&self) -> &str {
        ""
    }
    #[zbus(property, name = "owner")]
    fn owner(&self) -> u32 {
        1000
    }
    #[zbus(property, name = "session_created")]
    fn session_created(&self) -> u64 {
        1797818863
    }
    #[zbus(property, name = "statistics")]
    fn statistics(&self) -> HashMap<String, i64> {
        HashMap::new()
    }
    #[zbus(property, name = "status")]
    fn status(&self) -> (u32, u32, String) {
        if self.0.lock().unwrap().connected {
            (2, 6, String::new())
        } else {
            (2, 4, "Username/password credentials needed".into())
        }
    }
    #[zbus(property, name = "backend_pid")]
    fn backend_pid(&self) -> u32 {
        42
    }
}
struct Login;
#[zbus::interface(name = "org.freedesktop.login1.Manager")]
impl Login {
    #[zbus(name = "GetSessionByPID")]
    fn get_session_by_pid(&self, _pid: u32) -> OwnedObjectPath {
        path("/org/freedesktop/login1/session/self")
    }
}
struct Settings;
#[zbus::interface(name = "org.freedesktop.portal.Settings")]
impl Settings {
    fn read(&self, ns: &str, key: &str) -> OwnedVariant {
        assert_eq!((ns, key), ("org.freedesktop.appearance", "color-scheme"));
        // Portal Settings.Read thực tế trên Ubuntu 24.04 trả về nested variant `(<<uint32 1>>,)`.
        OwnedVariant::try_from(Variant::Variant(Box::new(Variant::U32(1)))).unwrap()
    }
}
struct OpenUri;
#[zbus::interface(name = "org.freedesktop.portal.OpenURI")]
impl OpenUri {
    #[zbus(name = "OpenURI")]
    fn open_uri(
        &self,
        _parent: &str,
        uri: &str,
        _options: HashMap<String, OwnedVariant>,
    ) -> OwnedObjectPath {
        assert!(uri.starts_with("https://"));
        path("/org/freedesktop/portal/desktop/request/mock")
    }
}
struct Chooser;
#[zbus::interface(name = "org.freedesktop.portal.FileChooser")]
impl Chooser {
    async fn open_file(
        &self,
        _parent: &str,
        _title: &str,
        options: HashMap<String, OwnedVariant>,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> OwnedObjectPath {
        let token = <&str>::try_from(options.get("handle_token").unwrap()).unwrap();
        assert_eq!(
            options
                .get("filters")
                .unwrap()
                .value_signature()
                .to_string(),
            "a(sa(us))"
        );
        let sender = header
            .sender()
            .unwrap()
            .as_str()
            .trim_start_matches(':')
            .replace('.', "_");
        let p = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        let results = HashMap::from([("uris", Variant::from(vec!["file:///tmp/vpn%20test.ovpn"]))]);
        // Phát Response trước khi OpenFile trả về để kiểm tra thứ tự đăng ký.
        bus.emit_signal(
            None::<&str>,
            p.as_str(),
            "org.freedesktop.portal.Request",
            "Response",
            &(0u32, results),
        )
        .await
        .unwrap();
        path(&p)
    }
}
struct Harness {
    _dir: tempfile::TempDir,
    daemon: Child,
    service: Connection,
    bus: OpenVpnBus,
    state: Shared,
}
impl Drop for Harness {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}
impl Harness {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut daemon = Command::new("dbus-daemon")
            .arg("--session")
            .arg("--nofork")
            .arg("--print-address=1")
            .arg(format!("--address=unix:path={}/bus", dir.path().display()))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        if address.is_empty() {
            let mut error = String::new();
            std::io::Read::read_to_string(&mut daemon.stderr.take().unwrap(), &mut error).unwrap();
            let _ = daemon.wait();
            panic!("dbus-daemon: {error}");
        }
        let address = address.trim();
        let state = Shared::default();
        let service = zbus::connection::Builder::address(address)
            .name(CONFIG)
            .name(SESSIONS)
            .name("org.freedesktop.portal.Desktop")
            .name("org.freedesktop.login1")
            .serve_at(CONFIG_PATH, Config(state.clone()))
            .serve_at(CP, Config(state.clone()))
            .serve_at(SESSION_PATH, Sessions(state.clone()))
            .serve_at(SP, Sessions(state.clone()))
            .serve_at("/org/freedesktop/login1", Login)
            .serve_at("/org/freedesktop/portal/desktop", Settings)
            .serve_at("/org/freedesktop/portal/desktop", OpenUri)
            .serve_at("/org/freedesktop/portal/desktop", Chooser)
            .build()
            .await
            .unwrap();
        let connection = zbus::connection::Builder::address(address)
            .build()
            .await
            .unwrap();
        Self {
            _dir: dir,
            daemon,
            service,
            bus: OpenVpnBus::from_connection(connection),
            state,
        }
    }
}
async fn next<S: futures_util::Stream>(stream: S) -> S::Item {
    pin_mut!(stream);
    tokio::time::timeout(Duration::from_secs(3), stream.next())
        .await
        .unwrap()
        .unwrap()
}
// T-M1B-ROUND-REPLAY, CAPTURED.
#[tokio::test]
async fn t_m1b_round_replay() {
    let h = Harness::new().await;
    assert_eq!(transcript()["source"], "CAPTURED");
    h.state.lock().unwrap().cold = 1;
    assert!(
        h.bus.fetch_available_configs().await.unwrap()[0]
            .reference
            .usable
    );
    assert_eq!(h.bus.import_profile("captured", "dummy").await.unwrap(), CP);
    let session = h.bus.new_tunnel(CP).await.unwrap();
    assert_eq!(session.session_created, 1797818863);
    assert_eq!(
        h.bus.fetch_available_sessions().await.unwrap()[0]
            .details
            .as_ref()
            .unwrap()
            .status
            .1
            .code(),
        4
    );
    let slots = h.bus.fetch_pending_slots(SP).await.unwrap();
    assert_eq!(slots.len(), 3);
    for (actual, captured) in slots.iter().zip(self::slots()) {
        assert_eq!(
            actual.attention_type.code(),
            captured["type"].as_u64().unwrap() as u32
        );
        assert_eq!(
            actual.group.code(),
            captured["group"].as_u64().unwrap() as u32
        );
        assert_eq!(actual.id, captured["id"].as_u64().unwrap() as u32);
        assert_eq!(actual.name, captured["name"].as_str().unwrap());
        assert_eq!(
            actual.description,
            captured["description"].as_str().unwrap()
        );
        assert_eq!(actual.hidden_input, captured["hidden"].as_bool().unwrap());
    }
    assert_eq!(
        h.bus.ready_and_connect(SP).await,
        Err(DbusError::ReadyMissingCredentials)
    );
    let p = zbus::Proxy::new(&h.service, SESSIONS, SP, SESSIONS)
        .await
        .unwrap();
    assert_eq!(
        DbusError::from(p.call::<_, _, ()>("Ready", &()).await.unwrap_err()),
        DbusError::ReadyMissingCredentials
    );
    let owner = h.bus.get_name_owner(SESSIONS).await.unwrap().unwrap();
    let mut flow = AuthFlow::new(session, owner.clone(), 1, true);
    for slot in slots {
        let handle = SlotHandle {
            auth: flow.issue_handle(uuid::Uuid::new_v4(), 100),
            attention_type: slot.attention_type.code(),
            group: slot.group.code(),
            id: slot.id,
        };
        h.bus
            .provide_slot(
                SP,
                &handle,
                &owner,
                || h.bus.get_name_owner(SESSIONS),
                SecretString::new("000123".into()),
                |a| flow.take_handle(a, &owner, 0).is_ok(),
            )
            .await
            .unwrap();
    }
    assert!(h.bus.fetch_pending_slots(SP).await.unwrap().is_empty());
    h.bus.ready_and_connect(SP).await.unwrap();
    assert_eq!(
        h.bus.fetch_available_sessions().await.unwrap()[0]
            .details
            .as_ref()
            .unwrap()
            .status
            .1
            .code(),
        6
    );
    h.bus.disconnect(SP).await.unwrap();
    h.state.lock().unwrap().remove_error = 3;
    assert_eq!(h.bus.remove_profile(CP).await, Err(DbusError::NotFound));
    assert_eq!(
        h.state.lock().unwrap().calls,
        vec![
            "FetchAvailableConfigs",
            "FetchAvailableConfigs",
            "LookupConfigName",
            "Import",
            "NewTunnel",
            "Ready",
            "UserInputProvide",
            "UserInputProvide",
            "UserInputProvide",
            "Ready",
            "Connect",
            "Disconnect",
            "Remove"
        ]
    );
}
// T-M1B-NO-LOGFORWARD: mọi lời gọi bị mock từ chối bằng panic.
#[tokio::test]
async fn t_m1b_no_logforward() {
    let h = Harness::new().await;
    h.bus.new_tunnel(CP).await.unwrap();
    h.bus.fetch_available_sessions().await.unwrap();
    h.bus.fetch_pending_slots(SP).await.unwrap();
    h.bus.disconnect(SP).await.unwrap();
}
// T-M1B-STALE-PROVIDE.
#[tokio::test]
async fn t_m1b_stale_provide() {
    let h = Harness::new().await;
    let owner = h.bus.get_name_owner(SESSIONS).await.unwrap().unwrap();
    for case in 0..4 {
        let mut flow = AuthFlow::new(
            ovpn3_core::model::SessionRef {
                path: SP.into(),
                session_created: 1797818863,
            },
            owner.clone(),
            1,
            true,
        );
        let handle = SlotHandle {
            auth: flow.issue_handle(uuid::Uuid::new_v4(), 10),
            attention_type: 1,
            group: 1,
            id: 0,
        };
        if case == 1 {
            flow.advance_round();
        }
        if case == 3 {
            flow.cancel();
        }
        let current = if case == 0 {
            Some(":999.999".into())
        } else {
            Some(owner.clone())
        };
        let result = h
            .bus
            .provide_slot(
                SP,
                &handle,
                &owner,
                || async { Ok(current) },
                SecretString::new("never-send".into()),
                |a| {
                    flow.take_handle(a, &owner, if case == 2 { 10 } else { 0 })
                        .is_ok()
                },
            )
            .await;
        assert_eq!(result, Err(DbusError::HandleRevoked));
    }
    assert!(h.state.lock().unwrap().provided.is_empty());
}
// T-M1B-DBUS-REMOVE.
#[tokio::test]
async fn t_m1b_dbus_remove() {
    let h = Harness::new().await;
    assert_eq!(
        h.bus.remove_profile("captured").await,
        Err(DbusError::InvalidInput)
    );
    for (mode, result) in [
        (1, Err(DbusError::Denied)),
        (2, Err(DbusError::Unknown)),
        (0, Ok(())),
    ] {
        h.state.lock().unwrap().remove_error = mode;
        assert_eq!(h.bus.remove_profile(CP).await, result);
    }
    assert_eq!(
        h.state.lock().unwrap().calls,
        vec!["Remove", "Remove", "Remove"]
    );
}
// T-M1B-DUP-NAME-REJECT.
#[tokio::test]
async fn t_m1b_dup_name_reject() {
    let h = Harness::new().await;
    h.state.lock().unwrap().duplicate = true;
    assert_eq!(
        h.bus.import_profile("captured", "secret").await,
        Err(DbusError::DuplicateConfigName)
    );
    assert_eq!(h.state.lock().unwrap().calls, vec!["LookupConfigName"]);
}
// T-M1B-LAZY-BACKOFF.
#[tokio::test]
async fn t_m1b_lazy_backoff() {
    let h = Harness::new().await;
    let epochs = h.bus.watch_epochs(1).await.unwrap();
    let key = h.bus.fetch_available_configs().await.unwrap()[0]
        .reference
        .key
        .clone();
    h.service.release_name(CONFIG).await.unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while epochs.state.read().await.config_owner.is_some() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(epochs.state.read().await.session_owner.is_some());
    assert_eq!(h.bus.get_name_owner(CONFIG).await.unwrap(), None);
    h.service.request_name(CONFIG).await.unwrap();
    h.state.lock().unwrap().cold = 2;
    let configs = h.bus.fetch_available_configs().await.unwrap();
    assert_eq!(configs[0].reference.key, key);
    assert!(configs[0].reference.usable);
    assert_eq!(h.bus.fetch_config_text(CP).await.unwrap(), None);
    h.state.lock().unwrap().cold = 10;
    let before = h.state.lock().unwrap().calls.len();
    assert!(h.bus.fetch_available_configs().await.is_err());
    assert_eq!(h.state.lock().unwrap().calls.len() - before, 5);
}
// T-M1B-WAKE-REFETCH, mock login1.
#[tokio::test]
async fn t_m1b_wake_refetch() {
    let h = Harness::new().await;
    let events = watch_login1_events(h.bus.connection()).await.unwrap();
    for sleep in [true, false] {
        h.service
            .emit_signal(
                None::<&str>,
                "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager",
                "PrepareForSleep",
                &(sleep,),
            )
            .await
            .unwrap();
    }
    assert_eq!(next(events).await.unwrap(), SystemEvent::Wake);
    let events = watch_login1_events(h.bus.connection()).await.unwrap();
    h.service
        .emit_signal(
            None::<&str>,
            "/org/freedesktop/login1/session/self",
            "org.freedesktop.login1.Session",
            "Lock",
            &(),
        )
        .await
        .unwrap();
    assert_eq!(next(events).await.unwrap(), SystemEvent::Lock);
}
// T-M1B-PORTAL-MOCK; UNVERIFIED: OPEN_URL live flow.
#[tokio::test]
async fn t_m1b_portal_mock_unverified_open_url() {
    let h = Harness::new().await;
    let bus = h.bus.connection();
    assert_eq!(read_color_scheme(bus).await.unwrap(), ColorScheme::Dark);
    let themes = watch_color_scheme(bus).await.unwrap();
    h.service
        .emit_signal(
            None::<&str>,
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            "SettingChanged",
            &(
                "org.freedesktop.appearance",
                "color-scheme",
                Variant::from(2u32),
            ),
        )
        .await
        .unwrap();
    assert_eq!(next(themes).await.unwrap(), ColorScheme::Light);
    open_https_uri(
        bus,
        "",
        &validate_open_url("https://example.com/auth").unwrap(),
    )
    .await
    .unwrap();
    assert!(validate_open_url("http://example.com").is_err());
    assert!(!has_status_notifier_watcher(bus).await.unwrap());
    let watcher = watch_status_notifier_watcher(bus).await.unwrap();
    h.service
        .request_name("org.kde.StatusNotifierWatcher")
        .await
        .unwrap();
    assert!(next(watcher).await.unwrap());
    let watcher = watch_status_notifier_watcher(bus).await.unwrap();
    h.service
        .release_name("org.kde.StatusNotifierWatcher")
        .await
        .unwrap();
    assert!(!next(watcher).await.unwrap());
    assert_eq!(
        open_ovpn_file_chooser(bus, "")
            .await
            .unwrap()
            .unwrap()
            .to_str(),
        Some("/tmp/vpn test.ovpn")
    );
    assert!(decode_file_uri("file://remote/tmp/a.ovpn").is_err());
    assert!(decode_file_uri("file:///tmp/a%00.ovpn").is_err());
}

// T-M5m: chờ object bằng lời gọi đọc; tuyệt đối không gửi lại lệnh ghi.
#[tokio::test]
async fn t_m5m_remove_cold_object() {
    let h = Harness::new().await;
    h.state.lock().unwrap().object_cold = 2;
    assert_eq!(h.bus.remove_profile(CP).await, Ok(()));
    let s = h.state.lock().unwrap();
    assert_eq!(s.successful_removes, 1);
    assert_eq!(
        s.object_calls,
        vec![
            "import_timestamp",
            "import_timestamp",
            "import_timestamp",
            "Remove"
        ]
    );
}
#[tokio::test]
async fn t_m5m_remove_missing_object() {
    let h = Harness::new().await;
    h.state.lock().unwrap().object_missing = true;
    assert_eq!(h.bus.remove_profile(CP).await, Err(DbusError::NotFound));
    let s = h.state.lock().unwrap();
    assert_eq!(s.object_calls, vec!["import_timestamp"; 5]);
    assert_eq!(s.successful_removes, 0);
    assert!(s.calls.is_empty());
}
#[tokio::test]
async fn t_m5m_compression_cold_or_missing_object() {
    for missing in [false, true] {
        let h = Harness::new().await;
        {
            let mut s = h.state.lock().unwrap();
            s.object_cold = 2;
            s.object_missing = missing;
        }
        assert_eq!(
            h.bus.allow_server_compression(CP).await,
            if missing {
                Err(DbusError::NotFound)
            } else {
                Ok(())
            }
        );
        let s = h.state.lock().unwrap();
        if missing {
            assert_eq!(s.object_calls, vec!["import_timestamp"; 5]);
            assert!(s.calls.is_empty());
        } else {
            assert_eq!(
                s.object_calls,
                vec![
                    "import_timestamp",
                    "import_timestamp",
                    "import_timestamp",
                    "SetOverride"
                ]
            );
            assert_eq!(s.calls, vec!["SetOverride"]);
        }
    }
}
