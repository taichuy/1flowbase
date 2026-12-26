use super::{conversations, mapping, native, publications, run_service, workflow_schedule};
use crate::errors::ControlPlaneError;

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, Mutex},
};

use anyhow::Result;
use async_trait::async_trait;
use domain::AiNativeGenerateProfile;
use plugin_framework::provider_contract::{ProviderCompactProfile, ProviderInvocationCapability};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::ports::{
    ApiKeyRepository, AppendRunEventInput, ApplicationApiMappingRepository,
    ApplicationCompileContextRepository, ApplicationCompiledPlanRepository,
    ApplicationJsDependencySelectionRepository, ApplicationPublicationRepository,
    ApplicationRepository, AuthRepository, CacheStore, CreateApiKeyInput, CreateApplicationInput,
    CreateApplicationPublicationVersionInput, CreateApplicationTagInput, CreateFlowRunInput,
    DeactivateApplicationPublicationsInput, DeleteApplicationInput, FlowRepository,
    ReplaceApplicationApiMappingInput, ReplaceApplicationEnvironmentVariablesInput,
    ReplaceApplicationJsDependencySelectionInput, ReplaceWorkflowScheduleTriggerInput,
    SetApplicationApiEnabledInput, UpdateApplicationInput, UpdateProfileInput,
    UpsertCompiledPlanInput, WorkflowScheduleTriggerRepository,
};

const TEST_TENANT_ID: Uuid = Uuid::from_u128(0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa);
const TEST_WORKSPACE_ID: Uuid = Uuid::from_u128(0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb);
const TEST_ROOT_USER_ID: Uuid = Uuid::from_u128(0x33333333333333333333333333333333);

#[derive(Default)]
struct ApplicationPublicApiTestRepositoryInner {
    shared: BTreeSet<Uuid>,
    applications: HashMap<Uuid, domain::ApplicationRecord>,
    event_definitions: HashMap<Uuid, domain::event_center::EventDefinitionRecord>,
    registered_event_catalog: Vec<domain::event_center::EventCatalogEntry>,
    workflow_event_triggers: HashMap<Uuid, domain::event_center::WorkflowEventTriggerRecord>,
    api_keys: HashMap<Uuid, domain::ApiKeyRecord>,
    conversations:
        HashMap<(Uuid, Uuid, String, String), conversations::ApplicationPublicConversationRecord>,
    run_conversations: HashMap<Uuid, Uuid>,
    key_holder: Option<domain::UserRecord>,
    workspace_access_denied: bool,
    key_role_policies: HashMap<String, (domain::RoleConsolePolicy, domain::RoleApplicationScope)>,
    actor_permissions: Vec<String>,
    application_policies: Vec<(domain::RoleConsolePolicy, domain::RoleApplicationScope)>,
    mappings: HashMap<Uuid, mapping::ApplicationApiMappingDraft>,
    editor_states: HashMap<Uuid, domain::FlowEditorState>,
    compiled_plans: HashMap<Uuid, domain::CompiledPlanRecord>,
    publications: HashMap<Uuid, publications::ApplicationPublicationVersionRecord>,
    workflow_schedule_triggers: HashMap<Uuid, workflow_schedule::WorkflowScheduleTriggerRecord>,
    js_dependency_selections:
        HashMap<(Uuid, String, String), domain::ApplicationJsDependencySelection>,
    application_api_enabled: HashMap<Uuid, bool>,
    native_runs: HashMap<Uuid, native::NativeRunResult>,
    flow_runs: HashMap<Uuid, domain::FlowRunRecord>,
    flow_run_log_contexts: HashMap<Uuid, control_plane_contracts::ports::ApplicationRunLogContext>,
    node_runs: HashMap<Uuid, domain::NodeRunRecord>,
    callback_tasks: HashMap<Uuid, domain::CallbackTaskRecord>,
    callback_resume_attempts: HashMap<String, domain::FlowRunCallbackResumeAttemptRecord>,
    callback_resume_claim_leases: HashMap<Uuid, OffsetDateTime>,
    run_events: HashMap<Uuid, Vec<domain::RunEventRecord>>,
    application_environment_variables: HashMap<Uuid, Vec<domain::ApplicationEnvironmentVariable>>,
    editor_state_read_count: usize,
    next_flow_ordinal: u128,
    next_flow_version_sequence: i64,
    next_compiled_plan_ordinal: u128,
    next_publication_ordinal: u128,
    next_workflow_schedule_ordinal: u128,
    api_key_last_used_write_counts: HashMap<Uuid, usize>,
    fail_mark_api_key_used: bool,
    api_key_lookup_failure: Option<bool>,
    application_lookup_failure: Option<bool>,
    native_repository_failure: Option<(&'static str, bool)>,
    seal_terminal_run_events: bool,
    published_generate_manifest_capabilities: Option<BTreeSet<ProviderInvocationCapability>>,
    published_generate_capability_checks: usize,
    published_generate_capability_profiles: Vec<AiNativeGenerateProfile>,
    published_generate_capability_requirements: Vec<BTreeSet<ProviderInvocationCapability>>,
    published_count_tokens_capability_supported: Option<bool>,
    published_count_tokens_capability_checks: usize,
    published_compact_capability_supported: Option<bool>,
    published_compact_capability_checks: usize,
    published_compact_capability_profiles: Vec<ProviderCompactProfile>,
}

#[derive(Clone, Default)]
pub struct ApplicationPublicApiTestRepository {
    inner: Arc<Mutex<ApplicationPublicApiTestRepositoryInner>>,
}

impl ApplicationPublicApiTestRepository {
    pub fn set_shared_for_test(&self, id: Uuid, shared: bool) {
        let mut inner = self.inner.lock().unwrap();
        if shared {
            inner.shared.insert(id);
        } else {
            inner.shared.remove(&id);
        }
    }

