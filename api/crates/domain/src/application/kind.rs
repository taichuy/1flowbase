use super::{ApplicationRecord, ApplicationType, WorkflowTriggerType};
use serde::{Deserialize, Serialize};

/// Exhaustive, ordered partition of valid application/trigger pairs.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ApplicationKind {
    AgentFlow,
    WorkflowExtension,
    WorkflowSchedule,
    WorkflowEvent,
    AgentLogs,
}

impl ApplicationKind {
    pub const ALL: [Self; 5] = [
        Self::AgentFlow,
        Self::WorkflowExtension,
        Self::WorkflowSchedule,
        Self::WorkflowEvent,
        Self::AgentLogs,
    ];
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AgentFlow => "agent_flow",
            Self::WorkflowExtension => "workflow_extension",
            Self::WorkflowSchedule => "workflow_schedule",
            Self::WorkflowEvent => "workflow_event",
            Self::AgentLogs => "agent_logs",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == value)
    }
    pub fn from_parts(
        application_type: ApplicationType,
        workflow_trigger_type: Option<WorkflowTriggerType>,
    ) -> Option<Self> {
        Self::ALL.into_iter().find(|k| {
            k.application_type() == application_type
                && k.workflow_trigger_type() == workflow_trigger_type
        })
    }
    pub const fn application_type(self) -> ApplicationType {
        match self {
            Self::AgentFlow => ApplicationType::AgentFlow,
            Self::AgentLogs => ApplicationType::AgentLogs,
            Self::WorkflowExtension | Self::WorkflowSchedule | Self::WorkflowEvent => {
                ApplicationType::Workflow
            }
        }
    }
    pub const fn workflow_trigger_type(self) -> Option<WorkflowTriggerType> {
        match self {
            Self::WorkflowExtension => Some(WorkflowTriggerType::Extension),
            Self::WorkflowSchedule => Some(WorkflowTriggerType::Schedule),
            Self::WorkflowEvent => Some(WorkflowTriggerType::Event),
            Self::AgentFlow | Self::AgentLogs => None,
        }
    }
}

impl ApplicationRecord {
    pub fn kind(&self) -> Option<ApplicationKind> {
        ApplicationKind::from_parts(self.application_type, self.workflow_trigger_type)
    }
}
