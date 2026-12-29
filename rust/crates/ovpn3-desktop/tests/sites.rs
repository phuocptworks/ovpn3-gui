//! Bus riêng hoàn toàn; không chạm system bus, VPN thật hoặc Secret Service.
use ovpn3_core::{auth::SecretString, coordinator::Coordinator, model::Epoch, sites};
use ovpn3_dbus::{client::OpenVpnBus, config_mgr::SiteConfigProperties};
use ovpn3_desktop::{
    config_store::{BoundConfig, ConfigStore, SitesImport, SitesProfile, SitesSwap},
    dto::ErrorCode,
    keyring::{Keyring, SecretBackend},
    service::{AppService, Backend, LiveState},
};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use zbus::{OwnedObjectPath, OwnedVariant};

const OLD: &str = "/net/openvpn/v3/configuration/old";
const SESSION: &str = "/net/openvpn/v3/sessions/one";
const TEXT: &str = "client\nremote vpn.example.com 1194 udp\nauth-user-pass\ndhcp-option DOMAIN fixed.example.com second.example.com\ndhcp-option DOMAIN-SEARCH keep.example.com\n<ca>\ndhcp-option DOMAIN inline.example.com\n</ca>\ndhcp-option DOMAIN old.example.com\n";
fn object(s: &str) -> OwnedObjectPath {
    s.try_into().unwrap()
}
fn props(name: &str, timestamp: u64) -> SiteConfigProperties {
    SiteConfigProperties {
        name: name.into(),
        owner: rustix::process::getuid().as_raw(),
        import_timestamp: timestamp,
        persistent: true,
        single_use: true,
        readonly: false,
        locked_down: false,
        public_access: false,
        transfer_owner_session: true,
        dco: true,
        tags: vec!["work".into()],
        acl: vec![],
        overrides: HashMap::from([
            (
                "allow-compression".into(),
                OwnedVariant::from(zbus::Str::from("asym")),
            ),
            ("persist-tun".into(), OwnedVariant::from(true)),
        ]),
    }
}
#[derive(Clone)]
struct Cfg {
    p: SiteConfigProperties,
    text: String,
}
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    Denied,
    UnknownBefore,
    TimeoutAfter,
    TimeoutBefore,
    Disk,
}
struct State {
    configs: HashMap<String, Cfg>,
    calls: Vec<String>,
    fault: Option<(String, Fault)>,
    prop_reads: HashMap<String, usize>,
    next: usize,
    has_session: bool,
    session_config: String,
    created: u64,
    status: u32,
    otp: bool,
    disconnect_lingers: bool,
    dns: bool,
    dns_reads: usize,
    config_dir: PathBuf,
}
impl State {
    fn event(&mut self, event: &str) -> Option<Fault> {
        self.calls.push(event.into());
        if self.fault.as_ref().is_some_and(|(p, _)| p == event) {
            return self.fault.take().map(|(_, f)| f);
        }
        None
    }
    fn cfg(&self, path: &str) -> zbus::fdo::Result<&Cfg> {
        self.configs
            .get(path)
            .ok_or_else(|| zbus::fdo::Error::UnknownObject("missing".into()))
    }
    fn block_disk(&self) {
        std::fs::rename(&self.config_dir, self.config_dir.with_extension("backup")).unwrap();
        std::fs::write(&self.config_dir, "blocked").unwrap();
    }
    fn restore_disk(&self) {
        if self.config_dir.is_file() {
            std::fs::remove_file(&self.config_dir).unwrap();
            std::fs::rename(self.config_dir.with_extension("backup"), &self.config_dir).unwrap();
        }
    }
}
type Shared = Arc<Mutex<State>>;
async fn mutation(
    st: &Shared,
    event: &str,
    apply: impl FnOnce(&mut State),
) -> zbus::fdo::Result<()> {
    let fault = st.lock().unwrap().event(event);
    if fault == Some(Fault::Denied) {
        return Err(zbus::fdo::Error::AccessDenied("mock".into()));
    }
    if fault == Some(Fault::UnknownBefore) {
        return Err(zbus::fdo::Error::NoReply("mock".into()));
    }
    if fault == Some(Fault::TimeoutBefore) {
        tokio::time::sleep(std::time::Duration::from_secs(11)).await;
    }
    {
        let mut s = st.lock().unwrap();
        apply(&mut s);
        if fault == Some(Fault::Disk) {
            s.block_disk();
        }
    }
    if fault == Some(Fault::TimeoutAfter) {
        tokio::time::sleep(std::time::Duration::from_secs(11)).await;
    }
    Ok(())
}
struct Manager(Shared);
#[zbus::interface(name = "net.openvpn.v3.configuration")]
impl Manager {
    fn fetch_available_configs(&self) -> Vec<OwnedObjectPath> {
        let mut s = self.0.lock().unwrap();
        s.calls.push("ListConfigs".into());
        s.configs.keys().map(|s| object(s)).collect()
    }
    fn lookup_config_name(&self, name: &str) -> Vec<OwnedObjectPath> {
        let mut s = self.0.lock().unwrap();
        s.calls.push("LookupConfigName".into());
        s.configs
            .iter()
            .filter(|(_, c)| c.p.name == name)
            .map(|(p, _)| object(p))
            .collect()
    }
    async fn import(
        &self,
        name: &str,
        text: &str,
        single_use: bool,
        persistent: bool,
        #[zbus(object_server)] server: &zbus::ObjectServer,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let path = {
            let mut s = self.0.lock().unwrap();
            s.next += 1;
            format!("/net/openvpn/v3/configuration/new{}", s.next)
        };
        let mut p = props(name, 200);
        p.single_use = single_use;
        p.persistent = persistent;
        p.tags.clear();
        p.overrides.clear();
        p.dco = false;
        p.transfer_owner_session = false;
        // Giống Fetch thật: bỏ comments; không dùng marker để xác định phần app quản lý.
        let text = sites::config_tokens(text)
            .into_iter()
            .map(|l| l.join(" "))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        server
            .at(path.clone(), ConfigObject(self.0.clone(), path.clone()))
            .await
            .unwrap();
        mutation(&self.0, "Import", |s| {
            s.configs.insert(path.clone(), Cfg { p, text });
        })
        .await?;
        Ok(object(&path))
    }
}
struct ConfigObject(Shared, String);
impl ConfigObject {
    fn get<T>(&self, f: impl FnOnce(&SiteConfigProperties) -> T) -> zbus::fdo::Result<T> {
        let s = self.0.lock().unwrap();
        Ok(f(&s.cfg(&self.1)?.p))
    }
    fn role(&self) -> &str {
        if self.1 == OLD {
            "old"
        } else {
            "new"
        }
    }
}
#[zbus::interface(name = "net.openvpn.v3.configuration")]
impl ConfigObject {
    #[zbus(property, name = "name")]
    fn name(&self) -> zbus::fdo::Result<String> {
        let mut s = self.0.lock().unwrap();
        let n = s.prop_reads.entry(self.1.clone()).or_default();
        *n += 1;
        let event = format!("Props.{}.{}", self.role(), n);
        match s.event(&event) {
            Some(Fault::Denied) => return Err(zbus::fdo::Error::AccessDenied("mock".into())),
            Some(Fault::UnknownBefore) => return Err(zbus::fdo::Error::NoReply("mock".into())),
            _ => {}
        }
        Ok(s.cfg(&self.1)?.p.name.clone())
    }
    #[zbus(property, name = "name")]
    async fn set_name(&mut self, value: String) -> zbus::fdo::Result<()> {
        mutation(&self.0, "Rename", |s| {
            if let Some(c) = s.configs.get_mut(&self.1) {
                c.p.name = value;
            }
        })
        .await
    }
    #[zbus(property, name = "owner")]
    fn owner(&self) -> zbus::fdo::Result<u32> {
        self.get(|p| p.owner)
    }
    #[zbus(property, name = "import_timestamp")]
    fn import_timestamp(&self) -> zbus::fdo::Result<u64> {
        self.get(|p| p.import_timestamp)
    }
    #[zbus(property, name = "last_used_timestamp")]
    fn last_used_timestamp(&self) -> u64 {
        0
    }
    #[zbus(property, name = "persistent")]
    fn persistent(&self) -> zbus::fdo::Result<bool> {
        self.get(|p| p.persistent)
    }
    #[zbus(property, name = "single_use")]
    fn single_use(&self) -> zbus::fdo::Result<bool> {
        self.get(|p| p.single_use)
    }
    #[zbus(property, name = "readonly")]
    fn readonly(&self) -> zbus::fdo::Result<bool> {
        self.get(|p| p.readonly)
    }
    #[zbus(property, name = "locked_down")]
    fn locked_down(&self) -> zbus::fdo::Result<bool> {
        self.get(|p| p.locked_down)
    }
    #[zbus(property, name = "public_access")]
    fn public_access(&self) -> zbus::fdo::Result<bool> {
        self.get(|p| p.public_access)
    }
    #[zbus(property, name = "transfer_owner_session")]
    fn transfer_owner_session(&self) -> zbus::fdo::Result<bool> {
        self.get(|p| p.transfer_owner_session)
    }
    #[zbus(property, name = "transfer_owner_session")]
    async fn set_transfer_owner_session(&mut self, value: bool) -> zbus::fdo::Result<()> {
        mutation(&self.0, "Transfer", |s| {
            s.configs.get_mut(&self.1).unwrap().p.transfer_owner_session = value;
        })
        .await
    }
    #[zbus(property, name = "dco")]
    fn dco(&self) -> zbus::fdo::Result<bool> {
        self.get(|p| p.dco)
    }
    #[zbus(property, name = "dco")]
    async fn set_dco(&mut self, value: bool) -> zbus::fdo::Result<()> {
        mutation(&self.0, "Dco", |s| {
            s.configs.get_mut(&self.1).unwrap().p.dco = value;
        })
        .await
    }
    #[zbus(property, name = "tags")]
    fn tags(&self) -> zbus::fdo::Result<Vec<String>> {
        self.get(|p| p.tags.clone())
    }
    #[zbus(property, name = "acl")]
    fn acl(&self) -> zbus::fdo::Result<Vec<u32>> {
        self.get(|p| p.acl.clone())
    }
    #[zbus(property, name = "overrides")]
    fn overrides(&self) -> zbus::fdo::Result<HashMap<String, OwnedVariant>> {
        self.get(|p| p.overrides.clone())
    }
    #[zbus(property, name = "valid")]
    fn valid(&self) -> bool {
        true
    }
    fn fetch(&self) -> zbus::fdo::Result<String> {
        let mut s = self.0.lock().unwrap();
        if s.event(&format!("Fetch.{}", self.role())) == Some(Fault::Denied) {
            return Err(zbus::fdo::Error::AccessDenied("mock".into()));
        }
        Ok(s.cfg(&self.1)?.text.clone())
    }
    async fn set_override(&self, key: String, value: OwnedVariant) -> zbus::fdo::Result<()> {
        mutation(&self.0, &format!("SetOverride:{key}"), |s| {
            s.configs
                .get_mut(&self.1)
                .unwrap()
                .p
                .overrides
                .insert(key, value);
        })
        .await
    }
    async fn add_tag(&self, tag: String) -> zbus::fdo::Result<()> {
        mutation(&self.0, "AddTag", |s| {
            s.configs.get_mut(&self.1).unwrap().p.tags.push(tag);
        })
        .await
    }
    async fn remove(&self) -> zbus::fdo::Result<()> {
        mutation(&self.0, &format!("Remove.{}", self.role()), |s| {
            s.configs.remove(&self.1);
        })
        .await
    }
}
struct SessionManager(Shared);
#[zbus::interface(name = "net.openvpn.v3.sessions")]
impl SessionManager {
    fn fetch_available_sessions(&self) -> Vec<OwnedObjectPath> {
        if self.0.lock().unwrap().has_session {
            vec![object(SESSION)]
        } else {
            vec![]
        }
    }
    async fn new_tunnel(&self, path: OwnedObjectPath) -> zbus::fdo::Result<OwnedObjectPath> {
        mutation(&self.0, "NewTunnel", |s| {
            assert!(!s.has_session, "Không được tạo phiên thứ hai");
            s.has_session = true;
            s.session_config = path.to_string();
            s.created += 1;
            s.status = 20;
            s.otp = true;
        })
        .await?;
        Ok(object(SESSION))
    }
}
struct SessionObject(Shared);
#[zbus::interface(name = "net.openvpn.v3.sessions")]
impl SessionObject {
    #[zbus(property, name = "config_name")]
    fn config_name(&self) -> &str {
        "Office <test>"
    }
    #[zbus(property, name = "config_path")]
    fn config_path(&self) -> zbus::fdo::Result<OwnedObjectPath> {
        let s = self.0.lock().unwrap();
        if !s.has_session {
            return Err(zbus::fdo::Error::UnknownObject("missing".into()));
        }
        Ok(object(&s.session_config))
    }
    #[zbus(property, name = "owner")]
    fn owner(&self) -> u32 {
        rustix::process::getuid().as_raw()
    }
    #[zbus(property, name = "session_created")]
    fn session_created(&self) -> zbus::fdo::Result<u64> {
        let s = self.0.lock().unwrap();
        if !s.has_session {
            return Err(zbus::fdo::Error::UnknownObject("missing".into()));
        }
        Ok(s.created)
    }
    #[zbus(property, name = "device_name")]
    fn device_name(&self) -> &str {
        "lo"
    }
    #[zbus(property, name = "connected_to")]
    fn connected_to(&self) -> (String, String, u32) {
        ("udp".into(), "vpn.example.com".into(), 1194)
    }
    #[zbus(property, name = "statistics")]
    fn statistics(&self) -> HashMap<String, i64> {
        HashMap::new()
    }
    #[zbus(property, name = "backend_pid")]
    fn backend_pid(&self) -> u32 {
        42
    }
    #[zbus(property, name = "status")]
    fn status(&self) -> (u32, u32, String) {
        (2, self.0.lock().unwrap().status, String::new())
    }
    async fn disconnect(&self) -> zbus::fdo::Result<()> {
        mutation(&self.0, "Disconnect", |s| {
            if !s.disconnect_lingers {
                s.has_session = false;
            }
        })
        .await
    }
    fn user_input_queue_get_type_group(&self) -> Vec<(u32, u32)> {
        if self.0.lock().unwrap().otp {
            vec![(1, 4)]
        } else {
            vec![]
        }
    }
    fn user_input_queue_check(&self, _kind: u32, _group: u32) -> Vec<u32> {
        vec![0]
    }
    fn user_input_queue_fetch(
        &self,
        _kind: u32,
        _group: u32,
        _id: u32,
    ) -> (u32, u32, u32, String, String, bool) {
        (1, 4, 0, "static_challenge".into(), "OTP".into(), true)
    }
    fn ready(&self) {
        self.0.lock().unwrap().calls.push("Ready".into());
    }
    fn connect(&self) {
        self.0.lock().unwrap().calls.push("Connect".into());
    }
}
struct ResolveManager;
#[zbus::interface(name = "org.freedesktop.resolve1.Manager")]
impl ResolveManager {
    fn get_link(&self, _ifindex: i32) -> OwnedObjectPath {
        object("/org/freedesktop/resolve1/link/_1")
    }
}
struct ResolveLink(Shared);
#[zbus::interface(name = "org.freedesktop.resolve1.Link")]
impl ResolveLink {
    #[zbus(property, name = "DNS")]
    fn dns(&self) -> Vec<(i32, Vec<u8>)> {
        let mut s = self.0.lock().unwrap();
        s.dns_reads += 1;
        if s.dns {
            vec![(2, vec![1, 1, 1, 1])]
        } else {
            vec![]
        }
    }
}
struct PrivateBus(std::process::Child);
impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct Harness {
    service: AppService,
    now: Arc<AtomicU64>,
    st: Shared,
    store: ConfigStore,
    root: tempfile::TempDir,
    server: zbus::Connection,
    client: zbus::Connection,
    _daemon: PrivateBus,
}
impl Harness {
    async fn new(connected: bool, resolver: bool) -> Self {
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
        assert!(!address.is_empty(), "Không tạo được socket cho mock bus");
        let store = ConfigStore::new(Some(root.path()), false);
        store
            .update(|c| {
                c.settings.favorites = vec![OLD.into()];
                c.last_selected_profile = OLD.into();
                c.extra
                    .insert("future".into(), serde_json::json!({"keep":true}));
                let p = c.profiles.entry("Office <test>".into()).or_default();
                p.remember = true;
                p.saved = Some(true);
                p.username = "alice".into();
                p.auto_fill_revoked = true;
                p.saved_suspect = Some(true);
                p.bound_config = Some(BoundConfig {
                    path: OLD.into(),
                    import_timestamp: 100,
                });
                c.vpn_sites.insert(
                    OLD.into(),
                    SitesProfile {
                        name: "Office <test>".into(),
                        import_timestamp: 100,
                        domains: vec!["old.example.com".into()],
                    },
                );
            })
            .unwrap();
        let st = Arc::new(Mutex::new(State {
            configs: HashMap::from([(
                OLD.into(),
                Cfg {
                    p: props("Office <test>", 100),
                    text: TEXT.into(),
                },
            )]),
            calls: vec![],
            fault: None,
            prop_reads: HashMap::new(),
            next: 0,
            has_session: connected,
            session_config: OLD.into(),
            created: 300,
            status: 7,
            otp: false,
            disconnect_lingers: false,
            dns: false,
            dns_reads: 0,
            config_dir: store.path.parent().unwrap().to_owned(),
        }));
        let mut server = zbus::connection::Builder::address(address.trim())
            .name(ovpn3_dbus::client::CONFIG)
            .name(ovpn3_dbus::client::SESSIONS)
            .serve_at(ovpn3_dbus::client::CONFIG_PATH, Manager(st.clone()))
            .serve_at(OLD, ConfigObject(st.clone(), OLD.into()))
            .serve_at(ovpn3_dbus::client::SESSION_PATH, SessionManager(st.clone()))
            .serve_at(SESSION, SessionObject(st.clone()));
        if resolver {
            server = server
                .name("org.freedesktop.resolve1")
                .serve_at("/org/freedesktop/resolve1", ResolveManager)
                .serve_at("/org/freedesktop/resolve1/link/_1", ResolveLink(st.clone()));
        }
        let server = server.build().await.unwrap();
        let client = zbus::connection::Builder::address(address.trim())
            .build()
            .await
            .unwrap();
        let now = Arc::new(AtomicU64::new(1000));
        let service = Self::service_at(&root, &client, false, now.clone()).await;
        service.refresh_live().await.unwrap();
        let h = Self {
            service,
            now,
            st,
            store,
            root,
            server,
            client,
            _daemon: daemon,
        };
        h.prepare(None);
        h
    }
    async fn service(
        root: &tempfile::TempDir,
        client: &zbus::Connection,
        readonly: bool,
    ) -> AppService {
        Self::service_at(root, client, readonly, Arc::new(AtomicU64::new(1000))).await
    }
    async fn service_at(
        root: &tempfile::TempDir,
        client: &zbus::Connection,
        readonly: bool,
        now: Arc<AtomicU64>,
    ) -> AppService {
        let mut keyring = Keyring::new(SecretBackend::Mock, false);
        keyring.mock.items.insert(
            "Office <test>".into(),
            vec![(1, SecretString::new("saved-test-secret".into()))],
        );
        AppService::live_with_sites_clock(
            LiveState {
                bus: OpenVpnBus::from_connection(client.clone()),
                config: ConfigStore::new(Some(root.path()), false),
                keyring,
                coordinator: Coordinator::new(Epoch {
                    bus: 0,
                    config_owner: None,
                    session_owner: None,
                }),
            },
            readonly,
            Arc::new(move || now.load(Ordering::SeqCst)),
        )
        .await
        .unwrap()
    }
    fn prepare(&self, fault: Option<(&str, Fault)>) {
        let mut s = self.st.lock().unwrap();
        s.calls.clear();
        s.prop_reads.clear();
        s.fault = fault.map(|(p, f)| (p.into(), f));
    }
    async fn save(&self) -> Result<String, ovpn3_desktop::dto::ApiError> {
        self.service
            .save_profile_sites(OLD, vec!["new.example.com".into()])
            .await
    }
    async fn assert_login(&self) {
        let mut state = self.service.state.lock().await;
        let Backend::Live(live) = &mut state.backend else {
            panic!()
        };
        assert_eq!(live.keyring.mock.items["Office <test>"].len(), 1);
        assert_eq!(live.keyring.mock.secret_writes, 0);
        let c = self.store.load().unwrap();
        let p = &c.profiles["Office <test>"];
        assert!(
            p.remember
                && p.saved == Some(true)
                && p.auto_fill_revoked
                && p.saved_suspect == Some(true)
        );
        assert_eq!(p.username, "alice");
        assert_eq!(c.extra["future"]["keep"], true);
    }
    fn assert_usable(&self) {
        let c = self.store.load().unwrap();
        let s = self.st.lock().unwrap();
        let bound = c.profiles["Office <test>"].bound_config.as_ref().unwrap();
        let p = &s.configs[&bound.path];
        assert_eq!(p.p.import_timestamp, bound.import_timestamp);
        assert_eq!(p.p.name, "Office <test>");
        assert!(p.p.copied_from(&props("Office <test>", 100)));
        assert_eq!(c.settings.favorites, vec![bound.path.clone()]);
        assert_eq!(c.last_selected_profile, bound.path);
        assert!(p
            .text
            .contains("DOMAIN fixed.example.com second.example.com"));
        assert!(p.text.contains("DOMAIN-SEARCH keep.example.com"));
        assert!(p
            .text
            .contains("<ca>\ndhcp-option DOMAIN inline.example.com\n</ca>"));
    }
}

