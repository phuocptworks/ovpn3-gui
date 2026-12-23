use ovpn3_desktop::{
    instance::{AcquireOutcome, Instance},
    startup_notice::StartupNotice,
};
use std::{
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
};

#[test]
fn legacy_activation_is_served_and_validated() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("legacy.sock");
    let instance = match Instance::acquire(Some(root.path()), None, Some(&path)).unwrap() {
        AcquireOutcome::Primary(instance) => instance,
        _ => panic!("Cần primary instance"),
    };
    let listener = instance.legacy.as_ref().unwrap();
    let mut client = UnixStream::connect(&path).unwrap();
    client.write_all(b"show").unwrap();
    Instance::accept_legacy_activation(listener).unwrap();
    let mut client = UnixStream::connect(&path).unwrap();
    client.write_all(b"nope").unwrap();
    assert!(Instance::accept_legacy_activation(listener).is_err());
}

#[test]
fn running_legacy_app_is_raised_and_reported() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("legacy.sock");
    let legacy = UnixListener::bind(&path).unwrap();
    assert!(matches!(
        Instance::acquire(Some(root.path()), None, Some(&path)).unwrap(),
        AcquireOutcome::LegacyRunning
    ));
    let mut message = String::new();
    legacy
        .accept()
        .unwrap()
        .0
        .read_to_string(&mut message)
        .unwrap();
    assert_eq!(message, "show");
    for english in [false, true] {
        let (_, body) = StartupNotice::LegacyRunning.text(english);
        assert!(body.contains("VPN") && !body.contains(['<', '&']));
    }
}