    /// Inject a dependency fault after authentication, at a real native-run repository port.
    pub fn set_native_repository_failure(
        &self,
        operation: Option<&'static str>,
        unavailable: bool,
    ) {
        self.inner.lock().unwrap().native_repository_failure =
            operation.map(|op| (op, unavailable));
    }

    fn check_native_repository_failure(&self, operation: &'static str) -> Result<()> {
        if let Some((selected, unavailable)) = self.inner.lock().unwrap().native_repository_failure
        {
            if selected == operation {
                let source =
                    anyhow::Error::new(std::io::Error::other("isolated native repository failure"));
                let source = if unavailable {
                    source.context(ControlPlaneError::UpstreamUnavailable("native_repository"))
                } else {
                    source
                };
                return Err(source.context(operation));
            }
        }
        Ok(())
    }

    fn with_permissions(permissions: Vec<&str>) -> Self {
        Self::with_access(permissions, Vec::new())
    }

    fn with_access(
        permissions: Vec<&str>,
        console_policies: Vec<domain::RoleConsolePolicy>,
    ) -> Self {
        let repository = Self::default();
        let mut inner = repository
            .inner
            .lock()
            .expect("application public api test repo mutex poisoned");
        inner.actor_permissions = permissions.into_iter().map(str::to_string).collect();
        inner.application_policies = console_policies
            .into_iter()
            .map(|p| (p, domain::RoleApplicationScope::default()))
            .collect();
        drop(inner);
        repository
    }

    fn set_workflow_trigger_type(
        &self,
        application_id: Uuid,
        trigger_type: domain::WorkflowTriggerType,
    ) {
        if let Some(application) = self
            .inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .applications
            .get_mut(&application_id)
        {
            application.workflow_trigger_type = Some(trigger_type);
        }
    }

    fn seed_application_with_type(
        &self,
        actor_user_id: Uuid,
        name: &str,
        application_type: domain::ApplicationType,
    ) -> domain::ApplicationRecord {
        self.seed_application_with_type_in_workspace(
            TEST_WORKSPACE_ID,
            actor_user_id,
            name,
            application_type,
        )
    }

