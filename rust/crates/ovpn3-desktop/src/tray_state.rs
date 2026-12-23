//! Chỉ phát lệnh trình bày khi giá trị tray thay đổi.
use std::collections::HashMap;
#[derive(Default)]
pub struct TrayState {
    icon: bool,
    text: HashMap<String, String>,
}
impl TrayState {
    pub fn icon_changed(&mut self, connected: bool) -> bool {
        if self.icon == connected {
            return false;
        }
        self.icon = connected;
        true
    }
    pub fn text_changed(&mut self, id: &str, value: &str) -> bool {
        if self.text.get(id).is_some_and(|old| old == value) {
            return false;
        }
        self.text.insert(id.into(), value.into());
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn unchanged_tray_has_no_setters_over_five_seconds() {
        let mut state = TrayState::default();
        assert!(state.icon_changed(true));
        assert!(state.text_changed("status", "1 VPN"));
        let (mut icon_updates, mut text_updates) = (0, 0);
        for _ in 0..5 {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            icon_updates += usize::from(state.icon_changed(true));
            text_updates += usize::from(state.text_changed("status", "1 VPN"));
        }
        assert_eq!((icon_updates, text_updates), (0, 0));
        assert!(state.icon_changed(false));
        assert!(state.text_changed("status", "0 VPN"));
    }
}
