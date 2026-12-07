use super::*;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

struct Store {
    row: domain::PluginInstallationRecord,
    gets: AtomicUsize,
    lists: AtomicUsize,
}
impl CatalogRead for Store {
    async fn recipients(&self, _: Uuid) -> Result<Vec<domain::NotificationRecipientOption>> {
        Ok(vec![])
    }
    async fn assignments(&self, workspace_id: Uuid) -> Result<Vec<domain::PluginAssignmentRecord>> {
        Ok(vec![domain::PluginAssignmentRecord {
            id: self.row.id,
            installation_id: self.row.id,
            workspace_id,
            assigned_by: self.row.id,
            provider_code: String::new(),
            created_at: self.row.created_at,
        }])
    }
    async fn installation(&self, id: Uuid) -> Result<Option<domain::PluginInstallationRecord>> {
        assert_eq!(id, self.row.id);
        self.gets.fetch_add(1, SeqCst);
        Ok(Some(self.row.clone()))
    }
    async fn installations(&self) -> Result<Vec<domain::PluginInstallationRecord>> {
        self.lists.fetch_add(1, SeqCst);
        Ok(vec![self.row.clone()])
    }
}
struct Available;
#[async_trait]
impl NotificationProviderPort for Available {
    async fn available(&self, _: &ActorContext, _: Uuid, _: &ContributionId) -> Result<bool> {
        Ok(true)
    }
    async fn send(
        &self,
        _: &ActorContext,
        _: Uuid,
        _: &NotificationTypeDescriptor,
        _: Value,
        _: Value,
    ) -> Result<Value> {
        unreachable!()
    }
}
#[tokio::test]
async fn keyed_catalog_matches_listing_with_at_most_one_metadata_read() {
    let id = Uuid::now_v7();
    let actor = ActorContext::root(id, id, "root");
    let mut desc = system_notification_descriptor();
    desc.type_code = "sample/notification/test".into();
    let now = time::OffsetDateTime::now_utc();
    for (state, malformed) in [
        (domain::PluginDesiredState::ActiveRequested, false),
        (domain::PluginDesiredState::Disabled, false),
        (domain::PluginDesiredState::ActiveRequested, true),
    ] {
        let row = domain::PluginInstallationRecord {
            id,
            scope_id: id,
            category: domain::ExtensionCategory::CapabilityPlugins,
            organization: String::new(),
            provider_code: String::new(),
            plugin_id: String::new(),
            plugin_version: String::new(),
            contract_version: String::new(),
            protocol: String::new(),
            display_name: String::new(),
            source_kind: String::new(),
            trust_level: String::new(),
            verification_status: domain::PluginVerificationStatus::Valid,
            desired_state: state,
            expected_checksum: None,
            signature_status: domain::ExtensionSignatureStatus::Missing,
            signature_algorithm: None,
            signing_key_id: None,
            legacy_manifest_compatibility: None,
            metadata_json: json!({"notification_types":[desc]}),
            is_system_reserved: false,
            created_by: id,
            updated_by: None,
            created_at: now,
            updated_at: now,
        };
        let mut store = Store {
            row,
            gets: 0.into(),
            lists: 0.into(),
        };
        if malformed {
            let mut invalid = desc.clone();
            invalid.type_code = String::new();
            store.row.metadata_json = json!({"notification_types":[desc,invalid]});
        }
        let service =
            NotificationService::new(store, String::new()).with_provider(Arc::new(Available));
        assert!(
            service
                .type_entry(&actor, "system", None)
                .await
                .unwrap()
                .available
        );
        for (code, installation) in [
            (desc.type_code.as_str(), None),
            (desc.type_code.as_str(), Some(Uuid::now_v7())),
        ] {
            let err = service
                .type_entry(&actor, code, installation)
                .await
                .err()
                .unwrap();
            assert!(matches!(
                err.downcast_ref::<Error>(),
                Some(Error::Conflict("type_unavailable"))
            ));
        }
        let mut outsider = actor.clone();
        outsider.is_root = false;
        let denied = service
            .type_entry(&outsider, &desc.type_code, Some(id))
            .await
            .err()
            .unwrap();
        assert!(matches!(
            denied.downcast_ref::<Error>(),
            Some(Error::PermissionDenied("workspace_access_denied"))
        ));
        assert_eq!(service.repository.gets.load(SeqCst), 0);
        let single = service.type_entry(&actor, &desc.type_code, Some(id)).await;
        assert_eq!(service.repository.gets.load(SeqCst), 1);
        assert_eq!(service.repository.lists.load(SeqCst), 0);
        let all = service.types(&actor).await;
        if malformed {
            for err in [single.err().unwrap(), all.err().unwrap()] {
                assert!(matches!(
                    err.downcast_ref::<Error>(),
                    Some(Error::Conflict("notification_type_metadata"))
                ));
            }
        } else {
            let entry = single.unwrap();
            assert_eq!(
                entry.available,
                state == domain::PluginDesiredState::ActiveRequested
            );
            assert_eq!(json!(entry), json!(all.unwrap()[1]));
        }
    }
}

#[test]
fn list_index_agrees_with_first_match_for_duplicates_missing_and_distinct_installations() {
    let id = Uuid::now_v7();
    let entries = [None, Some(id), None].map(|installation_id| NotificationTypeCatalogEntry {
        descriptor: system_notification_descriptor(),
        installation_id,
        available: true,
        unavailable_reason: None,
    });
    let index = super::super::list_type_index(&entries);
    for installation in [None, Some(id), Some(Uuid::now_v7())] {
        for code in [entries[0].descriptor.type_code.as_str(), "missing"] {
            let expected = entries
                .iter()
                .find(|e| e.installation_id == installation && e.descriptor.type_code == code);
            assert_eq!(
                index
                    .get(&(installation, code))
                    .copied()
                    .map(std::ptr::from_ref),
                expected.map(std::ptr::from_ref)
            );
        }
    }
}
