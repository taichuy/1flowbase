use anyhow::Result;
use async_trait::async_trait;
use extension_contracts::provider_contract::{
    ProtocolContextEnvelope, CLIENT_PROTOCOL_ENVELOPE_PAYLOAD_KEY,
};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application_public_api::{
    api_keys::{ApplicationApiKeyService, CreateApplicationApiKeyCommand},
    callback_resume::{
        ApplicationPublishedCallbackAttemptRepository, ApplicationPublishedCallbackConsumer,
        ApplicationPublishedCallbackResumeService, CompletePublishedCallbackInput,
        PreparedPublishedCallbackResume, PublishedCallbackResumeSource,
        PublishedCallbackResumeTarget, ResumePublishedCallbackCommand,
    },
    compat::openai::history::completed_history,
    mapping::{
        ApplicationApiMappingConfig, ApplicationApiMappingInput, ApplicationApiMappingOutput,
    },
    native::{
        ApplicationNativeRunService, CreateNativeRunCommand, NativeExecutionModelParameters,
        NativeRunRequest,
    },
    protocol_translation::TranslationProtocol,
    publications::{ApplicationPublicationService, PublishApplicationCommand},
    run_service::ApplicationPublishedRunControlRepository,
    ApplicationPublicApiTestHarness, ApplicationPublicApiTestRepository,
};
use crate::ports::{
    FlowRepository, ProviderProtocolContextLocator, ProviderProtocolContextValue,
    ProviderTransportPayload,
};

#[derive(Clone)]
struct SettlingConsumer {
    repository: ApplicationPublicApiTestRepository,
    failure: Option<Value>,
    calls: Arc<AtomicUsize>,
}

#[async_trait]
impl ApplicationPublishedCallbackConsumer for SettlingConsumer {
    async fn complete_published_callback(
        &self,
        input: CompletePublishedCallbackInput,
    ) -> Result<domain::FlowRunRecord> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let callback = self
            .repository
            .get_published_callback_task(input.callback_task_id)
            .await?
            .unwrap();
        let result = if let Some(error) = &self.failure {
            self.repository
                .fail_waiting_callback_published_run(
                    callback.flow_run_id,
                    error.clone(),
                    OffsetDateTime::now_utc(),
                )
                .await?
        } else {
            self.repository
                .complete_waiting_callback_published_internal_run(
                    callback.flow_run_id,
                    json!({"answer":"done"}),
                    OffsetDateTime::now_utc(),
                )
                .await?
        };
        self.repository.complete_callback_task_for_test(callback.id);
        Ok(result.expect("waiting callback fixture"))
    }
}

type Service =
    ApplicationPublishedCallbackResumeService<ApplicationPublicApiTestRepository, SettlingConsumer>;
struct Fixture {
    service: Service,
    repository: ApplicationPublicApiTestRepository,
    consumer: SettlingConsumer,
    command: ResumePublishedCallbackCommand,
    flow_run_id: Uuid,
    callback_task_id: Uuid,
}

fn inference_binding() -> Value {
    json!({"provider_configuration_digest":"sha256:fixture", "provider_instance_id":Uuid::from_u128(99).to_string(),
        "node_id":"node-published-llm", "provider_code":"fixture", "protocol":"responses", "model":"fixture",
        "installation_id":Uuid::from_u128(100), "plugin_version":"fixture", "artifact_checksum":"fixture"})
}

