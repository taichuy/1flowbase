use super::super::super::{binding_actor, ActorContext, BindingAuthority, UserStatus};
use super::*;
use std::cell::Cell;

struct Authority {
    status: UserStatus,
    tenant: Option<Uuid>,
    calls: Cell<[u32; 3]>,
}
impl Authority {
    fn count(&self, index: usize) {
        let mut calls = self.calls.get();
        calls[index] += 1;
        self.calls.set(calls);
    }
}
impl BindingAuthority for Authority {
    async fn status(&self, _: Uuid) -> Result<Option<UserStatus>> {
        self.count(0);
        Ok(Some(self.status))
    }
    async fn tenant(&self, _: Uuid, _: Uuid) -> Result<Option<Uuid>> {
        self.count(1);
        Ok(self.tenant)
    }
    async fn roles(&self, user: Uuid, _: Uuid, workspace: Uuid) -> Result<ActorContext> {
        self.count(2);
        Ok(ActorContext::root(user, workspace, "root"))
    }
}
#[tokio::test]
async fn empty_scan_skips_user_workspace_and_role_reads_and_nonempty_scan_enforces_access() {
    let id = Uuid::now_v7();
    for (status, tenant, expected, calls) in [
        (
            UserStatus::Disabled,
            Some(id),
            Some("actor_disabled"),
            [1, 0, 0],
        ),
        (
            UserStatus::Active,
            None,
            Some("workspace_access_denied"),
            [1, 1, 0],
        ),
        (UserStatus::Active, Some(id), None, [1, 1, 1]),
    ] {
        let auth = Authority {
            status,
            tenant,
            calls: Cell::new([0; 3]),
        };
        assert!(
            admission_context(&[] as &[()], binding_actor(&auth, id, id))
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(auth.calls.get(), [0; 3]);
        let context = admission_context(&[()], binding_actor(&auth, id, id)).await;
        if let Some(code) = expected {
            assert_eq!(context.unwrap_err().to_string(), code);
        } else {
            assert_eq!(context.unwrap().unwrap().current_workspace_id, id);
        }
        assert_eq!(auth.calls.get(), calls);
    }
}