#[tokio::test]
async fn swap_noop_preserves_all_properties_login_and_profile_metadata() {
    let h = Harness::new(true, true).await;
    assert_eq!(
        h.service
            .save_profile_sites(OLD, vec!["old.example.com".into()])
            .await
            .unwrap(),
        OLD
    );
    assert!(!h.st.lock().unwrap().calls.contains(&"Import".into()));
    let new = h.save().await.unwrap();
    assert_ne!(new, OLD);
    h.assert_login().await;
    h.assert_usable();
    let c = h.store.load().unwrap();
    assert!(c.sites_swap.is_none());
    assert!(!c.vpn_sites.contains_key(OLD));
    assert_eq!(c.vpn_sites[&new].domains, ["new.example.com"]);
    let s = h.st.lock().unwrap();
    assert_eq!(s.configs.len(), 1);
    assert!(s.has_session);
    assert_eq!(s.session_config, OLD);
    let rename = s.calls.iter().position(|s| s == "Rename").unwrap();
    let remove = s.calls.iter().position(|s| s == "Remove.old").unwrap();
    assert!(rename < remove);
    assert!(!s
        .calls
        .iter()
        .any(|s| ["Disconnect", "NewTunnel", "Connect"].contains(&s.as_str())));
}

#[tokio::test]
async fn denial_at_every_bus_swap_step_restores_old_and_login() {
    for point in [
        "Props.old.1",
        "Fetch.old",
        "Props.old.2",
        "Import",
        "Props.new.1",
        "SetOverride:allow-compression",
        "SetOverride:persist-tun",
        "AddTag",
        "Dco",
        "Transfer",
        "Props.new.2",
        "Fetch.new",
        "Rename",
        "Props.new.3",
        "Remove.old",
    ] {
        let h = Harness::new(false, false).await;
        h.prepare(Some((point, Fault::Denied)));
        assert!(h.save().await.is_err(), "{point}");
        assert!(
            h.st.lock().unwrap().fault.is_none(),
            "Chưa tới fault {point}"
        );
        h.assert_login().await;
        h.assert_usable();
        assert_eq!(h.st.lock().unwrap().configs.len(), 1, "{point}");
        assert!(h.store.load().unwrap().sites_swap.is_none(), "{point}");
    }
}

