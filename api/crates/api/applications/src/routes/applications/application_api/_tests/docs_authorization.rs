use super::*;
use control_plane::errors::ControlPlaneError;
use domain::{
    ConsoleOperationId, ConsoleOperationPolicy, ConsoleOperationRowScope, ConsolePolicyGroup,
    RoleConsoleGroupPolicy, RoleConsolePolicy,
};

fn requests(application_id: Uuid) -> [(&'static str, ApplicationDocsInput); 4] {
    let locale = ConsoleLocaleHints::from_headers(&axum::http::HeaderMap::new());
    [
        (
            "get_application_api_docs_catalog",
            ApplicationDocsInput::Catalog {
                application_id,
                query_locale: None,
                locale: locale.clone(),
            },
        ),
        (
            "get_application_api_docs_category_operations",
            ApplicationDocsInput::CategoryOperations {
                application_id,
                category_id: "native".into(),
                query: ApplicationApiDocsQuery::default(),
                locale: locale.clone(),
            },
        ),
        (
            "get_application_api_docs_category_openapi",
            ApplicationDocsInput::CategoryOpenApi {
                application_id,
                category_id: "native".into(),
                query_locale: None,
                locale: locale.clone(),
            },
        ),
        (
            "get_application_api_docs_operation_openapi",
            ApplicationDocsInput::OperationOpenApi {
                // The requested spec's ID is data, not the endpoint's authorization operation.
                application_id,
                operation_id: "get_application_api_docs_catalog".into(),
                query_locale: None,
                locale,
            },
        ),
    ]
}

#[tokio::test]
async fn a_single_docs_grant_authorizes_only_that_endpoint_for_its_rows() {
    let user = Uuid::now_v7();
    let group = ConsolePolicyGroup::settings_feature(
        access_control::SYSTEM_APPLICATIONS_SETTINGS_FEATURE_ID,
    )
    .unwrap();
    for (granted, _) in requests(Uuid::nil()) {
        let service = ApplicationService::for_tests_with_console_policies(
            Vec::new(),
            vec![RoleConsolePolicy::new(
                Uuid::now_v7(),
                vec![RoleConsoleGroupPolicy::custom(
                    group.clone(),
                    vec![ConsoleOperationPolicy::row(
                        ConsoleOperationId::try_from(granted).unwrap(),
                        ConsoleOperationRowScope::Own,
                    )],
                )],
            )],
        );
        let repo = service.repository_for_tests();
        let actor = repo.load_actor_context_for_user(user).await.unwrap();
        let mine = service.seed_application_for_actor(user, "My docs");
        let other = service.seed_foreign_application("Other docs");
        for application_id in [mine.id, other.id] {
            for (requested, input) in requests(application_id) {
                let result = input.authorized_application(repo.clone(), &actor).await;
                if requested == granted && application_id == mine.id {
                    assert_eq!(result.unwrap().id, application_id);
                } else {
                    let expected = if requested == granted {
                        ControlPlaneError::NotFound("application")
                    } else {
                        ControlPlaneError::PermissionDenied("permission_denied")
                    };
                    assert_eq!(
                        result.unwrap_err().downcast_ref::<ControlPlaneError>(),
                        Some(&expected),
                        "{granted} must not allow {requested} for {application_id}"
                    );
                }
            }
        }
    }
}