    fn seed_application_with_type_in_workspace(
        &self,
        workspace_id: Uuid,
        actor_user_id: Uuid,
        name: &str,
        application_type: domain::ApplicationType,
    ) -> domain::ApplicationRecord {
        let subject_kind = application_type.as_str().to_string();
        let application = domain::ApplicationRecord {
            id: Uuid::now_v7(),
            workspace_id,
            application_type,
            workflow_trigger_type: match application_type {
                domain::ApplicationType::AgentFlow | domain::ApplicationType::AgentLogs => None,
                domain::ApplicationType::Workflow => Some(domain::WorkflowTriggerType::Extension),
            },
            name: name.to_string(),
            description: String::new(),
            icon: None,
            icon_type: None,
            icon_background: None,
            created_by: actor_user_id,
            updated_at: OffsetDateTime::now_utc(),
            release_version: 0,
            release_digest: None,
            tags: Vec::new(),
            sections: domain::ApplicationSections {
                orchestration: domain::ApplicationOrchestrationSection {
                    status: "planned".to_string(),
                    subject_kind,
                    subject_status: "unconfigured".to_string(),
                    current_subject_id: None,
                    current_draft_id: None,
                },
                api: domain::ApplicationApiSection {
                    status: "planned".to_string(),
                    credential_kind: "application_api_key".to_string(),
                    invoke_routing_mode: "api_key_bound_application".to_string(),
                    invoke_path_template: Some("/api/agent/v1/runs".to_string()),
                    api_capability_status: "not_published".to_string(),
                    credentials_status: "missing".to_string(),
                },
                logs: domain::ApplicationLogsSection {
                    status: "planned".to_string(),
                    runs_capability_status: "planned".to_string(),
                    run_object_kind: "application_run".to_string(),
                    log_retention_status: "planned".to_string(),
                },
                monitoring: domain::ApplicationMonitoringSection {
                    status: "planned".to_string(),
                    metrics_capability_status: "planned".to_string(),
                    metrics_object_kind: "application_metrics".to_string(),
                    tracing_config_status: "planned".to_string(),
                },
            },
        };
        self.inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .applications
            .insert(application.id, application.clone());
        if application.application_type == domain::ApplicationType::AgentFlow {
            self.seed_publishable_agent_flow(&application);
        }
        application
    }

    fn seed_application(&self, actor_user_id: Uuid, name: &str) -> domain::ApplicationRecord {
        self.seed_application_with_type(actor_user_id, name, domain::ApplicationType::AgentFlow)
    }

    pub fn contains_api_key(&self, api_key_id: Uuid) -> bool {
        self.inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .api_keys
            .contains_key(&api_key_id)
    }

    pub fn api_key_last_used_write_count(&self, api_key_id: Uuid) -> usize {
        self.inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .api_key_last_used_write_counts
            .get(&api_key_id)
            .copied()
            .unwrap_or_default()
    }

    /// Mirror Postgres: a terminal run rejects further run events.
    pub fn seal_terminal_run_events(&self, seal: bool) {
        self.inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .seal_terminal_run_events = seal;
    }

    /// Fault only this isolated fixture; Some(true) is classified unavailable,
    /// Some(false) retains an internal I/O error, None restores the repository.
    pub fn set_authentication_lookup_failure(&self, application: bool, failure: Option<bool>) {
        let mut inner = self.inner.lock().unwrap();
        if application {
            inner.application_lookup_failure = failure;
        } else {
            inner.api_key_lookup_failure = failure;
        }
    }

    pub fn fail_mark_api_key_used(&self, fail: bool) {
        self.inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .fail_mark_api_key_used = fail;
    }

    pub fn set_published_generate_manifest_capabilities(
        &self,
        capabilities: BTreeSet<ProviderInvocationCapability>,
    ) {
        self.inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .published_generate_manifest_capabilities = Some(capabilities);
    }

    pub fn published_generate_capability_checks(&self) -> usize {
        self.inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .published_generate_capability_checks
    }