fn transport_failure() -> Value {
    let deadline = (OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64 + 60_000;
    json!({"error_code":"provider_transport_unavailable", "failed_after_first_token":false,
    "native_inference_binding":inference_binding(),
    "provider_instance_id":Uuid::from_u128(99).to_string(),
    "ai_native_recovery":{
        "decision":"non_reproducible", "provider_final_commit":"lifecycle_only",
        "total_attempt_budget":3, "total_attempts_charged":1,
        "provider_directive":{"policy":{"type":"native_opaque","budget":{"max_inner_attempts":1,"absolute_deadline_unix_ms":deadline}},"transport_epoch":1,"initial_commit_level":"lifecycle_only"},
        "provider_inner_receipt":{"attempt":0,"transport":"ai_native_web_socket","transport_epoch":1,"socket_incarnation":1,"commit_level":"lifecycle_only","disposition":"logical_invocation_retry","reason":"transport_disconnected"}
    }})
}

fn terminal_transport_failure() -> Value {
    let mut failure = transport_failure();
    failure["failed_after_first_token"] = json!(true);
    failure["ai_native_recovery"]["decision"] = json!("semantic_terminal");
    failure["ai_native_recovery"]["provider_final_commit"] = json!("terminal");
    failure["ai_native_recovery"]["provider_inner_receipt"]["commit_level"] = json!("terminal");
    failure["ai_native_recovery"]["provider_inner_receipt"]["disposition"] =
        json!("terminal_interruption");
    failure["ai_native_recovery"]["provider_inner_receipt"]["reason"] = json!("semantic_failed");
    failure
}

async fn fixture(failure: Option<Value>) -> Fixture {
    fixture_with_configuration(failure, None).await
}

async fn fixture_with_configuration(failure: Option<Value>, tools: Option<Value>) -> Fixture {
    fixture_with_protocol_context(failure, tools, None).await
}

async fn fixture_with_protocol_context(
    failure: Option<Value>,
    tools: Option<Value>,
    protocol_context: Option<ProtocolContextEnvelope>,
) -> Fixture {
    fixture_with_outputs(failure, tools, protocol_context, false).await
}

async fn fixture_with_outputs(
    mut failure: Option<Value>,
    tools: Option<Value>,
    protocol_context: Option<ProtocolContextEnvelope>,
    multipart: bool,
) -> Fixture {
    let actor = Uuid::from_u128(0x11111111111111111111111111111111);
    let harness = ApplicationPublicApiTestHarness::new();
    let application = harness.seed_application(actor, "Native inference recovery");
    let repository = harness.repository();
    let editor_state = repository
        .get_or_create_editor_state(application.workspace_id, application.id, actor)
        .await
        .unwrap();
    let mut document = editor_state.draft.document;
    let start = document["graph"]["nodes"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|node| node["type"] == "start")
        .unwrap();
    start["config"]["model_list"] = json!(["fixture"]);
    FlowRepository::save_draft(
        &repository,
        application.workspace_id,
        application.id,
        actor,
        document,
        domain::FlowChangeKind::Logical,
        "Configure native recovery public model fixture",
    )
    .await
    .unwrap();
    let token = ApplicationApiKeyService::new(repository.clone())
        .create_api_key(CreateApplicationApiKeyCommand {
            actor_user_id: actor,
            application_id: application.id,
            name: "recovery".into(),
            expires_at: None,
        })
        .await
        .unwrap()
        .token;
    ApplicationPublicationService::new(repository.clone())
        .publish_active_version(PublishApplicationCommand {
            actor_user_id: actor,
            application_id: application.id,
            api_enabled: true,
            mapping: ApplicationApiMappingConfig {
                input: ApplicationApiMappingInput {
                    query_target: "node-start.query".into(),
                    model_target: None,
                    inputs_target: None,
                    history_target: None,
                    attachments_target: None,
                },
                output: ApplicationApiMappingOutput::default(),
                extension: None,
            },
        })
        .await
        .unwrap();
    repository.configure_runnable_published_generate_route(application.id);
    let mut request: NativeRunRequest =
        serde_json::from_value(json!({"query":"work", "model":"fixture"})).unwrap();
    request.client_protocol_envelope = protocol_context;
    let run = ApplicationNativeRunService::new(repository.clone())
        .create_native_run(CreateNativeRunCommand {
            protocol: TranslationProtocol::Native,
            bearer_token: token.clone(),
            request,
        })
        .await
        .unwrap();
    let original = json!({"model":"fixture", "input":[{"role":"user","content":"work"}]});
    let mut output = vec![
        json!({"type":"reasoning","id":"rs_1","summary":[],"encrypted_content":"opaque-reasoning"}),
        json!({"type":"compaction","encrypted_content":"opaque-compaction"}),
        json!({"type":"message","id":"msg_1","role":"assistant","content":[{"type":"output_text","text":"working"}],"phase":"commentary"}),
        json!({"type":"function_call","id":"fc_1","call_id":"call_1","name":"exec","arguments":"{}"}),
    ];
    if multipart {
        output[3] =
            json!({"type":"custom_tool_call","call_id":"call_1","name":"exec","input":"notify(1)"});
    }
    let history = completed_history(&original, None, &output)
        .unwrap()
        .unwrap();
    let flow = repository
        .get_published_flow_run(run.id)
        .await
        .unwrap()
        .unwrap();
    let sealed = NativeExecutionModelParameters::seal_published_reasoning_default(
        &flow.input_payload,
        ProviderTransportPayload::openai_responses(original.clone()).unwrap(),
    )
    .unwrap();
    let callback = repository.seed_pending_llm_tool_callback_task(run.id, json!({
        "tool_calls":[{"id":"call_1","name":"exec","arguments":{}}],
        "provider_metadata":{"native_response":{"response_id":format!("resp_{}", run.id),"binding":inference_binding(),"configuration_digest":sealed.configuration_digest().unwrap(),"history":history}}
    }));
    let mut body = original;
    body["input"].as_array_mut().unwrap().extend(output);
    body["input"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"function_call_output","call_id":"call_1","output":"done"}));
    if multipart {
        *body["input"].as_array_mut().unwrap().last_mut().unwrap() = json!({
            "type":"custom_tool_call_output","call_id":"call_1","output":"done"
        });
        body["input"].as_array_mut().unwrap().extend([
            json!({"type":"custom_tool_call_output","call_id":"call_1","output":"notify one"}),
            json!({"type":"custom_tool_call_output","call_id":"call_1","output":"notify two"}),
        ]);
    }
    if let Some(tools) = tools {
        body["tools"] = tools;
        if let Some(error) = failure.as_mut() {
            let failed_request = NativeExecutionModelParameters::seal_published_reasoning_default(
                &flow.input_payload,
                ProviderTransportPayload::openai_responses(body.clone()).unwrap(),
            )
            .unwrap();
            error["native_inference_configuration_digest"] =
                json!(failed_request.configuration_digest().unwrap());
        }
    }
    let results =
        crate::application_public_api::compat::openai::responses_index::native_tool_results(
            body["input"].as_array().unwrap()[5..].iter(),
        )
        .unwrap();
    let command = ResumePublishedCallbackCommand {
        anthropic_continuation: None,
        responses_continuation: None,
        transport_connection_scope: None,
        observation_context: None,
        reserved_attempt_id: None,
        native_transport: Some(ProviderTransportPayload::openai_responses(body).unwrap()),
        bearer_token: token,
        target: PublishedCallbackResumeTarget::FlowRun {
            flow_run_id: run.id,
            callback_task_id: callback.id,
        },
        source: PublishedCallbackResumeSource::OpenAiResponses,
        response_payload: json!({"tool_results":results}),
        response_mode: Some("blocking".into()),
    };
    let consumer = SettlingConsumer {
        repository: repository.clone(),
        failure,
        calls: Arc::new(AtomicUsize::new(0)),
    };
    let service = Service::new(repository.clone(), consumer.clone());
    service
        .resume_callback(command.clone())
        .await
        .expect("first receipt consumed once");
    Fixture {
        service,
        repository,
        consumer,
        command,
        flow_run_id: run.id,
        callback_task_id: callback.id,
    }
}

