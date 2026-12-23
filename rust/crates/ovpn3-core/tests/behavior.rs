use ovpn3_core::{
    auth::*, coordinator::*, enums::*, event_log::*, model::*, ovpn_meta::*, telemetry::*,
};
use uuid::Uuid;
fn session(n: u64) -> SessionRef {
    SessionRef {
        path: format!("/s/{n}"),
        session_created: n,
    }
}
fn config(n: u64) -> ConfigRef {
    ConfigRef {
        key: ProfileKey {
            owner_uid: 1,
            path: format!("/c/{n}"),
            import_timestamp: n,
        },
        name: "VPN".into(),
        usable: true,
        access: Access::Current,
    }
}
fn epoch() -> Epoch {
    Epoch {
        bus: 1,
        config_owner: Some(":1.1".into()),
        session_owner: Some(":1.2".into()),
    }
}
fn coordinator() -> Coordinator {
    let mut c = Coordinator::new(epoch());
    c.snapshot(
        &epoch(),
        1,
        vec![config(1), config(2)],
        vec![],
        Coverage::Complete,
    );
    c
}
#[test] // T-M1A-ENUMS-ALL
fn enums_all() {
    for n in 0..30 {
        assert_eq!(StatusMinor::from(n).code(), n);
        assert!(!matches!(StatusMinor::from(n), StatusMinor::Unknown(_)));
    }
    for n in 0..10 {
        assert_eq!(ClientAttentionGroup::from(n).code(), n);
    }
    assert_eq!(
        to_phase(StatusMajor::Connection, StatusMinor::CfgRequireUser),
        Some(Phase::Waiting)
    );
    assert_eq!(
        to_phase(StatusMajor::Process, StatusMinor::ProcKilled),
        Some(Phase::Done)
    );
}
#[test] // T-M1A-SINGLE-START
fn single_start() {
    let mut c = coordinator();
    let e = c.connect(&config(1).key).unwrap();
    c.created(&e.fence, Outcome::Ok, Some(session(1)));
    assert_eq!(c.start_round(&session(1), 0).len(), 1);
    assert!(c.start_round(&session(1), 0).is_empty());
    assert_eq!(c.start_round(&session(1), 1).len(), 1);
    assert!(c.start_round(&session(1), 0).is_empty());
}
#[test] // T-M1A-CANCEL-INFLIGHT
fn cancel_inflight() {
    let mut c = coordinator();
    let e = c.connect(&config(1).key).unwrap();
    assert!(c.cancel(&config(1).key).is_none());
    let effects = c.created(&e.fence, Outcome::Ok, Some(session(1)));
    assert_eq!(effects[0].verb, Verb::Disconnect);
    assert!(c.start_round(&session(1), 0).is_empty());
    assert!(c.cancel(&config(1).key).is_none());
}
#[test]
fn unknown_new_tunnel_can_be_dismissed_and_profile_retried() {
    let mut c = coordinator();
    let e = c.connect(&config(1).key).unwrap();
    c.created(&e.fence, Outcome::Unknown, None);
    assert!(c.connect(&config(1).key).is_none());
    assert!(c.cancel(&config(1).key).is_none());
    assert!(c.connect(&config(1).key).is_some());
}
#[test]
fn created_deduplicates_session_already_seen_by_a_snapshot() {
    let mut c = coordinator();
    let e = c.connect(&config(1).key).unwrap();
    c.snapshot(
        &epoch(),
        2,
        vec![config(1), config(2)],
        vec![Session {
            reference: session(1),
            profile: Some(config(1).key),
            phase: Phase::Waiting,
            access: Access::Current,
        }],
        Coverage::Complete,
    );
    c.created(&e.fence, Outcome::Ok, Some(session(1)));
    assert_eq!(c.view().sessions.len(), 1);
}
fn flow() -> AuthFlow {
    AuthFlow::new(session(1), ":1.2".into(), 1, true)
}
#[test] // T-M1A-HANDLE-REVOKE
fn handle_revoke() {
    let mut f = flow();
    let h = f.issue_handle(Uuid::nil(), 100);
    assert!(f.validate_handle(&h, ":1.2", 99).is_ok());
    assert!(f.validate_handle(&h, ":1.3", 0).is_err());
    assert!(f.validate_handle(&h, ":1.2", 100).is_err());
    f.advance_round();
    assert!(f.validate_handle(&h, ":1.2", 0).is_err());
    let h = f.issue_handle(Uuid::nil(), 100);
    f.cancel();
    assert!(f.validate_handle(&h, ":1.2", 0).is_err());
    let mut f = flow();
    let h = f.issue_handle(Uuid::nil(), 100);
    f.forget();
    assert!(f.validate_handle(&h, ":1.2", 0).is_err());
}
fn meta() -> SavedCredentialMeta {
    SavedCredentialMeta {
        saved: true,
        saved_suspect: false,
        auto_fill_revoked: false,
        credential_version: 1,
        bound_config: Some(BoundConfig {
            path: config(1).key.path,
            import_timestamp: 1,
        }),
    }
}
#[test] // T-M1A-SAVED-SUSPECT
fn saved_suspect() {
    let f = flow();
    let mut m = meta();
    assert!(f.can_auto_fill(SlotPurpose::VpnCredentials, &m, &config(1)));
    on_auth_failed_after_auto_submit(&mut m);
    assert!(!flow().can_auto_fill(SlotPurpose::VpnCredentials, &m, &config(1)));
    m.saved_suspect = false;
    assert!(!f.can_auto_fill(SlotPurpose::VpnCredentials, &m, &config(2)));
    m.auto_fill_revoked = true;
    assert!(!f.can_auto_fill(SlotPurpose::VpnCredentials, &m, &config(1)));
}
#[test] // T-M1A-SLOT-PURPOSE
fn slot_purpose() {
    for n in 0..12 {
        assert_eq!(
            flow().can_auto_fill(ClientAttentionGroup::from(n).purpose(), &meta(), &config(1)),
            n == 1
        );
    }
    let f = AuthFlow::new(session(1), ":1.2".into(), 1, false);
    assert!(!f.can_auto_fill(SlotPurpose::VpnCredentials, &meta(), &config(1)));
}
#[test] // T-M1A-VACANT-PER-PROFILE
fn vacant_per_profile() {
    let mut c = coordinator();
    c.snapshot(
        &epoch(),
        2,
        vec![config(1), config(2)],
        vec![Session {
            reference: session(1),
            profile: Some(config(1).key),
            phase: Phase::Waiting,
            access: Access::Denied,
        }],
        Coverage::Complete,
    );
    assert!(c.connect(&config(1).key).is_none());
    assert!(c.connect(&config(2).key).is_some());
    assert_eq!(c.view().coverage, Coverage::Complete);
}
#[test] // T-M1A-LAYOUT-COUNT
fn layout_count() {
    let mut v = ViewState::default();
    assert_eq!(v.recommended_layout(), LayoutMode::List);
    for (phase, app, count) in [
        (Phase::Connected, false, 1),
        (Phase::Reconnecting, false, 1),
        (Phase::Paused, true, 0),
        (Phase::Waiting, false, 0),
        (Phase::Connecting, true, 1),
    ] {
        v.sessions = vec![Session {
            reference: session(1),
            profile: None,
            phase,
            access: Access::Current,
        }];
        v.app_created_sessions.clear();
        if app {
            v.app_created_sessions.insert(session(1));
        }
        assert_eq!(v.layout_count(), count);
    }
    v.sessions[0].phase = Phase::Connected;
    assert_eq!(v.recommended_layout(), LayoutMode::Hero);
    v.sessions.push(Session {
        reference: session(2),
        profile: None,
        phase: Phase::Waiting,
        access: Access::Current,
    });
    v.app_created_sessions.insert(session(2));
    assert_eq!(v.layout_count(), 2);
    v.sessions.pop();
    assert_eq!(v.recommended_layout(), LayoutMode::Hero);
    v.browse_list = true;
    assert_eq!(v.recommended_layout(), LayoutMode::List);
}
#[test] // T-M1A-TELEMETRY-GAPS
fn telemetry_gaps() {
    let mut t = Telemetry::default();
    t.sample(session(1), 0.0, Some((0, 0)));
    t.sample(session(1), 0.2, Some((100, 20)));
    assert_eq!(t.samples(&session(1)).len(), 1);
    t.sample(session(1), 1.0, Some((200, 40)));
    assert_eq!(t.samples(&session(1)).back().unwrap().down, Some(200.0));
    t.sample(session(1), 2.0, Some((1, 1)));
    assert_eq!(t.samples(&session(1)).back().unwrap().down, None);
    t.sample(session(1), 3.0, None);
    t.on_wake(4.0);
    assert!(t.samples(&session(1)).iter().all(|s| s.down != Some(0.0)));
}
#[test] // T-M1A-LOG-GLOBAL-CAP
fn log_global_cap() {
    let mut l = EventLog::default();
    for n in 0..7 {
        for _ in 0..250 {
            l.append(session(n), None, SessionEventCode::Connected);
        }
    }
    assert_eq!(l.events().len(), 1000);
    assert!(
        l.events()
            .iter()
            .filter(|e| e.session == session(6))
            .count()
            <= 200
    );
    let last = l.events().back().unwrap().sequence;
    l.clear();
    l.append(session(99), None, SessionEventCode::Waiting);
    assert!(l.events()[0].sequence > last);
    assert_eq!(l.events()[0].alias, "VPN 8");
    let private = ExportDetails {
        profile: "office",
        account: "bob",
        device: "tun0",
        host: "server",
        ip: "1.2.3.4",
    };
    let text = l.export(true, Some(&private));
    for x in ["office", "bob", "tun0", "server", "1.2.3.4"] {
        assert!(!text.contains(x));
    }
    assert_eq!(
        AppNoticeCode::PlaintextLeft.message(),
        "Còn mật khẩu dạng văn bản"
    );
}
#[test] // T-M1A-OVPN-EXTERNAL-REF
fn ovpn_external_ref() {
    assert!(parse(&vec![b'a'; MAX_IMPORT_BYTES + 1]).is_err());
    assert!(parse(b"ca\0").is_err());
    assert!(parse(b"<ca>\ncertificate\n</ca>\nremote vpn.example 443 tcp\nauth-user-pass").is_ok());
    assert_eq!(
        parse(b"ca a\ncert b\nkey c\ntls-auth d").unwrap_err(),
        ImportError::ExternalFileRefs(vec![
            "ca".into(),
            "cert".into(),
            "key".into(),
            "tls-auth".into()
        ])
    );
    let mut d = ImportDraft {
        name: "x".into(),
        ..Default::default()
    };
    d.reset();
    assert_eq!(d, ImportDraft::default());
}
#[test] // T-M1A-SECRET-ZERO-LEAK
fn secret_zero_leak() {
    assert_eq!(format!("{:?}", SecretString::new("password".into())), "***");
    let form = AuthForm {
        username: "private".into(),
        secret: Some(SecretString::new("password".into())),
        remember: true,
    };
    let debug = format!("{form:?}");
    assert!(!debug.contains("password"));
    assert!(!debug.contains("private"));
    for u in [
        "http://example.com",
        "https://a:b@example.com",
        "https://example.com\n",
        "https://example.com\\x",
        "https://example.com:0",
        "https://[bad]",
    ] {
        assert!(validate_open_url(u).is_err(), "{u}");
    }
    assert!(validate_open_url("https://[::1]:443/x").is_ok());
}

