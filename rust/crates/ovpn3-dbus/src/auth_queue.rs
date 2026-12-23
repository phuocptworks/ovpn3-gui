use crate::{
    client::*,
    error::{DbusError, Result},
};
use ovpn3_core::{
    auth::{AuthHandle, SecretString},
    enums::{ClientAttentionGroup, ClientAttentionType, SlotPurpose},
};
use std::future::Future;
#[derive(Debug, Clone)]
pub struct PendingSlot {
    pub attention_type: ClientAttentionType,
    pub group: ClientAttentionGroup,
    pub id: u32,
    pub name: String,
    pub description: String,
    pub hidden_input: bool,
    pub purpose: SlotPurpose,
}
/// Slot được adapter ràng buộc với nonce riêng; core AuthHandle không chứa slot ID.
#[derive(Debug, Clone)]
pub struct SlotHandle {
    pub auth: AuthHandle,
    pub attention_type: u32,
    pub group: u32,
    pub id: u32,
}
impl OpenVpnBus {
    pub async fn fetch_pending_slots(&self, path: &str) -> Result<Vec<PendingSlot>> {
        verify_path(path, SESSION_PATH)?;
        let p = self.proxy(SESSIONS, path).await?;
        let groups: Vec<(u32, u32)> = read_call(&p, "UserInputQueueGetTypeGroup", &()).await?;
        let mut slots = Vec::new();
        for (t, g) in groups {
            let ids: Vec<u32> = read_call(&p, "UserInputQueueCheck", &(t, g)).await?;
            for id in ids {
                let (rt, rg, ri, name, description, hidden_input): (
                    u32,
                    u32,
                    u32,
                    String,
                    String,
                    bool,
                ) = read_call(&p, "UserInputQueueFetch", &(t, g, id)).await?;
                if (rt, rg, ri) != (t, g, id) {
                    return Err(DbusError::InvalidInput);
                }
                let group = ClientAttentionGroup::from(g);
                // UNVERIFIED: CHALLENGE_DYNAMIC, CHALLENGE_AUTH_PENDING, OPEN_URL chưa được live capture.
                slots.push(PendingSlot {
                    attention_type: t.into(),
                    group,
                    id,
                    name,
                    description,
                    hidden_input,
                    purpose: group.purpose(),
                });
            }
        }
        Ok(slots)
    }
    pub async fn provide_slot<O, F, V>(
        &self,
        path: &str,
        handle: &SlotHandle,
        expected_owner: &str,
        current_owner_fn: O,
        secret: SecretString,
        validate_fn: V,
    ) -> Result<()>
    where
        O: FnOnce() -> F,
        F: Future<Output = Result<Option<String>>>,
        V: FnOnce(&AuthHandle) -> bool,
    {
        verify_path(path, SESSION_PATH)?;
        if handle.auth.session.path != path || handle.auth.owner_unique_name != expected_owner {
            return Err(DbusError::HandleRevoked);
        }
        zbus::names::UniqueName::try_from(expected_owner).map_err(|_| DbusError::HandleRevoked)?;
        // Gửi tới unique owner, tránh chuyển secret sang tiến trình mới giữa kiểm tra và gửi.
        let p = zbus::Proxy::new(self.connection(), expected_owner, path, SESSIONS).await?;
        if current_owner_fn().await?.as_deref() != Some(expected_owner)
            || !validate_fn(&handle.auth)
        {
            return Err(DbusError::HandleRevoked);
        }
        let body = (
            handle.attention_type,
            handle.group,
            handle.id,
            secret.expose(),
        );
        limited(PROVIDE_LIMIT, p.call("UserInputProvide", &body)).await
    }
}