impl Fixture {
    async fn prepare(
        &self,
        command: &ResumePublishedCallbackCommand,
    ) -> Result<PreparedPublishedCallbackResume> {
        let actor = ApplicationApiKeyService::new(self.repository.clone())
            .authenticate_bearer_token(&command.bearer_token)
            .await?;
        self.service
            .prepare_callback_resume_for_actor(actor, command)
            .await
    }
    fn assert_receipt_unchanged(&self) {
        assert_eq!(self.consumer.calls.load(Ordering::SeqCst), 1);
        assert_eq!(self.repository.callback_resume_attempts().len(), 1);
    }
}

#[tokio::test]
async fn native_full_context_precommit_transport_admits_inference_only() {
    let f = fixture(Some(transport_failure())).await;
    let public_callback = f
        .repository
        .get_published_callback_task(f.callback_task_id)
        .await
        .unwrap()
        .unwrap();
    assert!(
        public_callback
            .request_payload
            .get("provider_metadata")
            .is_none(),
        "public projection stays private-state-free"
    );
    let PreparedPublishedCallbackResume::RecoverInference { grant } =
        f.prepare(&f.command).await.unwrap()
    else {
        panic!("must admit inference reconstruction")
    };
    assert_eq!(grant.callback_task_id, f.callback_task_id);
    assert_eq!(grant.failed_flow_run_id, f.flow_run_id);
    assert_eq!(grant.durable_value()["remaining_attempts"], 2);
    assert_eq!(grant.node_id, "node-published-llm");
    assert_eq!(grant.binding, inference_binding());
    assert_eq!(grant.provider_instance_id, Uuid::from_u128(99).to_string());
    assert_eq!(
        f.repository
            .get_published_flow_run(f.flow_run_id)
            .await
            .unwrap()
            .unwrap()
            .status,
        domain::FlowRunStatus::Failed
    );
    assert_eq!(
        f.repository
            .get_published_callback_task(f.callback_task_id)
            .await
            .unwrap()
            .unwrap()
            .status,
        domain::CallbackTaskStatus::Completed
    );
    f.assert_receipt_unchanged();
}

#[tokio::test]
async fn exhausted_provider_inner_budget_keeps_uncommitted_native_recovery_available() {
    let mut failure = transport_failure();
    failure["ai_native_recovery"]["provider_directive"]["policy"]["budget"]["max_inner_attempts"] =
        json!(2);
    failure["ai_native_recovery"]["provider_inner_receipt"]["attempt"] = json!(1);
    failure["ai_native_recovery"]["provider_inner_receipt"]["reason"] = json!("budget_exhausted");
    failure["ai_native_recovery"]["total_attempt_budget"] = json!(4);
    failure["ai_native_recovery"]["total_attempts_charged"] = json!(2);
    let f = fixture(Some(failure)).await;
    let PreparedPublishedCallbackResume::RecoverInference { grant } =
        f.prepare(&f.command).await.unwrap()
    else {
        panic!("an exhausted provider inner budget must allow the remaining Native budget")
    };
    assert_eq!(grant.durable_value()["remaining_attempts"], 2);
    f.assert_receipt_unchanged();
}

#[tokio::test]
async fn terminal_transport_failure_allows_new_responses_sampling_without_reconsuming_tools() {
    let f = fixture(Some(terminal_transport_failure())).await;
    assert!(matches!(
        f.prepare(&f.command).await.unwrap(),
        PreparedPublishedCallbackResume::StartNewTurnFromHistory
    ));
    f.assert_receipt_unchanged();

    let mut changed = f.command.clone();
    let mut body = changed.native_transport.take().unwrap().into_wire_body();
    body["input"][1]["encrypted_content"] = json!("changed");
    changed.native_transport = Some(ProviderTransportPayload::openai_responses(body).unwrap());
    assert_eq!(
        f.prepare(&changed).await.unwrap_err().to_string(),
        "conflict: native_recovery_history_mismatch"
    );
    f.assert_receipt_unchanged();
}