    pub fn published_generate_capability_profiles(&self) -> Vec<AiNativeGenerateProfile> {
        self.inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .published_generate_capability_profiles
            .clone()
    }

    pub fn published_generate_capability_requirements(
        &self,
    ) -> Vec<BTreeSet<ProviderInvocationCapability>> {
        self.inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .published_generate_capability_requirements
            .clone()
    }

    pub fn set_published_count_tokens_capability_supported(&self, supported: bool) {
        self.inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .published_count_tokens_capability_supported = Some(supported);
    }

    pub fn published_count_tokens_capability_checks(&self) -> usize {
        self.inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .published_count_tokens_capability_checks
    }

    pub fn set_published_compact_capability_supported(&self, supported: bool) {
        self.inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .published_compact_capability_supported = Some(supported);
    }

    pub fn published_compact_capability_checks(&self) -> usize {
        self.inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .published_compact_capability_checks
    }

    pub fn published_compact_capability_profiles(&self) -> Vec<ProviderCompactProfile> {
        self.inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .published_compact_capability_profiles
            .clone()
    }

    pub fn configure_published_generate_route(
        &self,
        application_id: Uuid,
        target_node_id: &str,
        llm_runtime: orchestration_runtime::compiled_plan::CompiledLlmRuntime,
    ) {
        use orchestration_runtime::compiled_plan::{CompiledNode, CompiledPlan};

        let mut inner = self
            .inner
            .lock()
            .expect("application public api test repo mutex poisoned");
        let compiled_plan_id = inner
            .publications
            .values()
            .find(|publication| publication.application_id == application_id)
            .expect("published generate route fixture requires a publication")
            .compiled_plan_id;
        let compiled_plan = inner
            .compiled_plans
            .get_mut(&compiled_plan_id)
            .expect("published generate route fixture requires a compiled plan");
        let node = CompiledNode {
            node_id: target_node_id.to_string(),
            node_type: "llm".to_string(),
            alias: "Published target".to_string(),
            container_id: None,
            dependency_node_ids: Vec::new(),
            downstream_node_ids: Vec::new(),
            bindings: Default::default(),
            outputs: Vec::new(),
            config: serde_json::json!({}),
            plugin_runtime: None,
            llm_runtime: Some(llm_runtime),
            code_runtime: None,
        };
        let mut plan: CompiledPlan = serde_json::from_value(compiled_plan.plan.clone())
            .expect("published generate route fixture requires a valid compiled plan");
        plan.nodes.insert(target_node_id.to_string(), node);
        if !plan
            .topological_order
            .iter()
            .any(|node_id| node_id == target_node_id)
        {
            plan.topological_order.push(target_node_id.to_string());
        }
        compiled_plan.plan =
            serde_json::to_value(plan).expect("published generate route fixture must serialize");
    }

    pub fn configure_runnable_published_generate_route(&self, application_id: Uuid) {
        self.configure_published_generate_route(
            application_id,
            "node-published-llm",
            orchestration_runtime::compiled_plan::CompiledLlmRuntime {
                provider_instance_id: Uuid::from_u128(0x55555555555555555555555555555555)
                    .to_string(),
                provider_instance_display_name: "Published Provider Fixture".into(),
                provider_code: "published_provider_fixture".into(),
                protocol: "published_protocol_fixture".into(),
                model: "published-model-fixture".into(),
                routing: None,
            },
        );
    }