#[tokio::test]
async fn timeout_on_every_mutation_is_unknown_and_never_replayed() {
    let mut tasks = tokio::task::JoinSet::new();
    for point in [
        "Import",
        "SetOverride:allow-compression",
        "SetOverride:persist-tun",
        "AddTag",
        "Dco",
        "Transfer",
        "Rename",
        "Remove.old",
    ] {
        tasks.spawn(async move {
            let h = Harness::new(false, false).await;
            h.prepare(Some((point, Fault::TimeoutAfter)));
            assert_eq!(
                h.save().await.unwrap_err().code,
                ErrorCode::Unknown,
                "{point}"
            );
            assert!(h.st.lock().unwrap().fault.is_none());
            h.assert_login().await;
            h.assert_usable();
            assert_eq!(
                h.st.lock()
                    .unwrap()
                    .calls
                    .iter()
                    .filter(|s| *s == point)
                    .count(),
                1,
                "{point}"
            );
            assert_eq!(h.st.lock().unwrap().configs.len(), 1, "{point}");
        });
    }
    while let Some(result) = tasks.join_next().await {
        result.unwrap();
    }
}

#[tokio::test]
async fn disk_failure_after_import_copy_rename_or_remove_keeps_a_complete_profile_and_recovers() {
    for point in ["Import", "Transfer", "Rename", "Remove.old"] {
        let h = Harness::new(false, false).await;
        h.prepare(Some((point, Fault::Disk)));
        assert!(h.save().await.is_err(), "{point}");
        h.st.lock().unwrap().restore_disk();
        let recovered = Harness::service(&h.root, &h.client, false).await;
        recovered.refresh_live().await.unwrap();
        h.assert_login().await;
        h.assert_usable();
        assert_eq!(h.st.lock().unwrap().configs.len(), 1, "{point}");
        assert!(h.store.load().unwrap().sites_swap.is_none(), "{point}");
    }
}

#[tokio::test]
async fn restrictions_and_login_in_progress_make_no_mutation() {
    for mode in [
        "owner",
        "readonly",
        "locked",
        "acl",
        "public",
        "waiting",
        "reconnecting",
        "connecting",
        "app-readonly",
    ] {
        let h = Harness::new(false, false).await;
        {
            let mut s = h.st.lock().unwrap();
            let p = &mut s.configs.get_mut(OLD).unwrap().p;
            match mode {
                "owner" => p.owner += 1,
                "readonly" => p.readonly = true,
                "locked" => p.locked_down = true,
                "acl" => p.acl.push(123),
                "public" => p.public_access = true,
                _ => {}
            }
            if ["waiting", "reconnecting", "connecting"].contains(&mode) {
                s.has_session = true;
                s.status = match mode {
                    "waiting" => 20,
                    "reconnecting" => 12,
                    _ => 6,
                };
            }
        }
        if mode == "app-readonly" {
            h.service.state.lock().await.readonly = true;
        }
        assert!(h.save().await.is_err(), "{mode}");
        assert!(
            !h.st.lock().unwrap().calls.contains(&"Import".into()),
            "{mode}"
        );
        h.assert_login().await;
    }
}