#[tokio::test]
async fn terminal_response_reissue_is_independent_of_the_old_transport_failure_reason() {
    for reason in [
        "semantic_failed",
        "transport_disconnected",
        "transport_rejected",
        "protocol_error",
        "budget_exhausted",
        "deadline_exceeded",
    ] {
        let mut failure = terminal_transport_failure();
        failure["failed_after_first_token"] = json!(false);
        failure["ai_native_recovery"]["provider_inner_receipt"]["reason"] = json!(reason);
        let f = fixture(Some(failure)).await;
        assert!(
            matches!(
                f.prepare(&f.command).await.unwrap(),
                PreparedPublishedCallbackResume::StartNewTurnFromHistory
            ),
            "a new sample must not reopen the old terminal attempt: {reason}"
        );
        f.assert_receipt_unchanged();
    }
}

#[tokio::test]
async fn terminal_response_reissue_cannot_change_accepted_tools_or_configuration() {
    let f = fixture(Some(terminal_transport_failure())).await;
    for mutation in 0..4 {
        let mut command = f.command.clone();
        let mut body = command.native_transport.take().unwrap().into_wire_body();
        match mutation {
            0 => {
                body["input"][5]["output"] = json!("changed");
                command.response_payload["tool_results"][0]["content"] = json!("changed");
            }
            1 => body["input"][1]["encrypted_content"] = json!("changed"),
            2 => body["model"] = json!("foreign"),
            3 => body["previous_response_id"] = json!("old-terminal-response"),
            _ => unreachable!(),
        }
        command.native_transport = Some(ProviderTransportPayload::openai_responses(body).unwrap());
        assert!(f.prepare(&command).await.is_err(), "mutation {mutation}");
        f.assert_receipt_unchanged();
    }
}

#[tokio::test]
async fn new_response_does_not_use_old_recovery_receipt_as_its_admission() {
    for mutation in 0..5 {
        let mut failure = terminal_transport_failure();
        match mutation {
            0 => failure["error_code"] = json!("provider_invalid_response"),
            1 => failure["ai_native_recovery"]["decision"] = json!("non_reproducible"),
            2 => failure["ai_native_recovery"]["provider_final_commit"] = json!("lifecycle_only"),
            3 => failure["ai_native_recovery"]["provider_inner_receipt"] = Value::Null,
            4 => {
                failure["ai_native_recovery"]["provider_inner_receipt"]["commit_level"] =
                    json!("lifecycle_only")
            }
            _ => unreachable!(),
        }
        let f = fixture(Some(failure)).await;
        assert!(
            matches!(
                f.prepare(&f.command).await.unwrap(),
                PreparedPublishedCallbackResume::StartNewTurnFromHistory
            ),
            "mutation {mutation}"
        );
        f.assert_receipt_unchanged();
    }
}

#[tokio::test]
async fn native_recovery_rejects_missing_changed_history_and_configuration() {
    let f = fixture(Some(transport_failure())).await;
    assert!(matches!(
        f.prepare(&f.command).await.unwrap(),
        PreparedPublishedCallbackResume::RecoverInference { .. }
    ));
    for mutation in 0..8 {
        let mut command = f.command.clone();
        if mutation == 0 {
            command.native_transport = None;
        } else {
            let mut body = command.native_transport.take().unwrap().into_wire_body();
            match mutation {
                1 => {
                    body["input"].as_array_mut().unwrap().remove(1);
                }
                2 => body["input"][1]["encrypted_content"] = json!("altered"),
                3 => body["input"][2]["encrypted_content"] = json!("altered"),
                4 => body["input"][3]["content"][0]["text"] = json!("altered"),
                5 => body["input"][4]["arguments"] = json!("altered"),
                6 => body["model"] = json!("different"),
                7 => body["previous_response_id"] = json!("resp_stale"),
                _ => unreachable!(),
            }
            command.native_transport =
                Some(ProviderTransportPayload::openai_responses(body).unwrap());
        }
        let expected = match mutation {
            0 => "native_recovery_full_context_required",
            7 => "native_tool_output_response_mismatch",
            1 => "native_recovery_history_item_count_mismatch",
            6 => "native_recovery_configuration_mismatch",
            _ => "native_recovery_history_mismatch",
        };
        let error = f.prepare(&command).await.unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("conflict: {expected}"),
            "mutation {mutation}"
        );
    }
    f.assert_receipt_unchanged();
}

#[tokio::test]
async fn private_recovery_evidence_stays_in_the_api_actor_scope() {
    let f = fixture(Some(transport_failure())).await;
    let actor = ApplicationApiKeyService::new(f.repository.clone())
        .authenticate_bearer_token(&f.command.bearer_token)
        .await
        .unwrap();
    assert!(matches!(
        f.prepare(&f.command).await.unwrap(),
        PreparedPublishedCallbackResume::RecoverInference { .. }
    ));
    for field in 0..4 {
        let mut other = actor.clone();
        let foreign = Uuid::from_u128(0x99999999999999999999999999999999);
        match field {
            0 => other.workspace_id = foreign,
            1 => other.application_id = foreign,
            2 => other.api_key_id = foreign,
            3 => other.creator_user_id = foreign,
            _ => unreachable!(),
        }
        let error = f
            .service
            .prepare_callback_resume_for_actor(other, &f.command)
            .await
            .unwrap_err();
        if field == 0 {
            assert_eq!(
                error.to_string(),
                "conflict: native_recovery_history_missing"
            );
        } else {
            assert!(matches!(
                error.downcast_ref::<crate::errors::ControlPlaneError>(),
                Some(crate::errors::ControlPlaneError::PermissionDenied(
                    "application_public_callback_resume"
                ))
            ));
        }
    }
    assert_eq!(f.repository.flow_run_count(), 1);
    f.assert_receipt_unchanged();
}