    pub fn configure_published_count_tokens_route(
        &self,
        application_id: Uuid,
        target_node_id: &str,
        llm_runtime: orchestration_runtime::compiled_plan::CompiledLlmRuntime,
    ) {
        use orchestration_runtime::compiled_plan::{CompiledNode, CompiledPlan};

        let mut inner = self
            .inner
            .lock()
            .expect("application public api test repo mutex poisoned");
        let compiled_plan_id = inner
            .publications
            .values()
            .find(|publication| publication.application_id == application_id)
            .expect("published CountTokens route fixture requires a publication")
            .compiled_plan_id;
        let compiled_plan = inner
            .compiled_plans
            .get_mut(&compiled_plan_id)
            .expect("published CountTokens route fixture requires a compiled plan");
        let node = CompiledNode {
            node_id: target_node_id.to_string(),
            node_type: "llm".to_string(),
            alias: "Published CountTokens target".to_string(),
            container_id: None,
            dependency_node_ids: Vec::new(),
            downstream_node_ids: Vec::new(),
            bindings: Default::default(),
            outputs: Vec::new(),
            config: serde_json::json!({}),
            plugin_runtime: None,
            llm_runtime: Some(llm_runtime),
            code_runtime: None,
        };
        let mut plan: CompiledPlan = serde_json::from_value(compiled_plan.plan.clone())
            .expect("published CountTokens route fixture requires a valid compiled plan");
        plan.nodes.insert(target_node_id.to_string(), node);
        if !plan
            .topological_order
            .iter()
            .any(|node_id| node_id == target_node_id)
        {
            plan.topological_order.push(target_node_id.to_string());
        }
        compiled_plan.plan =
            serde_json::to_value(plan).expect("published CountTokens route fixture must serialize");
    }

    fn configure_published_llm_node(
        &self,
        application_id: Uuid,
        target_node_id: &str,
        llm_runtime: orchestration_runtime::compiled_plan::CompiledLlmRuntime,
    ) {
        use orchestration_runtime::compiled_plan::{CompiledNode, CompiledPlan};

        let mut inner = self
            .inner
            .lock()
            .expect("application public api test repo mutex poisoned");
        let compiled_plan_id = inner
            .publications
            .values()
            .find(|publication| publication.application_id == application_id)
            .expect("published LLM fixture requires a publication")
            .compiled_plan_id;
        let compiled_plan = inner
            .compiled_plans
            .get_mut(&compiled_plan_id)
            .expect("published LLM fixture requires a compiled plan");
        let node = CompiledNode {
            node_id: target_node_id.to_string(),
            node_type: "llm".to_string(),
            alias: format!("{target_node_id} target"),
            container_id: None,
            dependency_node_ids: Vec::new(),
            downstream_node_ids: Vec::new(),
            bindings: Default::default(),
            outputs: Vec::new(),
            config: serde_json::json!({}),
            plugin_runtime: None,
            llm_runtime: Some(llm_runtime),
            code_runtime: None,
        };
        let mut plan: CompiledPlan = serde_json::from_value(compiled_plan.plan.clone())
            .expect("published LLM fixture requires a valid compiled plan");
        plan.nodes.insert(target_node_id.to_string(), node);
        if !plan
            .topological_order
            .iter()
            .any(|node_id| node_id == target_node_id)
        {
            plan.topological_order.push(target_node_id.to_string());
        }
        compiled_plan.plan =
            serde_json::to_value(plan).expect("published LLM fixture must serialize");
    }

    pub fn configure_published_compact_route(
        &self,
        application_id: Uuid,
        _profile: ProviderCompactProfile,
        target_node_id: &str,
        llm_runtime: orchestration_runtime::compiled_plan::CompiledLlmRuntime,
    ) {
        self.configure_published_llm_node(application_id, target_node_id, llm_runtime);
    }
}

pub struct ApplicationPublicApiTestHarness {
    repository: ApplicationPublicApiTestRepository,
}

impl ApplicationPublicApiTestHarness {
    pub fn new() -> Self {
        let applications_group = domain::ConsolePolicyGroup::settings_feature(
            access_control::SYSTEM_APPLICATIONS_SETTINGS_FEATURE_ID,
        )
        .expect("applications settings feature id must be valid");
        Self {
            repository: ApplicationPublicApiTestRepository::with_access(
                vec![
                    "state_model.manage.all",
                    "application.view.all",
                    "application.edit.all",
                ],
                vec![domain::RoleConsolePolicy::new(
                    Uuid::now_v7(),
                    vec![domain::RoleConsoleGroupPolicy::full(applications_group)],
                )],
            ),
        }
    }