#[tokio::test]
async fn orphan_session_maps_after_restart_blocks_second_connection_and_reconnects_via_otp() {
    let h = Harness::new(true, true).await;
    let new = h.save().await.unwrap();
    let recovered = Harness::service(&h.root, &h.client, false).await;
    recovered.refresh_live().await.unwrap();
    let snap = recovered.get_snapshot().await.unwrap();
    assert_eq!(snap.sessions[0].config_path.as_deref(), Some(new.as_str()));
    assert!(snap.sessions[0].sites_pending);
    assert_eq!(snap.profiles[0].site_count, 3);
    assert!(recovered.connect_profile(&new).await.is_err());
    assert!(!h.st.lock().unwrap().calls.contains(&"NewTunnel".into()));
    recovered.reconnect_profile(&new).await.unwrap();
    {
        let s = h.st.lock().unwrap();
        assert_eq!(s.calls.iter().filter(|s| *s == "Disconnect").count(), 1);
        assert_eq!(s.calls.iter().filter(|s| *s == "NewTunnel").count(), 1);
        assert_eq!(s.session_config, new);
    }
    let snap = recovered.get_snapshot().await.unwrap();
    assert!(!snap.sessions[0].sites_pending);
    assert!(!snap.auth_prompts.is_empty());
    assert_eq!(snap.auth_prompts[0].step, "otp");
}

#[tokio::test]
async fn no_dns_once_per_session_and_resolver_unavailable_is_silent() {
    for resolver in [true, false] {
        let h = Harness::new(true, resolver).await;
        let snap = h.service.get_snapshot().await.unwrap();
        assert_eq!(snap.sessions[0].sites_no_dns, resolver);
        h.service.refresh_live().await.unwrap();
        assert_eq!(h.st.lock().unwrap().dns_reads, usize::from(resolver));
        h.st.lock().unwrap().created += 1;
        h.st.lock().unwrap().dns = true;
        h.service.refresh_live().await.unwrap();
        assert!(!h.service.get_snapshot().await.unwrap().sessions[0].sites_no_dns);
    }
}

#[tokio::test]
async fn reconnect_failure_timeout_or_lingering_session_stops_without_new_tunnel() {
    let mut tasks = tokio::task::JoinSet::new();
    for (fault, lingers) in [
        (Some(Fault::Denied), false),
        (Some(Fault::TimeoutAfter), false),
        (None, true),
    ] {
        tasks.spawn(async move {
            let h = Harness::new(true, false).await;
            h.prepare(fault.map(|f| ("Disconnect", f)));
            h.st.lock().unwrap().disconnect_lingers = lingers;
            let result = h.service.reconnect_profile(OLD).await;
            assert!(result.is_err());
            if lingers || fault == Some(Fault::TimeoutAfter) {
                assert_eq!(result.unwrap_err().code, ErrorCode::Unknown);
            }
            assert_eq!(
                h.st.lock()
                    .unwrap()
                    .calls
                    .iter()
                    .filter(|s| *s == "Disconnect")
                    .count(),
                1
            );
            assert!(!h.st.lock().unwrap().calls.contains(&"NewTunnel".into()));
        });
    }
    while let Some(r) = tasks.join_next().await {
        r.unwrap();
    }
}

#[tokio::test]
async fn import_inserts_validated_sites_before_one_import_and_preserves_inline_and_fixed() {
    let h = Harness::new(false, false).await;
    let path = h.root.path().join("test.ovpn");
    std::fs::write(&path, TEXT).unwrap();
    let new = h
        .service
        .import_profile_with_sites(
            "Imported",
            path.to_str().unwrap(),
            vec!["HTTPS://bücher.de/a".into(), "fixed.example.com".into()],
        )
        .await
        .unwrap();
    {
        let s = h.st.lock().unwrap();
        assert_eq!(s.calls.iter().filter(|s| *s == "Import").count(), 1);
        assert!(s.configs[&new]
            .text
            .contains("dhcp-option DOMAIN xn--bcher-kva.de"));
        assert!(s.configs[&new]
            .text
            .contains("<ca>\ndhcp-option DOMAIN inline.example.com\n</ca>"));
    }
    assert_eq!(
        h.store.load().unwrap().vpn_sites[&new].domains,
        ["xn--bcher-kva.de"]
    );
    h.prepare(None);
    assert!(h
        .service
        .import_profile_with_sites(
            "Bad",
            path.to_str().unwrap(),
            vec!["example.com\nremote injected".into()]
        )
        .await
        .is_err());
    assert!(!h.st.lock().unwrap().calls.contains(&"Import".into()));
}

#[tokio::test]
async fn overlap_fixed_rows_and_managed_metadata_disappearing_are_safe() {
    let h = Harness::new(false, false).await;
    let rows = h.service.get_profile_sites(OLD).await.unwrap().rows;
    assert_eq!(rows.iter().filter(|r| r.existing).count(), 2);
    assert!(!rows.last().unwrap().existing);
    let list = h
        .service
        .evaluate_sites(vec![], vec![], "a.fixed.example.com".into(), None, None)
        .await
        .unwrap();
    assert_eq!(list.rows[0].overlaps, ["Office <test>"]);
    h.store.update(|c| c.vpn_sites.clear()).unwrap();
    assert!(h
        .service
        .get_profile_sites(OLD)
        .await
        .unwrap()
        .rows
        .iter()
        .all(|r| r.existing));
    assert_eq!(
        h.service.save_profile_sites(OLD, vec![]).await.unwrap(),
        OLD
    );
    assert!(!h.st.lock().unwrap().calls.contains(&"Import".into()));
}

#[tokio::test]
async fn import_timeout_that_finishes_late_is_cleaned_by_its_reserved_journal_only() {
    let h = Harness::new(false, false).await;
    h.prepare(Some(("Import", Fault::TimeoutBefore)));
    assert_eq!(h.save().await.unwrap_err().code, ErrorCode::Unknown);
    assert!(h.store.load().unwrap().sites_swap.is_some());
    tokio::time::sleep(std::time::Duration::from_millis(1300)).await;
    let recovered = Harness::service(&h.root, &h.client, false).await;
    recovered.refresh_live().await.unwrap();
    h.assert_usable();
    assert_eq!(h.st.lock().unwrap().configs.len(), 1);
    assert!(h.store.load().unwrap().sites_swap.is_none());
    // Profile có tên giống temp nhưng không có journal không bị dọn.
    let foreign = "/net/openvpn/v3/configuration/foreign";
    let p = props(&format!("ovpn3-gui-sites-{}", uuid::Uuid::new_v4()), 999);
    h.st.lock().unwrap().configs.insert(
        foreign.into(),
        Cfg {
            p,
            text: TEXT.into(),
        },
    );
    h.server
        .object_server()
        .at(foreign, ConfigObject(h.st.clone(), foreign.into()))
        .await
        .unwrap();
    let _ = Harness::service(&h.root, &h.client, false).await;
    assert_eq!(h.st.lock().unwrap().configs.len(), 2);
}

#[tokio::test]
async fn crash_after_migration_or_remove_is_recovered_without_repeating_remove() {
    for removed in [false, true] {
        let h = Harness::new(false, false).await;
        let new = "/net/openvpn/v3/configuration/replacement";
        let p = props("Office <test>", 200);
        h.st.lock().unwrap().configs.insert(
            new.into(),
            Cfg {
                p: p.clone(),
                text: TEXT.replace("old.example.com", "new.example.com"),
            },
        );
        h.server
            .object_server()
            .at(new, ConfigObject(h.st.clone(), new.into()))
            .await
            .unwrap();
        h.store
            .update(|c| {
                c.settings.favorites = vec![new.into()];
                c.last_selected_profile = new.into();
                c.profiles.get_mut("Office <test>").unwrap().bound_config = Some(BoundConfig {
                    path: new.into(),
                    import_timestamp: 200,
                });
                c.vpn_sites.insert(
                    new.into(),
                    SitesProfile {
                        name: p.name.clone(),
                        import_timestamp: 200,
                        domains: vec!["new.example.com".into()],
                    },
                );
                c.sites_swap = Some(SitesSwap {
                    old: ovpn3_core::model::ProfileKey {
                        owner_uid: p.owner,
                        path: OLD.into(),
                        import_timestamp: 100,
                    },
                    name: p.name.clone(),
                    temporary_name: format!("ovpn3-gui-sites-{}", uuid::Uuid::new_v4()),
                    new: Some(ovpn3_core::model::ProfileKey {
                        owner_uid: p.owner,
                        path: new.into(),
                        import_timestamp: 200,
                    }),
                    ready: true,
                    migrated: true,
                    removal_started: removed,
                    cleanup_started: false,
                    mutation_sent_at: None,
                    bound_migrated: true,
                    favorite_migrated: true,
                    selected_migrated: true,
                    sites: vec!["new.example.com".into()],
                });
            })
            .unwrap();
        if removed {
            h.st.lock().unwrap().configs.remove(OLD);
        }
        h.prepare(None);
        let _ = Harness::service(&h.root, &h.client, false).await;
        h.assert_login().await;
        h.assert_usable();
        assert_eq!(h.st.lock().unwrap().configs.len(), 1);
        assert!(!h.st.lock().unwrap().calls.contains(&"Remove.old".into()));
        assert!(h.store.load().unwrap().sites_swap.is_none());
    }
}