#[tokio::test]
async fn new_responses_request_does_not_replay_semantic_untrusted_expired_or_exhausted_attempts() {
    for mutation in 0..7 {
        let mut failure = transport_failure();
        match mutation {
            0 => failure["failed_after_first_token"] = json!(true),
            1 => {
                failure["ai_native_recovery"]["provider_final_commit"] =
                    json!("semantic_committed");
            }
            2 => {
                failure["ai_native_recovery"]["provider_inner_receipt"]["commit_level"] =
                    json!("semantic_committed");
            }
            3 => failure["ai_native_recovery"]["provider_inner_receipt"] = Value::Null,
            4 => {
                failure["ai_native_recovery"]["provider_directive"]["policy"]["budget"]
                    ["absolute_deadline_unix_ms"] = json!(1)
            }
            5 => failure["ai_native_recovery"]["total_attempts_charged"] = json!(3),
            6 => {
                failure["ai_native_recovery"]["provider_inner_receipt"]["reason"] =
                    json!("protocol_error")
            }
            _ => unreachable!(),
        }
        let f = fixture(Some(failure)).await;
        assert!(
            matches!(f.prepare(&f.command).await.unwrap(),
                PreparedPublishedCallbackResume::StartNewTurnFromHistory),
            "failure mutation {mutation} must start a new lifecycle without an internal replay grant"
        );
        f.assert_receipt_unchanged();
    }
}

#[tokio::test]
async fn successful_callback_duplicate_keeps_original_run_and_consumes_once() {
    let f = fixture(None).await;
    let PreparedPublishedCallbackResume::Resume { initial_run } =
        f.prepare(&f.command).await.unwrap()
    else {
        panic!("success must replay")
    };
    assert_eq!(initial_run.id, f.flow_run_id);
    let replay = f.service.resume_callback(f.command.clone()).await.unwrap();
    assert_eq!(replay.run.id, f.flow_run_id);
    assert_eq!(
        replay.run.status,
        crate::application_public_api::native::NativeRunStatus::Succeeded
    );
    f.assert_receipt_unchanged();
}

#[tokio::test]
async fn recovery_successor_duplicates_project_same_linked_run() {
    assert_recovery_successor_context(None).await;
}

#[tokio::test]
async fn recovery_successor_rebinds_changed_protocol_context_locator() {
    assert_recovery_successor_context(Some(recovery_protocol_context("current-http"))).await;
}

#[tokio::test]
async fn recovery_successor_preserves_matching_protocol_context_locator() {
    assert_recovery_successor_context(Some(recovery_protocol_context("original-ws"))).await;
}

fn recovery_protocol_context(session: &str) -> ProtocolContextEnvelope {
    ProtocolContextEnvelope {
        source_protocol: "openai_responses".into(),
        headers: std::collections::BTreeMap::from([("session-id".into(), vec![session.into()])]),
        ..Default::default()
    }
}

