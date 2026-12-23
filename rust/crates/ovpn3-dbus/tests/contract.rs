use ovpn3_dbus::{client::OpenVpnBus, error::DbusError};
#[test]
fn sanitized_errors() {
    let error = DbusError::from(zbus::Error::Failure("secret-value".into()));
    assert_eq!(error, DbusError::Unknown);
    assert!(!format!("{error:?} {error}").contains("secret-value"));
}
#[test]
fn parameterized_bus_api() {
    fn accepts_connection(_: fn(zbus::Connection) -> OpenVpnBus) {}
    accepts_connection(OpenVpnBus::from_connection);
}

use std::collections::BTreeMap;
#[derive(Default, Debug, PartialEq, Eq)]
struct Signature {
    input: String,
    output: String,
}
// Bộ đọc XML giới hạn cho fixture Introspect: đọc interface/member/arg/property,
// bỏ qua DTD và comment; không truy cập entity hay tài nguyên bên ngoài.
fn parse(xml: &str) -> BTreeMap<(String, String), Signature> {
    let mut result = BTreeMap::new();
    let mut interface = String::new();
    let mut member: Option<(String, String)> = None;
    fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
        let prefix = format!("{name}=\"");
        tag.split_once(&prefix)
            .and_then(|(_, tail)| tail.split_once('"').map(|(value, _)| value))
    }
    for part in xml.split('<').skip(1) {
        let tag = part.split('>').next().unwrap().trim();
        if tag.starts_with("interface ") {
            interface = attr(tag, "name").unwrap().into();
        } else if tag.starts_with("method ") || tag.starts_with("signal ") {
            let name = attr(tag, "name").unwrap().to_string();
            result.insert((interface.clone(), name.clone()), Signature::default());
            member = Some((interface.clone(), name));
            if tag.ends_with('/') {
                member = None;
            }
        } else if tag.starts_with("/method") || tag.starts_with("/signal") {
            member = None;
        } else if tag.starts_with("property ") {
            result.insert(
                (interface.clone(), attr(tag, "name").unwrap().into()),
                Signature {
                    input: String::new(),
                    output: attr(tag, "type").unwrap().into(),
                },
            );
        } else if tag.starts_with("arg ") {
            if let Some(key) = &member {
                let signature = result.get_mut(key).unwrap();
                if attr(tag, "direction") == Some("in") {
                    signature.input.push_str(attr(tag, "type").unwrap());
                } else {
                    signature.output.push_str(attr(tag, "type").unwrap());
                }
            }
        }
    }
    result
}
// T-M1B-INTROSPECT-CONTRACT. CAPTURED: cả bốn XML v27.2.
#[test]
fn t_m1b_introspect_contract() {
    let config = "net.openvpn.v3.configuration";
    let session = "net.openvpn.v3.sessions";
    let cases = [
        (
            include_str!("../fixtures/introspect/config_manager.xml"),
            config,
            vec![
                ("FetchAvailableConfigs", "", "ao"),
                ("LookupConfigName", "s", "ao"),
                ("Import", "ssbb", "o"),
                ("ConfigurationManagerEvent", "", "oqu"),
            ],
        ),
        (
            include_str!("../fixtures/introspect/config_object.xml"),
            config,
            vec![
                ("Fetch", "", "s"),
                ("Remove", "", ""),
                ("name", "", "s"),
                ("owner", "", "u"),
                ("import_timestamp", "", "t"),
                ("last_used_timestamp", "", "t"),
                ("persistent", "", "b"),
                ("readonly", "", "b"),
                ("valid", "", "b"),
            ],
        ),
        (
            include_str!("../fixtures/introspect/session_manager.xml"),
            session,
            vec![
                ("FetchAvailableSessions", "", "ao"),
                ("NewTunnel", "o", "o"),
                ("SessionManagerEvent", "", "oqu"),
            ],
        ),
        (
            include_str!("../fixtures/introspect/session_object.xml"),
            session,
            vec![
                ("Ready", "", ""),
                ("Connect", "", ""),
                ("Disconnect", "", ""),
                ("UserInputQueueGetTypeGroup", "", "a(uu)"),
                ("UserInputQueueCheck", "uu", "au"),
                ("UserInputQueueFetch", "uuu", "uuussb"),
                ("UserInputProvide", "uuus", ""),
                ("StatusChange", "", "uus"),
                ("AttentionRequired", "", "uus"),
                ("config_name", "", "s"),
                ("config_path", "", "o"),
                ("connected_to", "", "(ssu)"),
                ("device_name", "", "s"),
                ("owner", "", "u"),
                ("session_created", "", "t"),
                ("statistics", "", "a{sx}"),
                ("status", "", "(uus)"),
                ("backend_pid", "", "u"),
            ],
        ),
    ];
    for (xml, interface, members) in cases {
        let parsed = parse(xml);
        for (member, input, output) in members {
            assert_eq!(
                parsed.get(&(interface.into(), member.into())),
                Some(&Signature {
                    input: input.into(),
                    output: output.into()
                }),
                "{interface}.{member}"
            );
        }
        assert_eq!(
            parsed.get(&("org.freedesktop.DBus.Properties".into(), "Get".into())),
            Some(&Signature {
                input: "ss".into(),
                output: "v".into()
            })
        );
    }
    // Đối chứng âm: bộ kiểm tra phải phân biệt thay đổi chữ ký.
    assert_ne!(
        parse(include_str!("../fixtures/introspect/config_manager.xml")),
        parse(
            &include_str!("../fixtures/introspect/config_manager.xml")
                .replace("type=\"ao\"", "type=\"as\"")
        )
    );
}
