//! Chính sách đóng cửa sổ và thoát có giới hạn, giữ VPN đã kết nối.
use crate::config_store::{config_home, ConfigError};
use std::{future::Future, path::Path, time::Duration};
#[derive(Debug, PartialEq, Eq)]
pub enum CloseDecision {
    HideToTray,
    MinimizeToTaskbar,
    Quit,
}
pub fn close_decision(
    minimize_to_tray: bool,
    tray_available: bool,
    quitting: bool,
) -> CloseDecision {
    if quitting {
        CloseDecision::Quit
    } else if minimize_to_tray && tray_available {
        CloseDecision::HideToTray
    } else {
        CloseDecision::MinimizeToTaskbar
    }
}
#[derive(Debug, PartialEq, Eq)]
pub enum QuitOutcome {
    Aborted,
    Finished {
        quitted: bool,
        cancelled: Vec<String>,
        inflight_ok: bool,
    },
}
/// Chỉ nhận các attempt đang tạo do coordinator đã lọc; không nhận VPN đã kết nối.
pub async fn request_quit<C, CF, D, DF>(
    interactive: bool,
    pending_creating_cancels: Vec<String>,
    confirm_fn: impl FnOnce(&[String]) -> bool,
    mut cancel_fn: C,
    drain_fn: D,
) -> QuitOutcome
where
    C: FnMut(String) -> CF,
    CF: Future<Output = ()>,
    D: FnOnce() -> DF,
    DF: Future<Output = bool>,
{
    if interactive && !pending_creating_cancels.is_empty() && !confirm_fn(&pending_creating_cancels)
    {
        return QuitOutcome::Aborted;
    }
    let inflight_ok = tokio::time::timeout(Duration::from_secs(3), async {
        let cancels: Vec<_> = pending_creating_cancels
            .iter()
            .map(|name| cancel_fn(name.clone()))
            .collect();
        futures_util::future::join_all(cancels).await;
        drain_fn().await
    })
    .await
    .unwrap_or(false);
    QuitOutcome::Finished {
        quitted: true,
        cancelled: pending_creating_cancels,
        inflight_ok,
    }
}
pub fn autostart(root: Option<&Path>, readonly: bool, enabled: bool) -> Result<(), ConfigError> {
    if readonly {
        return Err(ConfigError::ReadOnly);
    }
    let path = config_home(root).join("autostart/openvpn3-gui.desktop");
    if enabled {
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path,"[Desktop Entry]\nType=Application\nName=ovpn3-gui\nExec=/usr/bin/openvpn3-gui --minimized\nIcon=openvpn3-gui\nStartupWMClass=openvpn3-gui\n")?;
    } else {
        match std::fs::remove_file(path) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