async fn assert_recovery_successor_context(current_context: Option<ProtocolContextEnvelope>) {
    let original_context = recovery_protocol_context("original-ws");
    let f = fixture_with_protocol_context(
        Some(transport_failure()),
        None,
        Some(original_context.clone()),
    )
    .await;
    let PreparedPublishedCallbackResume::RecoverInference { grant } =
        f.prepare(&f.command).await.unwrap()
    else {
        panic!("recovery grant")
    };
    let mut request: NativeRunRequest =
        serde_json::from_value(json!({"query":"reconstructed"})).unwrap();
    request.client_protocol_envelope = current_context.clone();
    let frozen_input = grant.frozen_input_payload.clone();
    let expected_grant = grant.durable_value();
    request.metadata.set_inference_recovery(*grant);
    let actor = ApplicationApiKeyService::new(f.repository.clone())
        .authenticate_bearer_token(&f.command.bearer_token)
        .await
        .unwrap();
    let original_count = f.repository.flow_run_count();
    let barrier = Arc::new(tokio::sync::Barrier::new(16));
    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..16 {
        let barrier = barrier.clone();
        let repository = f.repository.clone();
        let actor = actor.clone();
        let request = request.clone();
        tasks.spawn(async move {
            barrier.wait().await;
            ApplicationNativeRunService::new(repository)
                .create_native_run_for_actor(actor, request, TranslationProtocol::Native)
                .await
        });
    }
    let mut winners = Vec::new();
    let mut losers = 0;
    while let Some(result) = tasks.join_next().await {
        match result.expect("create task must not panic") {
            Ok(run) => winners.push(run),
            Err(crate::application_public_api::native::NativeRunError::Validation(crate::application_public_api::native::NativeRunValidationError::IdempotencyConflict)) => losers += 1,
            Err(error) => panic!("unexpected admission failure: {error:?}"),
        }
    }
    assert_eq!(
        winners.len(),
        1,
        "one inference execution owner among 16 submissions"
    );
    assert_eq!(losers, 15);
    assert_eq!(f.repository.flow_run_count(), original_count + 1);
    let successor = winners.pop().unwrap();
    assert_ne!(successor.id, f.flow_run_id);
    let persisted = f
        .repository
        .get_published_flow_run(successor.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        persisted.idempotency_key,
        Some(format!("native-inference-recovery:{}", f.callback_task_id))
    );
    assert_eq!(
        persisted.input_payload["sys"]["native_inference_recovery"]["remaining_attempts"],
        expected_grant["remaining_attempts"]
    );
    assert_eq!(
        persisted.input_payload["sys"]["native_inference_recovery"]["absolute_deadline_unix_ms"],
        expected_grant["absolute_deadline_unix_ms"]
    );
    assert_eq!(
        persisted.input_payload["sys"]["native_inference_recovery"]["failed_flow_run_id"],
        json!(f.flow_run_id)
    );
    assert_eq!(
        persisted.input_payload["node-start"], frozen_input["node-start"],
        "recovery must not remap the replacement query into original workflow input"
    );
    assert_eq!(persisted.input_payload["env"], frozen_input["env"]);
    let old_locator_value = &frozen_input[CLIENT_PROTOCOL_ENVELOPE_PAYLOAD_KEY];
    let old_locator = ProviderProtocolContextLocator::parse(old_locator_value)
        .unwrap()
        .expect("the predecessor has a sealed protocol context locator");
    match current_context {
        Some(envelope) => {
            let changed = envelope != original_context;
            let staged = ProviderProtocolContextValue::from_envelope(envelope).unwrap();
            let current_locator_value =
                &persisted.input_payload[CLIENT_PROTOCOL_ENVELOPE_PAYLOAD_KEY];
            let locator = ProviderProtocolContextLocator::parse(current_locator_value)
                .unwrap()
                .expect("the successor locator must parse");
            assert!(
                staged.matches_locator(&locator),
                "current staged context must resolve"
            );
            assert_eq!(staged.matches_locator(&old_locator), !changed);
            assert_eq!(current_locator_value != old_locator_value, changed);
        }
        None => assert!(
            persisted
                .input_payload
                .get(CLIENT_PROTOCOL_ENVELOPE_PAYLOAD_KEY)
                .is_none(),
            "a successor without current context must not retain the predecessor locator"
        ),
    }
    let mut frozen_business = frozen_input.clone();
    let mut successor_business = persisted.input_payload.clone();
    for payload in [&mut frozen_business, &mut successor_business] {
        payload
            .as_object_mut()
            .unwrap()
            .remove(CLIENT_PROTOCOL_ENVELOPE_PAYLOAD_KEY);
        if let Some(sys) = payload.get_mut("sys").and_then(Value::as_object_mut) {
            for key in [
                "native_inference_recovery",
                "public_run_idempotency_fingerprint",
                "public_provider_transport",
            ] {
                sys.remove(key);
            }
            if sys.is_empty() {
                payload.as_object_mut().unwrap().remove("sys");
            }
        }
    }
    assert_eq!(
        successor_business, frozen_business,
        "all frozen business inputs remain intact"
    );
    for _ in 0..2 {
        let PreparedPublishedCallbackResume::Resume { initial_run } =
            f.prepare(&f.command).await.unwrap()
        else {
            panic!("must replay linked successor")
        };
        assert_eq!(initial_run.id, successor.id);
        assert_eq!(
            initial_run.metadata["native_inference_recovery_replay"],
            true
        );
        let replay = f.service.resume_callback(f.command.clone()).await.unwrap();
        assert_eq!(replay.run.id, successor.id);
        assert_eq!(replay.attempt.flow_run_id, f.flow_run_id);
    }
    let extended = appended_context(&f.command);
    assert!(matches!(
        f.prepare(&extended).await.unwrap(),
        PreparedPublishedCallbackResume::StartNewTurnFromHistory
    ));
    assert_eq!(f.repository.flow_run_count(), original_count + 1);
    f.assert_receipt_unchanged();
}

#[tokio::test]
async fn missing_or_changed_internal_binding_does_not_mint_a_recovery_grant() {
    for field in [
        None,
        Some("provider_configuration_digest"),
        Some("node_id"),
        Some("model"),
        Some("artifact_checksum"),
    ] {
        let mut failure = transport_failure();
        if let Some(field) = field {
            failure["native_inference_binding"][field] = json!("changed");
        } else {
            failure
                .as_object_mut()
                .unwrap()
                .remove("native_inference_binding");
        }
        let f = fixture(Some(failure)).await;
        assert!(matches!(
            f.prepare(&f.command).await.unwrap(),
            PreparedPublishedCallbackResume::StartNewTurnFromHistory
        ));
        f.assert_receipt_unchanged();
    }
}

#[tokio::test]
async fn changed_configuration_recovery_binds_failed_request_not_previous_callback() {
    let tools = json!([{"type":"function","name":"new_tool","parameters":{"type":"object","properties":{}}}]);
    let f = fixture_with_configuration(Some(transport_failure()), Some(tools)).await;
    assert!(matches!(
        f.prepare(&f.command).await.unwrap(),
        PreparedPublishedCallbackResume::RecoverInference { .. }
    ));
    for tools in [None, Some(json!([]))] {
        let mut command = f.command.clone();
        let mut body = command.native_transport.take().unwrap().into_wire_body();
        if let Some(tools) = tools {
            body["tools"] = tools;
        } else {
            body.as_object_mut().unwrap().remove("tools");
        }
        command.native_transport = Some(ProviderTransportPayload::openai_responses(body).unwrap());
        assert_eq!(
            f.prepare(&command).await.unwrap_err().to_string(),
            "conflict: native_recovery_configuration_mismatch"
        );
    }
    f.assert_receipt_unchanged();
}