#[test]
fn lifecycle_fences_and_quit() {
    let mut c = coordinator();
    let e = c.connect(&config(1).key).unwrap();
    c.created(&e.fence, Outcome::Ok, Some(session(1)));
    c.snapshot(
        &epoch(),
        2,
        vec![config(1), config(2)],
        vec![Session {
            reference: session(1),
            profile: Some(config(1).key),
            phase: Phase::Connected,
            access: Access::Current,
        }],
        Coverage::Complete,
    );
    assert!(c.cancel(&config(1).key).is_none());
    assert!(c.request_quit().is_empty());
    assert!(c.disconnect(&session(1)).is_some());
    assert!(c.disconnect(&session(1)).is_none());
    let mut old = epoch();
    old.bus = 0;
    c.ended(&old, &session(1));
    assert_eq!(c.view().sessions.len(), 1);
    let mut new = epoch();
    new.config_owner = None;
    c.rebind(new.clone());
    assert!(c.config_stale);
    assert_eq!(c.view().profiles[0].key, config(1).key);
    c.ended(&new, &session(1));
    assert!(c.view().sessions.is_empty());
}
#[test]
fn auth_groups_and_save_after_connected() {
    let mut f = flow();
    f.add_slot(1, 0);
    f.add_slot(4, 0);
    assert_eq!(f.slots().len(), 2);
    f.pending_save(true, SecretString::new("sensitive".into()));
    assert!(f.on_session_connected(&session(2)).is_none());
    assert!(f.on_session_connected(&session(1)).is_some());
    assert!(f.on_session_connected(&session(1)).is_none());
    f.pending_save(true, SecretString::new("sensitive".into()));
    f.forget();
    assert!(f.on_session_connected(&session(1)).is_none());
}
#[test]
fn unknown_creation_never_replays_and_failure_can_retry() {
    let mut c = coordinator();
    let e = c.connect(&config(1).key).unwrap();
    c.created(&e.fence, Outcome::Unknown, None);
    assert!(c.connect(&config(1).key).is_none());
    let e = c.connect(&config(2).key).unwrap();
    c.created(&e.fence, Outcome::Denied, None);
    assert!(c.connect(&config(2).key).is_some());
}
#[test]
fn parser_scans_external_references_after_metadata_limit() {
    let mut data = "#".repeat(MAX_META_SCAN_BYTES);
    data.push_str("\nkey external.pem\n");
    assert_eq!(
        parse(data.as_bytes()),
        Err(ImportError::ExternalFileRefs(vec!["key".into()]))
    );
    for directive in [
        "tls-crypt",
        "tls-crypt-v2",
        "pkcs12",
        "secret",
        "auth-user-pass",
    ] {
        assert!(matches!(
            parse(format!("{directive} file").as_bytes()),
            Err(ImportError::ExternalFileRefs(_))
        ));
    }
}

