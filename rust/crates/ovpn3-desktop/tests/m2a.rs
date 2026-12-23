use ovpn3_core::auth::SecretString;
use ovpn3_desktop::{config_store::*, keyring::*, lifecycle::*};
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
};
#[test]
fn config_compat() {
    let t = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(Some(t.path()), false);
    store
        .update(|c| {
            c.extra.insert("auto_compat".into(), true.into());
            let p = c.profiles.entry("vpn".into()).or_default();
            p.extra.insert("allow_weak_compat".into(), false.into());
            p.password = Some("legacy".into());
            c.settings.favorites = vec!["b".into(), "a".into(), "a".into()];
        })
        .unwrap();
    let real = t.path().join("real.json");
    fs::rename(&store.path, &real).unwrap();
    symlink(&real, &store.path).unwrap();
    store.update(|_| {}).unwrap();
    assert!(fs::symlink_metadata(&store.path)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(
        fs::metadata(real).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let c = store.load().unwrap();
    assert!(!c.profiles["vpn"].remember);
    assert_eq!(c.settings.favorites, vec!["a", "b"]);
    assert_eq!(c.extra["auto_compat"], true);
    assert_eq!(c.profiles["vpn"].extra["allow_weak_compat"], false);
    assert!(store.has_plaintext_password("vpn").unwrap());
    let missing = t.path().join("missing");
    let ro = ConfigStore::new(Some(&missing), true);
    assert!(matches!(
        ro.update(|_| panic!()),
        Err(ConfigError::ReadOnly)
    ));
    assert!(!missing.exists());
}
#[test]
fn concurrent_config() {
    let t = tempfile::tempdir().unwrap();
    std::thread::scope(|scope| {
        for _ in 0..8 {
            let root = t.path();
            scope.spawn(move || {
                let store = ConfigStore::new(Some(root), false);
                for _ in 0..10 {
                    store
                        .update(|c| {
                            let n = c.extra.get("counter").and_then(|v| v.as_u64()).unwrap_or(0);
                            c.extra.insert("counter".into(), (n + 1).into());
                        })
                        .unwrap();
                }
            });
        }
    });
    assert_eq!(
        ConfigStore::new(Some(t.path()), false)
            .load()
            .unwrap()
            .extra["counter"],
        80
    );
}
#[tokio::test]
async fn keyring_multi_and_bootstrap() {
    let t = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(Some(t.path()), false);
    store
        .update(|c| {
            let p = c.profiles.entry("vpn".into()).or_default();
            p.remember = true;
            p.password = Some("legacy".into());
        })
        .unwrap();
    let mut k = Keyring::new(SecretBackend::Mock, false);
    k.mock.items.insert(
        "vpn".into(),
        vec![
            (1, SecretString::new("old".into())),
            (9, SecretString::new("new".into())),
        ],
    );
    let mut config = store.load().unwrap();
    bootstrap_saved(&mut config, &mut k).await;
    bootstrap_saved(&mut config, &mut k).await;
    assert_eq!(k.mock.presence_checks, 1);
    assert_eq!(k.mock.secret_reads, 0);
    assert!(store.has_plaintext_password("vpn").unwrap());
    match k.get_secret("vpn").await {
        KeyringRead::Found {
            secret,
            modified,
            duplicate_detected,
        } => {
            assert_eq!(secret.expose(), "new");
            assert_eq!(modified, 9);
            assert!(duplicate_detected)
        }
        _ => panic!(),
    };
    store.update(|c| *c = config).unwrap();
    k.mock.delete_limit = Some(1);
    assert_eq!(
        forget(&store, &mut k, "vpn").await.unwrap(),
        KeyringDelete::Partial {
            deleted: 1,
            remaining: 1
        }
    );
    assert_eq!(store.load().unwrap().profiles["vpn"].saved, Some(true));
    k.mock.delete_limit = None;
    assert_eq!(k.delete_secret("vpn").await, KeyringDelete::Deleted(1));
    assert!(matches!(k.get_secret("vpn").await, KeyringRead::NotFound));
    k.mock.locked = true;
    k.mock
        .items
        .insert("vpn".into(), vec![(1, SecretString::new("x".into()))]);
    assert!(matches!(k.get_secret("vpn").await, KeyringRead::Locked));
    k.mock.unavailable = true;
    assert!(matches!(
        k.get_secret("vpn").await,
        KeyringRead::Unavailable
    ));
}
#[tokio::test]
async fn quit_two_phase() {
    let t = tempfile::tempdir().unwrap();
    let _root = t.path();
    assert_eq!(
        request_quit(
            true,
            vec!["creating".into()],
            |_| false,
            |_| async { panic!() },
            || async { panic!() }
        )
        .await,
        QuitOutcome::Aborted
    );
    let mut cancelled = vec![];
    let result = request_quit(
        false,
        vec!["creating".into()],
        |_| panic!(),
        |n| {
            cancelled.push(n);
            async {}
        },
        || async { true },
    )
    .await;
    assert_eq!(cancelled, vec!["creating"]);
    assert!(matches!(
        result,
        QuitOutcome::Finished {
            inflight_ok: true,
            ..
        }
    ));
}
#[test]
fn autostart_rollback() {
    let t = tempfile::tempdir().unwrap();
    autostart(Some(t.path()), false, true).unwrap();
    let path = t.path().join("config/autostart/openvpn3-gui.desktop");
    assert!(fs::read_to_string(&path)
        .unwrap()
        .contains("Name=ovpn3-gui"));
    autostart(Some(t.path()), false, false).unwrap();
    assert!(!path.exists());
    assert!(matches!(
        autostart(Some(t.path()), true, true),
        Err(ConfigError::ReadOnly)
    ));
    fs::write(t.path().join("config/autostart/blocker"), "").unwrap();
    fs::remove_dir_all(t.path().join("config/autostart")).unwrap();
    fs::write(t.path().join("config/autostart"), "").unwrap();
    assert!(autostart(Some(t.path()), false, true).is_err());
    assert_eq!(
        close_decision(true, false, false),
        CloseDecision::MinimizeToTaskbar
    );
}
#[test]
fn single_instance() {
    use ovpn3_desktop::instance::*;
    let t = tempfile::tempdir().unwrap();
    let primary = match Instance::acquire(Some(t.path()), None, None) {
        Ok(AcquireOutcome::Primary(p)) => p,
        Err(InstanceError::Io(e)) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!("SOCKET BLOCKED: {e}");
            return;
        }
        _ => panic!(),
    };
    std::thread::scope(|scope| {
        let handle = scope.spawn(|| primary.accept_activation().unwrap());
        assert!(matches!(
            Instance::acquire(Some(t.path()), Some("token"), None).unwrap(),
            AcquireOutcome::Activated
        ));
        assert_eq!(handle.join().unwrap(), Some("token".into()));
    });
}
#[tokio::test]
async fn save_after_connected_plaintext_warn() {
    use ovpn3_core::{auth::AuthFlow, model::SessionRef};
    let t = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(Some(t.path()), false);
    store
        .update(|c| {
            let p = c.profiles.entry("vpn".into()).or_default();
            p.password = Some("legacy".into());
            p.saved_suspect = Some(true);
        })
        .unwrap();
    assert_eq!(store.plaintext_profiles().unwrap(), vec!["vpn"]);
    let session = SessionRef {
        path: "/session/1".into(),
        session_created: 1,
    };
    let mut flow = AuthFlow::new(session.clone(), ":1.1".into(), 1, true);
    flow.pending_save(true, SecretString::new("new".into()));
    let mut k = Keyring::new(SecretBackend::Mock, false);
    assert!(k.mock.items.is_empty());
    assert!(store.has_plaintext_password("vpn").unwrap());
    let pending = flow.on_session_connected(&session).unwrap();
    assert!(matches!(
        save_connected(
            &store,
            &mut k,
            "vpn",
            BoundConfig {
                path: "/config/1".into(),
                import_timestamp: 3
            },
            pending
        )
        .await
        .unwrap(),
        KeyringWrite::Saved { .. }
    ));
    let p = &store.load().unwrap().profiles["vpn"];
    assert_eq!(p.saved, Some(true));
    assert_eq!(p.saved_suspect, Some(false));
    assert_eq!(p.credential_version, Some(1));
    assert!(p.password.is_none());
    assert_eq!(p.bound_config.as_ref().unwrap().import_timestamp, 3);
    flow.pending_save(true, SecretString::new("failure".into()));
    k.mock.unavailable = true;
    assert_eq!(
        save_connected(
            &store,
            &mut k,
            "vpn",
            BoundConfig {
                path: "/config/2".into(),
                import_timestamp: 4
            },
            flow.on_session_connected(&session).unwrap()
        )
        .await
        .unwrap(),
        KeyringWrite::Unavailable
    );
    assert_eq!(
        store.load().unwrap().profiles["vpn"].credential_version,
        Some(1)
    );
    assert!(!fs::read_to_string(&store.path).unwrap().contains("failure"));
}
#[test]
fn legacy_and_symlink() {
    use ovpn3_desktop::instance::*;
    use std::{io::Read, os::unix::net::UnixListener};
    let t = tempfile::tempdir().unwrap();
    let legacy = t.path().join("legacy");
    let listener = match UnixListener::bind(&legacy) {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            eprintln!("SOCKET BLOCKED: {e}");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    std::thread::scope(|scope| {
        let handle = scope.spawn(|| {
            let (mut s, _) = listener.accept().unwrap();
            let mut b = [0; 4];
            s.read_exact(&mut b).unwrap();
            assert_eq!(&b, b"show");
        });
        assert!(matches!(
            Instance::acquire(Some(t.path()), None, Some(&legacy)).unwrap(),
            AcquireOutcome::LegacyRunning
        ));
        handle.join().unwrap();
    });
    drop(listener);
    fs::remove_file(&legacy).unwrap();
    let victim = t.path().join("victim");
    fs::write(&victim, "untouched").unwrap();
    symlink(&victim, &legacy).unwrap();
    let outcome = Instance::acquire(Some(t.path()), None, Some(&legacy)).unwrap();
    assert!(matches!(outcome, AcquireOutcome::Primary(ref inst) if inst.legacy.is_none()));
    assert_eq!(fs::read_to_string(victim).unwrap(), "untouched");
}
#[test]
fn real_home_untouched() {
    let real = std::env::var_os("M2A_REAL_HOME")
        .or_else(|| std::env::var_os("HOME"))
        .unwrap();
    let paths = [
        std::path::PathBuf::from(&real).join(".config/openvpn3-gui/config.json"),
        std::path::PathBuf::from(&real).join(".config/autostart"),
    ];
    let snapshot = || {
        paths
            .iter()
            .map(|p| {
                fs::metadata(p)
                    .ok()
                    .map(|m| (m.modified().unwrap(), m.len()))
            })
            .collect::<Vec<_>>()
    };
    let before = snapshot();
    let t = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(Some(t.path()), false);
    store.update(|_| {}).unwrap();
    autostart(Some(t.path()), false, true).unwrap();
    autostart(Some(t.path()), false, false).unwrap();
    assert_eq!(before, snapshot());
}