#[tokio::test]
async fn malformed_failed_configuration_evidence_cannot_fall_back_to_old_callback() {
    for invalid in [
        Value::Null,
        json!({"digest":"not-a-string"}),
        json!("sha256:forged"),
    ] {
        let mut failure = transport_failure();
        failure["native_inference_configuration_digest"] = invalid;
        let f = fixture(Some(failure)).await;
        assert_eq!(
            f.prepare(&f.command).await.unwrap_err().to_string(),
            "conflict: native_recovery_configuration_mismatch"
        );
        f.assert_receipt_unchanged();
    }
}

#[tokio::test]
async fn completed_callback_configuration_refresh_keeps_receipt_identity() {
    let f = fixture_with_configuration(None, Some(json!([]))).await;
    for tools in [
        json!([]),
        json!([{"type":"function","name":"new_tool","parameters":{"type":"object","properties":{}}}]),
    ] {
        let mut command = f.command.clone();
        let mut body = command.native_transport.take().unwrap().into_wire_body();
        body["tools"] = tools;
        command.native_transport = Some(ProviderTransportPayload::openai_responses(body).unwrap());
        f.service.resume_callback(command).await.unwrap();
        f.assert_receipt_unchanged();
    }
}

fn appended_context(command: &ResumePublishedCallbackCommand) -> ResumePublishedCallbackCommand {
    let mut command = command.clone();
    let mut body = command.native_transport.take().unwrap().into_wire_body();
    body["input"].as_array_mut().unwrap().extend([
        json!({"type":"reasoning","summary":[],"encrypted_content":"new-reasoning"}),
        json!({"role":"user","content":"Queued user context"}),
        json!({"type":"future_context_boundary","opaque":{"preserved":true}}),
    ]);
    command.native_transport = Some(ProviderTransportPayload::openai_responses(body).unwrap());
    command
}

#[tokio::test]
async fn consumed_full_context_extension_starts_new_turn_without_recovery_successor() {
    for failure in [None, Some(transport_failure())] {
        let f = fixture(failure).await;
        let count = f.repository.flow_run_count();
        for (refresh, context_before_output) in [(false, false), (true, false), (false, true)] {
            let mut command = appended_context(&f.command);
            if refresh {
                let mut body = command.native_transport.take().unwrap().into_wire_body();
                body["tools"] =
                    json!([{"type":"function","name":"fresh","parameters":{"type":"object"}}]);
                body["reasoning"] = json!({"effort":"high"});
                command.native_transport =
                    Some(ProviderTransportPayload::openai_responses(body).unwrap());
            }
            if context_before_output {
                let mut body = command.native_transport.take().unwrap().into_wire_body();
                let items = body["input"].as_array_mut().unwrap();
                let context = items.remove(7);
                items.insert(5, context);
                command.native_transport =
                    Some(ProviderTransportPayload::openai_responses(body).unwrap());
            }
            let original_body = command.native_transport.clone().unwrap();
            assert!(matches!(
                f.prepare(&command).await.unwrap(),
                PreparedPublishedCallbackResume::StartNewTurnFromHistory
            ));
            assert_eq!(command.native_transport.as_ref(), Some(&original_body));
        }
        assert_eq!(f.repository.flow_run_count(), count);
        f.assert_receipt_unchanged();
    }
}

#[tokio::test]
async fn consumed_full_context_extension_cannot_bypass_receipt_or_history_identity() {
    let f = fixture(Some(transport_failure())).await;
    for mutation in 0..8 {
        let mut command = appended_context(&f.command);
        let mut body = command.native_transport.take().unwrap().into_wire_body();
        match mutation {
            0 => body["input"][1]["encrypted_content"] = json!("tampered"),
            1 => body["input"][5]["output"] = json!("tampered"),
            2 => body["input"][5]["call_id"] = json!("foreign"),
            3 => body["model"] = json!("foreign"),
            4 => command.response_payload["tool_results"][0]["content"] = json!("tampered"),
            5 => command.source = PublishedCallbackResumeSource::OpenAiChat,
            6 => body["input"]
                .as_array_mut()
                .unwrap()
                .push(json!({"type":"function_call_output","call_id":"call_1","output":"done"})),
            7 => body["input"].as_array_mut().unwrap().push(
                json!({"type":"function_call","call_id":"next","name":"exec","arguments":"{}"}),
            ),
            _ => unreachable!(),
        }
        command.native_transport = Some(ProviderTransportPayload::openai_responses(body).unwrap());
        assert!(f.prepare(&command).await.is_err(), "mutation {mutation}");
    }
    f.assert_receipt_unchanged();
}

