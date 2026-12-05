use std::{path::Path, path::PathBuf, sync::Arc};

use anyhow::Result;
use serde_json::{json, Value};
use time::OffsetDateTime;
use time_tz::{OffsetDateTimeExt, TimeZone};
use uuid::Uuid;

use super::{
    run_service::ApplicationPublishedFlowRunRepository,
    workflow_invocation::{
        InvokeWorkflowCommand, WorkflowInvocationService, WorkflowInvocationTrigger,
    },
    workflow_start_http_inputs::{
        build_workflow_start_schedule_input_payload, parse_workflow_start_schedule_inputs,
    },
};
use crate::{
    application::{authorize_application_operation, ApplicationOperation},
    errors::ControlPlaneError,
    ports::{
        ApplicationCompileContextRepository, ApplicationCompiledPlanRepository,
        ApplicationPublicationRepository, ApplicationRepository, FlowRepository,
        PublishedPlanCache, ReplaceWorkflowScheduleTriggerInput, TaskQueue,
        WorkflowScheduleTriggerRepository,
    },
};

pub const WORKFLOW_SCHEDULE_RUN_QUEUE: &str = "workflow-schedule-runs";

pub use control_plane_contracts::application_public_api::WorkflowScheduleTriggerRecord;

#[derive(Debug, Clone)]
pub struct ReplaceWorkflowScheduleTriggerCommand {
    pub actor_user_id: Uuid,
    pub application_id: Uuid,
    pub enabled: bool,
    pub cron: String,
    pub timezone: String,
    pub input_payload: Value,
}

#[derive(Debug, Clone)]
pub struct GetWorkflowScheduleTriggerCommand {
    pub actor_user_id: Uuid,
    pub application_id: Uuid,
}

