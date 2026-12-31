//! Exercise the live grant intersection, not an echo-side permission emulator.
use super::*;

const MANIFEST: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../test-fixtures/conformance-echo/manifest.json"
));

fn authorized_echo(raw: &str) -> (State, PluginDataBinding, PluginDataRequest) {
    let (mut state, mut binding, read) = fixture();
    let manifest = plugin_framework::parse_plugin_manifest(raw).unwrap();
    let installation = &mut state.installation;
    installation.plugin_id = manifest.versioned_plugin_id().unwrap();
    installation.provider_code = manifest.plugin_code().unwrap().to_owned();
    installation.organization = manifest.publisher_namespace;
    installation.plugin_version = manifest.version;
    let managed = manifest.managed.unwrap();
    let contribution = managed.module.contributions[0].contribution_id.clone();
    installation.metadata_json["managed"] = json!(managed);
    installation.metadata_json["managed_service_permissions"]["storage"] =
        json!(manifest.permissions.storage);
    binding
        .publisher_namespace
        .clone_from(&installation.organization);
    binding.plugin_code.clone_from(&installation.provider_code);
    binding
        .plugin_version
        .clone_from(&installation.plugin_version);
    binding.managed_subject = Some(ManagedContributionSubject::new(
        ManagedInstallationId::new(installation.id.to_string()).unwrap(),
        ManagedWorkspaceId::new(binding.workspace_id.clone()).unwrap(),
        contribution.clone(),
    ));
    for grant in &mut state.snapshot.authorizations {
        grant.contribution_id = contribution.as_str().into();
    }
    (state, binding, read)
}

#[test]
fn reauthorization_and_permission_narrowing_have_identical_closure() {
    let renamed = MANIFEST
        .replace("conformance-echo", "renamed-echo")
        .replace("acme", "independent");
    let write = PluginDataRequest {
        operations: vec![PluginDataOperation::Delete {
            target: PluginDataTarget::OwnedCollection {
                collection_code: "connections".into(),
            },
            filters: vec![],
        }],
        idempotency_key: None,
    };
    write.validate().unwrap();
    for raw in [MANIFEST, &renamed] {
        let (mut state, binding, read) = authorized_echo(raw);
        // Keep the original read/write binding throughout: cached authority cannot win.
        let check = |state: &State, binding: &PluginDataBinding, expected: [bool; 2]| {
            for (request, allowed) in [&read, &write].into_iter().zip(expected) {
                let result =
                    validate_authority(binding, request, &state.installation, &state.snapshot);
                if allowed {
                    result.unwrap();
                } else {
                    let error = result.unwrap_err();
                    assert_eq!(error.kind, PluginDataErrorKind::PermissionDenied);
                    assert_eq!(error.code, "plugin_data_authority_denied");
                }
            }
        };
        // Isolate identity mismatches without changing the installation or its grants.
        let mut foreign = binding.clone();
        foreign.publisher_namespace = "other".into();
        check(&state, &foreign, [false, false]);
        foreign
            .publisher_namespace
            .clone_from(&binding.publisher_namespace);
        foreign.plugin_code = "other-echo".into();
        check(&state, &foreign, [false, false]);
        check(&state, &binding, [true, true]);
        state.snapshot.authorizations[1].status = ContributionAuthorizationStatus::Revoked;
        check(&state, &binding, [false, false]);
        let mut read_grant = state.snapshot.authorizations[1].clone();
        read_grant.id = Uuid::now_v7();
        read_grant.permission = "plugin_data.owned.read".into();
        read_grant.status = ContributionAuthorizationStatus::Active;
        state.snapshot.authorizations.push(read_grant);
        let permissions = &mut state.installation.metadata_json["managed"]["module"]
            ["contributions"][0]["required_permissions"];
        *permissions = json!(["service.execute", "plugin_data.owned.read"]);
        check(&state, &binding, [true, false]);
        state.installation.desired_state = PluginDesiredState::Disabled;
        check(&state, &binding, [false, false]);
        state.installation.desired_state = PluginDesiredState::ActiveRequested;
        state.snapshot.authorizations.clear();
        check(&state, &binding, [false, false]);
    }
}