#[tokio::test]
async fn incremental_reissue_uses_owned_predecessor_without_reconsuming_tool_results() {
    let f = fixture(Some(terminal_transport_failure())).await;
    let actor = ApplicationApiKeyService::new(f.repository.clone())
        .authenticate_bearer_token(&f.command.bearer_token)
        .await
        .unwrap();
    let callback = f
        .repository
        .find_native_responses_callbacks_by_call_ids(
            actor.workspace_id,
            actor.application_id,
            actor.api_key_id,
            actor.creator_user_id,
            &["call_1".to_owned()],
        )
        .await
        .unwrap()
        .pop()
        .unwrap();
    let mut command = f.command.clone();
    let mut body = command.native_transport.take().unwrap().into_wire_body();
    body["previous_response_id"] =
        callback.request_payload["provider_metadata"]["native_response"]["response_id"].clone();
    body["input"] = json!([{"type":"function_call_output","call_id":"call_1","output":"done"}]);
    command.native_transport =
        Some(ProviderTransportPayload::openai_responses(body.clone()).unwrap());
    assert!(matches!(
        f.prepare(&command).await.unwrap(),
        PreparedPublishedCallbackResume::StartNewTurnFromHistory
    ));
    for mutation in 0..4 {
        let mut invalid = command.clone();
        let mut changed = body.clone();
        match mutation {
            0 => changed["previous_response_id"] = json!("resp_foreign"),
            1 => changed["input"][0]["output"] = json!("changed"),
            2 => {
                let duplicate = changed["input"][0].clone();
                changed["input"].as_array_mut().unwrap().push(duplicate);
            }
            3 => changed["model"] = json!("foreign"),
            _ => unreachable!(),
        }
        invalid.native_transport =
            Some(ProviderTransportPayload::openai_responses(changed).unwrap());
        assert!(f.prepare(&invalid).await.is_err(), "mutation {mutation}");
    }
    f.assert_receipt_unchanged();
}

#[tokio::test]
async fn failed_recovery_successor_allows_new_full_and_incremental_responses() {
    let f = fixture(Some(transport_failure())).await;
    let PreparedPublishedCallbackResume::RecoverInference { grant } =
        f.prepare(&f.command).await.unwrap()
    else {
        panic!("recovery grant");
    };
    let mut request: NativeRunRequest =
        serde_json::from_value(json!({"query":"reconstructed"})).unwrap();
    request.metadata.set_inference_recovery(*grant);
    let actor = ApplicationApiKeyService::new(f.repository.clone())
        .authenticate_bearer_token(&f.command.bearer_token)
        .await
        .unwrap();
    let successor = ApplicationNativeRunService::new(f.repository.clone())
        .create_native_run_for_actor(actor, request, TranslationProtocol::Native)
        .await
        .unwrap();
    let mut incremental = f.command.clone();
    let mut body = incremental
        .native_transport
        .take()
        .unwrap()
        .into_wire_body();
    body["previous_response_id"] = json!(format!("resp_{}", f.flow_run_id));
    body["input"] = json!([{"type":"function_call_output","call_id":"call_1","output":"done"}]);
    incremental.native_transport = Some(ProviderTransportPayload::openai_responses(body).unwrap());
    let PreparedPublishedCallbackResume::Resume { initial_run } =
        f.prepare(&incremental).await.unwrap()
    else {
        panic!("active successor must retain its single execution owner");
    };
    assert_eq!(initial_run.id, successor.id);
    let duplicate = f
        .service
        .resume_callback(incremental.clone())
        .await
        .unwrap();
    assert_eq!(duplicate.run.id, successor.id);
    f.repository
        .set_flow_run_status_for_test(successor.id, domain::FlowRunStatus::Failed);
    for command in [&f.command, &incremental] {
        assert!(matches!(
            f.prepare(command).await.unwrap(),
            PreparedPublishedCallbackResume::StartNewTurnFromHistory
        ));
    }
    assert_eq!(
        f.repository.flow_run_count(),
        2,
        "admission does not reexecute tools or start a concurrent run"
    );
    f.assert_receipt_unchanged();
}

#[tokio::test]
async fn multipart_receipt_supports_recovery_and_delta_reissue_without_reconsumption() {
    let f = fixture_with_outputs(Some(transport_failure()), None, None, true).await;
    assert!(matches!(
        f.prepare(&f.command).await.unwrap(),
        PreparedPublishedCallbackResume::RecoverInference { .. }
    ));
    f.assert_receipt_unchanged();
    let f = fixture_with_outputs(Some(terminal_transport_failure()), None, None, true).await;
    for delta in [false, true] {
        let mut command = f.command.clone();
        let mut body = command.native_transport.take().unwrap().into_wire_body();
        if delta {
            body["previous_response_id"] = json!(format!("resp_{}", f.flow_run_id));
            body["input"] = json!(body["input"].as_array().unwrap()[5..]);
        }
        command.native_transport =
            Some(ProviderTransportPayload::openai_responses(body.clone()).unwrap());
        assert!(matches!(
            f.prepare(&command).await.unwrap(),
            PreparedPublishedCallbackResume::StartNewTurnFromHistory
        ));
        body["input"].as_array_mut().unwrap().last_mut().unwrap()["output"] =
            json!("tampered notification");
        command.native_transport = Some(ProviderTransportPayload::openai_responses(body).unwrap());
        assert!(
            f.prepare(&command).await.is_err(),
            "changed wire must not reuse the accepted multipart receipt"
        );
        f.assert_receipt_unchanged();
    }
}