#[derive(Debug, Clone, Copy)]
pub struct DispatchWorkflowScheduleCommand {
    pub application_id: Uuid,
    pub scheduled_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkflowScheduleDispatchOutcome {
    Dispatched(WorkflowScheduleDispatchResult),
    Skipped { reason: &'static str },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowScheduleDispatchResult {
    pub run_id: Uuid,
    pub status: domain::FlowRunStatus,
    pub task_id: Option<String>,
}

pub struct WorkflowScheduleTriggerService<R> {
    repository: R,
    zone_source: ScheduleZoneSource,
    published_plan_cache: Option<Arc<dyn PublishedPlanCache>>,
}

impl<R> WorkflowScheduleTriggerService<R>
where
    R: ApplicationRepository + WorkflowScheduleTriggerRepository,
{
    pub fn new(repository: R) -> Self {
        Self {
            repository,
            zone_source: ScheduleZoneSource::default(),
            published_plan_cache: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_zone_files(mut self, etc: PathBuf) -> Self {
        self.zone_source = ScheduleZoneSource {
            etc,
            tz_env: || None,
        };
        self
    }

    pub fn with_published_plan_cache(mut self, cache: Arc<dyn PublishedPlanCache>) -> Self {
        self.published_plan_cache = Some(cache);
        self
    }

    pub async fn get_trigger(
        &self,
        command: GetWorkflowScheduleTriggerCommand,
    ) -> Result<Option<WorkflowScheduleTriggerRecord>> {
        let actor = self
            .repository
            .load_actor_context_for_user(command.actor_user_id)
            .await?;
        let application = self
            .repository
            .get_application(actor.current_workspace_id, command.application_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("application"))?;
        authorize_application_operation(
            &self.repository,
            &actor,
            &application,
            ApplicationOperation::GetWorkflowScheduleTrigger,
        )
        .await?;
        if application.application_type != domain::ApplicationType::Workflow {
            return Err(ControlPlaneError::InvalidInput("application_type").into());
        }
        if application.workflow_trigger_type == Some(domain::WorkflowTriggerType::Event) {
            return Err(ControlPlaneError::InvalidInput("workflow_trigger_type").into());
        }

        self.repository
            .get_workflow_schedule_trigger(application.id)
            .await
    }

    pub async fn replace_trigger(
        &self,
        command: ReplaceWorkflowScheduleTriggerCommand,
    ) -> Result<WorkflowScheduleTriggerRecord>
    where
        R: ApplicationCompileContextRepository
            + ApplicationPublicationRepository
            + ApplicationCompiledPlanRepository
            + FlowRepository,
    {
        let actor = self
            .repository
            .load_actor_context_for_user(command.actor_user_id)
            .await?;
        let application = self
            .repository
            .get_application(actor.current_workspace_id, command.application_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("application"))?;
        authorize_application_operation(
            &self.repository,
            &actor,
            &application,
            ApplicationOperation::ReplaceWorkflowScheduleTrigger,
        )
        .await?;
        validate_schedule_cron(&command.cron)?;
        validate_schedule_timezone(&command.timezone)?;
        if application.application_type != domain::ApplicationType::Workflow {
            return Err(ControlPlaneError::InvalidInput("application_type").into());
        }
        if application.workflow_trigger_type == Some(domain::WorkflowTriggerType::Event) {
            return Err(ControlPlaneError::InvalidInput("workflow_trigger_type").into());
        }

        if command.enabled {
            let document = self
                .repository
                .load_flow_draft_document(application.workspace_id, application.id)
                .await?
                .unwrap_or_else(|| {
                    domain::default_flow_document_for_application(
                        application.application_type,
                        Uuid::nil(),
                    )
                });
            crate::flow::validate_flow_draft_document(&document)?;
            let context = self
                .repository
                .build_application_compile_context(application.workspace_id, application.id)
                .await?;
            orchestration_runtime::compiler::ensure_flow_analysis_valid(
                &orchestration_runtime::compiler::analyze_flow_document_for_application(
                    &document,
                    &context,
                    application.application_type,
                ),
            )?;
            // Schedules execute the immutable active publication, which may differ
            // from the editable draft. Check both its source and the actual plan.
            if let Some(publication) = self
                .repository
                .load_active_application_publication(application.id)
                .await?
            {
                crate::flow::validate_flow_draft_document(&publication.document_snapshot)?;
                orchestration_runtime::compiler::ensure_flow_analysis_valid(
                    &orchestration_runtime::compiler::analyze_flow_document_for_application(
                        &publication.document_snapshot,
                        &context,
                        application.application_type,
                    ),
                )?;
                let record = self
                    .repository
                    .get_application_compiled_plan(publication.compiled_plan_id)
                    .await?
                    .ok_or(ControlPlaneError::NotFound("compiled_plan"))?;
                let plan = serde_json::from_value(record.plan)?;
                crate::orchestration_runtime::compile_context::ensure_compiled_plan_runnable(
                    &plan,
                )?;
            }
        }

        self.repository
            .replace_workflow_schedule_trigger(&ReplaceWorkflowScheduleTriggerInput {
                actor_user_id: command.actor_user_id,
                workspace_id: application.workspace_id,
                application_id: application.id,
                enabled: command.enabled,
                cron: command.cron,
                timezone: command.timezone.trim().to_owned(),
                input_payload: command.input_payload,
            })
            .await
    }

    /// Scans enabled schedule triggers and dispatches every trigger whose
    /// cron expression matches `now_utc` in its configured timezone. The
    /// scheduled minute is used as the idempotency anchor, so repeated ticks
    /// within the same minute do not enqueue duplicate runs.
    pub async fn dispatch_due_schedules(
        &self,
        now_utc: OffsetDateTime,
        task_queue: Option<&dyn TaskQueue>,
    ) -> Result<Vec<WorkflowScheduleTickEntry>>
    where
        R: ApplicationPublicationRepository
            + ApplicationCompiledPlanRepository
            + ApplicationPublishedFlowRunRepository
            + Clone
            + 'static,
    {
        let scheduled_at = now_utc
            .replace_second(0)
            .expect("zero seconds is always valid")
            .replace_nanosecond(0)
            .expect("zero nanoseconds is always valid");
        let triggers = self
            .repository
            .list_enabled_workflow_schedule_triggers()
            .await?;
        let mut entries = Vec::new();

        let mut tick = TickTimezone::default();
        for trigger in triggers {
            let Some(timezone) = tick.resolve(&self.zone_source, &trigger.timezone).await? else {
                entries.push(WorkflowScheduleTickEntry {
                    application_id: trigger.application_id,
                    outcome: WorkflowScheduleDispatchOutcome::Skipped {
                        reason: "invalid_timezone",
                    },
                });
                continue;
            };

            if !workflow_schedule_cron_matches(&trigger.cron, scheduled_at.to_timezone(timezone)) {
                continue;
            }

            let outcome = self
                .dispatch_due_schedule_in_tick(
                    DispatchWorkflowScheduleCommand {
                        application_id: trigger.application_id,
                        scheduled_at,
                    },
                    task_queue,
                    &mut tick,
                )
                .await?;
            entries.push(WorkflowScheduleTickEntry {
                application_id: trigger.application_id,
                outcome,
            });
        }

        Ok(entries)
    }

    pub async fn dispatch_due_schedule(
        &self,
        command: DispatchWorkflowScheduleCommand,
        task_queue: Option<&dyn TaskQueue>,
    ) -> Result<WorkflowScheduleDispatchOutcome>
    where
        R: ApplicationPublicationRepository
            + ApplicationCompiledPlanRepository
            + ApplicationPublishedFlowRunRepository
            + Clone
            + 'static,
    {
        self.dispatch_due_schedule_in_tick(command, task_queue, &mut TickTimezone::default())
            .await
    }

    async fn dispatch_due_schedule_in_tick(
        &self,
        command: DispatchWorkflowScheduleCommand,
        task_queue: Option<&dyn TaskQueue>,
        tick: &mut TickTimezone,
    ) -> Result<WorkflowScheduleDispatchOutcome>
    where
        R: ApplicationPublicationRepository
            + ApplicationCompiledPlanRepository
            + ApplicationPublishedFlowRunRepository
            + Clone
            + 'static,
    {
        let Some(trigger) = self
            .repository
            .get_workflow_schedule_trigger(command.application_id)
            .await?
        else {
            return Ok(WorkflowScheduleDispatchOutcome::Skipped {
                reason: "not_configured",
            });
        };
        if !trigger.enabled {
            return Ok(WorkflowScheduleDispatchOutcome::Skipped { reason: "disabled" });
        }
        let application = self
            .repository
            .get_application(trigger.workspace_id, trigger.application_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("application"))?;
        if application.application_type != domain::ApplicationType::Workflow {
            return Ok(WorkflowScheduleDispatchOutcome::Skipped {
                reason: "application_type_mismatch",
            });
        }
        if application.workflow_trigger_type != Some(domain::WorkflowTriggerType::Schedule) {
            return Ok(WorkflowScheduleDispatchOutcome::Skipped {
                reason: "trigger_type_mismatch",
            });
        }
        let Some(timezone) = tick.resolve(&self.zone_source, &trigger.timezone).await? else {
            return Ok(WorkflowScheduleDispatchOutcome::Skipped {
                reason: "invalid_timezone",
            });
        };
        let Some(publication) = self
            .repository
            .load_active_application_publication(trigger.application_id)
            .await?
        else {
            return Ok(WorkflowScheduleDispatchOutcome::Skipped {
                reason: "application_not_published",
            });
        };
        let start_contract =
            match parse_workflow_start_schedule_inputs(&publication.document_snapshot) {
                Ok(contract) => contract,
                Err(_) => {
                    return Ok(WorkflowScheduleDispatchOutcome::Skipped {
                        reason: "invalid_input_defaults",
                    });
                }
            };
        let node_input_payload = match build_workflow_start_schedule_input_payload(
            &start_contract,
            &trigger.input_payload,
        ) {
            Ok(payload) => payload,
            Err(_) => {
                return Ok(WorkflowScheduleDispatchOutcome::Skipped {
                    reason: "invalid_input_defaults",
                });
            }
        };
        let scheduled_at = command
            .scheduled_at
            .replace_second(0)
            .expect("zero seconds is always valid")
            .replace_nanosecond(0)
            .expect("zero nanoseconds is always valid");
        let idempotency_key = schedule_idempotency_key(trigger.application_id, scheduled_at);
        let mut invocation = WorkflowInvocationService::new(self.repository.clone());
        if let Some(cache) = &self.published_plan_cache {
            invocation = invocation.with_published_plan_cache(cache.clone());
        }
        let invoked = invocation
            .invoke(InvokeWorkflowCommand {
                actor_user_id: trigger.updated_by,
                publication,
                node_input_payload,
                trigger: WorkflowInvocationTrigger::Schedule {
                    trigger_id: trigger.id,
                    cron: trigger.cron.clone(),
                    timezone: if trigger.timezone.is_empty() {
                        timezone.name().to_owned()
                    } else {
                        trigger.timezone.clone()
                    },
                    scheduled_at,
                    idempotency_key: idempotency_key.clone(),
                },
            })
            .await?;
        let flow_run = invoked.flow_run;
        let task_id = match task_queue {
            Some(queue) => Some(
                queue
                    .enqueue(
                        WORKFLOW_SCHEDULE_RUN_QUEUE,
                        json!({
                            "application_id": trigger.application_id,
                            "flow_run_id": flow_run.id,
                            "scheduled_at": scheduled_at,
                        }),
                        Some(&idempotency_key),
                    )
                    .await?,
            ),
            None => None,
        };

        Ok(WorkflowScheduleDispatchOutcome::Dispatched(
            WorkflowScheduleDispatchResult {
                run_id: flow_run.id,
                status: flow_run.status,
                task_id,
            },
        ))
    }
}

fn schedule_idempotency_key(application_id: Uuid, scheduled_at: OffsetDateTime) -> String {
    format!(
        "workflow-schedule:{}:{}",
        application_id,
        scheduled_at.unix_timestamp()
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowScheduleTickEntry {
    pub application_id: Uuid,
    pub outcome: WorkflowScheduleDispatchOutcome,
}

/// Resolves the wall-clock time for a trigger timezone (empty follows the server); `None` means the
/// timezone cannot be resolved and the trigger must be skipped.
pub fn resolve_workflow_schedule_local_time(
    timezone: &str,
    now_utc: OffsetDateTime,
) -> Option<OffsetDateTime> {
    let source = ScheduleZoneSource::default();
    let tz = source
        .configured(timezone)
        .unwrap_or_else(|| system_zone_from_files(&source.etc))?;
    Some(now_utc.to_timezone(tz))
}

struct ScheduleZoneSource {
    etc: PathBuf,
    tz_env: fn() -> Option<String>,
}

impl Default for ScheduleZoneSource {
    fn default() -> Self {
        Self {
            etc: "/etc".into(),
            tz_env: || std::env::var("TZ").ok(),
        }
    }
}

impl ScheduleZoneSource {
    // Some(None) means an invalid explicit setting: do not fall back to files.
    fn configured(&self, timezone: &str) -> Option<Option<&'static time_tz::Tz>> {
        let timezone = timezone.trim();
        if !timezone.is_empty() {
            return Some(time_tz::timezones::get_by_name(timezone));
        }
        (self.tz_env)().map(|name| system_zone_by_name(&name))
    }
}

#[derive(Default)]
struct TickTimezone {
    file_zone: Option<Option<&'static time_tz::Tz>>,
}

impl TickTimezone {
    async fn resolve(
        &mut self,
        source: &ScheduleZoneSource,
        timezone: &str,
    ) -> Result<Option<&'static time_tz::Tz>> {
        if let Some(zone) = source.configured(timezone).or(self.file_zone) {
            return Ok(zone);
        }
        let etc = source.etc.clone();
        let zone = tokio::task::spawn_blocking(move || system_zone_from_files(&etc)).await?;
        self.file_zone = Some(zone);
        Ok(zone)
    }
}

fn system_zone_from_files(etc: &Path) -> Option<&'static time_tz::Tz> {
    let name = std::fs::read_link(etc.join("localtime"))
        .ok()
        .and_then(|path| {
            path.to_str()?
                .rsplit_once("/zoneinfo/")
                .map(|(_, name)| name.to_owned())
        })
        .or_else(|| std::fs::read_to_string(etc.join("timezone")).ok())?;
    system_zone_by_name(&name)
}

fn system_zone_by_name(system_timezone: &str) -> Option<&'static time_tz::Tz> {
    let name = system_timezone.trim().trim_start_matches(':');
    let name = name
        .rsplit_once("/zoneinfo/")
        .map_or(name, |(_, name)| name);
    // An explicitly empty TZ selects UTC, as in the operating system.
    time_tz::timezones::get_by_name(if name.is_empty() { "UTC" } else { name })
}

/// Matches a five-field cron expression (minute hour day-of-month month
/// day-of-week) against a local wall-clock minute. Supports `*`, lists,
/// ranges and step values, mirroring `validate_schedule_cron`.
pub fn workflow_schedule_cron_matches(cron: &str, local: OffsetDateTime) -> bool {
    let fields = cron.split_whitespace().collect::<Vec<_>>();
    if fields.len() != 5 {
        return false;
    }

    let minute = i64::from(local.minute());
    let hour = i64::from(local.hour());
    let day_of_month = i64::from(local.day());
    let month = i64::from(u8::from(local.month()));
    let day_of_week = i64::from(local.weekday().number_days_from_sunday());

    let minute_matches = cron_field_matches(fields[0], minute, 0, 59);
    let hour_matches = cron_field_matches(fields[1], hour, 0, 23);
    let day_of_month_matches = cron_field_matches(fields[2], day_of_month, 1, 31);
    let month_matches = cron_field_matches(fields[3], month, 1, 12);
    // Both 0 and 7 mean Sunday in common cron dialects.
    let day_of_week_matches = cron_field_matches(fields[4], day_of_week, 0, 7)
        || (day_of_week == 0 && cron_field_matches(fields[4], 7, 0, 7));

    minute_matches && hour_matches && day_of_month_matches && month_matches && day_of_week_matches
}

fn cron_field_matches(field: &str, value: i64, min: i64, max: i64) -> bool {
    field.split(',').any(|part| {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => match step.parse::<i64>() {
                Ok(step) if step > 0 => (range, step),
                _ => return false,
            },
            None => (part, 1),
        };

        let (start, end) = if range == "*" {
            (min, max)
        } else if let Some((start, end)) = range.split_once('-') {
            match (start.parse::<i64>(), end.parse::<i64>()) {
                (Ok(start), Ok(end)) if start <= end => (start, end),
                _ => return false,
            }
        } else {
            match range.parse::<i64>() {
                // A bare value with a step (e.g. `9/2`) extends to the field max.
                Ok(start) if step > 1 => (start, max),
                Ok(start) => (start, start),
                Err(_) => return false,
            }
        };

        value >= start && value <= end && (value - start) % step == 0
    })
}

fn validate_schedule_cron(cron: &str) -> Result<()> {
    let fields = cron.split_whitespace().collect::<Vec<_>>();
    let valid = fields.len() == 5
        && fields.iter().all(|field| {
            !field.is_empty()
                && field.chars().all(|character| {
                    character.is_ascii_digit() || matches!(character, '*' | ',' | '-' | '/')
                })
        });
    if valid {
        Ok(())
    } else {
        Err(ControlPlaneError::InvalidInput("cron").into())
    }
}

fn validate_schedule_timezone(timezone: &str) -> Result<()> {
    let timezone = timezone.trim();
    let valid = timezone.is_empty()
        || timezone == "UTC"
        || timezone == "Etc/UTC"
        || timezone.split_once('/').is_some_and(|(region, name)| {
            matches!(
                region,
                "Africa"
                    | "America"
                    | "Antarctica"
                    | "Arctic"
                    | "Asia"
                    | "Atlantic"
                    | "Australia"
                    | "Europe"
                    | "Indian"
                    | "Pacific"
                    | "Etc"
            ) && name
                .split('/')
                .all(|part| !part.is_empty() && part.chars().all(is_timezone_name_character))
        });
    if valid {
        Ok(())
    } else {
        Err(ControlPlaneError::InvalidInput("timezone").into())
    }
}

fn is_timezone_name_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '+')
}