#[tokio::test]
async fn import_disk_failure_keeps_sites_journal_until_cleanup_or_metadata_completion() {
    for point in ["Import", "Rename"] {
        let h = Harness::new(false, false).await;
        let path = h.root.path().join("test.ovpn");
        std::fs::write(&path, TEXT).unwrap();
        h.prepare(Some((point, Fault::Disk)));
        assert!(h
            .service
            .import_profile_with_sites(
                "Imported",
                path.to_str().unwrap(),
                vec!["new.example.net".into()]
            )
            .await
            .is_err());
        h.st.lock().unwrap().restore_disk();
        let recovered = Harness::service(&h.root, &h.client, false).await;
        recovered.refresh_live().await.unwrap();
        let c = h.store.load().unwrap();
        assert!(c.sites_import.is_none(), "{point}");
        {
            let s = h.st.lock().unwrap();
            if point == "Import" {
                assert_eq!(s.configs.len(), 1);
            } else {
                let (path, _) = s
                    .configs
                    .iter()
                    .find(|(_, c)| c.p.name == "Imported")
                    .unwrap();
                assert_eq!(c.vpn_sites[path].domains, ["new.example.net"]);
                assert_eq!(s.calls.iter().filter(|c| *c == "Rename").count(), 1);
            }
        }
        h.assert_login().await;
        h.assert_usable();
    }
}

#[tokio::test]
async fn concurrent_saves_send_one_import_and_preserve_unmatched_credential_binding() {
    let h = Harness::new(false, false).await;
    h.store
        .update(|c| {
            c.profiles.get_mut("Office <test>").unwrap().bound_config = Some(BoundConfig {
                path: "/another/profile".into(),
                import_timestamp: 999,
            })
        })
        .unwrap();
    let (one, two) = tokio::join!(h.save(), h.save());
    assert_ne!(one.is_ok(), two.is_ok());
    assert_eq!(
        h.st.lock()
            .unwrap()
            .calls
            .iter()
            .filter(|c| *c == "Import")
            .count(),
        1
    );
    let c = h.store.load().unwrap();
    let bound = c.profiles["Office <test>"].bound_config.as_ref().unwrap();
    assert_eq!(bound.path, "/another/profile");
    assert_eq!(bound.import_timestamp, 999);
    h.assert_login().await;
}

#[tokio::test]
async fn duplicate_names_never_orphan_a_session_or_allow_a_second_connection() {
    let h = Harness::new(true, false).await;
    let duplicate = "/net/openvpn/v3/configuration/duplicate";
    h.st.lock().unwrap().configs.insert(
        duplicate.into(),
        Cfg {
            p: props("Office <test>", 999),
            text: TEXT.into(),
        },
    );
    h.server
        .object_server()
        .at(duplicate, ConfigObject(h.st.clone(), duplicate.into()))
        .await
        .unwrap();
    h.service.refresh_live().await.unwrap();
    h.prepare(None);
    assert_eq!(
        h.save().await.unwrap_err().code,
        ErrorCode::SitesAmbiguousName
    );
    assert!(!h.st.lock().unwrap().calls.contains(&"Import".into()));
    // Phiên ngoài app có path đã mất: tên trùng phải giữ trạng thái chưa ánh xạ.
    h.st.lock().unwrap().session_config = "/net/openvpn/v3/configuration/gone".into();
    h.service.refresh_live().await.unwrap();
    assert!(h.service.get_snapshot().await.unwrap().sessions[0]
        .config_path
        .is_none());
    assert_eq!(
        h.service.connect_profile(OLD).await.unwrap_err().code,
        ErrorCode::SitesAmbiguousName
    );
    assert_eq!(
        h.service.connect_profile(duplicate).await.unwrap_err().code,
        ErrorCode::SitesAmbiguousName
    );
    assert!(!h.st.lock().unwrap().calls.contains(&"NewTunnel".into()));
    h.assert_login().await;
    h.assert_usable();
}

