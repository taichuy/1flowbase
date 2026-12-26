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
    /// User-facing order shared by the creation form and the role scope editor.
    /// ALL keeps the independent persisted rules and wire order.
    pub const CATALOG: [Self; 5] = [
        Self::AgentFlow,
        Self::WorkflowSchedule,
        Self::WorkflowEvent,
        Self::WorkflowExtension,
        Self::AgentLogs,
    ];

    pub fn catalog_label(self, locale: &str) -> &'static str {
        let (en, zh) = match self {
            Self::AgentFlow => ("LLM Gateway", "LLM 网关"),
            Self::WorkflowSchedule => ("Scheduled Task", "定时任务"),
            Self::WorkflowEvent => ("Event Trigger", "事件触发"),
            Self::WorkflowExtension => ("API Extension", "API 扩展"),
            Self::AgentLogs => ("Log Collection", "日志采集"),
        };
        if locale == "zh_Hans" {
            zh
        } else {
            en
        }
    }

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

/// A registered application type or workflow subtype. Catalog order and message identity
/// preserve the public catalog contract independently of the scope picker's display order.
pub struct ApplicationKindNode {
    pub key: &'static str,
    pub application_type: ApplicationType,
    pub workflow_trigger_type: Option<WorkflowTriggerType>,
    pub kind: Option<ApplicationKind>,
    pub en_us: &'static str,
    pub zh_hans: &'static str,
    pub catalog_order: usize,
    pub children: &'static [Self],
}

impl ApplicationKindNode {
    const fn leaf(
        kind: ApplicationKind,
        en_us: &'static str,
        zh_hans: &'static str,
        catalog_order: usize,
    ) -> Self {
        Self {
            key: kind.as_str(),
            kind: Some(kind),
            application_type: kind.application_type(),
            workflow_trigger_type: kind.workflow_trigger_type(),
            en_us,
            zh_hans,
            catalog_order,
            children: &[],
        }
    }
    pub fn catalog_message(&self) -> &'static str {
        if self.kind == Some(ApplicationKind::WorkflowExtension) {
            "Extension"
        } else {
            self.en_us
        }
    }
}

pub const APPLICATION_KIND_TREE: &[ApplicationKindNode] = &[
    ApplicationKindNode::leaf(ApplicationKind::AgentFlow, "Agent Flow", "Agent 应用", 0),
    ApplicationKindNode::leaf(ApplicationKind::AgentLogs, "Agent Logs", "Agent 日志", 2),
    ApplicationKindNode {
        key: "workflow",
        application_type: ApplicationType::Workflow,
        workflow_trigger_type: None,
        kind: None,
        en_us: "Workflow",
        zh_hans: "工作流",
        catalog_order: 1,
        children: &[
            ApplicationKindNode::leaf(
                ApplicationKind::WorkflowExtension,
                "API Extension",
                "API 扩展",
                1,
            ),
            ApplicationKindNode::leaf(ApplicationKind::WorkflowEvent, "Event", "事件", 0),
            ApplicationKindNode::leaf(ApplicationKind::WorkflowSchedule, "Schedule", "定时任务", 2),
        ],
    },
];
