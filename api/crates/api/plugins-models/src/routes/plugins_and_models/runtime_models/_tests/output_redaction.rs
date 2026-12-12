use super::*;
use control_plane_contracts::ports::{
    AppendPrivacyMaskingLogInput, ListPrivacyMaskingLogsQuery, PrivacyMaskingLogsQueryPage,
    PrivacyMaskingRepository, PrivacyMaskingRuntimePolicyRecord, PrivacyRunPayloadMask,
    UpsertPrivacyMaskingRuntimePolicyInput,
};
use extension_contracts::PrivacyMaskingPathStep::{Each, Key};
use runtime_core::{
    general_data_model_template::CoreGeneralOperationHandler as General,
    ordered_tree_template::CoreOrderedTreeOperationHandler as Tree,
};
use serde_json::json;
use ResolvedRuntimeOperationHandler::{Core, External, Ordered};

#[test]
fn trusted_record_paths_follow_handler_not_operation_name() {
    let items = vec![Key("items".into()), Each];
    for handler in [
        Core(General::ListRecords),
        Ordered(Tree::ListRecords),
        Ordered(Tree::ListRoots),
        Ordered(Tree::ListChildren),
    ] {
        assert_eq!(handler.record_prefix().as_ref(), Some(&items));
    }
    for handler in [
        Core(General::GetRecord),
        Core(General::CreateRecord),
        Core(General::UpdateRecord),
        Ordered(Tree::GetRecord),
        Ordered(Tree::CreateRecord),
        Ordered(Tree::UpdateRecord),
    ] {
        assert_eq!(handler.record_prefix(), Some(vec![]));
    }
    for handler in [Ordered(Tree::ListDescendants), Ordered(Tree::Search)] {
        assert_eq!(
            handler.record_prefix(),
            Some(vec![Key("items".into()), Each, Key("record".into())])
        );
    }
    assert_eq!(
        Ordered(Tree::ListAncestors).record_prefix(),
        Some(vec![Each])
    );
    for handler in [
        Core(General::DeleteRecord),
        Ordered(Tree::DeleteRecord),
        Ordered(Tree::Move),
        Ordered(Tree::DeleteSubtree),
        External,
    ] {
        assert_eq!(handler.record_prefix(), None);
    }
}

struct Policies(Uuid);
#[async_trait::async_trait]
impl PrivacyMaskingRepository for Policies {
    async fn list_active_privacy_masking_policies(
        &self,
        workspace_id: Uuid,
    ) -> anyhow::Result<Vec<PrivacyMaskingRuntimePolicyRecord>> {
        anyhow::ensure!(workspace_id == self.0, "wrong workspace");
        Ok(vec![PrivacyMaskingRuntimePolicyRecord {
            workspace_id,
            installation_id: Uuid::now_v7(),
            policy_version: 1,
            updated_by: None,
            updated_at: time::OffsetDateTime::UNIX_EPOCH,
            policy: serde_json::from_value(json!({"output_bindings":[
                {"target_kind":"interface","target_id":"data_model__00000000-0000-0000-0000-000000000000__list_records","enabled":true,"fields":[{"path":[{"key":"items"},"each",{"key":"memo"}],"literals":["secret"]}]},
                {"target_kind":"table","target_id":"contacts","enabled":true,"fields":[{"path":[{"key":"email"}],"literals":["secret"]}]}
            ]}))?,
        }])
    }
    async fn upsert_privacy_masking_policy(
        &self,
        _: &UpsertPrivacyMaskingRuntimePolicyInput,
    ) -> anyhow::Result<PrivacyMaskingRuntimePolicyRecord> {
        unreachable!()
    }
    async fn delete_privacy_masking_policies_for_installation(
        &self,
        _: Uuid,
    ) -> anyhow::Result<u64> {
        unreachable!()
    }
    async fn mask_privacy_run_inputs(
        &self,
        _: Uuid,
        _: Uuid,
        _: &PrivacyRunPayloadMask<'_>,
    ) -> anyhow::Result<()> {
        unreachable!()
    }
    async fn append_privacy_masking_log(
        &self,
        _: &AppendPrivacyMaskingLogInput,
    ) -> anyhow::Result<()> {
        unreachable!()
    }
    async fn list_privacy_masking_logs(
        &self,
        _: &ListPrivacyMaskingLogsQuery,
    ) -> anyhow::Result<PrivacyMaskingLogsQueryPage> {
        unreachable!()
    }
}

#[tokio::test]
async fn owned_output_masks_both_targets_without_mutating_cache_and_fails_closed() {
    let workspace = Uuid::now_v7();
    let kernel = PrivacyMaskingKernel::new(Arc::new(Policies(workspace)), "test-secret").unwrap();
    let cached = json!({"items":[{"memo":"secret","email":"secret"}],"total":1});
    let mut operation = ResolvedRuntimeOperation {
        handler: Core(General::ListRecords),
        operation_code: "list_records".into(),
        data_action: runtime_core::runtime_acl::RuntimeDataAction::View,
        path_parameters: Default::default(),
    };
    let ok = interface::RuntimeModelOperationStatus::Ok;
    let masked = operation
        .redacted_output(
            &kernel,
            workspace,
            Uuid::nil(),
            "contacts",
            (ok, cached.clone()),
        )
        .await
        .unwrap();
    assert_eq!(
        masked.data,
        json!({"items":[{"memo":"***","email":"***"}],"total":1})
    );
    assert!(operation
        .redacted_output(
            &kernel,
            workspace,
            Uuid::nil(),
            "contacts",
            (ok, json!({"items":[{"email":3}]}))
        )
        .await
        .is_err());
    assert!(operation
        .redacted_output(
            &kernel,
            Uuid::now_v7(),
            Uuid::nil(),
            "contacts",
            (ok, cached.clone())
        )
        .await
        .is_err());
    operation.handler = External;
    let external = operation
        .redacted_output(
            &kernel,
            workspace,
            Uuid::nil(),
            "contacts",
            (ok, cached.clone()),
        )
        .await
        .unwrap();
    assert_eq!(
        external.data,
        json!({"items":[{"memo":"***","email":"secret"}],"total":1})
    );
    assert_eq!(cached["items"][0]["memo"], "secret");
}