    pub fn new_with_permissions(permissions: Vec<&str>) -> Self {
        Self {
            repository: ApplicationPublicApiTestRepository::with_permissions(permissions),
        }
    }

    pub fn new_with_console_policies(console_policies: Vec<domain::RoleConsolePolicy>) -> Self {
        Self {
            repository: ApplicationPublicApiTestRepository::with_access(
                vec!["state_model.manage.all"],
                console_policies,
            ),
        }
    }

    pub fn set_application_policies(
        &self,
        policies: Vec<(domain::RoleConsolePolicy, domain::RoleApplicationScope)>,
    ) {
        self.repository.inner.lock().unwrap().application_policies = policies;
    }

    pub fn repository(&self) -> ApplicationPublicApiTestRepository {
        self.repository.clone()
    }

    pub fn last_used_cache(&self) -> ApplicationPublicApiTestCache {
        ApplicationPublicApiTestCache::default()
    }

    pub fn seed_application(&self, actor_user_id: Uuid, name: &str) -> domain::ApplicationRecord {
        self.repository.seed_application(actor_user_id, name)
    }

    pub fn seed_application_in_workspace(
        &self,
        workspace_id: Uuid,
        actor_user_id: Uuid,
        name: &str,
    ) -> domain::ApplicationRecord {
        self.repository.seed_application_with_type_in_workspace(
            workspace_id,
            actor_user_id,
            name,
            domain::ApplicationType::AgentFlow,
        )
    }

    pub fn seed_workflow_application(
        &self,
        actor_user_id: Uuid,
        name: &str,
    ) -> domain::ApplicationRecord {
        self.repository.seed_application_with_type(
            actor_user_id,
            name,
            domain::ApplicationType::Workflow,
        )
    }

    pub fn set_workflow_trigger_type(
        &self,
        application_id: Uuid,
        trigger_type: domain::WorkflowTriggerType,
    ) {
        self.repository
            .set_workflow_trigger_type(application_id, trigger_type);
    }
}

#[derive(Clone, Default)]
pub struct ApplicationPublicApiTestCache {
    inner: Arc<Mutex<ApplicationPublicApiTestCacheInner>>,
}

#[derive(Default)]
struct ApplicationPublicApiTestCacheInner {
    keys: HashMap<String, serde_json::Value>,
    last_ttl: Option<time::Duration>,
}

impl ApplicationPublicApiTestCache {
    pub fn last_ttl(&self) -> Option<time::Duration> {
        self.inner
            .lock()
            .expect("application public api test cache mutex poisoned")
            .last_ttl
    }
}

#[async_trait]
impl CacheStore for ApplicationPublicApiTestCache {
    async fn get_json(&self, key: &str) -> Result<Option<serde_json::Value>> {
        Ok(self
            .inner
            .lock()
            .expect("application public api test cache mutex poisoned")
            .keys
            .get(key)
            .cloned())
    }

    async fn set_json(
        &self,
        key: &str,
        value: serde_json::Value,
        ttl: Option<time::Duration>,
    ) -> Result<()> {
        let mut inner = self
            .inner
            .lock()
            .expect("application public api test cache mutex poisoned");
        inner.last_ttl = ttl;
        inner.keys.insert(key.to_string(), value);
        Ok(())
    }

    async fn set_if_absent_json(
        &self,
        key: &str,
        value: serde_json::Value,
        ttl: Option<time::Duration>,
    ) -> Result<bool> {
        let mut inner = self
            .inner
            .lock()
            .expect("application public api test cache mutex poisoned");
        inner.last_ttl = ttl;
        if inner.keys.contains_key(key) {
            return Ok(false);
        }
        inner.keys.insert(key.to_string(), value);
        Ok(true)
    }

    async fn increment_counter(
        &self,
        key: &str,
        amount: i64,
        ttl: Option<time::Duration>,
    ) -> Result<i64> {
        let mut inner = self
            .inner
            .lock()
            .expect("application public api test cache mutex poisoned");
        inner.last_ttl = ttl;
        let current = inner
            .keys
            .get(key)
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0);
        let next = current + amount;
        inner
            .keys
            .insert(key.to_string(), serde_json::Value::Number(next.into()));
        Ok(next)
    }