#[test]
fn exact_wire_tables() {
    let minors = [
        StatusMinor::Unset,
        StatusMinor::CfgError,
        StatusMinor::CfgOk,
        StatusMinor::CfgInlineMissing,
        StatusMinor::CfgRequireUser,
        StatusMinor::ConnInit,
        StatusMinor::ConnConnecting,
        StatusMinor::ConnConnected,
        StatusMinor::ConnDisconnecting,
        StatusMinor::ConnDisconnected,
        StatusMinor::ConnFailed,
        StatusMinor::ConnAuthFailed,
        StatusMinor::ConnReconnecting,
        StatusMinor::ConnPausing,
        StatusMinor::ConnPaused,
        StatusMinor::ConnResuming,
        StatusMinor::ConnDone,
        StatusMinor::SessNew,
        StatusMinor::SessBackendCompleted,
        StatusMinor::SessRemoved,
        StatusMinor::SessAuthUserpass,
        StatusMinor::SessAuthChallenge,
        StatusMinor::SessAuthUrl,
        StatusMinor::Pkcs11Sign,
        StatusMinor::Pkcs11Encrypt,
        StatusMinor::Pkcs11Decrypt,
        StatusMinor::Pkcs11Verify,
        StatusMinor::ProcStarted,
        StatusMinor::ProcStopped,
        StatusMinor::ProcKilled,
    ];
    let phases = [
        None,
        Some(Phase::Failed),
        Some(Phase::Ready),
        Some(Phase::Failed),
        Some(Phase::Waiting),
        Some(Phase::Connecting),
        Some(Phase::Connecting),
        Some(Phase::Connected),
        Some(Phase::Disconnecting),
        Some(Phase::Done),
        Some(Phase::Failed),
        Some(Phase::AuthFailed),
        Some(Phase::Reconnecting),
        Some(Phase::Paused),
        Some(Phase::Paused),
        Some(Phase::Resuming),
        Some(Phase::Done),
        Some(Phase::Connecting),
        Some(Phase::Done),
        Some(Phase::Done),
        Some(Phase::Waiting),
        Some(Phase::Waiting),
        Some(Phase::Waiting),
        Some(Phase::Waiting),
        Some(Phase::Waiting),
        Some(Phase::Waiting),
        Some(Phase::Waiting),
        Some(Phase::Connecting),
        Some(Phase::Done),
        Some(Phase::Done),
    ];
    for (n, minor) in minors.into_iter().enumerate() {
        assert_eq!(StatusMinor::from(n as u32), minor);
        assert_eq!(to_phase(StatusMajor::Connection, minor), phases[n]);
    }
    let groups = [
        ClientAttentionGroup::Unset,
        ClientAttentionGroup::UserPassword,
        ClientAttentionGroup::HttpProxyCreds,
        ClientAttentionGroup::PkPassphrase,
        ClientAttentionGroup::ChallengeStatic,
        ClientAttentionGroup::ChallengeDynamic,
        ClientAttentionGroup::ChallengeAuthPending,
        ClientAttentionGroup::Pkcs11Sign,
        ClientAttentionGroup::Pkcs11Decrypt,
        ClientAttentionGroup::OpenUrl,
    ];
    let purposes = [
        SlotPurpose::Unsupported,
        SlotPurpose::VpnCredentials,
        SlotPurpose::ProxyCredentials,
        SlotPurpose::PrivateKeyPassphrase,
        SlotPurpose::ChallengeStatic,
        SlotPurpose::ChallengeDynamic,
        SlotPurpose::AuthPending,
        SlotPurpose::Pkcs11,
        SlotPurpose::Pkcs11,
        SlotPurpose::WebAuth,
    ];
    for (n, g) in groups.into_iter().enumerate() {
        assert_eq!(ClientAttentionGroup::from(n as u32), g);
        assert_eq!(g.purpose(), purposes[n]);
    }
    assert_eq!(StatusMinor::from(100), StatusMinor::Unknown(100));
}
#[test]
fn telemetry_retention_and_reconnect() {
    let mut t = Telemetry::default();
    for n in 0..300 {
        t.sample(session(1), n as f64 * 0.5, Some((n * 100, n * 50)));
    }
    let samples = t.samples(&session(1));
    assert!(samples.len() <= 120);
    assert!(samples.back().unwrap().timestamp - samples.front().unwrap().timestamp <= 60.);
    t.reconnect(&session(1), 151.);
    assert_eq!(t.samples(&session(1)).back().unwrap().down, None);
    t.sample(session(2), 0., Some((10, 20)));
    assert_eq!(t.samples(&session(2)).len(), 1);
}

#[test]
fn telemetry_detects_reset_within_merged_samples() {
    let mut t = Telemetry::default();
    t.sample(session(1), 0., Some((100, 100)));
    t.sample(session(1), 0.1, Some((200, 200)));
    t.sample(session(1), 0.2, Some((150, 150)));
    assert_eq!(t.samples(&session(1)).len(), 2);
    assert_eq!(t.samples(&session(1)).back().unwrap().down, None);
}

#[test]
fn stale_metrics_and_old_session_are_ignored() {
    let mut c = coordinator();
    c.snapshot(
        &epoch(),
        2,
        vec![config(1)],
        vec![Session {
            reference: session(1),
            profile: Some(config(1).key),
            phase: Phase::Connected,
            access: Access::Current,
        }],
        Coverage::Complete,
    );
    let mut old = epoch();
    old.bus = 0;
    assert!(!c.metrics(&old, &session(1), 0., Some((0, 0))));
    assert!(!c.metrics(&epoch(), &session(2), 0., Some((0, 0))));
    assert!(c.metrics(&epoch(), &session(1), 0., Some((0, 0))));
    c.ended(&epoch(), &session(1));
    assert!(!c.metrics(&epoch(), &session(1), 1., Some((100, 100))));
}