#[tokio::test]
async fn reconnect_reservation_blocks_save_connect_and_double_click() {
    let h = Harness::new(true, false).await;
    h.prepare(Some(("Disconnect", Fault::TimeoutAfter)));
    let reconnect = h.service.reconnect_profile(OLD);
    let clicks = async {
        loop {
            if h.st.lock().unwrap().calls.contains(&"Disconnect".into()) {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(
            h.service.reconnect_profile(OLD).await.unwrap_err().code,
            ErrorCode::SitesBusy
        );
        assert_eq!(
            h.service.connect_profile(OLD).await.unwrap_err().code,
            ErrorCode::SitesBusy
        );
        assert_eq!(h.save().await.unwrap_err().code, ErrorCode::SitesBusy);
    };
    let (result, _) = tokio::join!(reconnect, clicks);
    assert_eq!(result.unwrap_err().code, ErrorCode::Unknown);
    let s = h.st.lock().unwrap();
    assert_eq!(s.calls.iter().filter(|c| *c == "Disconnect").count(), 1);
    assert!(!s
        .calls
        .iter()
        .any(|c| ["Import", "NewTunnel"].contains(&c.as_str())));
}

#[tokio::test]
async fn remove_timeout_before_apply_and_cleanup_timeout_never_replay() {
    let mut tasks = tokio::task::JoinSet::new();
    for point in ["Remove.old", "Remove.new"] {
        tasks.spawn(async move {
            let h = Harness::new(false, false).await;
            if point == "Remove.new" {
                // Lỗi chắc chắn ở verify dẫn tới cleanup; timeout chỉ áp lên cleanup.
                // Chuẩn bị journal của crash sau Import, trước verify.
                let new = "/net/openvpn/v3/configuration/replacement";
                let temp = format!("ovpn3-gui-sites-{}", uuid::Uuid::new_v4());
                let p = props(&temp, 200);
                h.st.lock().unwrap().configs.insert(
                    new.into(),
                    Cfg {
                        p: p.clone(),
                        text: TEXT.into(),
                    },
                );
                h.server
                    .object_server()
                    .at(new, ConfigObject(h.st.clone(), new.into()))
                    .await
                    .unwrap();
                h.store
                    .update(|c| {
                        c.sites_swap = Some(SitesSwap {
                            old: ovpn3_core::model::ProfileKey {
                                owner_uid: p.owner,
                                path: OLD.into(),
                                import_timestamp: 100,
                            },
                            name: "Office <test>".into(),
                            temporary_name: temp,
                            new: Some(ovpn3_core::model::ProfileKey {
                                owner_uid: p.owner,
                                path: new.into(),
                                import_timestamp: 200,
                            }),
                            ready: false,
                            migrated: false,
                            removal_started: false,
                            cleanup_started: false,
                            mutation_sent_at: None,
                            bound_migrated: true,
                            favorite_migrated: true,
                            selected_migrated: true,
                            sites: vec![],
                        })
                    })
                    .unwrap();
                h.prepare(Some((point, Fault::TimeoutAfter)));
                let _ = Harness::service(&h.root, &h.client, false).await;
            } else {
                h.prepare(Some((point, Fault::TimeoutBefore)));
                assert_eq!(h.save().await.unwrap_err().code, ErrorCode::Unknown);
                assert_eq!(h.st.lock().unwrap().configs.len(), 2);
                assert!(
                    h.store
                        .load()
                        .unwrap()
                        .sites_swap
                        .as_ref()
                        .unwrap()
                        .removal_started
                );
                h.service.connect_profile(OLD).await.unwrap();
            }
            let _ = Harness::service(&h.root, &h.client, false).await;
            assert_eq!(
                h.st.lock()
                    .unwrap()
                    .calls
                    .iter()
                    .filter(|c| *c == point)
                    .count(),
                1
            );
            h.assert_login().await;
            h.assert_usable();
        });
    }
    while let Some(r) = tasks.join_next().await {
        r.unwrap();
    }
}

// Journal được dựng tại đúng điểm crash; đồng hồ tiêm dùng chung qua các lần mở app.
async fn interrupted_swap(h: &Harness, removal: bool, cleanup: bool, has_new: bool) -> String {
    let new = "/net/openvpn/v3/configuration/replacement";
    let temp = format!("ovpn3-gui-sites-{}", uuid::Uuid::new_v4());
    if has_new {
        h.st.lock().unwrap().configs.insert(
            new.into(),
            Cfg {
                p: props(if removal { "Office <test>" } else { &temp }, 200),
                text: TEXT.replace("old.example.com", "new.example.com"),
            },
        );
        h.server
            .object_server()
            .at(new, ConfigObject(h.st.clone(), new.into()))
            .await
            .unwrap();
    }
    h.store
        .update(|c| {
            let old = ovpn3_core::model::ProfileKey {
                owner_uid: rustix::process::getuid().as_raw(),
                path: OLD.into(),
                import_timestamp: 100,
            };
            let new_key = has_new.then(|| ovpn3_core::model::ProfileKey {
                path: new.into(),
                import_timestamp: 200,
                ..old.clone()
            });
            if removal {
                c.settings.favorites = vec![new.into()];
                c.last_selected_profile = new.into();
                c.profiles.get_mut("Office <test>").unwrap().bound_config = Some(BoundConfig {
                    path: new.into(),
                    import_timestamp: 200,
                });
                c.vpn_sites.insert(
                    new.into(),
                    SitesProfile {
                        name: "Office <test>".into(),
                        import_timestamp: 200,
                        domains: vec!["new.example.com".into()],
                    },
                );
            }
            c.sites_swap = Some(SitesSwap {
                old,
                name: "Office <test>".into(),
                temporary_name: temp,
                new: new_key,
                ready: removal,
                removal_started: removal,
                cleanup_started: cleanup,
                mutation_sent_at: Some(1000),
                migrated: removal,
                bound_migrated: true,
                favorite_migrated: true,
                selected_migrated: true,
                sites: vec!["new.example.com".into()],
            });
        })
        .unwrap();
    h.prepare(None);
    new.into()
}

#[tokio::test]
async fn settled_swap_import_without_object_clears_journal_at_60_seconds() {
    for restart in [false, true] {
        let h = Harness::new(false, false).await;
        interrupted_swap(&h, false, false, false).await;
        h.now.store(1059, Ordering::SeqCst);
        h.service.refresh_live().await.unwrap();
        assert!(h.store.load().unwrap().sites_swap.is_some());
        h.now.store(1060, Ordering::SeqCst);
        if restart {
            let _ = Harness::service_at(&h.root, &h.client, false, h.now.clone()).await;
        } else {
            h.service.refresh_live().await.unwrap();
        }
        assert!(h.store.load().unwrap().sites_swap.is_none());
        assert!(!h
            .st
            .lock()
            .unwrap()
            .calls
            .iter()
            .any(|c| c == "Import" || c.starts_with("Remove")));
        h.assert_login().await;
        h.assert_usable();
    }
}

#[tokio::test]
async fn settled_import_without_object_clears_journal_at_60_seconds() {
    for restart in [false, true] {
        let h = Harness::new(false, false).await;
        h.store
            .update(|c| {
                c.sites_import = Some(SitesImport {
                    owner_uid: rustix::process::getuid().as_raw(),
                    name: "Imported".into(),
                    temporary_name: format!("ovpn3-gui-import-sites-{}", uuid::Uuid::new_v4()),
                    new: None,
                    cleanup_started: false,
                    mutation_sent_at: Some(1000),
                    sites: vec!["new.example.net".into()],
                })
            })
            .unwrap();
        h.now.store(1059, Ordering::SeqCst);
        h.service.refresh_live().await.unwrap();
        assert!(h.store.load().unwrap().sites_import.is_some());
        h.now.store(1060, Ordering::SeqCst);
        if restart {
            let _ = Harness::service_at(&h.root, &h.client, false, h.now.clone()).await;
        } else {
            h.service.refresh_live().await.unwrap();
        }
        assert!(h.store.load().unwrap().sites_import.is_none());
        assert!(!h
            .st
            .lock()
            .unwrap()
            .calls
            .iter()
            .any(|c| c == "Import" || c.starts_with("Remove")));
    }
}

#[tokio::test]
async fn settled_old_remove_keeps_original_and_rolls_back_metadata_before_cleanup() {
    for restart in [false, true] {
        let h = Harness::new(false, false).await;
        let new = interrupted_swap(&h, true, false, true).await;
        h.now.store(1059, Ordering::SeqCst);
        h.service.refresh_live().await.unwrap();
        assert!(h.store.load().unwrap().sites_swap.is_some());
        assert_eq!(h.store.load().unwrap().last_selected_profile, new);
        assert!(!h.st.lock().unwrap().calls.contains(&"Remove.new".into()));
        h.now.store(1060, Ordering::SeqCst);
        if restart {
            let _ = Harness::service_at(&h.root, &h.client, false, h.now.clone()).await;
        } else {
            h.service.refresh_live().await.unwrap();
        }
        assert!(h.store.load().unwrap().sites_swap.is_none());
        assert_eq!(h.st.lock().unwrap().configs.len(), 1);
        assert!(!h.st.lock().unwrap().calls.contains(&"Remove.old".into()));
        assert_eq!(
            h.st.lock()
                .unwrap()
                .calls
                .iter()
                .filter(|c| *c == "Remove.new")
                .count(),
            1
        );
        assert_eq!(
            h.store.load().unwrap().vpn_sites[OLD].domains,
            ["old.example.com"]
        );
        h.assert_login().await;
        h.assert_usable();
    }
}

#[tokio::test]
async fn settled_cleanup_retries_once_then_waits_another_full_period_if_unknown() {
    for variant in 0..3 {
        let h = Harness::new(false, false).await;
        let new = interrupted_swap(&h, false, true, true).await;
        if variant != 0 {
            let temp = format!("ovpn3-gui-import-sites-{}", uuid::Uuid::new_v4());
            // Rename mơ hồ có thể tới muộn trong lúc cleanup cũng còn mơ hồ.
            h.st.lock().unwrap().configs.get_mut(&new).unwrap().p.name = if variant == 2 {
                "Imported".into()
            } else {
                temp.clone()
            };
            h.store
                .update(|c| {
                    let j = c.sites_swap.take().unwrap();
                    c.sites_import = Some(SitesImport {
                        owner_uid: j.old.owner_uid,
                        name: "Imported".into(),
                        temporary_name: temp,
                        new: j.new,
                        cleanup_started: true,
                        mutation_sent_at: j.mutation_sent_at,
                        sites: j.sites,
                    });
                })
                .unwrap();
        }
        h.now.store(1059, Ordering::SeqCst);
        h.service.refresh_live().await.unwrap();
        assert!(!h.st.lock().unwrap().calls.contains(&"Remove.new".into()));
        h.prepare(Some(("Remove.new", Fault::UnknownBefore)));
        h.now.store(1060, Ordering::SeqCst);
        h.service.refresh_live().await.unwrap();
        assert_eq!(
            h.st.lock()
                .unwrap()
                .calls
                .iter()
                .filter(|c| *c == "Remove.new")
                .count(),
            1
        );
        h.now.store(1119, Ordering::SeqCst);
        h.service.refresh_live().await.unwrap();
        let _ = Harness::service_at(&h.root, &h.client, false, h.now.clone()).await;
        assert_eq!(
            h.st.lock()
                .unwrap()
                .calls
                .iter()
                .filter(|c| *c == "Remove.new")
                .count(),
            1
        );
        h.now.store(1120, Ordering::SeqCst);
        h.service.refresh_live().await.unwrap();
        let c = h.store.load().unwrap();
        assert!(c.sites_swap.is_none() && c.sites_import.is_none());
        assert_eq!(
            h.st.lock()
                .unwrap()
                .calls
                .iter()
                .filter(|c| *c == "Remove.new")
                .count(),
            2
        );
        assert_eq!(h.st.lock().unwrap().configs.len(), 1);
        h.assert_login().await;
        h.assert_usable();
    }
}

#[tokio::test]
async fn settled_guard_allows_intact_old_but_never_a_second_session_for_its_replacement() {
    for connected in [false, true] {
        let h = Harness::new(connected, false).await;
        let new = interrupted_swap(&h, true, false, true).await;
        h.service.refresh_live().await.unwrap();
        if connected {
            // Session của replacement cũng thuộc cùng profile logic, dù old vẫn có mặt.
            h.st.lock().unwrap().session_config = new.clone();
            h.service.refresh_live().await.unwrap();
            assert!(h.service.connect_profile(OLD).await.is_err());
            assert!(!h.st.lock().unwrap().calls.contains(&"NewTunnel".into()));
        } else {
            h.service.connect_profile(OLD).await.unwrap();
            assert_eq!(
                h.st.lock()
                    .unwrap()
                    .calls
                    .iter()
                    .filter(|c| *c == "NewTunnel")
                    .count(),
                1
            );
            assert!(h.service.connect_profile(OLD).await.is_err());
        }
        assert_eq!(
            h.service.connect_profile(&new).await.unwrap_err().code,
            ErrorCode::Unknown
        );
        assert!(h.store.load().unwrap().sites_swap.is_some());
    }
}

#[tokio::test]
async fn settled_missing_or_future_timestamp_starts_one_persisted_wait_in_both_journals() {
    for import in [false, true] {
        for sent_at in [None, Some(1100)] {
            let h = Harness::new(false, false).await;
            let new = interrupted_swap(&h, false, true, true).await;
            h.store
                .update(|c| {
                    let j = c.sites_swap.as_mut().unwrap();
                    j.mutation_sent_at = sent_at;
                    if import {
                        let j = c.sites_swap.take().unwrap();
                        c.sites_import = Some(SitesImport {
                            owner_uid: j.old.owner_uid,
                            name: "Imported".into(),
                            temporary_name: format!(
                                "ovpn3-gui-import-sites-{}",
                                uuid::Uuid::new_v4()
                            ),
                            new: j.new,
                            cleanup_started: true,
                            mutation_sent_at: sent_at,
                            sites: j.sites,
                        });
                    }
                })
                .unwrap();
            if import {
                h.st.lock().unwrap().configs.get_mut(&new).unwrap().p.name =
                    h.store.load().unwrap().sites_import.unwrap().temporary_name;
            }
            if sent_at.is_none() {
                // Bản cũ thật sự không có key, thay vì chỉ serialize null.
                let mut c = serde_json::to_value(h.store.load().unwrap()).unwrap();
                c[if import { "sites_import" } else { "sites_swap" }]
                    .as_object_mut()
                    .unwrap()
                    .remove("mutation_sent_at");
                std::fs::write(&h.store.path, serde_json::to_vec(&c).unwrap()).unwrap();
            }
            let recovered = Harness::service_at(&h.root, &h.client, false, h.now.clone()).await;
            let c = h.store.load().unwrap();
            assert_eq!(
                if import {
                    c.sites_import.unwrap().mutation_sent_at
                } else {
                    c.sites_swap.unwrap().mutation_sent_at
                },
                Some(1000)
            );
            assert!(!h.st.lock().unwrap().calls.contains(&"Remove.new".into()));
            h.now.store(1059, Ordering::SeqCst);
            let _ = Harness::service_at(&h.root, &h.client, false, h.now.clone()).await;
            assert!(!h.st.lock().unwrap().calls.contains(&"Remove.new".into()));
            h.now.store(1060, Ordering::SeqCst);
            recovered.refresh_live().await.unwrap();
            assert_eq!(
                h.st.lock()
                    .unwrap()
                    .calls
                    .iter()
                    .filter(|c| *c == "Remove.new")
                    .count(),
                1
            );
            let c = h.store.load().unwrap();
            assert!(c.sites_swap.is_none() && c.sites_import.is_none());
        }
    }
}

#[tokio::test]
async fn settled_old_remove_cleanup_unknown_restores_metadata_and_waits_before_retry() {
    let h = Harness::new(false, false).await;
    interrupted_swap(&h, true, false, true).await;
    h.prepare(Some(("Remove.new", Fault::UnknownBefore)));
    h.now.store(1060, Ordering::SeqCst);
    h.service.refresh_live().await.unwrap();
    let j = h.store.load().unwrap().sites_swap.unwrap();
    assert!(!j.removal_started && j.cleanup_started);
    assert_eq!(j.mutation_sent_at, Some(1060));
    h.assert_login().await;
    h.assert_usable();
    h.now.store(1119, Ordering::SeqCst);
    h.service.refresh_live().await.unwrap();
    assert_eq!(
        h.st.lock()
            .unwrap()
            .calls
            .iter()
            .filter(|c| *c == "Remove.new")
            .count(),
        1
    );
    h.now.store(1120, Ordering::SeqCst);
    let _ = Harness::service_at(&h.root, &h.client, false, h.now.clone()).await;
    assert!(h.store.load().unwrap().sites_swap.is_none());
    assert_eq!(
        h.st.lock()
            .unwrap()
            .calls
            .iter()
            .filter(|c| *c == "Remove.new")
            .count(),
        2
    );
    assert!(!h.st.lock().unwrap().calls.contains(&"Remove.old".into()));
}

#[tokio::test]
async fn settled_import_guard_blocks_unrecorded_profile_then_allows_completed_import() {
    for known_path in [false, true] {
        let h = Harness::new(false, false).await;
        let new = interrupted_swap(&h, false, false, true).await;
        let mut j = h.store.load().unwrap().sites_swap.unwrap();
        let temp = format!("ovpn3-gui-import-sites-{}", uuid::Uuid::new_v4());
        h.st.lock().unwrap().configs.get_mut(&new).unwrap().p.name = temp.clone();
        h.store.update(|c| c.sites_swap = None).unwrap();
        h.service.refresh_live().await.unwrap();
        h.store
            .update(|c| {
                c.sites_import = Some(SitesImport {
                    owner_uid: j.old.owner_uid,
                    name: "Imported".into(),
                    temporary_name: temp,
                    new: if known_path { j.new.clone() } else { None },
                    cleanup_started: false,
                    mutation_sent_at: Some(1000),
                    sites: j.sites.clone(),
                });
            })
            .unwrap();
        assert_eq!(
            h.service.connect_profile(&new).await.unwrap_err().code,
            ErrorCode::Unknown
        );
        assert!(!h.st.lock().unwrap().calls.contains(&"NewTunnel".into()));
        h.store
            .update(|c| c.sites_import.as_mut().unwrap().new = j.new.take())
            .unwrap();
        h.st.lock().unwrap().configs.get_mut(&new).unwrap().p.name = "Imported".into();
        h.service.refresh_live().await.unwrap();
        assert!(h.store.load().unwrap().sites_import.is_none());
        assert_eq!(
            h.store.load().unwrap().vpn_sites[&new].domains,
            ["new.example.com"]
        );
        assert!(!h
            .service
            .get_snapshot()
            .await
            .unwrap()
            .errors
            .iter()
            .any(|e| e.code == ErrorCode::Unknown));
        h.service.connect_profile(&new).await.unwrap();
    }
}

#[tokio::test]
async fn settled_recovery_releases_journal_without_touching_reused_old_identity() {
    let h = Harness::new(false, false).await;
    let new = interrupted_swap(&h, true, false, true).await;
    h.st.lock()
        .unwrap()
        .configs
        .get_mut(OLD)
        .unwrap()
        .p
        .import_timestamp = 999;
    h.now.store(1060, Ordering::SeqCst);
    h.service.refresh_live().await.unwrap();
    let c = h.store.load().unwrap();
    assert!(c.sites_swap.is_none());
    assert_eq!(
        c.profiles["Office <test>"]
            .bound_config
            .as_ref()
            .unwrap()
            .path,
        new
    );
    assert!(h.st.lock().unwrap().configs.contains_key(&new));
    assert_eq!(h.st.lock().unwrap().configs[OLD].p.import_timestamp, 999);
    assert!(!h
        .st
        .lock()
        .unwrap()
        .calls
        .iter()
        .any(|c| c.starts_with("Remove")));
    h.service.connect_profile(&new).await.unwrap();
    h.assert_login().await;
}

#[tokio::test]
async fn settled_no_journal_never_contacts_config_service_at_startup() {
    let h = Harness::new(false, false).await;
    h.prepare(None);
    let _ = Harness::service_at(&h.root, &h.client, false, h.now.clone()).await;
    assert!(h.st.lock().unwrap().calls.is_empty());
}

#[tokio::test]
async fn settled_late_import_object_is_ignored_after_journal_was_cleared() {
    for import in [false, true] {
        let h = Harness::new(false, false).await;
        interrupted_swap(&h, false, false, false).await;
        let j = h.store.load().unwrap().sites_swap.unwrap();
        let temp = if import {
            format!("ovpn3-gui-import-sites-{}", uuid::Uuid::new_v4())
        } else {
            j.temporary_name.clone()
        };
        if import {
            h.store
                .update(|c| {
                    c.sites_swap = None;
                    c.sites_import = Some(SitesImport {
                        owner_uid: j.old.owner_uid,
                        name: "Imported".into(),
                        temporary_name: temp.clone(),
                        new: None,
                        cleanup_started: false,
                        mutation_sent_at: Some(1000),
                        sites: j.sites,
                    });
                })
                .unwrap();
        }
        h.now.store(1060, Ordering::SeqCst);
        h.service.refresh_live().await.unwrap();
        let late = "/net/openvpn/v3/configuration/late";
        h.st.lock().unwrap().configs.insert(
            late.into(),
            Cfg {
                p: props(&temp, 200),
                text: TEXT.into(),
            },
        );
        h.server
            .object_server()
            .at(late, ConfigObject(h.st.clone(), late.into()))
            .await
            .unwrap();
        let recovered = Harness::service_at(&h.root, &h.client, false, h.now.clone()).await;
        recovered.refresh_live().await.unwrap();
        assert!(h.st.lock().unwrap().configs.contains_key(late));
        assert!(!h
            .st
            .lock()
            .unwrap()
            .calls
            .iter()
            .any(|c| c == "Import" || c.starts_with("Remove")));
        // Không còn journal chặn lần sửa sau trên bản gốc.
        h.save().await.unwrap();
        assert!(h.st.lock().unwrap().configs.contains_key(late));
    }
}

// Các object bị công cụ khác sửa phải được giữ nguyên; chỉ journal hết hạn được bỏ.
async fn obsolete_journal(case: &str) {
    const OTHER: &str = "/net/openvpn/v3/configuration/other";
    let h = Harness::new(false, false).await;
    let removal = case.starts_with("removed_") || case == "old_identity";
    let new = interrupted_swap(&h, removal, false, true).await;
    h.st.lock().unwrap().configs.insert(
        OTHER.into(),
        Cfg {
            p: props("Other", 300),
            text: TEXT.into(),
        },
    );
    h.server
        .object_server()
        .at(OTHER, ConfigObject(h.st.clone(), OTHER.into()))
        .await
        .unwrap();
    {
        let mut s = h.st.lock().unwrap();
        match case {
            "missing_old" | "missing_old_temp" | "removed_both" | "removed_name"
            | "removed_identity" => {
                s.configs.remove(OLD);
            }
            _ => {}
        }
        match case {
            "removed_both" => {
                s.configs.remove(&new);
            }
            "old_identity" => {
                s.configs.get_mut(OLD).unwrap().p.import_timestamp += 1;
            }
            "old_renamed" => {
                s.configs.get_mut(OLD).unwrap().p.name = "Original renamed elsewhere".into();
            }
            "removed_name" | "rollback_name" | "import_name" => {
                s.configs.get_mut(&new).unwrap().p.name = "Renamed elsewhere".into();
            }
            "removed_identity" | "rollback_identity" | "import_identity" => {
                s.configs.get_mut(&new).unwrap().p.import_timestamp += 1;
            }
            _ => {}
        }
    }
    h.store
        .update(|c| {
            let j = c.sites_swap.as_mut().unwrap();
            if case == "missing_old" {
                j.ready = true;
                h.st.lock().unwrap().configs.get_mut(&new).unwrap().p.name = j.name.clone();
            }
            if case == "wrong_owner" {
                j.old.owner_uid += 1;
            }
            if case == "bad_name" {
                j.temporary_name = "untrusted".into();
            }
            if case.starts_with("import_") {
                let j = c.sites_swap.take().unwrap();
                c.sites_import = Some(SitesImport {
                    owner_uid: j.old.owner_uid + u32::from(case == "import_owner"),
                    name: j.name,
                    temporary_name: if case == "import_bad_name" {
                        "untrusted".into()
                    } else {
                        format!("ovpn3-gui-import-sites-{}", uuid::Uuid::new_v4())
                    },
                    new: j.new,
                    cleanup_started: false,
                    mutation_sent_at: Some(1000),
                    sites: j.sites,
                });
            }
        })
        .unwrap();
    h.prepare(None);
    let before = h.st.lock().unwrap().configs.clone();
    h.now.store(1059, Ordering::SeqCst);
    assert_eq!(
        h.service
            .save_profile_sites(OTHER, vec![])
            .await
            .unwrap_err()
            .code,
        ErrorCode::Unknown,
        "{case}: phải chờ"
    );
    let c = h.store.load().unwrap();
    assert!(c.sites_swap.is_some() || c.sites_import.is_some(), "{case}");
    h.now.store(1060, Ordering::SeqCst);
    h.service.refresh_live().await.unwrap();
    let c = h.store.load().unwrap();
    assert!(
        c.sites_swap.is_none() && c.sites_import.is_none(),
        "{case}: journal mắc kẹt"
    );
    assert_eq!(
        h.service.save_profile_sites(OTHER, vec![]).await.unwrap(),
        OTHER,
        "{case}"
    );
    {
        let s = h.st.lock().unwrap();
        assert!(
            !s.calls
                .iter()
                .any(|c| c == "Import" || c.starts_with("Remove") || c == "Rename"),
            "{case}: {:?}",
            s.calls
        );
        assert_eq!(s.configs.len(), before.len());
        for (path, cfg) in &before {
            assert_eq!(s.configs[path].p, cfg.p, "{case}");
            assert_eq!(s.configs[path].text, cfg.text, "{case}");
        }
    }
    if !case.starts_with("import_") {
        let target = if case == "old_identity"
            || case == "wrong_owner"
            || case.starts_with("missing_old")
            || case == "removed_name"
        {
            Some(new.as_str())
        } else if case == "removed_both" || case == "removed_identity" {
            None
        } else {
            Some(OLD)
        };
        if let Some(target) = target {
            let bound = c.profiles["Office <test>"].bound_config.as_ref().unwrap();
            assert_eq!(bound.path, target, "{case}");
            assert_eq!(
                bound.import_timestamp, before[target].p.import_timestamp,
                "{case}"
            );
            assert_eq!(c.settings.favorites, [target], "{case}");
            assert_eq!(c.last_selected_profile, target, "{case}");
            assert_eq!(
                c.vpn_sites[target].domains,
                [if target == OLD {
                    "old.example.com"
                } else {
                    "new.example.com"
                }],
                "{case}"
            );
        }
    } else if case == "import_name" || case == "import_bad_name" || case == "import_owner" {
        assert_eq!(c.vpn_sites[&new].domains, ["new.example.com"], "{case}");
    }
    h.assert_login().await;
    // Sau khi đã chứng minh recovery không mutation, thử một Save có thay đổi thật.
    let saved = h
        .service
        .save_profile_sites(OTHER, vec!["later.example.net".into()])
        .await
        .unwrap();
    assert_ne!(saved, OTHER, "{case}");
    assert_eq!(
        h.store.load().unwrap().vpn_sites[&saved].domains,
        ["later.example.net"]
    );
    assert_eq!(
        h.st.lock()
            .unwrap()
            .calls
            .iter()
            .filter(|c| *c == "Import")
            .count(),
        1
    );
    h.assert_login().await;
}

#[tokio::test]
async fn obsolete_missing_old_finishes_ready_original_name() {
    obsolete_journal("missing_old").await;
}
#[tokio::test]
async fn obsolete_missing_old_keeps_temporary_copy() {
    obsolete_journal("missing_old_temp").await;
}
#[tokio::test]
async fn obsolete_removed_both_missing() {
    obsolete_journal("removed_both").await;
}
#[tokio::test]
async fn obsolete_removed_new_renamed() {
    obsolete_journal("removed_name").await;
}
#[tokio::test]
async fn obsolete_removed_new_identity_changed() {
    obsolete_journal("removed_identity").await;
}
#[tokio::test]
async fn obsolete_old_identity_changed() {
    obsolete_journal("old_identity").await;
}
#[tokio::test]
async fn obsolete_rollback_new_renamed() {
    obsolete_journal("rollback_name").await;
}
#[tokio::test]
async fn obsolete_rollback_new_identity_changed() {
    obsolete_journal("rollback_identity").await;
}
#[tokio::test]
async fn obsolete_swap_wrong_owner() {
    obsolete_journal("wrong_owner").await;
}
#[tokio::test]
async fn obsolete_swap_malformed_name() {
    obsolete_journal("bad_name").await;
}
#[tokio::test]
async fn obsolete_import_renamed() {
    obsolete_journal("import_name").await;
}
#[tokio::test]
async fn obsolete_import_identity_changed() {
    obsolete_journal("import_identity").await;
}
#[tokio::test]
async fn obsolete_import_wrong_owner() {
    obsolete_journal("import_owner").await;
}
#[tokio::test]
async fn obsolete_import_malformed_name() {
    obsolete_journal("import_bad_name").await;
}

#[tokio::test]
async fn obsolete_read_errors_keep_swap_and_import_journals_even_after_settle() {
    for import in [false, true] {
        for fault in [Fault::Denied, Fault::UnknownBefore] {
            let h = Harness::new(false, false).await;
            let new = interrupted_swap(&h, false, false, true).await;
            h.st.lock().unwrap().configs.get_mut(&new).unwrap().p.name = "Changed".into();
            if import {
                h.store
                    .update(|c| {
                        let j = c.sites_swap.take().unwrap();
                        c.sites_import = Some(SitesImport {
                            owner_uid: j.old.owner_uid,
                            name: j.name,
                            temporary_name: format!(
                                "ovpn3-gui-import-sites-{}",
                                uuid::Uuid::new_v4()
                            ),
                            new: j.new,
                            cleanup_started: false,
                            mutation_sent_at: Some(1000),
                            sites: j.sites,
                        });
                    })
                    .unwrap();
            }
            h.now.store(1060, Ordering::SeqCst);
            h.prepare(Some(("Props.new.1", fault)));
            let error = h.save().await.unwrap_err();
            assert_eq!(
                error.code,
                if fault == Fault::Denied {
                    ErrorCode::Denied
                } else {
                    ErrorCode::Unknown
                }
            );
            assert!(h.st.lock().unwrap().fault.is_none());
            let c = h.store.load().unwrap();
            assert!(c.sites_swap.is_some() || c.sites_import.is_some());
            // Lần đọc thành công kế tiếp được phép giải phóng; không mutation trên object lạ.
            h.service.refresh_live().await.unwrap();
            let c = h.store.load().unwrap();
            assert!(c.sites_swap.is_none() && c.sites_import.is_none());
            assert!(!h
                .st
                .lock()
                .unwrap()
                .calls
                .iter()
                .any(|c| c == "Import" || c.starts_with("Remove")));
            h.assert_login().await;
        }
    }
}

#[tokio::test]
async fn obsolete_old_renamed_preserves_both_copies() {
    obsolete_journal("old_renamed").await;
}