    async fn delete(&self, key: &str) -> Result<()> {
        self.inner
            .lock()
            .expect("application public api test cache mutex poisoned")
            .keys
            .remove(key);
        Ok(())
    }

    async fn touch(&self, key: &str, ttl: time::Duration) -> Result<bool> {
        let mut inner = self
            .inner
            .lock()
            .expect("application public api test cache mutex poisoned");
        inner.last_ttl = Some(ttl);
        Ok(inner.keys.contains_key(key))
    }
}

impl Default for ApplicationPublicApiTestHarness {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl WorkflowScheduleTriggerRepository for ApplicationPublicApiTestRepository {
    async fn get_workflow_schedule_trigger(
        &self,
        application_id: Uuid,
    ) -> Result<Option<workflow_schedule::WorkflowScheduleTriggerRecord>> {
        Ok(self
            .inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .workflow_schedule_triggers
            .get(&application_id)
            .cloned())
    }

    async fn list_enabled_workflow_schedule_triggers(
        &self,
    ) -> Result<Vec<workflow_schedule::WorkflowScheduleTriggerRecord>> {
        let mut triggers = self
            .inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .workflow_schedule_triggers
            .values()
            .filter(|trigger| trigger.enabled)
            .cloned()
            .collect::<Vec<_>>();
        triggers.sort_by_key(|trigger| trigger.application_id);
        Ok(triggers)
    }

    async fn replace_workflow_schedule_trigger(
        &self,
        input: &ReplaceWorkflowScheduleTriggerInput,
    ) -> Result<workflow_schedule::WorkflowScheduleTriggerRecord> {
        let mut inner = self
            .inner
            .lock()
            .expect("application public api test repo mutex poisoned");
        if !inner.applications.contains_key(&input.application_id) {
            return Err(ControlPlaneError::NotFound("application").into());
        }
        let existing = inner
            .workflow_schedule_triggers
            .get(&input.application_id)
            .cloned();
        inner.next_workflow_schedule_ordinal += 1;
        let now = OffsetDateTime::UNIX_EPOCH
            + time::Duration::seconds(inner.next_workflow_schedule_ordinal as i64);
        let record = workflow_schedule::WorkflowScheduleTriggerRecord {
            id: existing
                .as_ref()
                .map(|record| record.id)
                .unwrap_or_else(|| {
                    deterministic_test_id(
                        0x77777777777777770000000000000000,
                        inner.next_workflow_schedule_ordinal,
                    )
                }),
            workspace_id: input.workspace_id,
            application_id: input.application_id,
            enabled: input.enabled,
            cron: input.cron.clone(),
            timezone: input.timezone.clone(),
            input_payload: input.input_payload.clone(),
            created_by: existing
                .as_ref()
                .map(|record| record.created_by)
                .unwrap_or(input.actor_user_id),
            updated_by: input.actor_user_id,
            created_at: existing
                .as_ref()
                .map(|record| record.created_at)
                .unwrap_or(now),
            updated_at: now,
        };
        inner
            .workflow_schedule_triggers
            .insert(input.application_id, record.clone());
        Ok(record)
    }
}

pub(super) fn deterministic_test_id(prefix: u128, ordinal: u128) -> Uuid {
    Uuid::from_u128(prefix | ordinal)
}

mod api_key_repository;
mod application_repository;
mod auth_repository;
mod compiled_plan_repository;
mod event_repository;
mod flow_repository;
mod publication_repository;
mod repository_seeders;
mod run_repositories;

fn authentication_lookup_error(unavailable: bool) -> anyhow::Error {
    let error = anyhow::Error::new(std::io::Error::other(
        "isolated authentication dependency failure",
    ));
    let error = if unavailable {
        error.context(ControlPlaneError::UpstreamUnavailable(
            "authentication_dependency",
        ))
    } else {
        error
    };
    error.context("application authentication repository lookup")
}
